"""Exercise the same PTY window changes sent by mobile SSH clients on Linux."""
import fcntl
import http.server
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
            raise AssertionError((marker, data[-500:]))
        chunk = os.read(fd, 4096)
        if not chunk:
            raise EOFError(data[-500:])
        data.extend(chunk)
    return data


binary = pathlib.Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as home, http.server.HTTPServer(("127.0.0.1", 0), Health) as server:
    pid, fd = pty.fork()
    if pid == 0:
        resize(0, 30, 38)
        os.chdir(home)
        os.environ.update(HOME=home, LITHO_URL=f"http://127.0.0.1:{server.server_port}", TERM="xterm-256color")
        os.execv(binary, [str(binary), "--ephemeral", "--tools", "none"])
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        read_until(fd, b"> ")
        draft = b"mobile-ssh-draft"
        os.write(fd, draft)
        read_until(fd, draft)
        for rows, cols in [(12, 38), (12, 22), (15, 72), (30, 38)]:
            resize(fd, rows, cols)
            output = read_until(fd, draft)
            assert b"\x1b[2J" not in output, output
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
