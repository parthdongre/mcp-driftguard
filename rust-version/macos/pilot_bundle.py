#!/usr/bin/env python3
"""Bootstrap a private, self-contained DriftGuard preview on macOS."""

import argparse
import datetime
import hmac
import json
import os
import pwd
import queue
import secrets
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from types import SimpleNamespace

import managed_codex as managed

SERVICE_USER = "_driftguard"
CALLER = "/usr/bin/sudo"
SECURITY = "/usr/bin/security"
OPENSSL = "/usr/bin/openssl"
SAMPLE = "pilot-sample"
INSTALL = managed.Paths().install
MANAGER = INSTALL / "manager" / "driftguard-setup"
ENGINE = INSTALL / "driftguard-rust"


def run(*arguments, **kwargs):
    return subprocess.run([str(argument) for argument in arguments], check=True, **kwargs)


def director(*arguments, check=True):
    return subprocess.run(
        ["/usr/bin/dscl", ".", *arguments], text=True, capture_output=True, check=check, timeout=15
    )


def service_account():
    account = f"/Users/{SERVICE_USER}"
    group = f"/Groups/{SERVICE_USER}"
    expected_home = str(INSTALL / "data")
    try:
        existing = pwd.getpwnam(SERVICE_USER)
    except KeyError:
        existing = None
    if existing:
        if existing.pw_uid == 0 or existing.pw_dir != expected_home or existing.pw_shell != "/usr/bin/false":
            raise ValueError("The existing _driftguard account does not match the managed service.")
        return
    occupied = set()
    for category, key in (("/Users", "UniqueID"), ("/Groups", "PrimaryGroupID")):
        occupied.update(int(line.rsplit(None, 1)[-1]) for line in director("-list", category, key).stdout.splitlines())
    number = next((str(number) for number in range(450, 500) if number not in occupied), None)
    if number is None or director("-read", group, "PrimaryGroupID", check=False).returncode == 0:
        raise ValueError("Could not allocate a dedicated DriftGuard service account.")
    director("-create", group, "PrimaryGroupID", number)
    try:
        for key, value in (
            ("UniqueID", number), ("PrimaryGroupID", number),
            ("UserShell", "/usr/bin/false"), ("NFSHomeDirectory", expected_home),
            ("RealName", "DriftGuard Gateway"), ("IsHidden", "1"), ("Password", "*"),
        ):
            director("-create", account, key, value)
    except (OSError, subprocess.SubprocessError):
        director("-delete", account, check=False)
        director("-delete", group, check=False)
        raise


def remove_service_account():
    """Delete the _driftguard account and group, but only if they are the ones setup created."""
    try:
        existing = pwd.getpwnam(SERVICE_USER)
    except KeyError:
        return False
    if existing.pw_uid == 0 or existing.pw_uid >= 500 or existing.pw_shell != "/usr/bin/false" \
            or existing.pw_dir != str(INSTALL / "data"):
        raise ValueError("The _driftguard account was not created by DriftGuard setup, so it was left in place.")
    director("-delete", f"/Users/{SERVICE_USER}")
    director("-delete", f"/Groups/{SERVICE_USER}", check=False)
    return True


def ca_fingerprint():
    """SHA-1 of the local gateway CA, read before the install folder is deleted."""
    ca = INSTALL / "ca.pem"
    if not ca.is_file():
        return None
    out = run(OPENSSL, "x509", "-in", ca, "-noout", "-fingerprint", "-sha1",
              capture_output=True, text=True, timeout=15).stdout
    return out.split("=", 1)[1].strip().replace(":", "") if "=" in out else None


def uninstall_service():
    """Runs as administrator. Restores the earlier Codex policy, then removes the service."""
    paths = managed.Paths()
    if not paths.install.exists():
        print("No managed gateway is installed.")
    else:
        with managed.installation_lock(paths):
            managed.remove_installation(paths)
    if remove_service_account():
        print("Removed the _driftguard service account.")


