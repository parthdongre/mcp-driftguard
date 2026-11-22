# Managed Codex enforcement

Codex enforces the MCP allowlist. macOS protects the administrator's policy
and starts the DriftGuard service. DriftGuard authenticates clients and
decides which MCP calls to forward.

```text
Codex CLI ────────┐
                  ├─ Codex managed allowlist ─ HTTPS ─ DriftGuard MCP service
Codex desktop ────┘                                      │
                                                     Tool policy
                                                        │
                                     Local stdio MCPs and HTTPS MCPs
```

## Codex policy

On macOS, the system requirements file is `/etc/codex/requirements.toml`.
An administrator can also deliver requirements through Codex's Agent Security
settings or the `com.openai.codex` managed preference domain. Higher-priority
policy can change the effective requirements. Verify the effective policy in
each installed client before reporting enforcement.

The requirements allow only the `driftguard` MCP server at one exact HTTPS
URL and turn off native apps and plugins. The matching client configuration
makes `driftguard` a required server. Adding a config entry directly to
Codex cannot expand the allowed server list in an enforced client. DriftGuard
server registrations do not require a change to the Codex allowlist.

The Rust engine can generate the two TOML fragments for review:

```sh
printf '%s\n' '{"action":"managed_codex_policy","url":"https://driftguard.example.test/mcp"}' |
  rust-version/target/debug/driftguard-rust --db /tmp/driftguard-preview.sqlite
```

The two fragments are returned as `requirements_toml` and `config_toml`.
The example hostname is a placeholder. This command only generates text.
Review existing administrator rules and the effective allowlist before
installation. Merging another allowlist entry would expand the policy.

## Claude Code policy

The same service enforces Claude Code. `driftguard-setup enable-claude` writes
two files in `/Library/Application Support/ClaudeCode/`, which only an
administrator can change:

- `managed-mcp.json` lists one server, `driftguard`, at the gateway's HTTPS
  URL, with the Keychain helper as its `headersHelper`. While this file exists,
  Claude Code loads no other MCP server: not user or project servers, not
  plugin servers, not the claude.ai connectors it fetches itself, and not
  servers passed with `--mcp-config`. `claude mcp add` is refused.
- `managed-settings.d/50-driftguard.json` sets `NODE_EXTRA_CA_CERTS` to the
  gateway's local CA, and sets `allowManagedModsOnly` so mods a user installs
  cannot add tools outside the managed list.

Setup refuses to write either file when Claude Code already has a
`managed-mcp.json` or another managed settings file sets
`NODE_EXTRA_CA_CERTS`. It checks Claude Code twice: before the policy, that a
private test configuration can reach the gateway; after it, that the gateway
is connected and a directly configured server is not. If the second check
fails, setup removes the policy again. A problem with Claude Code does not stop
the Codex setup. `driftguard-setup disable-claude` removes only the Claude
Code files, `disable` removes both client policies, and full removal takes the
Claude Code files out before the service. Removal refuses to delete a file that
was edited after setup wrote it.

**Approvals are separate from the desktop app.** The managed gateway runs as its
own service account with its own database, which the app cannot read. Approving
or blocking a tool in the app changes only the app's workspace. For Codex and
Claude Code, use `sudo /Library/DriftGuard/manager/driftguard-setup approve
SERVER TOOL` or `block SERVER TOOL`. The Overview screen shows a "System
enforcement" note, read from the two policy files, whenever either client is
restricted to the gateway. The app does not run administrator commands itself.

What this does not cover: the connectors that the Claude desktop app delivers
in-process to its own Code sessions (Anthropic documents that no MCP setting
reaches them), and Claude Code's built-in tools such as Bash and WebFetch,
which are not MCP tools. Claude Code reads `managed-mcp.json` only from the
system folder, so the automated test (`rust-version/tests/claude_policy_smoke.py`)
checks the generated files, conflict refusal and removal in a temporary
folder, and checks with a real Claude Code client that the generated entry and
CA setting connect to a real gateway. Exclusive control itself is checked by
setup on the user's Mac.

## Disposable verification with real clients

Build the debug engine, then run these checks from the repository root. The Codex
check defaults to the CLI on PATH. Set `DRIFTGUARD_TEST_CODEX` to override it.
Set `DRIFTGUARD_TEST_CLAUDE` to the installed Claude Code executable to enable
its live HTTPS checks. Both checks use temporary client profiles.

