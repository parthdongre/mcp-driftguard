#!/usr/bin/env python3
"""Stage and control local Codex and Claude Code policy and the DriftGuard macOS daemon."""

import argparse
import contextlib
import fcntl
import json
import os
import plistlib
import pwd
import re
import shutil
import ssl
import stat
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path

LABEL = "io.driftguard.managed-gateway"
TOKEN_PATTERN = re.compile(rb"[A-Za-z0-9_-]{32,256}")
HELPER = b"""#!/bin/sh
token=$(/usr/bin/security find-generic-password -s io.driftguard.managed-gateway -w) || exit 1
case "$token" in ''|*[!a-zA-Z0-9_-]*) exit 1;; esac
if [ "${#token}" -lt 32 ] || [ "${#token}" -gt 256 ]; then exit 1; fi
printf '{"Authorization":"Bearer %s"}\\n' "$token"
"""


@dataclass(frozen=True)
class Paths:
    install: Path = Path("/Library/DriftGuard")
    policy: Path = Path("/etc/codex")
    daemons: Path = Path("/Library/LaunchDaemons")
    owner: int = 0
    group: int = 0
    claude: Path = Path("/Library/Application Support/ClaudeCode")


def protected_directory(path, owner, group, mode=0o755):
    if not path.exists():
        path.mkdir(mode=mode)
        os.chown(path, owner, group)
    metadata = path.lstat()
    if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != owner or metadata.st_mode & 0o022:
        raise ValueError(f"Expected a protected directory at {path}")


def regular_file(path, max_size, *, owner=None):
    metadata = path.lstat()
    if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > max_size:
        raise ValueError(f"Expected a regular file within the size limit at {path}")
    if owner is not None and (metadata.st_uid != owner or metadata.st_mode & 0o022):
        raise ValueError(f"Expected administrator ownership at {path}")
    return metadata


def atomic_file(path, data, owner, group, mode):
    with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".driftguard-", delete=False) as temp:
        temporary = Path(temp.name)
        try:
            os.fchown(temp.fileno(), owner, group)
            os.fchmod(temp.fileno(), mode)
            temp.write(data)
            temp.flush()
            os.fsync(temp.fileno())
            os.replace(temporary, path)
        finally:
            temporary.unlink(missing_ok=True)


@contextlib.contextmanager
def installation_lock(paths):
    protected_directory(paths.install, paths.owner, paths.group)
    fd = os.open(paths.install / "installer.lock", os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)


def daemon_plist(paths, service_user, port):
    root = paths.install
    return plistlib.dumps({
        "Label": LABEL,
        "UserName": service_user,
        "ProgramArguments": [
            str(root / "driftguard-rust"), "--db", str(root / "data" / "guard.sqlite3"),
            "serve", "--https", f"127.0.0.1:{port}", str(root / "server.pem"),
            str(root / "server.key"), str(root / "token"),
        ],
        "WorkingDirectory": str(root / "data"),
        "RunAtLoad": True,
        "KeepAlive": True,
        "ThrottleInterval": 5,
    })


def launchctl(*args, check=True):
    return subprocess.run(
        ["/bin/launchctl", *args], capture_output=True, text=True, check=check, timeout=20
    )


