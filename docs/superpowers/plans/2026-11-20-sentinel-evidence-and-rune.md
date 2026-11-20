# Sentinel call evidence and Rune implementation plan

**Goal** — Open a managed MCP call in Sentinel and establish which version the gateway evaluated, what authorized or blocked it, and what the gateway actually observed during delivery.

**Architecture** — The Rust gateway writes decision evidence alongside its existing SQLite audit events. Sentinel reads the selected call through its existing Tauri action. An independent Rune executable renders the same synthetic evidence for comparison. ARTEX contributes the idea of linking a decision to its evidence. DriftGuard supplies the implementation and owns enforcement.

**Planning baseline** — Branch `upgrade/two-day-release`, commit `0d1180d`, 20 November 2026. Paths below are relative to `mcp-driftguard/`. Tasks are implementation checkpoints for the executing engineer. Proposed budgets are acceptance targets. Measurements are still to be collected.

## Existing behavior and intended change

`rust-version/src/gateway.rs` checks the contract, argument policy, credentials, sensitive-value reuse, permission prompt and upstream identity before dispatch. `ReviewStore::authorize` commits a Sentinel call and a hash-chained authorization event before the upstream request. `Invocation::finish_with_reason` records the terminal event. Block events already carry a call ID and can contain policy evidence. `sentinel_evidence` also returns the last 15 relevant events by time and evaluates *current* eligibility. Those preceding events are valuable context, but two simultaneous calls can see the same list.

For example, someone approves version A of a read-only tool. A wording edit produces B and the deployed policy accepts B. A call uses B. Tomorrow the operator blocks the tool. Opening yesterday’s call should show A as the human baseline, B as the version used, the automatic approval that applied, the observed delivery outcome, and today’s block. The record must remain interpretable after a new approval or server identity replacement.

## Repository map

| Location | Work |
|---|---|
| `rust-version/src/schema.sql`, `review.rs` | Add additive lookup tables. Record decision and finish event IDs transactionally. Maintain selection, retention and clear semantics. |
| `rust-version/src/sentinel_evidence.rs` (new), `main.rs` | Typed serializable evidence, bounded read query, compatibility mapping and unit tests. Register the module in the existing binary. |
| `rust-version/src/gateway.rs`, `asks.rs`, `review.rs` | Carry the outcome of an ask and the upstream observation through the existing call path. Record each denial at its current owner. |
| `rust-version/src/audit.rs` | Reuse the existing event-chain append and verification. Exercise them in compatibility tests. |
| `desktop/src/Sentinel.tsx`, `types.ts`, `sentinel.css`; new `desktop/src/SentinelCallEvidence.tsx` | Select a call, fetch details, render decision, version comparison, delivery, and current eligibility. Keep the existing bridge action and allowlist. |
| `rust-version/tests/stdio_catalog.rs`, `http_gateway.rs`, `aggregate.rs`; new `rust-version/tests/fixtures/sentinel-evidence-v1.json` | Real gateway lifecycle tests plus one synthetic cross-renderer contract fixture containing named cases. |
| `desktop/scripts/browser-check.mjs`, `desktop/tests/` | Add the selected-call scenarios to the existing Rust-backed browser flow. Use focused UI unit tests for compatibility and labels. |
| New `experiments/profile_sentinel_evidence.py` | Repeatable local comparison of the baseline and candidate engine, SQLite footprint and selected-call latency. |
| New `experiments/rune-sentinel/{Cargo.toml,Cargo.lock,rust-toolchain.toml,src/main.rs,README.md}` | Independent native viewer and headless tests. Own its dependencies, lockfile and toolchain here. |
| `rust-version/README.md`, `docs/SECURITY_MODEL.md`; new `docs/research/SENTINEL_REVIEW_STUDY.md` | Document recorded facts, retention, uncertainty and the reviewer-comprehension protocol. |

## 1. Freeze the contract and baseline

