"""Interrupt a real local CLI after a fixture tool writes, then reopen its checkpoint."""
import contextlib
import http.server
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import tempfile
import threading
import time


class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"loaded":true,"model":"fixture","max_context":32768}')

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/v1/messages/count_tokens":
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b'{"input_tokens":64}')
            return
        self.server.calls.append(body)
        if len(self.server.calls) == 3:
            self.server.after_write.set()
            self.server.release.wait(20)
            return
        assert self.path == "/v1/messages"
        block = {"type": "text", "text": "checkpoint saved"}
        stop = "end_turn"
        if len(self.server.calls) == 2:
            block = {"type": "tool_use", "id": "one", "name": "create_file",
                     "input": {"path": "note.txt", "content": "once"}}
            stop = "tool_use"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in [{"type": "content_block_start", "content_block": block},
                      {"type": "message_delta", "delta": {"stop_reason": stop}},
                      {"type": "message_stop"}]:
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


@contextlib.contextmanager
def terminal(binary, root, port):
    master, slave = pty.openpty()
    import fcntl
    import struct
    import termios
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
    env = dict(os.environ, HOME=str(root), LITHO_HOME=str(root / "config"),
               LITHO_URL=f"http://127.0.0.1:{port}", TERM="xterm-256color")
    env.pop("NO_COLOR", None)
    proc = subprocess.Popen([binary, "--tools", "ask", "--no-instructions"], cwd=root, env=env, stdin=slave,
                            stdout=slave, stderr=slave, start_new_session=True)
    os.close(slave)
    try:
        banner = until(master, b"/help")
        # Red Panda text palette uses 256-color SGR; the logo fallback uses
        # truecolor SGR. Accept either banner layout.
        assert b"\x1b[38;5;" in banner or b"\x1b[38;2;" in banner
        yield master
    finally:
        proc.kill()
        proc.wait(timeout=5)
        os.close(master)


def until(fd, needle):
    end = time.monotonic() + 10
    buf = bytearray()
    while needle not in buf:
        if not select.select([fd], [], [], max(0, end - time.monotonic()))[0]:
            print(f"::error::Restart test timed out waiting for {needle!r}. Last output {bytes(buf[-300:])!r}", flush=True)
            raise AssertionError((needle, buf[-500:]))
        buf.extend(os.read(fd, 8192))
    return buf


with tempfile.TemporaryDirectory() as tmp, http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
    root = Path(tmp)
    binary = Path(sys.argv[1]).resolve()
    server.calls = []
    server.after_write = threading.Event()
    server.release = threading.Event()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with terminal(binary, root, server.server_port) as fd:
            os.write(fd, b"first\r")
            until(fd, b"checkpoint saved")
            deadline = time.monotonic() + 5
            while not list((root / "config").rglob("*.json")):
                assert time.monotonic() < deadline
                time.sleep(0.02)
            os.write(fd, b"create a note\r")
            until(fd, b"Approve?")
            os.write(fd, b"y")
            assert server.after_write.wait(10)
            assert (root / "note.txt").read_text() == "once"
        server.release.set()
        (root / "note.txt").write_text("manual edit")
        with terminal(binary, root, server.server_port) as fd:
            os.write(fd, b"/status\r")
            until(fd, b"2 messages")
            assert len(server.calls) == 3
            assert (root / "note.txt").read_text() == "manual edit"
    finally:
        server.release.set()
        server.shutdown()