def stage(paths, options):
    account = pwd.getpwnam(options.service_user)
    if account.pw_uid == 0:
        raise ValueError("Choose a dedicated unprivileged service account.")
    if not 1 <= options.port <= 65535:
        raise ValueError("Choose a valid HTTPS port.")
    root = paths.install
    installed = root / "service.json"
    daemon = paths.daemons / f"{LABEL}.plist"
    if installed.exists() or daemon.exists() or daemon.is_symlink():
        raise ValueError("A DriftGuard service is already staged.")
    protected_directory(paths.daemons, paths.owner, paths.group)

    regular_file(options.token_file, 258)
    token = options.token_file.read_bytes().rstrip(b"\r\n")
    if not TOKEN_PATTERN.fullmatch(token):
        raise ValueError("The token file must contain a URL-safe random token of 32–256 characters.")
    assets = [
        (options.engine, "driftguard-rust", 0o755, paths.owner, 128 * 1024 * 1024),
        (options.certificate, "server.pem", 0o644, paths.owner, 1024 * 1024),
        (options.ca, "ca.pem", 0o644, paths.owner, 1024 * 1024),
        (options.key, "server.key", 0o400, account.pw_uid, 1024 * 1024),
    ]
    for source, _, _, _, limit in assets:
        regular_file(source, limit)
    for source, name, mode, owner, _ in assets:
        atomic_file(root / name, source.read_bytes(), owner, paths.group, mode)
    atomic_file(root / "token", token + b"\n", account.pw_uid, paths.group, 0o400)
    atomic_file(root / "codex-headers", HELPER, paths.owner, paths.group, 0o755)
    protected_directory(root / "data", account.pw_uid, account.pw_gid, 0o700)
    if (root / "data").stat().st_mode & 0o077:
        raise ValueError("The service database directory must be private to the service user.")
    atomic_file(daemon, daemon_plist(paths, options.service_user, options.port), paths.owner, paths.group, 0o644)
    try:
        launchctl("bootstrap", "system", str(daemon))
        state = {"url": f"https://127.0.0.1:{options.port}/mcp", "service_user": options.service_user}
        atomic_file(installed, json.dumps(state).encode(), paths.owner, paths.group, 0o600)
    except Exception:
        launchctl("bootout", "system", str(daemon), check=False)
        daemon.unlink(missing_ok=True)
        raise
    return state


def remove_installation(paths):
    """Undo `stage` and `enable`: restore the earlier Codex policy, stop and delete the
    service, and delete its files. If the policy was edited after activation this raises
    before anything is changed, because deleting the service would leave Codex without
    the gateway its policy requires."""
    root = paths.install
    disable_claude(paths)
    backup_file = root / "policy-backup.json"
    if backup_file.exists():
        restore(paths, json.loads(backup_file.read_text()))
    daemon = paths.daemons / f"{LABEL}.plist"
    launchctl("bootout", "system", str(daemon), check=False)
    daemon.unlink(missing_ok=True)
    if root.exists() or root.is_symlink():
        metadata = root.lstat()
        if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != paths.owner or metadata.st_mode & 0o022:
            raise ValueError(f"Expected a protected directory at {root}; it was left in place.")
        shutil.rmtree(root)


SAMPLE_SERVER = "pilot-sample"
SAMPLE_TOOL = "read_sample"
# The definition the engine's built-in sample server reports. Only a tool that matches it exactly
# is approved again after an engine upgrade.
SAMPLE_DEFINITION = {
    "annotations": {"readOnlyHint": True},
    "description": "Read the fixed DriftGuard integration sample.",
    "inputSchema": {"additionalProperties": False, "type": "object"},
    "name": SAMPLE_TOOL,
}


def reapprove_sample(paths, state):
    """The sample server runs the engine binary, so replacing the engine changes its identity and
    revokes its approval. Approve it again when, and only when, it is still the built-in sample,
    is waiting for review, and has not been blocked. A decision the user made is never undone."""
    rows = service_request(paths, state, "gateway_servers")
    if not any(row["server_id"] == SAMPLE_SERVER for row in rows):
        return False
    service_request(paths, state, "check_gateway_server", server_id=SAMPLE_SERVER)
    review = service_request(paths, state, "review", server_id=f"gateway:direct:{SAMPLE_SERVER}",
                             tool_name=SAMPLE_TOOL)
    if review.get("definition") != SAMPLE_DEFINITION or review.get("status") != "pending" \
            or review.get("blocked") or review.get("shared_blocked"):
        return False
    decide_tool(paths, state, "approve", SAMPLE_SERVER, SAMPLE_TOOL)
    return True


def upgrade_engine(paths, state, source):
    engine = paths.install / "driftguard-rust"
    limit = 128 * 1024 * 1024
    regular_file(source, limit)
    regular_file(engine, limit, owner=paths.owner)
    previous = engine.read_bytes()
    replacement = source.read_bytes()
    if previous == replacement:
        return
    atomic_file(engine, replacement, paths.owner, paths.group, 0o755)
    service = f"system/{LABEL}"
    try:
        launchctl("kickstart", "-k", service)
        reapprove_sample(paths, state)
        endpoint_catalog(paths, state["url"])
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        atomic_file(engine, previous, paths.owner, paths.group, 0o755)
        launchctl("kickstart", "-k", service)
        raise