- [ ] In a disposable workspace, capture the current engine’s JSON for a successful call, argument denial, and selected historical call. Save only hand-authored synthetic examples in the repo. Extend `default_mode_approves_only_wording_changes_live` in `rust-version/tests/stdio_catalog.rs`. It exercises a registered route via `serve --registered notes`. The standalone profile path forces manual mode. The integration target uses a custom main, so explicitly invoke any new scenario there. Use a fake provider invocation counter as the independent delivery oracle.
- [ ] Keep the request `{"action":"sentinel_evidence","call_id":17}` and existing response fields `definition`, `changes`, `blocked_policy` and `current_policy`. Add a versioned `receipt` object, nullable on historical rows. Add nullable `approved_definition` to the detail response only. Return exact definitions from retained history where available. Render large definitions on expansion.
- [ ] Fix the wire vocabulary in the golden fixture. Example of the proposed receipt for the A-to-B call, with digests abbreviated here for readability:

```json
{
  "version": 1,
  "call_id": 17,
  "decision": "allowed",
  "reason": "version_approved",
  "observed": {"sha256":"B","review_revision":5},
  "baseline": {"sha256":"A","approval_event_id":71},
  "approval": {"source":"rule","event_id":84,"mode":"same_capabilities"},
  "change": {"class":"wording_only","event_id":85},
  "prompt": {"outcome":"not_required","ask_id":null},
  "decision_event_id":88,
  "finish_event_id":89,
  "delivery":"response_received",
  "outcome":"completed"
}
```

- [ ] Serialize the existing classifier wire names through the classifier’s own method in `capability.rs`; the wording-only value is `wording_only`. Use full engine digests. For a preflight denial, populate only facts reached by that point. A human approval of the tool and a human answer to a particular call are separate fields. Unknown attribution is explicit. Keep credentials, arguments, ask previews, raw responses, exception text and credential-derived hashes out of new evidence.
- [ ] Run the existing Rust, browser and classifier suites before changing code. Capture a release-build performance baseline using the workload in step 5. Keep the baseline commit, OS, CPU, toolchains and fixture seed with the measurements.

**Receipt semantics for implementers**

| Field | Required interpretation |
|---|---|
| `decision` / `reason` | `allowed` or `denied` at the gateway gate and a stable code emitted by that branch. Later output validation can withhold the result of an allowed call. |
| `approval.source` | `human`, `rule`, `model`, or `unknown` based on the decision path. A null approval means the recorded stage required none or had no matching record. |
| `prompt.outcome` | `not_reached`, `not_required`, `allowed_once`, `allowed_session`, `allowed_version`, `denied`, or `expired`. Emit a separate boolean `reused` for a remembered grant. |
| `delivery` | `withheld`, `response_received`, or `unknown`. An active or disconnected session defaults to unknown until a durable observation establishes otherwise. |
| `outcome` | Existing Sentinel state, including `active`, `completed`, `failed`, `blocked`, `unconfirmed`. An interrupted session can acquire the derived state `unconfirmed` even with no finish event. |
| Compatibility | New UI accepts absent or null receipt and ignores unknown optional fields. Unknown enum values render a neutral label. Validate a positive call ID using the existing request validation. |

## 2. Record evidence at the decision boundary

- [ ] Add two tables in `schema.sql`. Use `CREATE TABLE IF NOT EXISTS` for existing workspaces. Proposed minimum shapes:

