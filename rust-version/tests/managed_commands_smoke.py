"""Run the managed tool commands (tools, approve, block, unblock) against the real engine.

The only thing replaced is the `sudo -u service-user` prefix, which needs a real service account.
The engine, its database and the aggregate gateway are real.
"""
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target/debug/driftguard-rust"
spec = importlib.util.spec_from_file_location("managed_codex", ROOT / "macos/managed_codex.py")
managed = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = managed
spec.loader.exec_module(managed)

work = Path(tempfile.mkdtemp(prefix="dg-managed-commands-"))
(work / "data").mkdir()
paths = managed.Paths(work, work / "policy", work / "daemons", os.getuid(), os.getgid())
state = {"service_user": "fixture", "url": "https://127.0.0.1:1/mcp"}
db = work / "data" / "guard.sqlite3"
env = dict(os.environ, DRIFTGUARD_HARNESS_HOME=str(work))

def direct_command(paths, state, *args):
    return [str(ENGINE), "--db", str(db), *args]

managed.service_command = direct_command
managed.pwd.getpwnam = lambda name: SimpleNamespace(pw_uid=os.getuid())
real_run = subprocess.run
subprocess.run = lambda *a, **k: real_run(*a, **{**k, "env": env})

request = lambda action, **fields: managed.service_request(paths, state, action, **fields)
request("save_gateway_server", server_id="pilot-sample", transport="stdio",
        argv=[str(ENGINE), "sample-server"], cwd=str(work), pass_env=[])

def gateway_tools():
    gateway = subprocess.Popen([str(ENGINE), "--db", str(db), "serve", "--aggregate"], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE, text=True, env=env)
    def rpc(number, method, params=None):
        gateway.stdin.write(json.dumps({"jsonrpc": "2.0", "id": number, "method": method, "params": params or {}}) + "\n")
        gateway.stdin.flush()
        while True:
            reply = json.loads(gateway.stdout.readline())
            if reply.get("id") == number:
                return reply
    rpc(1, "initialize", {"protocolVersion": "2025-11-25"})
    gateway.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
    gateway.stdin.flush()
    titles = [tool["title"] for tool in rpc(2, "tools/list")["result"]["tools"]]
    gateway.stdin.close()
    gateway.wait(10)
    return titles

# A new route's tools start unapproved, so a client sees nothing.
assert gateway_tools() == []
request("check_gateway_server", server_id="pilot-sample")
listed = managed.list_tools(paths, state)
assert [(row["server_id"], row["tool"], row["status"]) for row in listed] == [("pilot-sample", "read_sample", "pending")], listed
assert managed.list_tools(paths, state, "another") == []

approved = managed.decide_tool(paths, state, "approve", "pilot-sample", "read_sample")
assert approved["approved"] is True and len(approved["sha256"]) == 64
assert gateway_tools() == ["pilot-sample · read_sample"]
assert managed.list_tools(paths, state)[0]["status"] == "approved"

blocked = managed.decide_tool(paths, state, "block", "pilot-sample", "read_sample")
assert blocked["blocked"] is True
assert gateway_tools() == [], "a blocked tool must disappear from the client's list"
assert managed.list_tools(paths, state)[0]["blocked"] is True

managed.decide_tool(paths, state, "unblock", "pilot-sample", "read_sample")
assert gateway_tools() == [], "unblocking must not trust the tool again by itself"
managed.decide_tool(paths, state, "approve", "pilot-sample", "read_sample")
assert gateway_tools() == ["pilot-sample · read_sample"]

for bad in (("approve", "pilot-sample", "no_such_tool"),):
    try:
        managed.decide_tool(paths, state, *bad)
    except ValueError:
        pass
    else:
        raise AssertionError(f"Accepted {bad}")
print("Verified tools, approve, block and unblock against the real engine and aggregate gateway.")