def endpoint_catalog(paths, url):
    context = ssl.create_default_context(cafile=str(paths.install / "ca.pem"))
    # A local credential must never follow an HTTP redirect or a proxy.
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *args, **kwargs):
            return None

    opener = urllib.request.build_opener(
        urllib.request.ProxyHandler({}), urllib.request.HTTPSHandler(context=context), NoRedirect()
    )
    token = (paths.install / "token").read_text().strip()
    headers = {
        "Authorization": f"Bearer {token}",
        "Content-Type": "application/json",
        "Accept": "application/json, text/event-stream",
    }

    def request(method, payload=None):
        body = json.dumps(payload).encode() if payload is not None else None
        req = urllib.request.Request(url, data=body, headers=headers, method=method)
        with opener.open(req, timeout=30) as response:
            data = response.read(1024 * 1024 + 1)
            if len(data) > 1024 * 1024:
                raise ValueError("The gateway response exceeded the preflight limit.")
            return response.headers, json.loads(data) if data else None

    reply = None
    for attempt in range(5):
        try:
            result_headers, reply = request("POST", {
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "protocolVersion": "2025-11-25", "capabilities": {},
                    "clientInfo": {"name": "driftguard-install-preflight", "version": "1"},
                },
            })
            break
        except urllib.error.URLError:
            if attempt == 4:
                raise
            time.sleep(1)
    session_id = result_headers.get("Mcp-Session-Id")
    if not session_id or reply.get("result", {}).get("protocolVersion") != "2025-11-25":
        raise ValueError("The gateway failed MCP initialization.")
    headers["Mcp-Session-Id"] = session_id
    headers["Mcp-Protocol-Version"] = "2025-11-25"
    try:
        request("POST", {"jsonrpc": "2.0", "method": "notifications/initialized"})
        _, reply = request("POST", {"jsonrpc": "2.0", "id": 2, "method": "tools/list"})
        tools = reply.get("result", {}).get("tools")
        if not tools:
            raise ValueError("Stage at least one available, approved upstream before enabling enforcement.")
        return len(tools)
    finally:
        request("DELETE")


def snapshot(path, paths):
    try:
        metadata = regular_file(path, 512 * 1024, owner=paths.owner)
    except FileNotFoundError:
        return None
    return {"text": path.read_bytes().decode("utf-8"), "mode": stat.S_IMODE(metadata.st_mode),
            "owner": metadata.st_uid, "group": metadata.st_gid}


def restore(paths, backup):
    entries = backup["files"]
    for name, entry in entries.items():
        current = snapshot(paths.policy / name, paths)
        previous_text = entry["before"]["text"] if entry["before"] else None
        current_text = current["text"] if current else None
        if current_text not in (previous_text, entry["installed"]):
            raise ValueError(f"{name} changed since activation. Review it before restoring the backup.")
    for name, entry in entries.items():
        path = paths.policy / name
        before = entry["before"]
        if before is None:
            path.unlink(missing_ok=True)
        else:
            atomic_file(path, before["text"].encode(), before["owner"], before["group"], before["mode"])
    (paths.install / "policy-backup.json").unlink()


def enable(paths, state):
    root = paths.install
    backup_path = root / "policy-backup.json"
    if backup_path.exists():
        raise ValueError("An activation or restore is already pending. Check status before proceeding.")
    catalog_size = endpoint_catalog(paths, state["url"])
    protected_directory(paths.policy, paths.owner, paths.group)
    filenames = {"requirements.toml": "requirements_toml", "managed_config.toml": "config_toml"}
    before = {name: snapshot(paths.policy / name, paths) for name in filenames}
    request = {
        "action": "managed_codex_install_policy", "url": state["url"],
        "headers_helper": str(root / "codex-headers"),
    }
    for name, key in filenames.items():
        request[key] = before[name]["text"] if before[name] else ""
    result = subprocess.run(
        [str(root / "driftguard-rust"), "--db", str(root / "data" / "guard.sqlite3")],
        input=json.dumps(request), text=True, capture_output=True, timeout=10,
        env={"PATH": "/usr/bin:/bin"}, cwd=root,
    )
    reply = json.loads(result.stdout)
    if result.returncode or not reply.get("ok"):
        raise ValueError(reply.get("error", {}).get("message", "Could not generate the installed policy."))
    backup = {
        "files": {name: {"before": before[name], "installed": reply["data"][key]}
                  for name, key in filenames.items()}
    }
    atomic_file(backup_path, json.dumps(backup).encode(), paths.owner, paths.group, 0o600)
    try:
        # Make the gateway available in the configuration before restricting the allowlist.
        for name in ("managed_config.toml", "requirements.toml"):
            installed = backup["files"][name]["installed"]
            atomic_file(paths.policy / name, installed.encode(), paths.owner, paths.group, 0o644)
    except Exception:
        restore(paths, backup)
        raise
    return catalog_size


