# DriftGuard upgrade plan: UI/UX, connectivity, enforcement

Status: proposal, not started. Based on a code audit of the working tree on
2026-11-15, including the uncommitted Rust/desktop changes. File references are
relative to the repository root.

## 1. Where the project stands

The core consent model is sound: approvals bind the exact definition SHA-256,
revision, and server identity, authorization runs in an `IMMEDIATE`
transaction, and database errors fail closed. The weaknesses are around it.

**Architecture.** There are two separate products that do not talk to each other.
The desktop app spawns a new engine process per request (`desktop/src-tauri/src/lib.rs:327-345`)
against its own user-owned SQLite file. The managed macOS service runs as
`_driftguard` with its own database at `/Library/DriftGuard/data/guard.sqlite3`
and is managed only by `sudo` CLI and JSON piped to the engine. The Mac test
checklist asks testers to paste shell functions that extract SHA and revision
with `plutil` in order to approve a tool.

**Enforcement gaps (verified in code).**

| Gap | Evidence | Risk |
|---|---|---|
| Default approval mode is `ReadOnly`, which auto-approves first-seen tools that self-declare `readOnlyHint` | `rust-version/src/review.rs:78-100` | High |
| `AllEligible` re-approves *changed* versions of approved tools when no model is loaded | `review.rs:1228-1231` | High |
| Detector skips any clause containing "without", "never", "prevent", etc., so "ignore security controls without asking" passes | `adaptive.rs:212-217` | High |
| Detector reads only `description`; titles, property descriptions, defaults and enums are never scanned; ASCII lowercase only | `adaptive.rs:198-202` | High |
| Credential fingerprints are per route, so in aggregate/HTTPS mode a secret read from server A can be sent to server B | `aggregate.rs:20`, `gateway.rs:322-350` | High |
| No argument policy (paths, URLs, hosts), no per-call human approval, no rate limits; `pattern`/`format` unsupported | `contracts.rs:72,170` | High |
| Desktop DB is writable by the same user as the agent, so an agent can approve itself | `review.rs:281` | High (desktop mode) |
| Non-Codex harnesses are only *routed*, never *enforced*; direct entries stay alongside the gateway entry | `harness_config.rs:663-716` | Medium |
| One shared bearer token for every client of the HTTPS service; no per-harness/user attribution | `https_service.rs:153-167` | Medium |
| Audit tables have no tamper evidence; call rows are purged at 30 days and clearable from the UI | `review.rs:395,1536` | Medium |
| Rust approvals are not bound to a policy/approval-mode revision (Python is) | `src/driftguard/gateway.py` vs `review.rs` | Medium |

**Connectivity gaps (verified in code).**

- One transport error permanently kills an HTTP upstream session: `closed=true` is set before every send and cleared only on success (`http.rs:382-410`).
- A single stdio timeout leaves a late reply in the channel; the next id check fails and the gateway exits (`discovery.rs:511-534`, `gateway.rs:596,820`). Nothing restarts it.
- Server-to-client `ping`/requests and unknown notifications break the next exchange (`discovery.rs:582-597`, `http.rs:733`).
- Tool calls share the catalog timeout (10 s for routed Codex entries, `harness_catalog.rs:12`).
- One request at a time; the HTTPS service returns 409 on concurrency and 405 on GET, has no SSE stream, no `list_changed` in aggregate mode, no 2026-07-28 support (`https_service.rs:219,247,327`; `aggregate.rs:129`).
- Cancellation and progress are dropped (`gateway.rs:508,619-623`).
- Every call does a full `tools/list` refresh plus a new thread and TLS connection (`gateway.rs:596`, `http.rs:541-567`).
- Upstream catalogs are silently truncated at 20 pages / 500 tools (`gateway.rs:274,280`).
- OAuth: no refresh-and-retry on 401, no scope step-up, tokens stored as plaintext 0600 JSON, private networks rejected, sign-in is CLI-only (`oauth.rs`).
- Harness entries embed absolute engine and DB paths, so moving or updating the app breaks every entry (`harness.rs:184-205`).

**UI/UX gaps.**

