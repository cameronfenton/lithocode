"""Exercise the same PTY window changes sent by mobile SSH clients on Linux."""
import fcntl
import http.server
import json
import os
import pathlib
import pty
import select
import signal
import struct
import sys
import tempfile
import termios
import threading
import time


class Health(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        self.server.posts += 1
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert self.path == "/v1/messages" and "tools" not in request
        assert request["messages"] == [{"role": "user", "content": "plan"}]
        answer = json.dumps([{"question": "Which client?", "choices": ["Desktop", "Mobile"]},
                             {"question": "Which language?", "choices": ["Rust", "Java"]}])
        events = [
            {"type": "content_block_start", "content_block": {"type": "text", "text": answer}},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}},
            {"type": "message_stop"},
        ]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in events:
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())

    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"loaded":true,"model":"fixture","max_context":131072}')


def resize(fd, rows, cols):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))


def read_until(fd, marker):
    deadline = time.monotonic() + 8
    data = bytearray()
    while marker not in data:
        if not select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            print(f"::error::PTY timeout waiting for {marker!r}. Last output {bytes(data[-300:])!r}", flush=True)
            raise AssertionError((marker, data[-500:]))
        chunk = os.read(fd, 4096)
        if not chunk:
            raise EOFError(data[-500:])
        data.extend(chunk)
    return data


binary = pathlib.Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as home, http.server.HTTPServer(("127.0.0.1", 0), Health) as server:
    server.posts = 0
    pid, fd = pty.fork()
    if pid == 0:
        resize(0, 30, 38)
        os.chdir(home)
        os.environ.update(HOME=home, LITHO_URL=f"http://127.0.0.1:{server.server_port}", TERM="xterm-256color")
        os.execv(binary, [str(binary), "--ephemeral", "--tools", "none"])
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        read_until(fd, b"> ")
        os.write(fd, b"/survey plan\r")
        read_until(fd, b"Desktop")
        os.write(fd, b"\r")
        read_until(fd, b"Rust")
        os.write(fd, b"=Kotlin\r")
        response = read_until(fd, b"Review the draft")
        assert b"Which language? Kotlin" in response, response
        assert b"Which client? Desktop" in response, response
        os.write(fd, b"\x15/status\r")
        read_until(fd, b"0 messages")
        assert server.posts == 1
        draft = b"mobile-ssh-draft"
        os.write(fd, draft)
        read_until(fd, draft)
        for rows, cols in [(12, 38), (12, 22), (15, 72), (30, 38)]:
            resize(fd, rows, cols)
            # The framed composer wraps the draft inside its border at 22 cols.
            marker = draft if cols >= 24 else draft[:-1]
            output = read_until(fd, marker)
            assert b"\x1b[2J" not in output, output
        # A long draft wraps above the status line and survives paging.
        os.write(fd, b"-continued-across-the-next-line")
        read_until(fd, b"next-line")
        os.write(fd, b"\x15/help\r")
        read_until(fd, b"/quit")
        resize(fd, 8, 38)
        read_until(fd, b"> ")
        os.write(fd, b"\x1b[5~")
        read_until(fd, b"PgDn")
        os.write(fd, b"\x1b[6~")
        read_until(fd, b"/help")
        os.write(fd, b"\x15/history\r")
        read_until(fd, b"t show tools")
        os.write(fd, b"t")
        read_until(fd, b"t hide tools")
        resize(fd, 10, 20)
        read_until(fd, b"q exit")
        os.write(fd, b"q")
        read_until(fd, b"> ")
    finally:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        os.close(fd)
        server.shutdown()
