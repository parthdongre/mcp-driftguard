"""Exercise the Claude Code policy install against a temporary filesystem.

With DRIFTGUARD_TEST_CLAUDE set to a Claude Code binary, also checks that the
generated server entry and CA setting connect a real Claude Code client to a real
DriftGuard HTTPS gateway. Claude Code reads managed-mcp.json only from the system
folder, so exclusive control itself is checked by setup on the user's Mac.
"""

import importlib.util
import json
import os
import secrets
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target/debug/driftguard-rust"
sys.path.insert(0, str(ROOT / "macos"))
spec = importlib.util.spec_from_file_location("managed_codex", ROOT / "macos/managed_codex.py")
installer = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = installer
spec.loader.exec_module(installer)
import pilot_bundle  # noqa: E402  (uses the managed_codex module loaded above)


def expect_error(text, action):
    try:
        action()
    except ValueError as error:
        assert text in str(error), error
    else:
        raise AssertionError(f"Expected an error containing {text!r}")


with tempfile.TemporaryDirectory(prefix="driftguard-claude-policy-") as directory:
    root = Path(directory)
    paths = installer.Paths(root / "install", root / "policy", root / "daemons",
                            os.getuid(), os.getgid(), root / "ClaudeCode")
    paths.install.mkdir()
    state = {"url": "https://127.0.0.1:8443/mcp", "service_user": "fixture-service"}
    mcp = paths.claude / installer.CLAUDE_MCP
    drop_in = paths.claude / installer.CLAUDE_SETTINGS

    # The gateway must pass its preflight before Claude Code depends on it.
    with patch.object(installer, "endpoint_catalog", side_effect=ValueError("Gateway offline")):
        expect_error("Gateway offline", lambda: installer.enable_claude(paths, state))
    assert not paths.claude.exists()

    with patch.object(installer, "endpoint_catalog", return_value=1):
        assert installer.enable_claude(paths, state) == 1
        expect_error("already installed", lambda: installer.enable_claude(paths, state))
    servers = json.loads(mcp.read_text())["mcpServers"]
    assert servers == {"driftguard": {"type": "http", "url": state["url"],
                                      "headersHelper": str(paths.install / "codex-headers")}}
    settings = json.loads(drop_in.read_text())
    assert settings["env"] == {"NODE_EXTRA_CA_CERTS": str(paths.install / "ca.pem")}
    assert settings["pluginConfigs"]["cc-plugin-sec-default@builtin"]["options"]["allowManagedModsOnly"] is True
    for path in (mcp, drop_in):
        assert path.stat().st_mode & 0o777 == 0o644
        assert "token" not in path.read_text().lower()

    # An edited policy is never removed silently.
    mcp.write_text(mcp.read_text() + " ")
    expect_error("changed since activation", lambda: installer.disable_claude(paths))
    assert drop_in.exists()
    mcp.write_text(mcp.read_text()[:-1])
    assert installer.disable_claude(paths) is True
    assert not paths.claude.exists(), "folders created by setup are removed again"
    assert installer.disable_claude(paths) is False

    # Someone else's Claude Code policy is left alone.
    paths.claude.mkdir()
    (paths.claude / "managed-settings.json").write_text('{"permissions":{"deny":["WebFetch"]}}')
    with patch.object(installer, "endpoint_catalog", return_value=1):
        assert installer.enable_claude(paths, state) == 1
        assert installer.disable_claude(paths) is True
    assert paths.claude.is_dir() and (paths.claude / "managed-settings.json").exists()
    assert not mcp.exists() and not (paths.claude / "managed-settings.d").exists()
    (paths.claude / "managed-settings.json").write_text('{"env":{"NODE_EXTRA_CA_CERTS":"/corp/ca.pem"}}')
    with patch.object(installer, "endpoint_catalog", return_value=1):
        expect_error("already sets NODE_EXTRA_CA_CERTS", lambda: installer.enable_claude(paths, state))
    (paths.claude / "managed-settings.json").unlink()
    mcp.write_text('{"mcpServers":{}}')
    with patch.object(installer, "endpoint_catalog", return_value=1):
        expect_error("already has an MCP policy", lambda: installer.enable_claude(paths, state))
    assert mcp.read_text() == '{"mcpServers":{}}'
    mcp.unlink()

    # Full removal takes the Claude Code policy out before the service it points at.
    with patch.object(installer, "endpoint_catalog", return_value=1):
        installer.enable_claude(paths, state)
    with patch.object(installer, "launchctl"):
        installer.remove_installation(paths)
    assert not mcp.exists() and not drop_in.exists() and not paths.install.exists()