def user_uninstall():
    run(CALLER, "-v")
    fingerprint = ca_fingerprint()
    # Administrator removal runs first. If it refuses (for example because the Codex policy
    # was edited after setup), nothing below runs and Codex keeps working.
    run(CALLER, "--", sys.executable, "_uninstall")
    account = pwd.getpwuid(os.getuid()).pw_name
    keychain = Path.home() / "Library" / "Keychains" / "login.keychain-db"
    run(SECURITY, "delete-generic-password", "-a", account, "-s", managed.LABEL, str(keychain),
        check=False, capture_output=True, timeout=60)
    if fingerprint:
        # -t also removes the trust setting that setup added for this certificate.
        run(SECURITY, "delete-certificate", "-Z", fingerprint, "-t", str(keychain),
            check=False, capture_output=True, timeout=60)
    print("Removed the DriftGuard service, its Keychain credential and its local certificate.")
    print("Restart Codex. To finish, quit the app and move MCP DriftGuard Rust.app to the Trash.")


def evaluation_ends():
    """End date of this build's evaluation license, or None for builds without one."""
    license_file = Path(sys.executable).resolve().parent / "license.json"
    if not license_file.is_file():
        return None
    return datetime.date.fromisoformat(json.loads(license_file.read_text())["expires"])


def check_evaluation(today=None):
    ends = evaluation_ends()
    if ends is None:
        return
    today = today or datetime.date.today()
    if today > ends:
        raise ValueError(f"This evaluation build expired on {ends.isoformat()}. Ask the sender for a new one. "
                         "Existing installs keep working; use Uninstall DriftGuard.command to remove them.")
    print(f"Evaluation license: valid until {ends.isoformat()} ({(ends - today).days} days left).", flush=True)


def generate_assets(directory):
    ca = directory / "ca.pem"
    ca_key = directory / "ca.key"
    cert = directory / "server.pem"
    key = directory / "server.key"
    token = directory / "token"
    ca_config = directory / "ca.conf"
    ca_config.write_text(
        "[req]\ndistinguished_name=dn\nprompt=no\nx509_extensions=ca\n"
        "[dn]\nCN=DriftGuard Local " + secrets.token_hex(6) + "\n[ca]\n"
        "basicConstraints=critical,CA:TRUE,pathlen:0\n"
        "keyUsage=critical,keyCertSign,cRLSign\nsubjectKeyIdentifier=hash\n"
    )
    server_config = directory / "server.conf"
    server_config.write_text(
        "[req]\ndistinguished_name=dn\nprompt=no\n[dn]\nCN=127.0.0.1\n[server]\n"
        "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\n"
        "extendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n"
        "authorityKeyIdentifier=keyid:always,issuer\nsubjectKeyIdentifier=hash\n"
    )
    csr = directory / "server.csr"
    run(OPENSSL, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "730",
        "-config", ca_config, "-keyout", ca_key, "-out", ca, capture_output=True, timeout=30)
    run(OPENSSL, "req", "-new", "-newkey", "rsa:2048", "-nodes", "-sha256", "-config",
        server_config, "-keyout", key, "-out", csr, capture_output=True, timeout=30)
    run(OPENSSL, "x509", "-req", "-in", csr, "-CA", ca, "-CAkey", ca_key, "-CAcreateserial",
        "-days", "365", "-sha256", "-extfile", server_config, "-extensions", "server",
        "-out", cert, capture_output=True, timeout=30)
    ca_key.unlink()
    token.write_text(secrets.token_urlsafe(48) + "\n")
    key.chmod(0o600)
    token.chmod(0o600)
    return cert, key, ca, token


def install_manager(paths, source):
    target = paths.install / "manager"
    if target.exists() or target.is_symlink():
        managed.protected_directory(target, paths.owner, paths.group)
        managed.regular_file(target / MANAGER.name, 128 * 1024 * 1024, owner=paths.owner)
        return
    source = source.resolve(strict=True)
    for file in source.rglob("*"):
        if file.is_symlink() and not file.resolve(strict=True).is_relative_to(source):
            raise ValueError("The installer contains a symlink outside its bundle.")
    with tempfile.TemporaryDirectory(dir=paths.install, prefix=".manager-") as staging:
        copy = Path(staging) / "manager"
        shutil.copytree(source, copy, symlinks=True, copy_function=shutil.copyfile)
        for item in [copy, *copy.rglob("*")]:
            os.chown(item, paths.owner, paths.group, follow_symlinks=False)
            if not item.is_symlink():
                relative = item.relative_to(copy)
                executable = (source / relative).stat().st_mode & 0o111
                item.chmod(0o755 if item.is_dir() or executable else 0o644)
        # PyInstaller embeds the runtime and resolves its libraries inside this directory.
        copy.rename(target)