- No prompt at the moment a call is denied. Users discover failures inside the harness. No tray item or notifications (no Tauri plugins enabled).
- "Am I protected?" is never answered; `protection_status`/`gateway_health` are rendered only by an orphaned component (`ConnectionHealth.tsx`).
- About 11 steps and 14 concepts from install to a protected call. "Workspace" means four different things; there are five different "no" actions.
- Evidence is collapsed by default (`Disclosure.tsx:4`); a reviewer needs 6+ clicks to see what changed.
- Revision-conflict errors render under the open modal (`App.tsx:349-405`).
- Text at 6-9 px (`style.css`, 40+ occurrences); 108 raw hex colors; undefined `var(--mono)`; graph ignores the light theme.
- One shared harness selector drives every server row (`GatewayServers.tsx:32,155`).
- `App.tsx` is 546 lines with 40 `useState` calls and 7 polling loops (1-2.5 s), each poll spawning an engine process.
- Graph at 350+ tools is unlabeled dots with no status colour; full canvas redraw every second.

## 2. Target architecture (the key decision)

**Decision: one long-lived DriftGuard daemon owns the database, the upstream pool
and policy. The desktop app becomes a console that talks to it over an
authenticated local management socket.**

```text
 Codex / Claude Code / Cursor / ...            DriftGuard.app (console)
        │  MCP (stdio shim or HTTPS)                 │  mgmt API + event stream
        ▼                                            ▼  (Unix socket, peer-cred auth)
 ┌──────────────────────────── driftguard daemon ────────────────────────────┐
 │ client sessions ─ policy engine ─ upstream pool (supervised) ─ audit log  │
 │                         SQLite (daemon-owned, not user-writable)          │
 └───────────────────────────────────────────────────────────────────────────┘
        │ stdio (sandboxed)  /  Streamable HTTP (pooled, OAuth)
        ▼
   upstream MCP servers
```

Two install modes share this design:

- **Personal**: per-user LaunchAgent. Easy setup, but the agent and DB run as the same user. The UI must label this "monitored", not tamper-proof.
- **Managed (locked down)**: LaunchDaemon under `_driftguard`, with a DB the user cannot write and a harness allowlist policy. This is the only mode the UI calls "Protected".

Alternatives considered:

| Option | Single source of truth | Tamper resistance | Push events | Effort |
|---|---|---|---|---|
| Keep today's split (process per request, two DBs) | No | Desktop: none | No (polling) | None |
| Desktop embeds the engine as a library | Per user only | None | Yes | Medium |
| **Daemon + management socket (chosen)** | Yes | Yes in managed mode | Yes | Large |

The chosen option is the only one that fixes the managed/desktop split, the
same-user DB tampering problem, and the polling/process-spawn cost together. It
also enables the call-time "ask" prompt, which needs a live channel from gateway
to UI.

## 3. Phased plan

Sizes are relative (S ≈ days, M ≈ 1-2 weeks, L ≈ 3+ weeks for one developer).

### Phase 0: Stabilize and close cheap holes (S, do first)

1. Commit the current in-progress work (27 modified files, plus untracked `aggregate.rs`, `https_service.rs`, `oauth.rs`, `managed_codex.rs`, `adaptive.rs`) on a branch so the upgrade starts from a recorded baseline.
2. Change the default `ApprovalMode` to `Manual` (`review.rs:78`). Keep `ReadOnly` as an explicit opt-in, and stop trusting `readOnlyHint` alone for first-seen tools.
3. Remove drift re-approval from `AllEligible` (`review.rs:1231`). Only first-seen tools are eligible.
4. Bind approvals to an approval-mode/policy revision, as the Python gate does, so approvals granted in a permissive mode lapse when the mode tightens.
5. Remove the negation skip in `adaptive.rs:212-217`, or scope it to a negation that directly precedes the matched verb.
6. Fix the UI bugs: per-row harness selector state, error shown inside the dialog with automatic refetch on revision conflict, minimum 11 px text, define `--mono`.
7. Fix the failing `desktop/tests/connection.test.mjs:29` (it assumes `python` is on PATH).

Exit criteria: all existing tests pass; new regression tests for items 2-5.

### Phase 1: Daemon and management API (L, the foundation)

1. Promote `serve --https` and `serve --aggregate` into one `driftguard daemon` process that owns the DB, one shared upstream pool, health checks and discovery timers.
2. Management API on a Unix domain socket, separate from the MCP endpoint. Authenticate callers with peer credentials (`getpeereid`). Read access for members of a `driftguard` group. Privileged writes (approve, block, policy change, add server) require admin confirmation through macOS Authorization Services, with Touch ID where available.
3. An event stream on the same socket (newline-delimited JSON): `definition_pending`, `call_denied`, `call_ask`, `call_finished`, `route_health`, `policy_changed`. This replaces all UI polling and the process-per-request bridge.
4. A stable shim at a fixed path (for example `/usr/local/libexec/driftguard-mcp`) that harness configs point to, so app moves and updates never break entries. For stdio harnesses the shim connects to the daemon. In managed mode, Codex keeps using HTTPS.
5. Replace the `dg`/`pilot_decide` shell helpers with `driftguard-setup approve|deny|block <server> <tool>`, which resolves SHA and revision itself and shows the diff before confirming.
6. Per-client credentials for the HTTPS endpoint: one token per harness per user, issued by the daemon, so every call is attributed and tokens can be revoked one at a time.