CLAUDE_SERVER = "driftguard"
CLAUDE_MCP = "managed-mcp.json"
CLAUDE_SETTINGS = Path("managed-settings.d") / "50-driftguard.json"
CA_VARIABLE = "NODE_EXTRA_CA_CERTS"


def claude_policy(paths, state):
    """The two system files that put Claude Code behind the gateway.

    `managed-mcp.json` gives the gateway exclusive control: Claude Code then loads no
    other MCP server, including project `.mcp.json` servers, plugin servers, servers
    passed with --mcp-config and the claude.ai connectors it fetches itself. The
    drop-in settings file tells it to trust the gateway's local CA, and stops mods a
    user installs from loading, because a mod can add tools outside managed MCP."""
    root = paths.install
    servers = {"mcpServers": {CLAUDE_SERVER: {
        "type": "http", "url": state["url"], "headersHelper": str(root / "codex-headers"),
    }}}
    settings = {
        "env": {CA_VARIABLE: str(root / "ca.pem")},
        "pluginConfigs": {"cc-plugin-sec-default@builtin": {"options": {"allowManagedModsOnly": True}}},
    }
    encode = lambda value: (json.dumps(value, indent=2) + "\n").encode()
    return {CLAUDE_MCP: encode(servers), str(CLAUDE_SETTINGS): encode(settings)}


def claude_conflicts(paths):
    """Refuse to change a Claude Code policy that someone else manages."""
    policy = paths.claude
    if (policy / CLAUDE_MCP).exists() or (policy / CLAUDE_MCP).is_symlink():
        raise ValueError("Claude Code already has an MCP policy (managed-mcp.json). DriftGuard left it unchanged.")
    sources = [policy / "managed-settings.json"]
    if (policy / CLAUDE_SETTINGS.parent).is_dir():
        sources += sorted((policy / CLAUDE_SETTINGS.parent).glob("*.json"))
    for source in sources:
        if source == policy / CLAUDE_SETTINGS or not source.exists():
            continue
        regular_file(source, 1024 * 1024, owner=paths.owner)
        try:
            settings = json.loads(source.read_text())
        except ValueError as error:
            raise ValueError(f"Could not read the Claude Code policy at {source}.") from error
        if CA_VARIABLE in (settings.get("env") or {}):
            raise ValueError(f"{source} already sets {CA_VARIABLE}. DriftGuard left the Claude Code policy unchanged.")


def enable_claude(paths, state):
    """Write the Claude Code policy after the gateway passes its preflight."""
    backup_path = paths.install / "claude-policy-backup.json"
    if backup_path.exists():
        raise ValueError("The Claude Code policy is already installed. Check status before proceeding.")
    catalog_size = endpoint_catalog(paths, state["url"])
    claude_conflicts(paths)
    created = [str(directory) for directory in (paths.claude, paths.claude / CLAUDE_SETTINGS.parent)
               if not directory.exists()]
    protected_directory(paths.claude, paths.owner, paths.group)
    protected_directory(paths.claude / CLAUDE_SETTINGS.parent, paths.owner, paths.group)
    files = claude_policy(paths, state)
    backup = {"installed": {name: data.decode() for name, data in files.items()}, "created": created}
    atomic_file(backup_path, json.dumps(backup).encode(), paths.owner, paths.group, 0o600)
    try:
        # Trust and settings first, so the exclusive server list never points at an untrusted gateway.
        for name in (str(CLAUDE_SETTINGS), CLAUDE_MCP):
            atomic_file(paths.claude / name, files[name], paths.owner, paths.group, 0o644)
    except Exception:
        disable_claude(paths)
        raise
    return catalog_size