```sh
cargo build --locked --manifest-path rust-version/Cargo.toml
python3 rust-version/tests/codex_client_smoke.py
DRIFTGUARD_TEST_CLAUDE=/absolute/path/to/claude python3 rust-version/tests/claude_policy_smoke.py
```

Codex exercises tool invocation, server stop, shared blocking and reapproval.
The fixture counts upstream calls and verifies the audit chain. Claude Code checks
HTTPS discovery, certificate trust, credentials and loss of the fixture service.
A local model-response fixture drives real Claude tool calls before blocking and
after reapproval. Fresh Claude sessions see no tool after blocking or while it
awaits reapproval. The test uses loopback model responses and a test API key.
Verification of active system policy requires the installed-client acceptance
checks below.

## Installed policy and managed tool review

With both policies active, run the updated setup binary's `verify-installed`
command as the signed-in client user. It checks fresh client profiles against
the installed gateway and returns a nonzero status if a policy is absent or a
client check fails. The command tests a harmless bundled sample. The manual
installed-service outage and restoration checks remain part of acceptance.

Use the administrator's managed tool commands when reviewing service-owned
tools. The review response contains both the tool definition and the exact
`sha256` and `revision` that an operator can pass back on approval.

```sh
sudo /Library/DriftGuard/manager/driftguard-setup tools
sudo /Library/DriftGuard/manager/driftguard-setup review SERVER TOOL
sudo /Library/DriftGuard/manager/driftguard-setup approve SERVER TOOL --expected-sha256 HASH --expected-revision REVISION
sudo /Library/DriftGuard/manager/driftguard-setup block SERVER TOOL
```

A reviewed version that changed before approval returns an error. Unblocking
returns the tool to review under the service's existing policy.

## DriftGuard service

The service should run outside Codex under a dedicated service identity.
On a standalone Mac, an administrator-managed launchd job can start it on
boot and supervise restarts. The engine, service configuration, and policy
files belong in administrator-controlled locations. The service can listen
on loopback with a trusted TLS certificate for a local deployment. A team
deployment can use an authenticated HTTPS endpoint on a managed network.

The Rust engine now has a single downstream catalog for all registered
upstreams in a workspace. Run it over stdio with:

```sh
rust-version/target/debug/driftguard-rust --db /path/to/guard.sqlite3 serve --aggregate
```

It discovers registered servers on catalog requests, assigns stable tool IDs,
and reads the current upstream definition and policy for each invocation. An
unavailable upstream is omitted from the catalog. Other upstreams remain
available. The aggregate mode supports catalog pagination. The user-facing
titles identify the server and original tool name.

The client-facing Streamable HTTP adapter is available for loopback testing:

```sh
rust-version/target/debug/driftguard-rust --db /path/to/guard.sqlite3 serve --https \
  127.0.0.1:8443 /path/to/cert.pem /path/to/key.pem /path/to/token-file
```

The certificate must cover the configured host and be trusted by the client.
The token file contains one random URL-safe bearer token of 32–256 characters.
Use restrictive permissions on both the token file and private key. The
endpoint is `https://127.0.0.1:8443/mcp`. It expects `Authorization: Bearer …`,
supports JSON POST and session DELETE, and uses a separate aggregate worker for
each MCP session. Browser origins and non-loopback hosts are rejected. GET
returns 405 because the adapter has no standalone event stream.

For a disposable Codex CLI profile, add `bearer_token_env_var = "DRIFTGUARD_MCP_TOKEN"`
to the generated `[mcp_servers.driftguard]` configuration and supply that
environment variable to the CLI process. Use `CODEX_CA_CERTIFICATE` to point the
pilot client to its test CA bundle. The token file remains on the service side.
Desktop authentication and administrator-managed certificate installation are
part of the deployment work.

Run the local smoke test after building the Rust engine. It uses Python 3,
OpenSSL with `-addext`, a disposable certificate, and a temporary SQLite store.

```sh
cargo build --locked --manifest-path rust-version/Cargo.toml
python3 rust-version/tests/https_service_smoke.py
```