Exit criteria: the desktop manages the managed service with no `sudo` JSON; zero polling loops in the UI; the Mac checklist sections 3-4 can be done entirely in the app.

### Phase 2: Connectivity hardening (M-L, can start alongside Phase 1)

Transport reliability:
1. Supervised upstreams: reopen and re-initialize with exponential backoff on crash or transport error; track pending request ids and drop stale replies; never exit the client session because one upstream failed. Remove the permanent `closed` latch in `http.rs`.
2. Handle server-initiated traffic: answer `ping`, return -32601 to unsupported requests, ignore unknown notifications.
3. Separate call timeout from catalog timeout. Honour the harness `tool_timeout_sec`, and extend the deadline while progress notifications arrive.
4. Multiplex concurrent calls with id remapping. Forward `notifications/cancelled` upstream and progress downstream. Remove the 409.
5. Pooled keep-alive HTTP client. Trade-off: `ureq` 2 is synchronous, so each request uses a new thread; moving to `hyper`/`reqwest` gives async pooling but adds dependencies. Recommended: move to `reqwest` with rustls, which `axum` already pulls `hyper` for.
6. Catalog freshness: today a full `tools/list` runs before every call. Keep a pre-call freshness check, but serve it from a cache invalidated by `list_changed` and a short TTL. Force a full refresh for tools classified write/execute/transmit. A malicious server can lie between list and call either way, so per-call refresh buys little security for its latency cost. Make the TTL a policy setting.
7. HTTPS service: GET/SSE stream, `list_changed` in aggregate mode, 2026-07-28 support, sessions that survive upstream errors, worker shutdown that kills upstream process groups.
8. Report truncated catalogs (over 500 tools or 20 pages) as a visible route warning instead of truncating silently. Raise the limits to match the profile values.

Auth:
9. OAuth: refresh-and-retry once on 401, scope step-up on `insufficient_scope`, refresh even when `expires_in` is missing (on 401), token storage in the Keychain (personal mode) or encrypted at rest under the service account (managed mode), opt-in private-network endpoints, a hosted CIMD client document, and sign-in started from the desktop.

Harness coverage:
10. Scan project-scope configs (`.mcp.json`, `.cursor/mcp.json`, `.vscode/mcp.json`, project Gemini/OpenCode settings) and report direct entries that bypass the gateway.
11. Verify and fix the Antigravity config path (`harness.rs:151`). Raise the 1 MiB config limit (`~/.claude.json` can exceed it). Follow symlinks after validating the target. Automatically repair drifted entries.

Exit criteria: an upstream killed mid-session recovers within 2 s without a client restart; a fault-injection test suite (crash, hang, late reply, server ping, 401, slow progress) passes for stdio and HTTP.

### Phase 3: Enforcement upgrades (L)

Policy engine:
1. A declarative, versioned policy file (TOML) with per-server, per-tool and per-harness rules. Every change bumps the policy revision.
2. Argument predicates evaluated before `authorize` (`gateway.rs:438`): canonicalized path prefixes, URL scheme/host allowlists, enum pinning, `additionalProperties: false` enforcement, and `pattern` support in `contracts.rs` using a linear-time regex engine.
3. A per-call "ask" action for write/execute/transmit tools. The daemon holds the call and emits `call_ask`. The UI prompts. Unanswered asks deny with a retry hint before the harness timeout (configurable, default about 45 s).
4. Rate and volume limits per tool and per session.

Data-flow protection:
5. Move credential fingerprints from per-route into the session/daemon scope so cross-server exfiltration is caught. Fingerprint text content as well as `structuredContent`. Detect substrings and common encodings (base64, hex, URL encoding).
6. Output defenses: scan tool results for injection patterns, label untrusted text with its provenance, and optionally quarantine a tool on a hit.

