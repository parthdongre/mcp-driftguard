# DriftGuard project status

**21 November 2026, IST · `upgrade/two-day-release` · source reviewed through `4086b1a`**

DriftGuard has a working Rust MCP gateway, a desktop review and audit interface, and a macOS evaluation package. Real Codex and Claude Code clients have exercised the gateway in disposable profiles. The immediate product milestone is to verify system-wide MCP policy in fresh installed client sessions. The paper still needs independently labeled data and frozen evaluation.

This snapshot consolidates the work journal, source history, and test reports. Counts below describe the recorded runs. The [work journal](WORK_JOURNAL.md) preserves the detailed chronology.

## Completed engineering

| Area | Delivered |
|---|---|
| Research prototype | Python corpus mining, canonical tool snapshots, semantic and structural features, capability changes, learned baselines, sequential drift analysis, annotation and adjudication tools, reproducibility and evaluation utilities. The product uses Rust. |
| Rust gateway | Local stdio and remote HTTP/HTTPS MCP routing, discovery and catalog bounds, provider authentication including managed OAuth support, tool contract checks, approval tied to a tool definition and server identity, reconnection and transport recovery. |
| Client integration | Harness configuration and route discovery, separate handling for local and hosted catalogs, and desktop connection, routing and activity views. Codex and Claude Code have dedicated macOS policy generation and verification. |
| Prevention and controls | Exact-version approval, denial and quarantine, shared tool blocks and unblock, whole-server stop/resume, call-time permission prompts, argument rules, sensitive-value reuse protection, and result screening. The system-managed gateway keeps its own approvals and supports administrator list, approve, block and unblock commands. |
| Change review | Comparison against the last human-approved version, capability and wording classifications, and automatic carry-forward for eligible wording changes. New capabilities and suspicious changes go to review. Contract-term edits now get stricter treatment. The desktop explains what changed and opens purpose, input contract and changed fields for review. |
| Sentinel and audit | Hash-chained events and per-call receipts linking the approved and evaluated definitions, approval source, prompt outcome and observed delivery. Historical decisions and current eligibility are shown separately. The desktop compares retained definitions in paired or stacked panels and distinguishes an offline gateway from a version awaiting approval. |
| Desktop usability | Connection graph, security review, activity, settings, approval prompts, tray notifications and live refresh. System-enforcement notice reads installed policy files. Schema blocks can take keyboard focus. The blocking flow has an audit report and six screenshots. |
| macOS distribution | Evaluation DMG with Intel and Apple silicon packaging, setup/uninstall, policy preflight and rollback, service and sample-tool upgrade checks, and artifact checksums. The latest journaled DMG includes the Claude connection-status fix and first-review UX change. Its reported checksum starts with `39028704`. |
| Performance | Indexed call evidence lookups, shorter SQLite lock retries under contention, and repeatable benchmark scripts with provider counts and audit verification. |
| Experiments | An ARTEX-inspired evidence design was implemented directly in DriftGuard. The macOS Rust desktop package includes a Rune companion that opens a read-only recent-call snapshot from Call history and displays the same validated audit references as Tauri. The owner reopened production Rune adoption and VoiceOver review on 21 November. |

## What was verified

| Check | Recorded result |
|---|---|
| Rust and desktop | 136 Rust unit tests plus integration suites, 50 desktop unit tests, production frontend build and 51 Rust-backed browser checks in the blocking audit. That browser run reported zero automated accessibility violations in sampled states. Later review-panel changes were checked separately, including the focusable schema fix. |
| Routed MCP blocking | Manual and adaptive shared blocks across two gateway routes denied calls with zero additional provider invocations. Server stop denied calls before dispatch. Unblocking left the tool pending until reapproval. |
| Real Codex CLI 0.154.0 | The disposable app-server test verified approval, successful calls, server stop, shared block, and reapproval. Exactly two approved calls reached the provider. Denial receipts and the audit chain verified. |
| Real Claude Code 2.1.78 | The disposable HTTPS test verified certificate and credential handling, loss of service, actual tool execution, and execution after exact-version reapproval. Fresh sessions could not discover the tool while blocked or pending. The model responses came from a loopback fixture. |
| Native macOS | The packaged app initialized the Rust engine and review store. A separate validation bundle displayed synthetic call evidence and both definitions. Keyboard navigation and Space/Return disclosure controls worked. This native check used one Mac. |
| Load | In three paired 2,000-call runs across four concurrent sessions, median run-level p95 fell from 26.06 to 21.22 ms. A separate 100,000-call run recorded zero unexpected failures, exact provider counts and a valid audit chain. It measured 21.99 ms call p95 and 5.18 ms detail p95 including process startup. Background verification overlapped the stress run. |
| Detector development | The contract-term change reduced unsafe automatic approvals from 12 to 4 of 107 development cases and from 4 to 3 of 42 held-out capability-change cases. Development prompts rose from 79.5 to 86.4 per 100 changes. The labels were AI-assigned and the held-out data shares repository sources with development data. |

