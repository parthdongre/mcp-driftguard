# Opt-in gateway security model

DriftGuard is a research prototype with an explicit host integration boundary. A host or
client must use `GuardStore` and the protected transport path for the gate to apply. It
does not intercept Claude, ChatGPT, IDE extensions, other MCP clients, operating-system
traffic, or direct connections to a configured server. Running the desktop review app
alone does not route those clients through DriftGuard.

## What approval binds

An approval is a local record binding all of the following:

| Binding | Source and purpose |
| --- | --- |
| Configured `server_id` | Host-controlled identifier; names from `serverInfo` are not identities |
| Server fingerprint | Host-controlled transport/configuration identity; transport must verify it |
| `auth_context` | Opaque caller/principal context, never an OAuth token or password |
| Protocol version | Explicit version selected for that connection |
| Exact definition SHA-256 | Stable JSON with sorted object keys; all string whitespace, literal values, array ordering and extensions retained |
| Policy revision | Explicit review/enforcement configuration version |
| Current tool revision | Monotonic local observation/review/removal revision, preventing stale review actions |

The canonical semantic hash is separate. It normalizes presentation whitespace in actual
tool/schema descriptions and titles, and order of schema `required`/`enum` arrays. It
preserves data inside defaults, constants, examples, enum members and unknown extension
fields. Consent always uses the **exact** hash. In Manual mode a semantically equivalent
edit still requires explicit review. The Rust engine's default mode,
`same_capabilities`, can approve some edits without a person; see
[Same-capability approval](#same-capability-approval-the-default).

## Same-capability approval (the default)

New workspaces start in `same_capabilities` mode. It never approves a tool seen for the
first time. When a tool a person approved changes, the engine compares the new version with
the version the person approved (the `user_baselines` table), not with the previous
version. Comparing with the approved version stops a series of small edits from adding up
to a large change unnoticed. The change gets one of four classes: Unchanged, Wording only,
New capability or Suspicious. The checks run from most to least severe, and anything
uncertain becomes New capability.

A changed version is approved without a person only when all of these hold:

- a person explicitly approved an earlier version of this tool;
- the change is Unchanged or Wording only against that version;
- the previous version is still approved;
- the adaptive assessment is clean, the definition is callable, and no model override,
  quarantine, denial or block applies.

Each such approval writes an `auto_approvals` row and a `tool_auto_approved` event with
the class and reason, and the desktop app notifies the user.

**Remaining risk.** The classifier reads operations, resources, hosts, hidden characters,
orders to the assistant and schema structure from the definition. It does not understand
every sentence. A short description edit that changes what a tool returns, accepts or when
it acts, with no schema change, can be classed Wording only. On a held-out set of 94 real
upstream changes with AI-assigned development labels, 3 of 42 labeled capability changes
would have been approved this way ([evaluation](CHANGE_REVIEW_EVALUATION.md)). Users who need every change
reviewed should choose **Require manual approval**.

**Existing workspaces.** Approvals made before this mode existed have no `user_baselines`
row, so the mode does nothing for those tools until the user approves each one once more.
Until then their changes wait for review as before.

A fingerprint is a binding supplied by a trusted host, not cryptographic remote server
attestation. A server that keeps the same identity and definition can still change its
implementation. That behavior is outside definition-drift detection.

## Catalog and review lifecycle

The host registers a server identity, retrieves the entire tool catalog, and ingests it
in one transaction. Pagination must be completed before ingestion. Duplicate names,
non-object root schemas, malformed root fields, nonfinite/non-JSON values, excess nesting
and byte/tool limits reject the catalog and invalidate invocation trust. Input/output
schemas are checked against bundled metaschemas: inputs support Draft 7 and 2020-12,
and outputs support 2020-12. Format evaluation is disabled: the metaschema check does
not run attacker regex patterns. Separate bounded, reference-free validators check
call arguments and contracted structured outputs; unsupported contracts fail closed.
A failed assessment also invalidates
trust. No user `$ref`, icon URL or other definition URL is fetched. A stale transport
identity cannot ingest a catalog or invalidate a newer configured binding.

The initial limits are 500 tools, 64 KiB per definition, 2 MiB per catalog and 48 nested
levels. Definitions larger than 8 KiB use exact-change manual review without lexical or
temporal scoring, bounding the cost of `SequenceMatcher` on adversarial inputs. Changed
definitions also share a 64 KiB comparison-input budget per catalog; later changes use
the same manual-review fallback when that budget is exhausted.

Harness review-only catalogs may contain up to 5,000 tools / 8 MiB, retaining
the per-definition and nesting limits. Those identities cannot authorize calls.
For live calls, text content remains restricted and credential checked. Approved
structured output is forwarded only when it passes the supported output contract
and credential checks. Embedded resources, media and arbitrary metadata are not
forwarded. Returned text and structured data remain untrusted.

| State | Invocation | How it arises |
| --- | --- | --- |
| `pending` | Denied | First observation or exact definition change requiring review |
| `approved` | Eligible for current checks | Explicit review of the exact hash and current revision |
| `denied` | Denied | Explicit denial |
| `quarantined` | Denied; approval rejected | Explicit quarantine or suspicious approved-baseline/temporal evidence |
| `revoked` | Denied | Explicit revocation, removal, identity/principal/protocol change, policy change or invalidation |

Re-observing identical bytes does not clear a denial/quarantine/revocation or accumulate
repeated fictitious temporal drift. Removing a tool revokes its approval; reappearance
does not restore it. A changed quarantined definition becomes a new review object and
must independently pass the current observation and explicit review process.

Review actions require both `expected_hash` and `expected_revision`. A stale review is
rejected, including a definition that changed away and returned to the same exact bytes.
Quarantine is latched per exact hash and cannot be cleared by denial, revocation or
removal/reappearance. Quarantined definitions cannot be approved through this API. Approval of a reviewed
pending definition creates the next temporal baseline and resets accumulated evidence.

## Research evidence in the product

Changed definitions are compared to the last approved baseline for the same configured
identity and policy using the existing
`rule_baseline`, capability features and `SequentialDriftMonitor`. Temporal CUSUM state
is persisted with observations. Identical reobservations leave that state unchanged.
Denial/revocation remove invocation authority while retaining the historical baseline
for comparison; they do not erase earlier approval evidence.
These are transparent heuristic research baselines. Scores are evidence summaries, not
calibrated probabilities of compromise, proof of a tool's implementation, or publication
accuracy claims. Safety annotations are untrusted claims; keyword-based capability
inference does not establish runtime permissions.

Initial unapproved definitions have no trusted historical baseline and receive
`unreviewed` evidence. They require human review; this path does not claim initial-schema
poisoning detection. Large-definition fallback labels an edit `C2` operationally to demand
review; it does not establish that the edit is a legitimate expansion.

## Before invocation

The protected transport refreshes the complete catalog before dispatch. `authorize_call`
checks the stored identity binding, active policy, current catalog, exact approval, hash,
presence, approval state and expected revision. `dispatch` performs that check and invokes
the trusted transport callback while holding a local lock and SQLite `BEGIN IMMEDIATE`
transaction. Other cooperating store processes cannot revise local trust during the
protected dispatch. A returned `CallPermit` is descriptive evidence and is not a reusable
bearer token; dispatch must perform authorization again.

This does not eliminate the remote race between discovery and execution. MCP `tools/call`
does not carry a server-enforced expected definition hash. A malicious server can present
one definition and execute different behavior, change immediately after discovery, omit
notifications, or return malicious output. The gate makes no claim to prevent those
behaviors. Output policy, argument schema validation, authorization and execution
sandboxing require complementary transport/host/server controls.

## Persistence, audit and trust assumptions

SQLite stores exact observed definitions, approvals, revisions, state, temporal evidence
and audit metadata. Default reopening adopts the stored policy revision. An explicitly
mismatched policy cannot silently replace it; `set_policy_revision` is the explicit
invalidation operation. An already-open process with an obsolete policy fails invocation
checks. Database failures fail closed; no in-memory fallback grants approval.

The local database and host integration code are trusted. The database is not encrypted
and its audit rows are not cryptographically tamper-evident. Definitions can themselves
contain sensitive text or default values, so reviewing/exporting raw definitions requires
the same care as handling the original schema. The core call audit records tool IDs,
hashes, revisions and generic success/failure metadata, not raw tool arguments or results.
`record_event` callers must likewise provide only bounded nonsecret metadata. Transport
credentials are not an appropriate `auth_context` value.

New database files use mode `0600` and newly created state directories use `0700` on
POSIX, subject to the user's umask potentially restricting them further. Existing files
and directories retain their permissions. Database symlinks and other nonregular file
targets are rejected. Existing parent directories remain part of the trusted local
boundary; this is not protection against an attacker who can replace paths in those
directories during opening. Windows access remains governed by the user's filesystem
ACLs. HTTP credentials use endpoint-bound native OS stores or explicitly named
environment variables; they are not stored in SQLite. See the credential boundary below.

## Current MCP protocol guidance

Official sources checked on 15 October 2026:

- [2026-07-28 changelog](https://modelcontextprotocol.io/specification/2026-07-28/changelog):
  the current core is stateless; the old initialization/session architecture is not the
  design for a new 2026 transport.
- [Tools](https://modelcontextprotocol.io/specification/2026-07-28/server/tools):
  `tools/list` supports pagination; names are scoped to a server; annotations are
  untrusted; `notifications/tools/list_changed` is the exact notification method.
- [Subscriptions](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions):
  clients explicitly request `toolsListChanged` through `subscriptions/listen`, check the
  acknowledgment and correlate stream messages using subscription metadata.
- [Caching](https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/caching):
  TTL is a freshness hint rather than an immutability guarantee. Private responses must
  remain bound to the authorization context; notifications invalidate cached responses.
  Pagination provides no cross-page consistency guarantee.
- [Streamable HTTP](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http):
  HTTP adapters must implement per-message POST, required routing/version headers,
  body/header agreement, JSON/SSE responses and subscription streams. An older protocol
  adapter must be explicitly versioned and must not claim 2026 compliance.

The store is transport-independent and does not itself claim wire-protocol compliance.

## Native bridge deadline and response boundary

The native reviewer uses one 20-second deadline for queueing behind another
request, writing stdin, consuming bounded stdout/stderr and waiting for child
exit. The fixed Python module emits UTF-8 JSON bytes, independent of platform text
encoding. Strict envelope/exit checks reject malformed or success-looking output
from an unsuccessful process; the module's intentional safe error envelope on
exit 1 remains usable. Diagnostics are counted/discarded and never echoed.

Definition collection uses a separate discovery lock and a 105-second native
deadline around the collector's 90-second operation budget. It cannot hold the
review-request lock; concurrent fetches fail promptly instead of queueing. Hosted
catalog imports remain normal bounded review requests, do not launch providers,
and cannot authorize tool execution. See [hosted catalogs](HOSTED_APP_CATALOG.md).

Timeout cancellation releases the response awaits and requests direct-child
termination; it does not promise hard real-time OS termination or descendant
sandboxing. On Windows, Tokio can use internal blocking pipe workers which may
outlive cancellation when descendants retain handles. No bounded underlying-worker
lifetime or full process-tree cleanup is claimed. A review mutation may commit
before its response times out: the client must refresh, not automatically replay.

The 11 process-helper tests run with an actual installed isolated Python module.
Headless Linux validation removes only Tauri window/command wiring and verifies
all resolved dependency identities against the production lock. It does not
exercise native windows or certify the Linux GTK stack; see
[audit/DEPENDENCY_FINDINGS.md](audit/DEPENDENCY_FINDINGS.md).

## Packaged runtime and HTTP credential boundary — 17 October followup

Packaged release builds resolve one fixed engine from the installed application's
resources. They do not accept `DRIFTGUARD_PYTHON` environment overrides. Debug builds
retain the explicitly configured virtual-environment workflow. The renderer cannot
choose an executable, module, state path or command-line arguments for review IPC.
The packaged engine dispatches only the fixed bridge/gateway/credential entry points.

Harness discovery extends the fixed review bridge with `harness_scan` and
`harness_fetch`. The renderer may select an absolute project directory and a
discovered source/digest, but cannot submit a raw executable, argv, arbitrary
configuration filename or database path. The Python collector reads known Codex
and Claude configuration locations, revalidates the selection, and can launch
that configured server or the installed harness's fixed discovery command.
Selecting **Fetch definitions** authorizes startup with user permissions; this is
not sandboxing or a defense against a compromised authorized renderer. Collection
never invokes tools or starts model turns. Its `harness:` observations are
review-only and cannot authorize a live gateway identity. See
[harness connections](HARNESS_CONNECTIONS.md) for protocol, authentication and
collection limits.

The HTTP upstream validates TLS, disables redirects/ambient proxies, serializes
bounded JSON/SSE exchanges and never automatically replays failed calls.
Modern routing mirrors body metadata into required method/name/parameter headers;
invalid routing annotations withhold the affected tool. Legacy remote session
identifiers are opaque, bounded and never persisted. Modern HTTP has no such
protocol sessions; the fresh local approval nonce still separates gateway instances.

Native credential accounts bind the exact configured source identifier and HTTPS
endpoint. Store/remove actions return availability metadata only, never a stored
value. Windows uses Credential Manager; macOS uses Keychain; Linux uses Secret
Service through `secret-tool`, with no plaintext fallback. Secrets necessarily
exist in process memory while authenticating and checking output. This does not
claim memory erasure, a compromised-renderer defense, or resistance to another
process with the same local account and native-store authority. Credential unlock
may require OS interaction. No OAuth discovery/refresh implementation is claimed.

Heartbeats record process activity only and cannot create consent. Old gateway
instances cannot overwrite replacement activity. A recent local heartbeat is not
remote liveness, execution attestation or proof of systemwide interception.

The compatibility sources backport the upstream GLib mutable out-pointer fix and
replace unmaintained macro helpers. The raw dated RustSec report is retained
separately from the source-level compatibility decision; neither substitutes for
independent security review. Signing, notarization, update trust and manual native
usability/accessibility verification remain production-release requirements.


## App-managed Codex sample connection

The native allowlist includes fixed connect/status/verify/disconnect and
run/cancel sample actions. Renderer input cannot select a process, database,
path or model prompt. Explicit verification approves only the displayed current
`read_text_file` version and reads the app-owned sample file. The app installs
Filesystem MCP 2.0.1 with npm lifecycle scripts disabled, restricts it to that
sample folder and creates one backed-up Codex TOML entry. Config writes use a
cross-process lock and compare the current contents before replacing them.
Disconnect restores original bytes only while the installed hash still matches;
newer edits are preserved. This is not a general-purpose configuration editor.

A shared background gateway binds raw TCP to 127.0.0.1 with random 256-bit
tokens, bounded messages and 16 concurrent sockets. Separate private data and
controller token files prevent an MCP adapter from approving tools. No token is
placed in the Codex command line, renderer or audit output. Private files use
owner-only Unix permissions; on Windows they inherit the user's app-data ACLs.
No HTTP API, login startup service or copied harness authentication is created.
The process runs until Disconnect or host shutdown. Downstream reconnects retain
the live upstream identity; gateway/upstream restarts invalidate consent.

Only an explicit Run sample action launches a normal authenticated Codex task.
It uses `exec --ignore-user-config --ephemeral --sandbox read-only` with fixed
MCP overrides, never sandbox bypass flags, and a fixed prompt. Normal CLI auth
stays in CODEX_HOME. The task is cancellable, limited to 90 seconds and 4 MiB of
output, and never forwards raw CLI output into the UI. A model's final text is
not proof: success requires an actual successful sample MCP call tagged to this
adapter. A read-only shell sandbox does not restrict MCP server behavior; the
separate Filesystem root and exact-version approval enforce this sample scope.

## Sentinel decision receipts

New Rust gateway calls carry compact decision evidence in the existing audit
stream. The selected-call view distinguishes the historical authorization,
the observed upstream response, and current version eligibility. A matching RPC
response establishes an upstream observation. Transport failure and interrupted
sessions leave delivery unknown. Hosted routes observe the local broker boundary.
A recorded response does not establish the provider's external side effects.

Receipts contain tool digests, event references, approval origin and bounded
reason codes. Arguments, raw tool responses, prompt previews, upstream error
messages and source identities are excluded. Older calls can have partial or
unavailable provenance. Clearing call history removes selectable details and
preserves the existing security audit events.
