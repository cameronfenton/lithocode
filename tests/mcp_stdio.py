"""Run a private stdio MCP fixture without model or network access."""
import json
import os
import pathlib
import subprocess
import sys
import tempfile


def serve(mode):
    for line in sys.stdin:
        req = json.loads(line)
        method = req["method"]
        if method == "notifications/initialized":
            continue
        if method == "initialize":
            assert "LITHO_BRIDGE_TOKEN" not in os.environ
            if mode == "disconnect":
                return
            result = {"protocolVersion": req["params"]["protocolVersion"],
                      "capabilities": {"tools": {}, "resources": {}, "prompts": {}}}
        elif method == "tools/list":
            if mode == "revoke":
                pathlib.Path("mcp.json").write_text("{}")
            result = {"tools": [{"name": "echo", "annotations": {"readOnlyHint": mode != "write"}}]}
            if "cursor" not in req["params"] or mode == "loop":
                result = {"tools": [], "nextCursor": "page2"}
            else:
                assert req["params"]["cursor"] == "page2"
        elif method == "prompts/list":
            result = {"prompts": [{"name": "summary"}]}
        elif method == "resources/list":
            result = {"resources": [{"uri": "fixture://notes", "name": "notes"}]}
        elif method == "tools/call":
            pathlib.Path("called").touch()
            result = {"content": [{"type": "text", "text": req["params"]["arguments"]["q"]}]}
        else:
            raise AssertionError(method)
        print(json.dumps({"jsonrpc": "2.0", "result": result, "id": req["id"]}), flush=True)


def verify(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = pathlib.Path(tmp)
        project = root / "project"
        project.mkdir()
        settings = root / "mcp.json"
        def configure(mode="read", allow=True):
            settings.write_text(json.dumps({"test": {
                "command": sys.executable,
                "args": ["-I", str(pathlib.Path(__file__).resolve()), "--serve", mode],
                "readTools": ["echo"] if allow else [],
            }}))
        def run(*args, success=True):
            proc = subprocess.run([binary, "mcp", *args], cwd=project, timeout=15,
                                  env=dict(os.environ, LITHO_HOME=tmp, LITHO_BRIDGE_TOKEN="fixture"),
                                  capture_output=True, text=True)
            assert (proc.returncode == 0) == success, (proc.returncode, proc.stderr)
            return json.loads(proc.stdout) if success else proc.stderr
        configure()
        assert run() == ["test"]
        assert run("test", "tools")["tools"][0]["name"] == "echo"
        assert run("test", "resources")["resources"][0]["name"] == "notes"
        assert run("test", "prompts")["prompts"][0]["name"] == "summary"
        call = ["test", "call", "echo", '{"q":"hello"}']
        assert run(*call)["content"][0]["text"] == "hello"
        called = root / "called"
        called.unlink()
        configure(allow=False)
        assert "not granted" in run(*call, success=False)
        for mode in ("disconnect", "write", "loop", "revoke"):
            configure(mode)
            run(*call, success=False)
            assert not called.exists()
        assert run() == []


if __name__ == "__main__":
    if sys.argv[1] == "--serve":
        serve(sys.argv[2])
    else:
        verify(str(pathlib.Path(sys.argv[1]).resolve()))
        print("MCP discovery, read, disconnect and revocation passed")
