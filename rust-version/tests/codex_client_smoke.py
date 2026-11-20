"""Exercise one real Codex client against a local gateway with a counted provider."""

import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading


ENGINE = Path(__file__).resolve().parents[1] / "target/debug/driftguard-rust"
TOOL = "read_fixture"
EXPECTED = "DriftGuard fixture result"


def provider():
    for line in sys.stdin:
        request = json.loads(line)
        if "id" not in request:
            continue
        method = request["method"]
        if method == "initialize":
            result = {
                "protocolVersion": request["params"]["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "counted-fixture", "version": "1"},
            }
        elif method == "tools/list":
            result = {"tools": [{
                "name": TOOL,
                "description": "Read a fixed fixture note.",
                "inputSchema": {"type": "object", "additionalProperties": False},
            }]}
        elif method == "tools/call":
            assert request["params"]["name"] == TOOL
            with Path("invocations").open("a") as log:
                log.write("call\n")
            result = {"content": [{"type": "text", "text": EXPECTED}]}
        else:
            raise ValueError(f"Unexpected fixture method: {method}")
        print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)


def verify(binary, root):
    home = root / "config"
    home.mkdir()
    db = root / "review.sqlite3"
    profile = root / "profile.json"
    profile.write_text(json.dumps({
        "server_id": "fixture", "cwd": str(root),
        "argv": [sys.executable, str(Path(__file__).resolve()), "--provider"],
    }))
    env = dict(os.environ, CODEX_HOME=str(home), DRIFTGUARD_HARNESS_HOME=str(root))
    (home / "config.toml").write_text(
        "[features]\napps=false\nplugins=false\n[mcp_servers.fixture]\n"
        f"command={json.dumps(str(ENGINE))}\n"
        f"args={json.dumps(['--db', str(db), 'serve', str(profile)])}\n"
    )
    route = {"server_id": "gateway:direct:fixture", "tool_name": TOOL}

    def bridge(action, **fields):
        response = subprocess.run(
            [ENGINE, "--db", db], input=json.dumps(dict(action=action, **fields)),
            capture_output=True, text=True, env=env, timeout=15, check=True,
        )
        reply = json.loads(response.stdout)
        assert reply["ok"], (action, reply.get("error"))
        return reply["data"]

    def approve():
        version = bridge("review", **route)
        bridge("approve", **route, expected_sha256=version["sha256"],
               expected_revision=version["revision"])

    with subprocess.Popen(
        [binary, "app-server", "--strict-config"], cwd=root, env=env,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
    ) as client:
        replies = queue.Queue()
        sequence = 0

        def read_replies():
            for line in client.stdout:
                replies.put(line)
            replies.put(None)

        threading.Thread(target=read_replies, daemon=True).start()

        def rpc(method, *, notification=False, **params):
            nonlocal sequence
            message = {"method": method, "params": params}
            if not notification:
                sequence += 1
                message["id"] = sequence
            client.stdin.write(json.dumps(message) + "\n")
            client.stdin.flush()
            if notification:
                return None
            while True:
                line = replies.get(timeout=25)
                assert line is not None, f"Codex exited during {method}"
                reply = json.loads(line)
                if reply.get("id") == sequence:
                    return reply

        try:
            assert "result" in rpc("initialize", clientInfo={"name": "driftguard-smoke", "version": "1"})
            rpc("initialized", notification=True)
            thread = rpc("thread/start", cwd=str(root), ephemeral=True, sandbox="read-only",
                         approvalPolicy="never")["result"]["thread"]["id"]
            catalog = rpc("mcpServerStatus/list", threadId=thread, detail="toolsAndAuthOnly", limit=100)
            assert not any(server["tools"] for server in catalog["result"]["data"])

            def call():
                return rpc("mcpServer/tool/call", threadId=thread, server="fixture", tool=TOOL, arguments={})

            def expect_success():
                result = call()["result"]
                assert not result.get("isError") and result["content"][0]["text"] == EXPECTED

            def expect_denial(reason):
                reply = call()
                assert "error" in reply or reply["result"].get("isError")
                latest = bridge("sentinel_calls")[0]
                assert latest["reason"] == reason
                receipt = bridge("sentinel_evidence", call_id=latest["id"])["receipt"]
                assert receipt["delivery"] == "withheld"
                assert (root / "invocations").read_text() == "call\n"

            approve()
            expect_success()
            bridge("sentinel_stop", server_id=route["server_id"])
            expect_denial("server_stopped")
            bridge("sentinel_resume", server_id=route["server_id"])
            bridge("block_tool_all", **route)
            expect_denial("tool_blocked")
            bridge("unblock_tool_all", **route)
            expect_denial("version_not_approved")
            approve()
            expect_success()
            assert (root / "invocations").read_text() == "call\ncall\n"
            assert bridge("verify_audit")["ok"]
        finally:
            client.terminate()
            try:
                client.wait(timeout=5)
            except subprocess.TimeoutExpired:
                client.kill()
                client.wait(timeout=5)


if __name__ == "__main__":
    if sys.argv[1:] == ["--provider"]:
        provider()
    else:
        codex = os.environ.get("DRIFTGUARD_TEST_CODEX") or shutil.which("codex")
        if not codex:
            raise SystemExit("Install Codex CLI or set DRIFTGUARD_TEST_CODEX to its executable.")
        with tempfile.TemporaryDirectory(prefix="driftguard-real-codex-") as directory:
            verify(codex, Path(directory))
        print("Verified real Codex: approval, server stop, tool block, reapproval, provider count and audit.")