def disable_claude(paths):
    """Remove the Claude Code policy files DriftGuard wrote. Raises before changing anything
    if either file was edited after it was installed."""
    backup_path = paths.install / "claude-policy-backup.json"
    if not backup_path.exists():
        return False
    backup = json.loads(backup_path.read_text())
    for name, installed in backup["installed"].items():
        path = paths.claude / name
        if path.exists() or path.is_symlink():
            regular_file(path, 1024 * 1024, owner=paths.owner)
            if path.read_text() != installed:
                raise ValueError(f"{path} changed since activation. Review it before removing DriftGuard's Claude Code policy.")
    # The server list goes first, so Claude Code is never left trusting a gateway it cannot reach.
    for name in (CLAUDE_MCP, str(CLAUDE_SETTINGS)):
        (paths.claude / name).unlink(missing_ok=True)
    for directory in reversed(backup["created"]):
        with contextlib.suppress(OSError):
            Path(directory).rmdir()
    backup_path.unlink()
    return True


def service_command(paths, state, *args):
    service_user = state["service_user"]
    if pwd.getpwnam(service_user).pw_uid == 0:
        raise ValueError("The gateway must run as an unprivileged service user.")
    root = paths.install
    return ["/usr/bin/sudo", "-H", "-u", service_user, "--", str(root / "driftguard-rust"),
            "--db", str(root / "data" / "guard.sqlite3"), *args]


def service_request(paths, state, action, **fields):
    result = subprocess.run(
        service_command(paths, state),
        input=json.dumps({"action": action, **fields}), text=True, capture_output=True,
        cwd=paths.install, timeout=60,
    )
    try:
        reply = json.loads(result.stdout)
    except ValueError as error:
        raise ValueError("Could not reach the managed gateway database.") from error
    if result.returncode or not reply.get("ok"):
        raise ValueError(reply.get("error", {}).get("message", "Managed gateway request failed."))
    return reply["data"]


def decide_tool(paths, state, command, server, tool, *, expected_sha256=None, expected_revision=None):
    """Approve, block or unblock one tool of one managed route. Approval binds to the exact
    definition shown, so a tool that changes between looking and approving is refused."""
    def request(action, **fields):
        return service_request(paths, state, action, **fields)
    source = f"gateway:direct:{server}"
    if command == "review":
        return request("review", server_id=source, tool_name=tool)
    if command == "block":
        request("block_tool_all", server_id=source, tool_name=tool)
        return {"server_id": server, "tool": tool, "blocked": True}
    if command == "unblock":
        request("unblock_tool_all", server_id=source, tool_name=tool)
        return {"server_id": server, "tool": tool, "blocked": False,
                "note": "The tool is not trusted again until you approve its current version."}
    request("check_gateway_server", server_id=server)
    review = request("review", server_id=source, tool_name=tool)
    if expected_sha256 is not None and (
        review["sha256"] != expected_sha256 or review["revision"] != expected_revision
    ):
        raise ValueError("The managed tool version changed. Review its current definition before approving.")
    if review["status"] == "quarantined":
        raise ValueError("This version is quarantined and cannot be approved. Review it before changing anything.")
    request("approve", server_id=source, tool_name=tool,
            expected_sha256=review["sha256"], expected_revision=review["revision"])
    return {"server_id": server, "tool": tool, "approved": True, "sha256": review["sha256"],
            "description": review.get("description")}


def list_tools(paths, state, server=None):
    rows = service_request(paths, state, "list_tools")
    prefix = "gateway:direct:"
    return [{"server_id": row["server_id"][len(prefix):], "tool": row["tool_name"], "status": row["status"],
             "blocked": bool(row.get("blocked"))}
            for row in rows if row["server_id"].startswith(prefix)
            and (server is None or row["server_id"] == prefix + server)]