[UI and blocking audit](audit/uiux-blocking-2026-11-20/REPORT.md) · [Native interaction record](audit/sentinel-native-interaction.json) · [Lock retry benchmark](audit/sentinel-lock-retry.json) · [100,000-call stress report](audit/sentinel-stress-100000.json) · [Detector evaluation](CHANGE_REVIEW_EVALUATION.md)

## New code awaiting verification

- The review UI labels local gateway and catalog sources and explains decision scope.
  The MCPs screen shows system gateway enforcement and its administrator commands. The managed
  CLI exposes the current review and lets an operator pin approval to its hash and revision.
- The setup binary has a `verify-installed` command for active macOS policies.
  The Rust desktop preview workflow includes Linux packaging/startup and package hashes.
  The DMG builder can require Developer ID signing and notarization.
- `experiments/compare_sentinel_evidence.py` runs paired, alternating engine benchmarks
  and retains per-session latency spread. `experiments/freeze_reviewed_corpus.py`
  validates the reviewed corpus, then writes a frozen split and hashes.

## Still to do

| Priority | Work | Completion condition |
|---|---|---|
| 1 | **Installed system-policy acceptance** | On an authorized macOS installation, verify fresh Codex and Claude Code sessions use only the configured DriftGuard MCP route within the policy's scope. Show a successful tool call, rejection of an extra directly configured fixture, a block with zero upstream dispatch, restart/outage behavior, and policy restoration. The last recorded inspection found the service running and both policy files absent. Disposable client runs establish routed behavior. |
| 2 | **Connect desktop decisions to the managed service** | Design an authenticated service interface for policy status and scoped review/block operations. The UI should identify which authority will receive a decision, and the service should enforce, record and verify the change. Today the desktop workspace and system service maintain separate approvals. |
| 3 | **Clarify route and protection scope** | Label managed, catalog-only and system-enforced entries in plain language. Explain what Deny, Quarantine and Block across harnesses affect. First-review purpose and input-contract disclosure are already implemented. |
| 4 | **Verify and ship the release** | Run the current build's native workflows and installer on the intended platforms, especially Windows and Linux. Review the authorization, IPC, credentials and recovery paths independently. Complete production signing/notarization, trusted updates, rollback and artifact provenance. The evaluation package has local build verification. |
| 5 | **Finish performance validation** | Repeat controlled stress comparisons on the current build and measure CPU, fairness and lock behavior with sustained contention. The earlier results cover successful stdio calls on one Mac. |
| 6 | **Adopt Rune and review with VoiceOver** | Compare the connected native Sentinel preview with Tauri and complete manual VoiceOver tasks before expanding rollout. |
| 7 | **Add WorkOS operator sign-in** | Connect AuthKit to a management API with organization and role checks. Verify read-only access first, then add audited version-bound decisions. |
| 8 | **Finish the paper evidence** | Expand the eligible natural-history corpus to at least 30 contributing repositories and target at least 500 independently labeled transitions. Use two human annotators, adjudicate disagreements, freeze source and label manifests, and report agreement. Run repository-disjoint, temporal, and independent external evaluation with calibrated baselines, uncertainty and false-prompt costs. Run the reviewer-comprehension study before claiming the evidence UI helps people decide. Refresh the literature review before submission. |

The paper acquisition tracker records 494 primary candidates from 11 contributing groups, 227 reference records and zero independent human labels. The separate Rust detector evaluation used a development dataset. Each has its own eligibility and labeling rules. [Paper readiness](PAPER_READINESS.md) · [Paper protocol](PAPER_PROTOCOL.md) · [Reviewer study draft](research/SENTINEL_REVIEW_STUDY.md)

Whole-client MCP policy applies only where the client honors the installed policy. Claude built-in tools, in-process Claude Desktop connectors and execution outside that policy boundary follow different controls. [Managed policy and verification commands](MANAGED_CODEX.md) · [Platform verification](CROSS_PLATFORM_TESTING.md) · [Release gates](RELEASE_READINESS.md)

[Rune adoption, VoiceOver tasks and WorkOS integration](RUNE_AND_WORKOS.md) · [Frontend development program](superpowers/plans/2026-11-21-frontend-development-program.md)