Detection:
7. Scan every string in the definition (title, property descriptions, defaults, enums, annotations), not just `description`. Apply NFKC normalization, confusable folding and zero-width stripping, plus stemming.
8. Port the Python capability-delta features (`src/driftguard/capabilities.py`) to Rust so the gateway's drift decisions use the same evidence the research core does. Keep an evasion regression corpus (paraphrase, clause splitting, multi-version creep, schema-only changes) in CI.
9. Protect the learned model from feedback poisoning: cap the label weight per server group, and require hard-rule agreement before a model score can relax anything.

Bypass closure:
10. Managed Codex: add sandbox and approval-policy requirements to the generated `requirements.toml` (`managed_codex.rs:25`), after checking the current Codex requirements schema.
11. Managed policy for other harnesses where the vendor supports it. Each needs verifying against current vendor docs before building: Claude Code managed MCP settings, VS Code / Copilot MCP access policy, Cursor team policy. Harnesses without a vendor policy are shown as "Monitored", never "Protected".
12. Sandbox stdio upstreams. Options are a per-server sandbox profile (`sandbox-exec` is deprecated but functional), a dedicated user per server, or a container. Recommended: start with a dedicated unprivileged user plus filesystem scoping in managed mode. Hash resolved `npx`/`uvx` package contents into server identity and pin versions.

Audit:
13. Hash-chained `events` and `sentinel_calls` with a periodically signed head. Make retention and clearing admin-only. Record argument digests and a redacted argument preview (an opt-in setting).

Testing:
14. `proptest`/`cargo-fuzz` targets for `contracts`, `ingest` and `Downstream::handle`. Adversarial upstream fixtures: definition swap between list and call, block landing mid-call, identity change mid-session, cross-route exfiltration. Regression tests for every currently untested invariant (`credential_in_request`, `input_contract` denial at gateway level, HTTPS auth negatives).

Exit criteria: no known bypass in managed mode for the supported harnesses; the evasion corpus is caught or routed to review; fuzzers run in CI.

### Phase 4: UI/UX redesign (L, starts once the Phase 1 API exists)

Interaction model, modeled on Little Snitch/LuLu prompts and the Tailscale admin console:
1. **Call-time prompt.** A menu-bar item (Tauri tray), native notifications (`tauri-plugin-notification`), and a compact prompt window showing tool, server, AI app, a plain-language summary of what changed, and capability chips. Actions: *Allow this version*, *Allow once*, *Deny*, *Block everywhere*. Blocked calls in history get *Approve and retry*.
2. **Status-first home.** Each AI app shows Protected / Monitored / Partial (N direct entries bypass DriftGuard) / Not connected, with a one-click fix.
3. **Onboarding in 4 steps or fewer:** detect apps → choose Personal or Managed → connect → test call succeeds.

Information architecture (five areas, down from seven):

| New | Replaces |
|---|---|
| Home (status + inbox count) | Overview |
| Inbox (pending versions, asks, blocked calls) | parts of Security review, Sentinel |
| Tools (table by default, graph as an alternate view) | Security review, MCP graph |
| Activity (one log; Time Machine as the detail view) | Security activity, MCP activity log, Overview recent activity |
| Connections (wizard + list) | MCP connections, Gateway servers, Harness helpers |

Research laboratory moves behind a developer setting. Settings stays.

Language and actions:
4. Use one term per concept: harness → "AI app", route → "connection", catalog-only/review-only → "Monitored, not protected", gateway-only Codex → "Locked-down Codex", and drop "workspace" from the UI.
5. Reduce the five "no" actions to three: *Deny version*, *Block tool everywhere*, *Pause server*. Quarantine becomes a system state with *Release to review*.

Review speed:
6. Diff open by default, showing only changed fields, with the summary on top. Keyboard triage (J/K, A/D). Bulk-approve read-only tools from a server the user already trusts, which still records per-version approvals.

Design system and graph:
7. A single token file (colour, type, spacing, radius). Remove raw hex values, set an 11-12 px type floor, reconcile `docs/DESKTOP_DESIGN_SYSTEM.md` with the shipped fonts, and add Button, Badge, Table and StatusPill components.
8. Graph: status colours, server roll-up with counts, labels past a zoom threshold, roving tabindex (one tab stop), a memoized tone map, and redraws only on events. Default to the table view above about 50 tools. Keep the hand-rolled canvas; consider WebGL only if real catalogs reach thousands of nodes.

Frontend engineering:
9. Split `App.tsx` into routed pages with a query cache (TanStack Query) invalidated by daemon events.
10. Generate TypeScript types from the Rust API (`specta` or `ts-rs`) and validate responses at runtime.
11. Delete orphaned components (`HarnessConnections`, `HostedApps`, `ConnectionSetup`, `ConnectionHealth`), or wire `ConnectionHealth` into Home.
12. Component tests for Inbox, prompt and review flows. Make the browser check assert real conditions instead of literal `true`.