```sql
CREATE TABLE IF NOT EXISTS sentinel_event_refs (
    call_id INTEGER PRIMARY KEY,
    decision_event_id INTEGER NOT NULL,
    finish_event_id INTEGER
);
CREATE TABLE IF NOT EXISTS tool_review_refs (
    server_id TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    revision INTEGER NOT NULL,
    approval_event_id INTEGER,
    baseline_event_id INTEGER,
    change_event_id INTEGER,
    PRIMARY KEY (server_id, tool_name)
);
```

  Use database-generated IDs scoped to the workspace. Keep source identity internal to the existing sources table. HTTP identity can incorporate a credential fingerprint. Do not copy it into any new column or payload. Add an SQLite trigger on `sources` identity changes deleting current refs for that server. Key current pointers by server/tool and validate their digest and revision. A trigger on removal or change of the tool’s status, revision or digest invalidates the old pointer; a current writer captures any still-valid baseline pointer before that change and installs fresh refs after the final tool row update. Older writers also run these triggers, so their writes leave missing provenance rather than a stale attribution. Test the actual HTTP identity and credential fingerprint for absence from all new records. The first table indexes immutable evidence already written in the audit stream. The second is a replaceable pointer to current review state. Capture the relevant fields into the decision event at call time so later changes to current state cannot alter a receipt. Keep the original call row as the authority for whether a call is visible.

- [ ] In `review.rs` introduce a variant of `event` returning the inserted event ID. Save it immediately after the events insert and before appending the chain entry. Preserve the existing unit-returning wrapper for unaffected callers. Put new fields only on new events. Verify existing audit hashes before and after upgrade.
- [ ] Maintain `tool_review_refs` in the transaction that changes a tool’s status or definition. Cover explicit decisions, discovery-time approvals, bulk approval of pending tools, model/adaptive outcomes, automatic carry-forward, revocation, removal/reappearance and identity resets. Record the provenance that **won the final status**. An explicit approval refreshes both the human baseline and the current approval reference. A rule approval preserves the human baseline reference. Invalidate stale refs on identity change or digest/revision mismatch. Use a known current approval with unknown origin for legacy or mixed-version writers. Never infer a person from an approved status or use the current approval-mode setting to explain an older event.
- [ ] At `authorize`, read the matching refs and current human baseline under the same immediate transaction as authorization. Persist compact digest, revision, approval origin/mode, change classification, prompt outcome and exact supporting event IDs in the existing decision event. Write its ID to `sentinel_event_refs` before commit. Record the gateway’s existing reason and policy evidence for denials. Use an explicit unavailable value when no matching fact exists.
- [ ] In `gateway.rs::ask_permission`, return structured prompt context for allow-once, cached session permission, persisted version permission, skipped prompt, denial and expiry. Capture ask ID only when known, with scope and a stable reason. Preserve the final authorization check after an answer. Keep the transient preview in its existing lifecycle. Handle the separate argument-rule denial writer in `ReviewStore::check_argument_policy`. Pass the known definition digest into early denials when available.
- [ ] Record observable delivery stages. Before dispatch, a rejected call has `withheld`. A committed permit starts at `unknown`. A valid upstream reply establishes `response_received` even when the tool reports an error or output screening rejects the result. Preserve the distinction through the current combined request/validation result. A transport failure or interrupted completion stays `unknown` where delivery cannot be established. A reply establishes receipt at the configured upstream boundary, not the provider’s external side effects. Store the observation and bounded outcome code in the existing finish event. Update its ID atomically with the final call state. Link output screening signals here when available.
- [ ] Carry the delivery observation from the transport that can verify it. In `rust-version/src/discovery.rs::Peer::request` and `rust-version/src/http.rs::accept`, recognize a valid reply to this request, including a matching, well-formed JSON-RPC error. Propagate the bounded observation alongside the existing success or error through `Upstream::request`. Never relax the existing protocol validation or expose the upstream error body in the receipt. Wrong IDs, malformed messages, timeouts and unrelated notifications leave delivery unknown. In `rust-version/src/codex_hosted.rs`, identify the local broker as the observation boundary. A broker reply establishes broker receipt only. Add matching-error, wrong-ID and timeout fixtures for both stdio and HTTP, and a simulated broker case.
- [ ] Exercise upstream identity-verification and internal failures before authorization. If a verified call record can be written safely, record a bounded pre-dispatch failure reason. If the database itself cannot record the decision, propagate failure before dispatch. After a dispatch, an evidence-write failure must never trigger another upstream invocation.
- [ ] Test rollback at both transaction boundaries, simultaneous calls, a block arriving while a prompt is open, and process exit after authorization. Durable permission and completed delivery are distinct. Test with two database connections against a real temporary file.