The macOS installer is in `rust-version/macos/managed_codex.py`. Use it
from a trusted checkout. It uses `launchd` for service supervision and installs
the engine at `/Library/DriftGuard`. An administrator provisions the unprivileged
service account, server certificate, signing CA bundle, and shared bearer token
first. Use a certificate with the loopback IP in its subject alternative names.

```sh
cargo build --locked --release --manifest-path rust-version/Cargo.toml
sudo python3 -I rust-version/macos/managed_codex.py stage \
  --service-user _driftguard --port 8443 \
  --engine rust-version/target/release/driftguard-rust \
  --certificate /path/to/server.pem --key /path/to/server.key \
  --ca /path/to/ca.pem --token-file /path/to/token-file
```

Staging starts the HTTPS service. It leaves the Codex policy files alone.
The managed database starts empty at
`/Library/DriftGuard/data/guard.sqlite3`. Register an upstream using the
engine and that database under the service account before enabling policy.
The service account needs access to the upstream executable, working directory,
and credentials. Register provider endpoints directly where the hosted Codex
broker would conflict with the system policy.

Before activating policy, make the CA trusted by both Codex clients and add
a generic password to each intended user's login Keychain with service name
`io.driftguard.managed-gateway` and the bearer token as its password. The installed
credential helper retrieves that item within the current login session. Ensure
each login Keychain has only one matching item. Pilot the HTTPS connection
using the helper and confirm that the desktop app launched from Finder can
connect too. Terminal environment variables do not provision Finder launches.

```sh
sudo python3 -I rust-version/macos/managed_codex.py status
sudo python3 -I rust-version/macos/managed_codex.py enable
sudo python3 -I rust-version/macos/managed_codex.py disable
```

Enable verifies TLS, MCP initialization, and an approved tool catalog before
writing the system policy. It stores the previous configuration and requirements
under `/Library/DriftGuard/policy-backup.json`. Restart both Codex clients and
verify the effective policy against the checks below. A higher-precedence
cloud or device policy may still affect the result. Disable restores the
saved configuration. It refuses to replace either policy file if another
administrator edited its contents after activation. The staged service
can keep running after policy rollback.

## Adding tools and managing the switch

After staging, an administrator can add a remote MCP and check its catalog
using the managed service's database:

```sh
sudo python3 -I rust-version/macos/managed_codex.py add-https \
  cloudflare-docs https://docs.mcp.cloudflare.com/mcp
sudo python3 -I rust-version/macos/managed_codex.py routes
sudo python3 -I rust-version/macos/managed_codex.py check-route cloudflare-docs
sudo python3 -I rust-version/macos/managed_codex.py remove-route cloudflare-docs
```

`add-https` and `check-route` report the connection state and the saved
policy for each discovered tool. `catalog_ready` confirms discovery. Tools
must also be eligible under gateway policy before Codex can call them.
Open a fresh Codex session to refresh its catalog. These commands use the
service account and leave the Codex allowlist in place. A route that reports
`sign_in_required` stays unavailable until the provider authorizes it.

### Sign in to a provider

Build the updated Rust engine and use the installer to replace the service
binary. The upgrade restarts the gateway, so open a fresh Codex session
afterward. If preflight fails, the installer restores the previous binary.

```sh
cargo build --locked --release --manifest-path rust-version/Cargo.toml
sudo python3 -I rust-version/macos/managed_codex.py upgrade \
  --engine rust-version/target/release/driftguard-rust
sudo python3 -I rust-version/macos/managed_codex.py add-https \
  binance https://agent.binance.com/mcp/agentic
sudo python3 -I rust-version/macos/managed_codex.py oauth-info binance
```

For a provider that supports public Dynamic Client Registration, run
`sign-in SERVER`. For a pre-registered public client, pass its client ID and
the port registered for `http://127.0.0.1:PORT/oauth/callback`.
Providers such as Binance advertise OAuth Client ID Metadata Documents.
Serve the following JSON over public HTTPS. Set `client_id` to the exact
URL that serves it.

```json
{
  "client_id": "https://app.example.com/driftguard-oauth-client.json",
  "client_name": "DriftGuard",
  "redirect_uris": ["http://127.0.0.1:47670/oauth/callback"],
  "grant_types": ["authorization_code", "refresh_token"],
  "response_types": ["code"],
  "token_endpoint_auth_method": "none"
}
```

