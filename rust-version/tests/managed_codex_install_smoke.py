"""Exercise the macOS installer against a temporary filesystem and mocked launchd."""

import importlib.util
import json
import os
import plistlib
import secrets
import sys
import tempfile
import tomllib
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("managed_codex", ROOT / "macos/managed_codex.py")
installer = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = installer
spec.loader.exec_module(installer)

with tempfile.TemporaryDirectory(prefix="driftguard-managed-test-") as directory:
    root = Path(directory)
    paths = installer.Paths(root / "install", root / "policy", root / "daemons",
                            os.getuid(), os.getgid())
    paths.policy.mkdir()
    requirements = paths.policy / "requirements.toml"
    defaults = paths.policy / "managed_config.toml"
    former_requirements = b'[features]\r\nhooks = false\r\n[mcp_servers.other.identity]\r\nurl = "https://example.test/mcp"\r\n'
    former_defaults = b'[mcp_servers.other]\nurl = "https://example.test/mcp"\n'
    requirements.write_bytes(former_requirements)
    defaults.write_bytes(former_defaults)
    asset = root / "fixture"
    asset.write_text("fixture")
    token = root / "token"
    token.write_text(secrets.token_urlsafe(32))
    options = SimpleNamespace(
        service_user="fixture-service", port=8443,
        engine=ROOT / "target/debug/driftguard-rust",
        certificate=asset, key=asset, ca=asset, token_file=token,
    )
    account = SimpleNamespace(pw_uid=os.getuid(), pw_gid=os.getgid())
    with installer.installation_lock(paths), patch.object(installer.pwd, "getpwnam", return_value=account), patch.object(installer, "launchctl") as launch:
        state = installer.stage(paths, options)
        launch.assert_called_once_with("bootstrap", "system", str(paths.daemons / f"{installer.LABEL}.plist"))
        with (paths.daemons / f"{installer.LABEL}.plist").open("rb") as stream:
            daemon = plistlib.load(stream)
        assert daemon["UserName"] == "fixture-service"
        assert daemon["ProgramArguments"][4:6] == ["--https", "127.0.0.1:8443"]
        assert requirements.read_bytes() == former_requirements
        assert defaults.read_bytes() == former_defaults

        with patch.object(installer, "endpoint_catalog", side_effect=ValueError("Gateway offline")):
            try:
                installer.enable(paths, state)
            except ValueError as error:
                assert str(error) == "Gateway offline"
            else:
                raise AssertionError("Enabled enforcement without a healthy gateway")
        assert requirements.read_bytes() == former_requirements

        with patch.object(installer, "endpoint_catalog", return_value=1):
            assert installer.enable(paths, state) == 1
        policy = tomllib.loads(requirements.read_text())
        assert policy["features"] == {"hooks": False, "apps": False, "plugins": False}
        assert set(policy["mcp_servers"]) == {"driftguard"}
        assert policy["mcp_servers"]["driftguard"]["identity"]["url"] == state["url"]
        config = tomllib.loads(defaults.read_text())
        assert config["mcp_servers"]["driftguard"]["required"] is True
        assert config["mcp_servers"]["other"]["url"] == "https://example.test/mcp"

        backup_file = paths.install / "policy-backup.json"
        backup = json.loads(backup_file.read_text())
        installed_requirements = requirements.read_bytes()
        requirements.write_bytes(installed_requirements + b"# changed by an administrator\n")
        try:
            installer.restore(paths, backup)
        except ValueError as error:
            assert "changed since activation" in str(error)
        else:
            raise AssertionError("Replaced a policy edited after activation")
        requirements.write_bytes(installed_requirements)
        installer.restore(paths, backup)
        assert requirements.read_bytes() == former_requirements
        assert defaults.read_bytes() == former_defaults
        assert not backup_file.exists()

        installed_engine = paths.install / "driftguard-rust"
        original_engine = installed_engine.read_bytes()
        replacement_engine = root / "replacement"
        replacement_engine.write_bytes(b"replacement")
        # Re-approving the sample needs a real engine. engine_upgrade_smoke.py covers it with one.
        reapprove = patch.object(installer, "reapprove_sample", return_value=True)
        reapprove.start()
        with patch.object(installer, "endpoint_catalog", side_effect=ValueError("Gateway offline")):
            try:
                installer.upgrade_engine(paths, state, replacement_engine)
            except ValueError as error:
                assert str(error) == "Gateway offline"
            else:
                raise AssertionError("Kept an engine that failed its preflight")
        assert installed_engine.read_bytes() == original_engine
        with patch.object(installer, "endpoint_catalog", return_value=1):
            installer.upgrade_engine(paths, state, replacement_engine)
        assert installed_engine.read_bytes() == replacement_engine.read_bytes()
        reapprove.stop()

        server = "provider-docs"
        url = "https://example.test/mcp"
        rows = []
        connection_state = "catalog_ready"

        def engine(command, *, input, cwd, **kwargs):
            assert cwd == paths.install
            assert command[:5] == ["/usr/bin/sudo", "-H", "-u", options.service_user, "--"]
            assert command[5:] == [str(paths.install / "driftguard-rust"), "--db",
                                  str(paths.install / "data" / "guard.sqlite3")]
            request = json.loads(input)
            action = request["action"]
            if action == "save_gateway_server":
                assert not rows and request["url"] == url
                rows.append({"server_id": server, "url": url, "transport": "http",
                             "state": "configured", "use_os_vault": False, "args": []})
            elif action == "check_gateway_server":
                rows[0]["state"] = connection_state
            elif action == "gateway_policy_preview":
                assert rows[0]["state"] == "catalog_ready"
            elif action == "remove_gateway_server":
                rows.clear()
            data = ([{"name": "read_docs", "decision": "eligible"}]
                    if action == "gateway_policy_preview" else rows)
            return SimpleNamespace(stdout=json.dumps({"ok": True, "data": data}), returncode=0)

        with patch.object(installer.subprocess, "run", side_effect=engine):
            def manage(command, **fields):
                return installer.manage_routes(paths, state, SimpleNamespace(command=command, **fields))

            ready = {"server_id": server, "state": "catalog_ready",
                     "tools": [{"name": "read_docs", "decision": "eligible"}]}
            assert manage("add-https", server=server, url=url) == ready
            assert manage("add-https", server=server, url=url) == ready
            assert manage("check-route", server=server) == ready
            assert manage("routes") == [
                {"server_id": server, "state": "catalog_ready", "transport": "http", "url": url}
            ]
            try:
                manage("add-https", server=server, url="https://other.test/mcp")
            except ValueError as error:
                assert "belongs to another route" in str(error)
            else:
                raise AssertionError("Replaced an existing managed route")
            connection_state = "sign_in_required"
            assert manage("check-route", server=server) == {
                "server_id": server, "state": "sign_in_required", "tools": []
            }
            assert manage("remove-route", server=server) == {"server_id": server, "removed": True}
            assert manage("routes") == []
    # Full removal restores the earlier policy first, then deletes the service.
    # The upgrade test above left a stand-in file as the engine. Policy generation needs the real one.
    installed_engine.write_bytes((ROOT / "target/debug/driftguard-rust").read_bytes())
    installed_engine.chmod(0o755)
    with patch.object(installer, "endpoint_catalog", return_value=1):
        installer.enable(paths, state)
    activated = requirements.read_bytes()
    assert activated != former_requirements
    requirements.write_bytes(activated + b"# changed after activation\n")
    try:
        installer.remove_installation(paths)
    except ValueError as error:
        assert "changed since activation" in str(error)
    else:
        raise AssertionError("Removed the service while Codex policy still required it")
    assert paths.install.exists() and (paths.daemons / f"{installer.LABEL}.plist").exists()
    requirements.write_bytes(activated)
    with patch.object(installer, "launchctl") as removal_launch:
        installer.remove_installation(paths)
    assert requirements.read_bytes() == former_requirements
    assert defaults.read_bytes() == former_defaults
    assert not paths.install.exists()
    assert not (paths.daemons / f"{installer.LABEL}.plist").exists()
    removal_launch.assert_called_once_with("bootout", "system", str(paths.daemons / f"{installer.LABEL}.plist"), check=False)

print("Verified staging, allowlist, policy rollback, engine upgrade and rollback, managed route operations, and full removal.")
