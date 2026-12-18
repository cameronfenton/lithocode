"""Live Ctrl+O check: tool details start collapsed, expand, and persist across turns."""
import http.server
import json
import os
from pathlib import Path
import sys
import tempfile
import threading

from persist_pty import Terminal


class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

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
        assert self.path == "/v1/messages"
        self.server.calls.append(body)
        last = body["messages"][-1]["content"]
        if isinstance(last, list):
            block = {"type": "text", "text": "read complete"}
            stop = "end_turn"
        else:
            block = {
                "type": "tool_use",
                "id": f"t{len(self.server.calls)}",
                "name": "read_file",
                "input": {"path": "note.txt"},
            }
            stop = "tool_use"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in [
            {"type": "content_block_start", "content_block": block},
            {"type": "message_delta", "delta": {"stop_reason": stop}},
            {"type": "message_stop"},
        ]:
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


def ask(term, prompt, expected_bytes, timeout=20):
    term.send(prompt + "\r")
    return term.read_until(expected_bytes, timeout=timeout)


with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
    server.calls = []
    threading.Thread(target=server.serve_forever, daemon=True).start()
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        (root / "note.txt").write_text("alpha\n")
        term = Terminal(
            binary,
            root,
            server.server_port,
            ["--tools", "read", "--no-instructions"],
        )
        server.terminal = term
        try:
            term.read_until(b"/help")
            # Default: collapsed. Tool name shows, arguments do not.
            out = ask(term, "check note", b"read complete")
            assert b"read_file" in out, out[-600:]
            assert b"path note.txt" not in out, out[-600:]

            # Ctrl+O expands; details show on the next turn.
            term.send("\x0f")
            out = term.read_until(b"Tool details expanded")
            assert b"expanded" in out
            out = ask(term, "check again", b"read complete")
            assert b"path note.txt" in out, out[-800:]
            # Choice persists: no second toggle needed.
            out = ask(term, "check third time", b"read complete")
            assert b"path note.txt" in out, out[-800:]

            # Ctrl+O collapses again; details stay hidden on later turns.
            term.send("\x0f")
            out = term.read_until(b"Tool details collapsed")
            assert b"collapsed" in out
            out = ask(term, "check once more", b"read complete")
            assert b"read_file" in out and b"path note.txt" not in out, out[-800:]
            term.send("/exit\r")
        finally:
            term.close()
            server.terminal = None
    print("details toggle live acceptance passed")
    server.shutdown()