## 3. Read evidence efficiently and surface it in Sentinel

- [ ] `sentinel_evidence.rs` should start from a retained call ID, join its decision and finish events by primary key and resolve only its referenced approval/change events. Validate event kinds, call IDs, source, tool and digests as applicable. On conflicting references expose incomplete evidence. For definitions resolve by source, tool and captured digest. Approval can increment the review revision without writing another history definition. Keep that revision and the content digest conceptually distinct. Never substitute the latest definition when history is unavailable.
- [ ] Keep the preceding-events list labeled as context. Label the live query **Current version eligibility**. Explain that it checks the route and version at inspection time. Argument rules, prompts, credential screening and session-local checks require an actual request. Legacy calls can still show their recorded state, exact directly linked evidence and definition. Absence of a receipt yields **Detailed decision evidence unavailable for this call**. Missing or expired call IDs retain the existing unavailable-record response.
- [ ] Enforce call-detail retention in the current clear and expiry transactions. Delete index rows for the exact calls being deleted. An alternative is an explicit versioned delete trigger on `sentinel_calls`, tested with the repo’s default SQLite settings. Retain the hash-chain history under its existing security-audit semantics. Explain in user docs that clearing call history removes selectable call details and preserves security events. Only compact metadata belongs in that durable stream.
- [ ] In `Sentinel.tsx`, load detail for the selected call only. Refetch on selected call completion and relevant policy changes, coalescing bursts. Cancel or ignore obsolete responses on selection change and on unmount. Handle cleared, loading, legacy, error and interrupted states. Keep the last known historical decision visible during a live-policy refresh.
- [ ] In `SentinelCallEvidence.tsx`, present the decision and delivery first, then the approved/observed versions and recorded change, then **Current version eligibility**. Use textual state labels, keyboard-accessible disclosures and a stacked diff on narrow windows. Reuse the review panel’s existing classification wording. Render definitions as escaped text. Bound expansion and show a clear truncation indicator for oversized previews.
- [ ] Verify a decision first in the real Rust-backed browser path, then in the packaged macOS app. Exercise repeated selection and the current filters, stop/resume and clear actions. Include a previous engine response without the new fields.

## 4. Correctness gates before release

| Scenario | Required observation |
|---|---|
| Human approves A, rule accepts wording change B, then tool is blocked | A, B and the original rule stay on the old receipt. Current eligibility becomes blocked. One provider invocation. |
| Definition gains a capability | Review is required under the default mode. A call submitted while ineligible produces zero provider invocations and records the denying stage where it entered the gate. |
| Concurrent operations on one tool, distinct asks, later identity reuse | Every receipt resolves its own call, version and supporting evidence. Prior receipts survive reset of current review pointers. |
| Input rule, credential check, denied/expired ask, or quarantine | Correct stage and reason, zero provider invocations. Search new serialized evidence for unique test argument/result markers and assert absence. |
| Valid response, upstream tool error, filtered response, ambiguous transport failure, process interruption | Completion, response received and unknown delivery are distinguishable. No implicit retry. |
| Old database, two concurrent opens, older writer, repeated clear/expiry | Open succeeds, old calls remain readable until cleared, orphan links cannot restore deleted calls, original event chain verifies. |
| Routed stdio, HTTP and aggregate calls | Shared gateway records the facts once. Route identity matches what the desktop shows. Unmanaged traffic stays outside the measured population. |

Run from the repo root after implementing the relevant step:

```sh
cargo fmt --manifest-path rust-version/Cargo.toml -- --check
cargo test --locked --manifest-path rust-version/Cargo.toml
cargo build --locked --manifest-path rust-version/Cargo.toml
(cd desktop && npm ci && npm test && npm run build)
(cd desktop && DRIFTGUARD_TEST_RUST_ENGINE="$PWD/../rust-version/target/debug/driftguard-rust" DRIFTGUARD_TEST_PYTHON="$PWD/../.venv/bin/python" npm run test:browser)
(cd desktop && npm run desktop:package:rust -- --bundles app)
```