```sh
sudo python3 -I rust-version/macos/managed_codex.py sign-in binance \
  --client-id https://app.example.com/driftguard-oauth-client.json \
  --callback-port 47670
sudo python3 -I rust-version/macos/managed_codex.py check-route binance
```

The installer opens the provider's authorization page in the invoking user's
browser when possible. The user chooses permissions on that page. An optional
`--scope` requests a specific provider scope. The gateway uses PKCE and a
loopback callback, keeps each grant in service-owned files, and refreshes
access tokens when expiry and a refresh token are provided. Tool calls still
go through DriftGuard's policy. Run `sign-out SERVER` to remove the local
grant. Provider-side revocation is managed with the provider.

This flow supports public HTTPS endpoints and public OAuth clients. Confidential clients and
private authorization endpoints require separate support.

The DriftGuard desktop app should use an authenticated management interface
to register upstreams and view activity. Keep that interface separate from
the MCP endpoint. Codex clients should receive tool access only. The service
should store the registry and policy database with write access limited to
its service identity. Upstream credentials should be bound to their provider
and held by the service. Each laptop can use the same managed service or run
its own controlled instance with local credentials.

The installer reports service and policy-file status. Verification of the
effective policy is a separate check in each client. Stopping the service
while enforcement is on leaves Codex restricted to the gateway endpoint.

### Automatic quarantine

The managed service evaluates registered tool definitions at the configured
discovery interval and during live gateway checks. High-risk changes can
quarantine the exact tool version. Explicit review decisions supply feedback
for local model calibration. Inspect the service's settings and calibration
metrics through the administrator CLI.

```sh
sudo python3 -I rust-version/macos/managed_codex.py quarantine-status
sudo python3 -I rust-version/macos/managed_codex.py quarantine on
sudo python3 -I rust-version/macos/managed_codex.py quarantine on --no-block-across-harnesses
sudo python3 -I rust-version/macos/managed_codex.py quarantine off
```

Turning off automation leaves existing blocks and quarantines in force.

## Hosted connectors

The current Codex-hosted broker obtains its upstream catalog through the
user's signed-in Codex app-server. Applying the native-app restriction to that
same broker session removes its upstream access. For enforcement, use a
provider's direct MCP endpoint or a broker on a separately managed identity
or machine that can access the hosted tools and accepts requests only from
DriftGuard. Validate actual tool availability, approval behavior, and provider
authentication before migration.

## Activation checks

For a first-time private test, use the self-contained Mac preview ZIP.
It includes the desktop app, the Rust gateway, and a bundled setup runtime.
The recipient runs **Install DriftGuard.command** from their regular login.
Setup creates a dedicated service account, local certificates, and login
credentials, then tests Codex and applies the policy. **Check Setup.command**
rechecks the gateway. **Turn Off Enforcement.command** restores the prior
Codex policy.

Build the ZIP on macOS with Tauri’s build dependencies and a Python
environment with PyInstaller. For a universal ZIP, install both Rust macOS
targets and use a universal Python environment.

```sh
DRIFTGUARD_PACKAGER_PYTHON=/path/to/venv/bin/python \
  DRIFTGUARD_MAC_TARGET=universal-apple-darwin \
  rust-version/macos/build-preview.sh /absolute/path/DriftGuard-Mac-Preview.zip
```

The script writes a SHA-256 checksum next to the ZIP. Preview builds use
ad-hoc signing. Developer ID signing and notarization are separate release
steps.

1. From a fresh CLI session and desktop session, list the effective MCP
   servers and call a harmless tool through DriftGuard. Match the gateway logs.
2. Add an extra MCP entry in a disposable Codex configuration and start a new
   session in both clients. Confirm the extra server stays disabled.
3. Register a new upstream through DriftGuard. Verify both clients can discover
   and use it through the existing gateway endpoint.
4. Stop the service and confirm that the required route fails. Restart it and
   confirm recovery. Repeat after a reboot.
5. Restore the previous policy and verify the intended former access.

This design covers MCP calls from managed local Codex clients. To constrain
access through shell commands, other apps, or cloud executors, apply the
corresponding OS, network, and workspace controls separately.

[OpenAI managed configuration](https://learn.chatgpt.com/docs/enterprise/managed-configuration#locations-and-precedence)
· [MCP identity allowlist](https://learn.chatgpt.com/docs/enterprise/security-cookbook#allow-only-approved-mcp-servers)