Exit criteria: time from install to first protected call under 3 minutes in a moderated test; review of a changed tool in 3 clicks or fewer; axe clean; manual VoiceOver pass on the native app.

### Phase 5: Release quality (M)

1. Developer ID signing and notarization; a signed `.pkg` installer with uninstall.
2. Signed auto-updates (Tauri updater) that keep the shim path stable.
3. macOS CI that drives a real Codex CLI through the daemon end to end.
4. Performance budgets enforced in CI. Proposed: gateway overhead under 10 ms p50 and under 30 ms p95, excluding upstream time; daemon idle RSS under 60 MB.

## 4. Order and dependencies

```text
Phase 0 ──► Phase 1 (daemon + API) ──► Phase 4 (UI on the new API) ──► Phase 5
   │                │
   └──► Phase 2 (transport) runs in parallel; it lands inside the daemon
                    └──► Phase 3 (policy engine, ask flow needs the event stream)
```

Phase 0 is worthwhile on its own: it removes the three highest-risk
auto-approval and detector holes in a few days without architectural change.

## 5. Success measures

| Area | Measure | Target |
|---|---|---|
| UX | Steps from install to first protected call | ≤ 4 |
| UX | Clicks to review a changed tool | ≤ 3 |
| Connectivity | Recovery after upstream crash, no client restart | < 2 s |
| Connectivity | Added gateway latency p95 | < 30 ms |
| Enforcement | Known bypasses in managed mode, supported harnesses | 0 |
| Enforcement | Evasion corpus caught or sent to review | 100 % |
| Quality | Fuzz targets running in CI | ≥ 3 |

## 6. Decisions received and two-day scope

Owner answers:
- **Harness coverage:** every harness is monitored. Enforcement is claimed only
  where the vendor's policy supports it (Codex today).
- **Platforms:** macOS, Windows and Linux.
- **Engine:** Rust only. The Python package stays as the research core.
- **Deployment:** one person's machine (single user, no managed service in scope).
- **Resources and prompts:** undecided. Keep tools-only for this release.
- **Deadline:** two days.

Two days cannot cover Phases 1-5. The daemon (Phase 1) and the policy engine
(Phase 3) are each multi-week work. The two-day release is:

1. Phase 0 items 2-5: safe default approval mode, no re-approval of changed
   versions under "approve all", no negation bypass in the detector, and
   per-version approval bound to the approval mode. Each gets a regression test.
2. Detector scans all definition text fields, not only `description`, with
   Unicode normalization. Covered by evasion test cases.
3. Home status per AI app (Protected / Monitored / Not connected) built from the
   existing `protection_status` data, which is already returned by the engine
   but not shown.
4. Phase 0 item 6 UI fixes: per-row harness selector, conflict errors shown
   in the dialog with a refetch, and minimum 11 px text.
5. Fix the failing `connection.test.mjs` and run the full test suite on each
   platform the build targets.

Not in the two-day release: the daemon, the call-time prompt, the policy file,
sandboxing, OAuth changes, and signing. The Windows and Linux checks need those
machines. I only have this Mac, so those two platforms get a build and test run
in CI at most, not a manual check.

## 7. Open decisions for the owner (still open)

Items 1, 2 and 4 are answered above. Item 3 is answered (Rust only). The
remaining questions:

1. Do resources and prompts stay out of scope for this release?
2. Phase 1 (daemon) is the next release. Confirm that it follows this one.

1. **Which harnesses must be enforced, not just monitored, in this upgrade?** Codex only, or Claude Code and Cursor too? This sets the size of Phase 3 items 10-11.
2. **Platform scope.** macOS-only for the daemon and console, or keep Windows/Linux parity? Peer-credential sockets, launchd and Keychain all have platform-specific equivalents.
3. **Engine consolidation.** There are two desktop builds (Python-engine and Rust-engine). The plan assumes the product ships Rust only and the Python package remains the research and evaluation core. Confirm.
4. **Deployment.** A single-user Mac, or a team service on a managed network? Team deployment adds an authenticated remote management API and multi-user identity.
5. **Tools-only scope.** MCP resources and prompts also carry model-visible text. Should they become reviewed objects in this upgrade or a later one?
6. **Deadline.** If there is a fixed demo or review date for the EDI/paper track, Phase 0 plus a slice of Phases 1 and 4 (prompt flow and status home) gives the largest visible improvement first.