Use the existing browser-check Python prerequisites and Playwright Chromium installation. In the result, require `rust_bridge_via_test_ipc: true`, the expected fixture assertions and zero new accessibility violations on the evidence screen. Run the existing macOS/Windows Rust preview workflow for packaging. Browser assertions and native screen-reader checks cover different failure modes.

## 5. Optimize against a recorded baseline

- [ ] Build both engines with `cargo build --release --locked --manifest-path rust-version/Cargo.toml` in separate checkouts. Give each run a fresh temporary database. Use the same fake stdio provider, data seed and machine. Exercise authorization, denied preflight, successful finish, the 200-call list and a selected detail. Include 10,000- and 100,000-call histories, four concurrent sessions and repeated revisions of the same tool.
- [ ] Implement the benchmark in `experiments/profile_sentinel_evidence.py` with options `--engine`, `--calls`, `--sessions`, `--seed`, `--output`. Run five alternating baseline/candidate rounds after warm-up. Track new receipt bytes separately using full-size SHA-256 fields. Report p50/p95, sample counts, failed calls, busy timeouts, DB bytes per call including journal/WAL as applicable, and peak memory. Measure gateway round trip on persistent MCP sessions, engine detail query separately from desktop IPC/startup, and click-to-visible time in the packaged app.
- [ ] Proposed targets on the baseline machine: ≤10% added p95 managed-call latency (use a 1 ms absolute allowance for a very fast baseline), ≤50 ms p95 engine detail lookup at 100k calls, ≤200 ms p95 click-to-visible for a warm desktop, and zero unexpected lock failures. Report actual storage growth before deciding a byte budget. Investigate misses before enabling the panel in a release.
- [ ] Inspect `EXPLAIN QUERY PLAN` on actual seeded data. Expect point lookups for receipt, decision, finish and provenance. Measure the existing blocked-policy JSON lookup, digest lookup for history and context-query cost separately. On receipt-backed calls read blocked-policy metadata from the linked decision event directly. Add a composite history index on `(server_id, tool_name, sha256, revision)` only if measured scans dominate. Keep hashes and classification at observation time where already available. Avoid copying definitions into every call or computing a graph, whole-history diff or JSON scan in the dispatch path.
- [ ] Fetch definitions only in detail responses. Deduplicate equal baseline/observed bodies in the new response representation when necessary, preserve the existing definition field and enforce the Tauri response bound. If the combined response approaches the 16 MiB bridge limit, omit optional baseline text with an explicit status, retain both digests, and test a large valid definition. Keep list payload and pagination stable.

## 6. Compare Rune with the shipping renderer

- [ ] Create the independent crate under `experiments/rune-sentinel/`. Use the upstream `AppSpec` example, with a fixture-driven view and the first scene named `allowed`. Pin the following upstream revision and use its Rust 1.99.1 toolchain locally. DriftGuard’s existing Rust preview CI uses 1.89. Keep the experimental crate outside both shipping manifests and the DMG build. Include the upstream MIT notice when distributing an experimental binary.

```toml
[dependencies]
rune = { git = "https://github.com/anomalyco/rune", rev = "e61dc49e9dda2ce2d206766f67c633972800c4ad" }
```