def bootstrap(engine, manager, port):
    paths = managed.Paths()
    with managed.installation_lock(paths):
        state_file = paths.install / "service.json"
        if state_file.exists():
            raise ValueError("A managed gateway already exists. Use its administrator commands.")
        install_manager(paths, manager)
        service_account()
        with tempfile.TemporaryDirectory(prefix="driftguard-pki-", dir="/private/tmp") as private:
            cert, key, ca, token = generate_assets(Path(private))
            state = managed.stage(paths, SimpleNamespace(
                service_user=SERVICE_USER, port=port, engine=engine,
                certificate=cert, key=key, ca=ca, token_file=token,
            ))
        managed.service_request(paths, state, "save_gateway_server", server_id=SAMPLE, transport="stdio",
                                argv=[str(ENGINE), "sample-server"], cwd=str(INSTALL / "data"), pass_env=[])
        # Approvals are manual by default. The installer approves only the sample tool it created,
        # because its self-test needs one callable tool. Every other tool waits for the user.
        managed.decide_tool(paths, state, "approve", SAMPLE, "read_sample")
        count = managed.endpoint_catalog(paths, state["url"])
        print(f"Managed gateway started. {count} tool ready.", flush=True)


def client_credentials():
    token = run(CALLER, "--", MANAGER, "_client-token", text=True, capture_output=True).stdout.strip()
    if not managed.TOKEN_PATTERN.fullmatch(token.encode("ascii")):
        raise ValueError("The managed gateway returned an invalid bootstrap credential.")
    account = pwd.getpwuid(os.getuid()).pw_name
    keychain = Path.home() / "Library" / "Keychains" / "login.keychain-db"
    if not keychain.is_file():
        raise ValueError("Sign in to a macOS account with a login Keychain and run setup again.")
    secret_input = " ".join(shlex.quote(part) for part in (
        "add-generic-password", "-U", "-a", account, "-s", managed.LABEL,
        "-w", token, "-T", SECURITY, str(keychain),
    )) + "\n"
    run(SECURITY, "-i", input=secret_input, text=True, capture_output=True, timeout=90)
    run(SECURITY, "add-trusted-cert", "-r", "trustRoot", "-p", "ssl", "-s", "127.0.0.1",
        "-k", keychain, INSTALL / "ca.pem", capture_output=True, timeout=90)
    headers = json.loads(run(INSTALL / "codex-headers", capture_output=True, text=True, timeout=15).stdout)
    if not hmac.compare_digest(headers["Authorization"], f"Bearer {token}"):
        raise ValueError("The Codex helper could not read the correct login Keychain credential.")


def codex_binaries():
    cli = shutil.which("codex")
    found = []
    for path in [cli, Path.home() / ".local/bin/codex", Path("/opt/homebrew/bin/codex"), Path("/usr/local/bin/codex")]:
        if path and os.access(path, os.X_OK):
            found.append(("Codex CLI", Path(path)))
            break
    for directory in [Path("/Applications"), Path.home() / "Applications"]:
        for app in ["Codex.app", "ChatGPT.app"]:
            resources = directory / app / "Contents/Resources"
            for relative in ("codex-cli/bin/codex", "bin/codex", "codex"):
                path = resources / relative
                if path.is_file() and os.access(path, os.X_OK):
                    found.append(("Codex desktop runtime", path))
                    break
    return found