def sign_in(paths, state, options):
    command = service_command(paths, state, "oauth-login", options.server)
    for flag, value in (("--client-id", options.client_id), ("--scope", options.scope),
                        ("--callback-port", options.callback_port)):
        if value is not None:
            command.extend([flag, str(value)])

    manager = os.environ.get("SUDO_USER")
    with subprocess.Popen(command, cwd=paths.install, stdout=subprocess.PIPE, text=True) as child:
        try:
            for line in child.stdout:
                message = json.loads(line)
                url = message.get("authorize_url")
                if url:
                    print(f"Open this URL to authorize DriftGuard:\n{url}", flush=True)
                    if manager and manager != "root":
                        user_id = pwd.getpwnam(manager).pw_uid
                        try:
                            subprocess.run(
                                ["/bin/launchctl", "asuser", str(user_id), "/usr/bin/sudo", "-u", manager,
                                 "--", "/usr/bin/open", url],
                                capture_output=True, timeout=10, check=False,
                            )
                        except (OSError, subprocess.TimeoutExpired):
                            pass  # The URL is available in the terminal.
                else:
                    print(json.dumps(message), flush=True)
            return child.wait()
        finally:
            if child.poll() is None:
                child.terminate()


def manage_routes(paths, state, options):
    def request(action, **fields):
        return service_request(paths, state, action, **fields)

    rows = request("gateway_servers")
    if options.command == "routes":
        return [
            {key: row[key] for key in ("server_id", "transport", "state", "url")}
            for row in rows
        ]

    server = options.server
    existing = next((row for row in rows if row["server_id"] == server), None)
    if options.command == "add-https":
        if existing and (existing["transport"] != "http" or existing["url"] != options.url
                         or existing["use_os_vault"]):
            raise ValueError("This name belongs to another route. Choose a different name.")
        if not existing:
            request("save_gateway_server", server_id=server, transport="http", url=options.url)
    elif not existing:
        raise ValueError("This managed gateway route is not registered.")

    if options.command == "remove-route":
        request("remove_gateway_server", server_id=server)
        return {"server_id": server, "removed": True}

    checked = request("check_gateway_server", server_id=server)
    row = next(row for row in checked if row["server_id"] == server)
    tools = (request("gateway_policy_preview", server_id=server)
             if row["state"] == "catalog_ready" else [])
    return {"server_id": server, "state": row["state"], "tools": tools}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    staging = commands.add_parser("stage", help="Install and start the local HTTPS service")
    staging.add_argument("--service-user", required=True)
    staging.add_argument("--port", type=int, default=8443)
    for name in ("engine", "certificate", "key", "ca", "token-file"):
        staging.add_argument(f"--{name}", type=Path, required=True)
    upgrade = commands.add_parser("upgrade", help="Replace the engine and restart the managed gateway")
    upgrade.add_argument("--engine", type=Path, required=True)
    commands.add_parser("enable", help="Apply the system Codex policy after the service preflight")
    commands.add_parser("enable-claude", help="Apply the system Claude Code policy after the service preflight")
    commands.add_parser("disable", help="Restore the saved Codex policy and remove the Claude Code policy")
    commands.add_parser("disable-claude", help="Remove only the Claude Code policy")
    commands.add_parser("tools", help="List tools on managed routes with their status").add_argument("server", nargs="?")
    for verb, text in (("review", "Show the current managed tool review"),
                       ("approve", "Approve the current version of one tool"),
                       ("block", "Block one tool across managed client routes"),
                       ("unblock", "Lift a block (the tool then needs approval again)")):
        decision = commands.add_parser(verb, help=text)
        decision.add_argument("server")
        decision.add_argument("tool")
        if verb == "approve":
            decision.add_argument("--expected-sha256")
            decision.add_argument("--expected-revision", type=int)
    commands.add_parser("remove", help="Restore the Codex policy, then delete the service and its files")
    commands.add_parser("status", help="Report service and policy files")
    commands.add_parser("routes", help="List routes registered with the managed gateway")
    commands.add_parser("quarantine-status", help="Show automatic quarantine and calibration status")
    quarantine = commands.add_parser("quarantine", help="Turn automatic quarantine on or off")
    quarantine.add_argument("mode", choices=("on", "off"))
    quarantine.add_argument("--block-across-harnesses", action=argparse.BooleanOptionalAction)
    add = commands.add_parser("add-https", help="Register and check a remote HTTPS MCP route")
    add.add_argument("server")
    add.add_argument("url")
    signin = commands.add_parser("sign-in", help="Authorize a remote HTTPS route in your browser")
    signin.add_argument("server")
    signin.add_argument("--client-id")
    signin.add_argument("--scope")
    signin.add_argument("--callback-port", type=int)
    for command, help_text in (
        ("check-route", "Refresh a managed route's catalog and show its tool policy"),
        ("remove-route", "Remove a managed gateway route"),
        ("oauth-info", "Inspect a managed route's provider sign-in options"),
        ("sign-out", "Delete the service's saved OAuth grant for a route"),
    ):
        commands.add_parser(command, help=help_text).add_argument("server")
    options = parser.parse_args()
    if sys.platform != "darwin" or os.geteuid() != 0:
        parser.error("Run this macOS utility with administrator privileges.")
    paths = Paths()
    with installation_lock(paths):
        if options.command == "stage":
            state = stage(paths, options)
            print(f"Service staged at {state['url']}.")
            return
        backup_file = paths.install / "policy-backup.json"
        state_file = paths.install / "service.json"
        state = json.loads(state_file.read_text()) if state_file.exists() else None
        if options.command == "status":
            installed = backup_file.exists()
            active = launchctl("print", f"system/{LABEL}", check=False).returncode == 0
            print(json.dumps({
                "service": state, "loaded": active, "policy_backup_saved": installed,
                "claude_policy_installed": (paths.install / "claude-policy-backup.json").exists(),
                "effective_client_policy_verified": False,
            }))
        elif options.command == "tools" and state is not None:
            print(json.dumps(list_tools(paths, state, options.server)))
        elif options.command in ("review", "approve", "block", "unblock") and state is not None:
            expected_sha256 = getattr(options, "expected_sha256", None)
            expected_revision = getattr(options, "expected_revision", None)
            if (expected_sha256 is None) != (expected_revision is None):
                raise ValueError("Provide both the reviewed SHA-256 and revision.")
            print(json.dumps(decide_tool(
                paths, state, options.command, options.server, options.tool,
                expected_sha256=expected_sha256, expected_revision=expected_revision,
            )))
        elif options.command == "remove":
            remove_installation(paths)
            print("DriftGuard's service, policy changes and files were removed.")
        elif options.command in ("disable", "disable-claude"):
            claude = disable_claude(paths)
            codex = options.command == "disable" and backup_file.exists()
            if codex:
                restore(paths, json.loads(backup_file.read_text()))
                print("Previous Codex settings restored. Restart both Codex clients.")
            if claude:
                print("DriftGuard's Claude Code policy removed. Restart Claude Code.")
            if not codex and not claude:
                print("No DriftGuard policy is installed.")
        elif state is None:
            raise ValueError("Stage the HTTPS service first.")
        elif options.command == "upgrade":
            upgrade_engine(paths, state, options.engine)
            print("Managed gateway engine is up to date. Open a new Codex session.")
        elif options.command == "sign-in":
            sys.exit(sign_in(paths, state, options))
        elif options.command == "quarantine-status":
            print(json.dumps(service_request(paths, state, "adaptive_quarantine")))
        elif options.command == "quarantine":
            scope = {} if options.block_across_harnesses is None else {
                "block_across_harnesses": options.block_across_harnesses,
            }
            print(json.dumps(service_request(
                paths, state, "set_adaptive_quarantine", enabled=options.mode == "on", **scope,
            )))
        elif options.command in ("oauth-info", "sign-out"):
            verb = "oauth-info" if options.command == "oauth-info" else "oauth-logout"
            subprocess.run(service_command(paths, state, verb, options.server),
                           cwd=paths.install, check=True, timeout=60)
        elif options.command in ("routes", "add-https", "check-route", "remove-route"):
            print(json.dumps(manage_routes(paths, state, options)))
        elif options.command == "enable-claude":
            checked = enable_claude(paths, state)
            print(f"Claude Code policy written after checking {checked} gateway tools. Restart Claude Code.")
        else:
            checked = enable(paths, state)
            print(f"System policy written after checking {checked} gateway tools. Restart both Codex clients and verify their routes.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(f"DriftGuard installation stopped: {error}", file=sys.stderr)
        sys.exit(1)