# The desktop's "System enforcement" note must recognize exactly what the installer writes.
# Install both policies with the real installer code, copy them to the layout the engine reads
# under an isolated home, and ask the real engine.
import shutil  # noqa: E402

with tempfile.TemporaryDirectory(prefix="driftguard-status-roundtrip-") as directory:
    root = Path(directory)
    paths = installer.Paths(root / "install", root / "policy", root / "daemons",
                            os.getuid(), os.getgid(), root / "ClaudeCode")
    paths.install.mkdir()
    shutil.copy2(ENGINE, paths.install / "driftguard-rust")
    state = {"url": "https://127.0.0.1:8443/mcp", "service_user": "fixture-service"}

    def engine_status(home):
        reply = subprocess.run([ENGINE, "--db", str(home / "status.sqlite3")],
                               input=json.dumps({"action": "enforcement_status"}), capture_output=True,
                               text=True, env=dict(os.environ, DRIFTGUARD_HARNESS_HOME=str(home)), check=True)
        message = json.loads(reply.stdout)
        assert message["ok"], reply.stdout
        return message["data"]

    layout = root / "home"
    layout.mkdir()
    before = engine_status(layout)
    assert not before["codex"]["installed"] and not before["claude_code"]["installed"], before
    with patch.object(installer, "endpoint_catalog", return_value=1):
        installer.enable(paths, state)
        installer.enable_claude(paths, state)
    codex_file = layout / "system/etc/codex/requirements.toml"
    claude_file = layout / "system/Library/Application Support/ClaudeCode/managed-mcp.json"
    for target in (codex_file, claude_file):
        target.parent.mkdir(parents=True)
    shutil.copy2(paths.policy / "requirements.toml", codex_file)
    shutil.copy2(paths.claude / installer.CLAUDE_MCP, claude_file)
    after = engine_status(layout)
    assert after["codex"] == {"installed": True, "url": state["url"]}, after
    assert after["claude_code"] == {"installed": True, "url": state["url"]}, after
    # Removing the policies makes the note disappear.
    with patch.object(installer, "launchctl"):
        installer.remove_installation(paths)
    codex_file.unlink()
    claude_file.unlink()
    assert not engine_status(layout)["codex"]["installed"]

# The status parser reads `claude mcp list` output.
sample = ("Checking MCP server health\u2026\n\n"
          "driftguard: https://127.0.0.1:8443/mcp (HTTP) - \u2714 Connected\n"
          "other: https://example.test/mcp (HTTP) - \u2718 Failed to connect\n"
          "slow: https://127.0.0.1:9/mcp (HTTP) - ! Connected \u00b7 tools fetch failed \u2014 Request timed out\n")
with patch.object(pilot_bundle.subprocess, "run", return_value=SimpleNamespace(stdout=sample)):
    routes = pilot_bundle.claude_routes(Path("claude"), Path(tempfile.gettempdir()))
assert set(routes) == {"driftguard", "other", "slow"}
assert pilot_bundle.connected(routes["driftguard"])
assert pilot_bundle.connected("\u2713 Connected")  # Claude Code 2.1.78
assert not pilot_bundle.connected(routes["other"]) and not pilot_bundle.connected(routes["slow"])

