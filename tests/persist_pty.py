"""Exercise the /persist loop in a real pseudo-terminal against a fake model.

Checks task order and dependency gating, context reset between tasks, the
verification gate feeding failures back until tests pass, /health backoff
delays, and the three-attempt cap on a failing task.

Linux uses the standard `pty` module; Windows needs `pywinpty`.
"""
import http.server
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import time

DELAYS = []


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        assert self.path == "/health"
        self.server.health_times.append(time.monotonic())
        n = len(self.server.health_times)
        loaded = n == 1 or n >= 4
        self.send_response(200)
        self.end_headers()
        body = {"loaded": loaded, "model": "fixture", "max_context": 32768}
        self.wfile.write(json.dumps(body).encode())

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/v1/messages/count_tokens":
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b'{"input_tokens":64}')
            return
        assert self.path == "/v1/messages"
        self.server.calls.append(body)
        user = body["messages"][-1]["content"]
        text = user if isinstance(user, str) else json.dumps(user)
        if "Failing task" in text:
            self.send_response(500)
            self.end_headers()
            self.wfile.write(b"MODEL_OUTAGE_MARKER")
            return
        block = {"type": "text", "text": "work done"}
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in [
            {"type": "content_block_start", "content_block": block},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}},
            {"type": "message_stop"},
        ]:
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


class Terminal:
    def __init__(self, binary, root, port, extra_args=None):
        env = dict(
            os.environ,
            HOME=str(root),
            USERPROFILE=str(root),
            LITHO_HOME=str(root / "config"),
            LITHO_URL=f"http://127.0.0.1:{port}",
            TERM="xterm-256color",
        )
        env.pop("NO_COLOR", None)
        args = [
            str(binary),
            *(extra_args or ["--tools", "ask", "--no-instructions"]),
        ]
        if os.name == "nt":
            import winpty

            self.proc = winpty.PtyProcess.spawn(
                args, cwd=str(root), env=env, dimensions=(50, 120)
            )
            self.win = True
        else:
            import fcntl
            import pty
            import struct
            import subprocess
            import termios

            self.master, slave = pty.openpty()
            fcntl.ioctl(
                slave, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 120, 0, 0)
            )
            self.proc = subprocess.Popen(
                args,
                cwd=root,
                env=env,
                stdin=slave,
                stdout=slave,
                stderr=slave,
                start_new_session=True,
            )
            os.close(slave)
            self.win = False
        self.buf = bytearray()

    def read_until(self, needle, timeout=30):
        end = time.monotonic() + timeout
        start = len(self.buf)
        while needle not in self.buf[start:]:
            if time.monotonic() > end:
                print(
                    f"::error::persist test timed out waiting for {needle!r}. "
                    f"Last output {bytes(self.buf[-400:])!r}",
                    flush=True,
                )
                raise AssertionError((needle, self.buf[-500:]))
            try:
                if self.win:
                    if not self.proc.isalive():
                        raise EOFError(self.buf[-500:])
                    data = self.proc.read(4096)
                else:
                    import select

                    ready = select.select([self.master], [], [], 0.1)[0]
                    if not ready:
                        continue
                    data = os.read(self.master, 4096)
                if not data:
                    continue
            except EOFError:
                raise
            except Exception:
                time.sleep(0.02)
                continue
            self.buf.extend(
                data if isinstance(data, bytes) else data.encode("utf-8", "replace")
            )
        data = bytes(self.buf[start:])
        del self.buf[start:]
        return data

    def send(self, text):
        if self.win:
            self.proc.write(text)
        else:
            os.write(self.master, text.encode())

    def close(self):
        try:
            self.proc.kill()
            self.proc.wait(timeout=5)
        except Exception:
            pass
        if not self.win:
            try:
                os.close(self.master)
            except OSError:
                pass


def run(binary, server):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        (root / "verify.py").write_text(
            "from pathlib import Path\n"
            "import sys\n"
            "p = Path('counter.txt')\n"
            "n = int(p.read_text()) if p.exists() else 0\n"
            "n += 1\n"
            "p.write_text(str(n))\n"
            "if n <= 2:\n"
            "    print(f'VERIFY_FAIL_MARKER failed on run {n}', file=sys.stderr)\n"
            "    sys.exit(1)\n"
            "print('tests passed')\n"
        )
        verify = "python verify.py"
        term = Terminal(binary, root, server.server_port)
        server.terminal = term
        try:
            term.read_until(b"/help")
            for cmd in [
                "/task First task",
                "/task Second task",
                "/task Failing task",
                "/depends 2 1",
                "/depends 3 2",
            ]:
                term.send(cmd + "\r")
                term.read_until(b"Added task" if cmd.startswith("/task ") else b"Task updated")
            term.send("/tasks\r")
            term.read_until(b"Tasks: 1 open, 0 done, 2 blocked")
            term.send(f"/persist {verify}\r")
            out = term.read_until(b"Persist finished.", timeout=60)
            assert b"Task 1 done" in out, out[-800:]
            assert b"Task 2 done" in out, out[-800:]
            assert b"Task 3 failed after 3 attempts" in out, out[-800:]
            term.send("/tasks\r")
            term.read_until(b"Tasks: 1 open, 2 done, 0 blocked")
            term.send("/exit\r")
        finally:
            term.close()

        calls = server.calls
        assert len(calls) == 7, [c["messages"][-1]["content"] for c in calls]
        prompts = [
            c["messages"][-1]["content"] for c in calls
        ]
        assert prompts[0] == "First task", prompts[0]
        for i, run_no in [(1, 1), (2, 2)]:
            assert "Previous attempt failed verification" in prompts[i], prompts[i]
            assert f"VERIFY_FAIL_MARKER failed on run {run_no}" in prompts[i], prompts[i]
        assert "Completed tasks so far:" in prompts[3], prompts[3]
        assert "- First task" in prompts[3], prompts[3]
        assert "- Second task" not in prompts[3], prompts[3]
        assert "Now do this task: Second task" in prompts[3], prompts[3]
        for prompt in prompts[4:]:
            assert "Completed tasks so far:" in prompt, prompt
            assert "- First task" in prompt and "- Second task" in prompt, prompt
            assert "Now do this task: Failing task" in prompt, prompt
        # Context resets between tasks and attempts: only the current prompt.
        for c in calls:
            assert len(c["messages"]) == 1, c["messages"]
            assert c["messages"][0]["role"] == "user"
        # /health backoff: startup ok, then two not-loaded checks 200ms/400ms apart.
        times = server.health_times
        assert len(times) >= 4, times
        first_gap = times[2] - times[1]
        second_gap = times[3] - times[2]
        assert first_gap >= 0.15, first_gap
        assert second_gap >= 0.35, second_gap
        assert second_gap > first_gap, (first_gap, second_gap)
        # Tests ran twice with failures then passed for task 1, ran once more
        # for task 2, and never ran for task 3 because its turns all failed.
        assert (root / "counter.txt").read_text().strip() == "4"


if __name__ == "__main__":
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.health_times = []
        server.calls = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(Path(sys.argv[1]).resolve(), server)
            print("persist live acceptance passed")
        finally:
            if getattr(server, "terminal", None):
                server.terminal.close()
            server.shutdown()