- [ ] Load the same synthetic JSON as the Tauri fixture with `include_str!` and typed deserialization. Draw the call reason, approved/observed versions, delivery, historical decision and current policy. Start with plain accessible text and a two-column diff that stacks at narrow widths. Add `rune-kit` only for components actually used. The viewer needs no database path, gateway subprocess, network credential or approval command.
- [ ] Commit the generated crate-local lockfile. From `experiments/rune-sentinel/`, run `cargo test --locked`, `cargo build --release --locked`, then `cargo run --release --locked -- --snap /tmp/sentinel-rune.png --scene allowed`. Test semantic text and focus with Rune’s headless runtime. Run the same cases in Tauri, including unknown delivery, missing evidence and large diffs.
- [ ] On the same Mac and release settings, compare screen-reader completion of the review task, keyboard-only navigation, cold start to usable window, idle/peak RSS, artifact size and screenshot/tree test repeatability. Compare equivalent fixture viewers for renderer costs. Report installed-product costs separately. Advance Rune only with accessibility parity, no critical packaging issue and an observed benefit worth supporting a second renderer. Suggested first threshold is ≥20% better startup or peak RSS for the equivalent view. A later production decision requires Windows/Linux checks on every platform proposed for rollout.

## 7. Rollout and research

1. **Engine PR.** Schema, provenance, call lifecycle, additive API and Rust tests. Ship-readiness gate is the decision/delivery matrix, old-workspace compatibility and verified audit chain. Freeze the fixture when accepted.
2. **Desktop PR.** Sentinel timeline, browser/native accessibility, benchmark and docs. Recheck classifier regression tests. The feature explains existing decisions and should have zero effect on the approval outcome for the frozen cases. Trial with the sample tool in a disposable packaged workspace.
3. **Experimental PR.** Rune crate, locked dependencies, same fixture and renderer comparison. This can start after the contract freezes. Keep its build independent of the release job.
4. **Research handoff.** In `docs/research/SENTINEL_REVIEW_STUDY.md`, preregister a counterbalanced comparison of the current and upgraded Tauri views. Use matched scenarios in alternate orders. Primary measure is correctness on approved version, authorization reason and delivery status. Record time to correct answer and unknown-delivery errors. Keep each participant’s paired observations together in the analysis and report uncertainty. Pilot first, then size the study using pilot variance. The study tests evidence presentation. Classifier performance stays under the existing paper protocol.
5. **Rollback rehearsal.** Back up a disposable old-format database, upgrade it, create new evidence, then reopen a copy with the baseline engine and UI. Test read/write, clear/expiry and re-upgrade. Older readers ignore additive data. Treat rows written by older engines as partial. Ensure cleared calls remain inaccessible and collect orphan index rows on re-upgrade. If compatibility fails, release the fix before rollout. Operational fallback is the previous desktop/engine build with a verified backup available.

**First mergeable demonstration** — A harmless managed call uses B after A was approved. The call runs once, a later block takes effect, and Sentinel displays both the historical reason and the current block. Run this demonstration before spending time on a native renderer.