claude = os.environ.get("DRIFTGUARD_TEST_CLAUDE")
if claude:
    with tempfile.TemporaryDirectory(prefix="driftguard-claude-live-") as directory:
        root = Path(directory)
        ext = root / "server.ext"
        ext.write_text("basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\n"
                       "extendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n")
        quiet = {"check": True, "capture_output": True}
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                        "-subj", "/CN=DriftGuard test CA", "-addext", "basicConstraints=critical,CA:TRUE",
                        "-addext", "keyUsage=critical,keyCertSign,cRLSign",
                        "-keyout", root / "ca.key", "-out", root / "ca.pem"], **quiet)
        subprocess.run(["openssl", "req", "-new", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=127.0.0.1",
                        "-keyout", root / "key.pem", "-out", root / "server.csr"], **quiet)
        subprocess.run(["openssl", "x509", "-req", "-in", root / "server.csr", "-CA", root / "ca.pem",
                        "-CAkey", root / "ca.key", "-CAcreateserial", "-days", "1", "-extfile", ext,
                        "-out", root / "cert.pem"], **quiet)
        token = secrets.token_urlsafe(32)
        (root / "token").write_text(token)
        (root / "token").chmod(0o600)
        helper = root / "headers"
        helper.write_text(f"#!/bin/sh\nprintf '{{\"Authorization\":\"Bearer %s\"}}\\n' \"$(cat '{root}/token')\"\n")
        helper.chmod(0o755)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        env = dict(os.environ, DRIFTGUARD_HARNESS_HOME=str(root))
        database = ["--db", str(root / "guard.sqlite3")]
        for request in ({"action": "set_approval_mode", "mode": "all_eligible"},
                        {"action": "save_gateway_server", "server_id": "sample", "transport": "stdio",
                         "argv": [str(ENGINE), "sample-server"], "cwd": str(root), "pass_env": []}):
            reply = subprocess.run([ENGINE, *database], input=json.dumps(request), capture_output=True,
                                   text=True, env=env, check=True)
            assert json.loads(reply.stdout)["ok"], reply.stdout
        gateway = subprocess.Popen([ENGINE, *database, "serve", "--https", f"127.0.0.1:{port}",
                                    root / "cert.pem", root / "key.pem", root / "token"], env=env,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            for _ in range(100):
                with socket.socket() as probe:
                    if probe.connect_ex(("127.0.0.1", port)) == 0:
                        break
                time.sleep(0.1)
            # The same entry and CA setting that enable_claude writes, pointed at test files.
            live_paths = installer.Paths(root, root, root, os.getuid(), os.getgid(), root)
            files = installer.claude_policy(live_paths, {"url": f"https://127.0.0.1:{port}/mcp"})
            entry = json.loads(files[installer.CLAUDE_MCP])["mcpServers"]["driftguard"]
            entry["headersHelper"] = str(helper)
            ca = json.loads(files[str(installer.CLAUDE_SETTINGS)])["env"]
            config = root / "claude"
            config.mkdir()
            (config / ".claude.json").write_text(json.dumps({"mcpServers": {"driftguard": entry}}))
            routes = pilot_bundle.claude_routes(Path(claude), config)
            assert not pilot_bundle.connected(routes["driftguard"]), "the private CA is needed"
            routes = pilot_bundle.claude_routes(Path(claude), config, extra_env=ca)
            assert pilot_bundle.connected(routes["driftguard"]), routes
            from claude_client_fixture import run_client

            def bridge(action, **fields):
                reply = subprocess.run(
                    [ENGINE, *database], input=json.dumps(dict(action=action, **fields)),
                    capture_output=True, text=True, env=env, check=True, timeout=15,
                )
                return json.loads(reply.stdout)["data"]

            run_client(Path(claude), config, entry, ca, expect_tool=True)
            before = bridge("sentinel_calls")
            assert len(before) == 1 and before[0]["state"] == "completed", before
            route = {"server_id": before[0]["source"], "tool_name": "read_sample"}
            bridge("set_approval_mode", mode="manual")
            bridge("block_tool_all", **route)
            run_client(Path(claude), config, entry, ca, expect_tool=False)
            bridge("unblock_tool_all", **route)
            run_client(Path(claude), config, entry, ca, expect_tool=False)
            assert bridge("sentinel_calls") == before
            version = bridge("review", **route)
            bridge("approve", **route, expected_sha256=version["sha256"],
                   expected_revision=version["revision"])
            run_client(Path(claude), config, entry, ca, expect_tool=True)
            calls = bridge("sentinel_calls")
            assert len(calls) == 2 and calls[0]["state"] == "completed", calls
            assert bridge("verify_audit")["ok"]
            (root / "token").write_text(secrets.token_urlsafe(32))
            routes = pilot_bundle.claude_routes(Path(claude), config, extra_env=ca)
            assert not pilot_bundle.connected(routes["driftguard"]), "a wrong credential is refused"
            (root / "token").write_text(token)
            gateway.terminate()
            gateway.wait(timeout=10)
            routes = pilot_bundle.claude_routes(Path(claude), config, extra_env=ca)
            assert "driftguard" in routes, "Claude Code should still list the configured route"
            assert not pilot_bundle.connected(routes["driftguard"]), "a stopped gateway is unreachable"
        finally:
            if gateway.poll() is None:
                gateway.terminate()
                gateway.wait(timeout=10)
    print("Verified real Claude Code HTTPS tool calls, block and reapproval, authentication and service-down behavior.")

print("Verified Claude Code policy install, conflict refusal, edit protection and removal.")