def check_codex(binary, url, managed_policy, *, regular_profile=False):
    with tempfile.TemporaryDirectory(prefix="driftguard-codex-check-") as scratch:
        root = Path(scratch)
        home = root / "config"
        home.mkdir()
        if managed_policy:
            config = (
                '[mcp_servers.direct_pilot]\n'
                f'command={json.dumps(str(ENGINE))}\nargs=["sample-server"]\n'
            )
        else:
            config = (
                '[features]\napps=false\nplugins=false\n'
                '[mcp_servers.driftguard]\n'
                f'url={json.dumps(url)}\nhttp_headers_helper={json.dumps(str(INSTALL / "codex-headers"))}\n'
                'required=true\n'
            )
        (home / "config.toml").write_text(config)
        environment = dict(os.environ, CODEX_HOME=str(home))
        if regular_profile:
            environment.pop("CODEX_HOME", None)
        for name in ("CODEX_CA_CERTIFICATE", "SSL_CERT_FILE", "SSL_CERT_DIR"):
            environment.pop(name, None)
        client = subprocess.Popen([binary, "app-server", "--strict-config"], cwd=root, env=environment,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        replies = queue.Queue()
        def read_replies():
            for line in client.stdout:
                replies.put(line)
            replies.put(None)

        reader = threading.Thread(target=read_replies, daemon=True)
        reader.start()

        def rpc(method, params, request_id=None, *, expect_denial=False):
            message = {"jsonrpc": "2.0", "method": method, "params": params}
            if request_id is not None:
                message["id"] = request_id
            client.stdin.write(json.dumps(message) + "\n")
            client.stdin.flush()
            if request_id is None:
                return None
            while True:
                line = replies.get(timeout=20)
                if line is None:
                    raise ValueError("Codex closed its test session. Update Codex and try setup again.")
                reply = json.loads(line)
                if reply.get("id") == request_id:
                    if expect_denial:
                        problem = reply.get("error", {}).get("message", "").lower()
                        if not any(word in problem for word in ("unknown", "disabled", "not found")):
                            raise ValueError("Codex did not reject the directly configured test server.")
                        return None
                    if "result" not in reply:
                        raise ValueError(f"Codex did not complete {method}.")
                    return reply["result"]

        try:
            rpc("initialize", {"clientInfo": {"name": "driftguard-setup", "version": "1"}}, 1)
            rpc("initialized", {})
            thread = rpc("thread/start", {"cwd": scratch, "ephemeral": True, "sandbox": "read-only",
                                          "approvalPolicy": "never"}, 2)["thread"]["id"]
            catalog = rpc("mcpServerStatus/list", {"threadId": thread, "detail": "toolsAndAuthOnly", "limit": 100}, 3)
            available = {route["name"]: route["tools"] for route in catalog["data"] if route["tools"]}
            if set(available) != {"driftguard"}:
                raise ValueError("Codex did not expose exactly the managed MCP route.")
            alias = next((name for name, tool in available["driftguard"].items()
                          if tool.get("title") == f"{SAMPLE} · read_sample"), None)
            if not alias:
                raise ValueError("The Codex catalog did not contain the DriftGuard pilot tool.")
            result = rpc("mcpServer/tool/call", {"threadId": thread, "server": "driftguard",
                                                "tool": alias, "arguments": {}}, 4)
            if result.get("isError") or not result.get("content"):
                raise ValueError("The DriftGuard pilot call did not complete.")
            if managed_policy and not regular_profile:
                rpc("mcpServer/tool/call", {"threadId":thread,"server":"direct_pilot","tool":"read_sample",
                                            "arguments":{}}, 5, expect_denial=True)
        except queue.Empty as error:
            raise ValueError("Codex timed out while checking the managed gateway.") from error
        finally:
            client.terminate()
            try:
                client.wait(timeout=3)
            except subprocess.TimeoutExpired:
                client.kill()
                client.wait(timeout=3)


def claude_binaries():
    """The Claude Code command, if one is installed for this user."""
    home = Path.home()
    for path in [shutil.which("claude"), home / ".local/bin/claude", home / ".claude/local/claude",
                 Path("/opt/homebrew/bin/claude"), Path("/usr/local/bin/claude")]:
        if path and os.access(path, os.X_OK):
            return Path(path)
    return None


def claude_routes(binary, config_dir, *, extra_env=None):
    """Runs `claude mcp list` with a private configuration folder and returns
    {server name: status text}. The user's own Claude Code settings are not read or changed."""
    environment = {key: value for key, value in os.environ.items()
                   if not key.startswith(("CLAUDE_", "ANTHROPIC_", "NODE_"))}
    environment.update(CLAUDE_CONFIG_DIR=str(config_dir), **(extra_env or {}))
    result = subprocess.run([str(binary), "mcp", "list"], cwd=config_dir, env=environment,
                            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=120)
    routes = {}
    for line in result.stdout.splitlines():
        name, separator, status = line.partition(": ")
        if separator and " - " in status and not name.startswith(" "):
            routes[name.strip()] = status.rsplit(" - ", 1)[1].strip()
    return routes


def connected(status):
    return status.startswith(("\u2713", "\u2714")) and "Connected" in status and "fail" not in status.lower()


def check_claude(binary, url, managed_policy, *, require_exclusive_catalog=False):
    """Before the policy: Claude Code can reach the gateway through the Keychain helper.
    After it: Claude Code connects to the gateway and to nothing else, even when the user's
    own configuration lists another server."""
    with tempfile.TemporaryDirectory(prefix="driftguard-claude-check-") as scratch:
        config = Path(scratch)
        entry = {"type": "http", "url": url, "headersHelper": str(INSTALL / "codex-headers")}
        servers = {"driftguard-check" if managed_policy else "driftguard": entry}
        if managed_policy:
            # A server the user added directly must not load under the managed policy.
            servers["direct-pilot"] = {"type": "stdio", "command": str(ENGINE), "args": ["sample-server"]}
        (config / ".claude.json").write_text(json.dumps({"mcpServers": servers}))
        extra = {} if managed_policy else {"NODE_EXTRA_CA_CERTS": str(INSTALL / "ca.pem")}
        routes = claude_routes(binary, config, extra_env=extra)
    if not connected(routes.get("driftguard", "")):
        raise ValueError(f"Claude Code could not use the DriftGuard gateway: {routes.get('driftguard', 'not listed')}.")
    outside = sorted(name for name, status in routes.items() if name != "driftguard" and connected(status))
    if require_exclusive_catalog and set(routes) != {"driftguard"}:
        raise ValueError("Claude Code listed an MCP route outside the managed gateway.")
    if managed_policy and outside:
        raise ValueError(f"Claude Code still connects to MCP servers outside DriftGuard: {', '.join(outside)}.")


def enable_claude(url, enabled_here):
    """Puts Claude Code behind the gateway. A problem here is reported and leaves Claude Code
    as it was; it does not stop the Codex setup."""
    binary = claude_binaries()
    if binary is None:
        return
    try:
        install_claude(binary, url, enabled_here)
    except (OSError, KeyError, ValueError, subprocess.SubprocessError) as error:
        detail = f"exit {error.returncode}" if isinstance(error, subprocess.CalledProcessError) else error
        print(f"Claude Code was left unchanged. {detail}", flush=True)


def install_claude(binary, url, enabled_here):
    check_claude(binary, url, False)
    print("Claude Code can call the staged gateway.", flush=True)
    if enabled_here:
        run(CALLER, "--", MANAGER, "enable-claude")
    try:
        check_claude(binary, url, True)
    except (OSError, KeyError, ValueError, subprocess.SubprocessError):
        if enabled_here:
            run(CALLER, "--", MANAGER, "disable-claude")
        raise
    print("Claude Code verified its managed policy: it loads only the DriftGuard gateway.", flush=True)


def user_install(options):
    check_evaluation()
    run(CALLER, "-v")
    status = None
    if MANAGER.is_file():
        status = json.loads(run(CALLER, "--", MANAGER, "status", text=True, capture_output=True).stdout)
    if not status or not status.get("service"):
        with tempfile.TemporaryDirectory(prefix="driftguard-preview-", dir="/private/tmp") as folder:
            root = Path(folder)
            manager = root / "manager"
            shutil.copytree(Path(sys.executable).parent, manager, symlinks=True)
            engine = root / "driftguard-rust"
            shutil.copy2(options.engine, engine)
            run(CALLER, "--", manager / MANAGER.name, "_bootstrap", engine, manager, str(options.port), cwd=root)
        status = json.loads(run(CALLER, "--", MANAGER, "status", text=True, capture_output=True).stdout)
    if not status.get("loaded") or not status.get("service"):
        raise ValueError("The managed gateway is not running. Check its administrator status.")
    client_credentials()
    url = status["service"]["url"]
    enable_claude(url, not status.get("claude_policy_installed"))
    clients = codex_binaries()
    if not clients:
        print("The gateway is staged. Install Codex desktop or CLI and rerun this setup to enable its policy.")
        return
    for label, binary in clients:
        check_codex(binary, url, False)
        print(f"{label} can call the staged gateway.", flush=True)
    enabled_here = not status["policy_backup_saved"]
    if enabled_here:
        run(CALLER, "--", MANAGER, "enable")
    try:
        for label, binary in clients:
            check_codex(binary, url, True)
            check_codex(binary, url, True, regular_profile=True)
            print(f"{label} verified managed policy and completed the pilot call.", flush=True)
    except (OSError, KeyError, ValueError, subprocess.SubprocessError):
        if enabled_here:
            run(CALLER, "--", MANAGER, "disable")
        raise
    print("Ready. Quit and reopen Codex and Claude Code so their regular sessions load the policy.", flush=True)


def check_setup():
    status = json.loads(run(CALLER, "--", MANAGER, "status", text=True, capture_output=True).stdout)
    if not status.get("service") or not status.get("loaded"):
        raise ValueError("The managed gateway is not running.")
    policy_active = status["policy_backup_saved"]
    print(f"Gateway running. Codex system policy {'installed' if policy_active else 'inactive'}.", flush=True)
    claude_active = bool(status.get("claude_policy_installed"))
    print(f"Claude Code system policy {'installed' if claude_active else 'inactive'}.", flush=True)
    binary = claude_binaries()
    if binary is not None:
        try:
            check_claude(binary, status["service"]["url"], claude_active)
            print("Claude Code reached the gateway.", flush=True)
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            print(f"Claude Code check failed. {error}", flush=True)
    clients = codex_binaries()
    if not clients:
        print("Install Codex CLI or desktop to test its MCP route.")
    for label, binary in clients:
        check_codex(binary, status["service"]["url"], policy_active, regular_profile=policy_active)
        print(f"{label} completed the pilot call.", flush=True)


def verify_installed_clients():
    """Check effective client policy using disposable profiles and the installed gateway."""
    env = dict(os.environ)
    env.pop("DRIFTGUARD_HARNESS_HOME", None)
    with tempfile.TemporaryDirectory(prefix="driftguard-installed-check-") as scratch:
        result = run(ENGINE, "--db", Path(scratch) / "status.sqlite3",
                     input='{"action":"enforcement_status"}', text=True,
                     capture_output=True, timeout=15, env=env)
    status = json.loads(result.stdout)["data"]
    clients = {
        "codex": [(label, binary) for label, binary in codex_binaries()],
        "claude_code": [("Claude Code", claude_binaries())],
    }
    checks = []
    for key, binaries in clients.items():
        client_policy = status[key]
        if not client_policy["installed"]:
            checks.append({"client": key, "result": "policy_absent"})
            continue
        if not binaries:
            binaries = [(key, None)]
        for label, binary in binaries:
            if binary is None:
                checks.append({"client": label, "result": "client_absent"})
                continue
            try:
                if key == "codex":
                    check_codex(binary, client_policy["url"], True)
                else:
                    check_claude(binary, client_policy["url"], True, require_exclusive_catalog=True)
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                checks.append({"client": label, "result": "failed", "detail": str(error)})
            else:
                checks.append({"client": label, "result": "passed"})
    print(json.dumps({"checks": checks}, indent=2))
    return 0 if all(check["result"] == "passed" for check in checks) else 1


def main():
    action = sys.argv[1] if len(sys.argv) > 1 else ""
    if action == "_bootstrap":
        if os.geteuid() != 0:
            raise ValueError("Administrator access is required to stage the service.")
        engine, manager, port = sys.argv[2:]
        bootstrap(Path(engine), Path(manager), int(port))
    elif action == "_client-token":
        if os.geteuid() != 0 or len(sys.argv) != 2:
            raise ValueError("Administrator access is required to enroll a client.")
        print((INSTALL / "token").read_text().strip())
    elif action == "_uninstall":
        if os.geteuid() != 0 or len(sys.argv) != 2:
            raise ValueError("Administrator access is required to remove the service.")
        uninstall_service()
    elif action == "uninstall":
        if os.geteuid() == 0 or len(sys.argv) != 2:
            raise ValueError("Open Uninstall DriftGuard.command from your normal macOS account.")
        user_uninstall()
    elif action == "install":
        if os.geteuid() == 0:
            raise ValueError("Open Install DriftGuard.command from your normal macOS account.")
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("--engine", type=Path, required=True)
        parser.add_argument("--port", type=int, default=8443)
        user_install(parser.parse_args(sys.argv[2:]))
    elif action == "verify-installed":
        if os.geteuid() == 0 or len(sys.argv) != 2:
            raise ValueError("Run installed client verification from your normal macOS account.")
        sys.exit(verify_installed_clients())
    elif action == "check":
        if os.geteuid() == 0 or len(sys.argv) != 2:
            raise ValueError("Run the check from your normal macOS account.")
        check_setup()
    else:
        managed.main()


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        # Never forward subprocess stderr from credential operations.
        print(f"Setup stopped while running {Path(error.cmd[0]).name} (exit {error.returncode}).", file=sys.stderr)
        sys.exit(1)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(f"Setup stopped. {error}", file=sys.stderr)
        sys.exit(1)