**Design references** — [ARTEX evidence and anchors](https://github.com/BaaRai/ARTEX), [Rune at the pinned revision](https://github.com/anomalyco/rune/tree/e61dc49e9dda2ce2d206766f67c633972800c4ad), [Rune headless example](https://github.com/anomalyco/rune/blob/e61dc49e9dda2ce2d206766f67c633972800c4ad/examples/hello/src/main.rs).

## Build progress on 20 November 2026

Implemented the additive receipt store, event references, selected-call response,
Sentinel evidence panel, bounded definition previews and synthetic renderer cases.
A standalone Rune viewer and a real gateway benchmark live under experiments.

The first benchmark completed 10,000 calls across four persistent gateway
processes driven round-robin. Debug-build p95 gateway round trip was 3.42 ms,
and p95 selected detail including process startup was 18.68 ms. SQLite occupied
21,016,576 bytes and the audit chain verified. These measurements preceded the
last provenance fixes and are an initial smoke measurement.

Open release gates include the alternating release-build baseline comparison,
100,000-call stress run, actual simultaneous request contention, packaged app
review with VoiceOver, Windows/Linux renderer checks and the human study.
The checkboxes above retain the full acceptance scope of the design.

Verified this implementation with the complete Rust suite (132 unit tests plus
integration targets), 47 desktop unit checks, a production UI build, and all 48
Rust-backed browser checks with zero reported accessibility violations. The
Rune experiment passes four runtime tests and a locked release build, with
repeatable screenshots. The additional wrong-ID/timeout/broker delivery
integration matrix remains a validation follow-up.

The macOS Tauri app package also builds successfully at
`desktop/src-tauri/target/release/bundle/macos/MCP DriftGuard Rust.app`.
Native interactive and VoiceOver review remains pending.

## Release-build measurements, 20 November 2026
Baseline is commit `14a2378` and the candidate is `e2700ac`, both built with
`cargo build --release --locked`. Apple silicon Mac, Python provider, seed 17,
a fresh database per run, runs alternated after a warm-up. These are single-machine
numbers taken while other applications were open.

| Workload | Baseline | Candidate |
|---|---|---|
| 1 session, 1,500 calls, p95 round trip (3 rounds) | 2.36 to 2.47 ms | 2.56 to 2.61 ms |
| 4 sessions taking turns, 2,000 calls, p95 (3 rounds) | 2.57 to 2.73 ms | 2.83 to 2.98 ms |
| 4 sessions at the same time, 2,000 calls, p95 (5 rounds) | 24.2 to 26.6 ms | 25.2 ms once, 41.4 to 42.6 ms four times |
| 100,000 calls, p50 round trip (2 runs) | 2.49 ms, 2.49 ms | 2.77 ms, 2.58 ms |
| 100,000 calls, selected-call detail p95, including process start | 41.7 and 43.9 ms | 5.3 and 4.8 ms |
| Database bytes per call | about 1,510 | about 2,100 |

- **Without simultaneous writers** the receipt adds 0.1 to 0.3 ms, which is inside
  the 1 ms allowance and about 4 to 11% of the p50.
- **With four sessions writing at once** the candidate's p95 is usually 42 ms
  against 25 ms. Neither engine uses WAL mode, so a session that finds the
  database locked waits through SQLite's backoff steps, and a slightly longer
  write transaction lands on a longer step. This misses the 10% target. Switching
  the journal mode changes durability behavior for every table, so it was not
  changed here and needs its own decision.
- **100,000-call tails are not reliable.** The baseline's own p95 ranged from 2.9
  to 6.3 ms between runs, so the tail at that size is not a regression claim.
- **Detail lookup** meets the ≤50 ms target at 100,000 calls. The baseline's
  detail query was about 8 times slower.
- **Storage** grows by about 590 bytes per call. No byte budget is set yet.
- The provider invocation count and the audit chain were checked in every run.

## Lock retry follow-up

A one-millisecond SQLite busy handler reduces contention without changing the
journal mode or transaction boundaries. It allows at most 5,000 waits. Operating
system scheduling can add time beyond the five seconds requested for backoff.

Three paired release runs with four simultaneous sessions and 2,000 calls each
measured median p95 of 26.06 ms for the earlier receipt binary and 21.22 ms
for the shorter retry, a 18.6% reduction. These samples compare
successful stdio calls and do not establish performance for other transports.
Every run checked provider invocation counts and the audit chain. Full raw
measurements and binary hashes are in `docs/audit/sentinel-lock-retry.json`.

The transport integration tests now exercise matching RPC errors, wrong IDs,
malformed errors, timeout, output filtering and simulated hosted-broker replies.
The HTTP worker preserves the bounded receipt marker across its thread channel.

## 100,000-call contention follow-up

The short-retry engine completed 100,000 measured calls from four concurrent
sessions with no unexpected failures, exactly 100,020 provider invocations
including warm-ups and a verified 300,075-entry audit chain. Selected-call detail
p95 including process startup was 5.18 ms. Background verification overlapped
part of the run. Full results are in `docs/audit/sentinel-stress-100000.json`.

The enforcement-status reader now validates the exclusive generated policy shape
and endpoint before the desktop reports system enforcement. Its regression
failed on the preceding implementation and passes after the fix. Verification
passes with 135 Rust unit tests, integration targets, 49 Rust-backed browser
checks, zero reported accessibility violations and a rebuilt macOS app bundle.
