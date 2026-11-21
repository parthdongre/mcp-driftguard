# Work journal

A running record of what was done on this project, newest entry first. Each entry
says what changed, which commits hold it, how it was checked, and what is still
open. Dates and times are local (IST) and match the commit timestamps. Commit
hashes are on branch `upgrade/two-day-release`.

To add an entry, copy the template at the bottom, put it directly under this
paragraph, and commit it with the work it describes.

## Standing rules

- Never run `sudo`, and never change `/Library/DriftGuard`, `/etc/codex`,
  `/Library/Application Support/ClaudeCode` or the live managed service on this Mac.
- Never push to GitHub. All work stays in local commits.
- Labels in `rust-version/eval/` are AI-assigned development labels, not human
  ground truth. They are not for publication.
- Rust product only. The Python research code (`src/`, `tests/`, `experiments/`,
  `data/`, `pyproject.toml`) is kept. Tag `pre-rust-only` marks the point before
  the Rust-only direction.
- Check a command's exit code, not only that its output matched a pattern.

## 2026-11-21: consolidated project status

- Added [PROJECT_STATUS.md](PROJECT_STATUS.md) with completed engineering,
  recorded checks, owner decisions, and prioritized product and research work.
- Cross-checked the journal and Git history through `4086b1a`. This was a
  documentation update based on recorded evidence.

## 2026-11-20 (night, follow-up): Claude Code tool execution and recovery

**Done**
- Extended the Claude smoke with a local model-response fixture. The installed
  Claude Code 2.1.78 client made a real MCP call through the disposable HTTPS
  gateway and returned the fixture provider result to the local model endpoint.
- Switched the fixture to manual review, applied a shared block, and verified that
  fresh Claude sessions received no tool while blocked or awaiting reapproval.
  Neither session added a call record. Exact-version reapproval restored the call.
  Sentinel recorded two completed calls and the audit chain verified.
- The existing trusted CA, wrong-credential and service-down cases also passed.
  The test uses a disposable Claude configuration and a loopback model endpoint.

**Checks:** live Claude Code smoke, fixture-only policy smoke, Python syntax and
`git diff --check` passed.

**Open:** effective exclusivity under the installed system policies, including
rejection of an extra directly configured server. The Claude block test checks
fresh-session tool discovery. Direct stale-call denial is covered by the real
Codex smoke and gateway integration tests.

## 2026-11-20 (night, follow-up): repeatable real-client regressions

**Done**
- Added `rust-version/tests/codex_client_smoke.py` using an isolated Codex
  app-server thread and a counted, read-only provider. Two approved calls reached
  the provider. Server stop, shared block and unblock before reapproval each
  withheld dispatch and retained the expected audit reason.
- Extended the Claude Code HTTPS smoke to restore the valid credential, stop the
  temporary gateway and confirm that the CLI reports the configured route as
  disconnected. Documented both smoke commands in `docs/MANAGED_CODEX.md`.

**Checks:** Codex CLI 0.154.0 and Claude Code 2.1.78 passed their live smoke tests.
Python compilation and `git diff --check` passed.

**Open:** active system-policy exclusivity and live Claude tool calls. This Claude
CLI's MCP commands expose configuration and connection status. The live test
uses that surface and a disposable service.

## 2026-11-20 (late night): owner decisions, recheck of Codex's fixes, first-review view

**Owner decisions**
- VoiceOver review and a Rune renderer are not wanted. They are closed, not pending.
  The Rune viewer in `experiments/rune-sentinel/` stays as an experiment and is
  not part of the product or the DMG.

**Done**
- Reviewed Codex's commits `19da97a` (UI blocking audit with six screenshots) and
  `1e3fdf9` (Claude Code check mark fix). The fix is real: my verification accepted
  only one of the two check mark characters Claude Code prints, so setup could have
  reported "could not use the gateway" on a Mac whose Claude Code prints the other.
  The DMG built before this commit has that bug.
- Acted on the audit's first usability finding. In a review, Purpose and Input
  contract now open by default, and any field that differs from the baseline opens
  too. Output contract and safety annotations stay collapsed when unchanged. The
  browser check asserts this, and fails when the change is removed.
- That change exposed a keyboard gap the collapsed sections had hidden: a wide
  schema block can scroll sideways but could not take focus. Definition blocks
  are now focusable (`tabIndex`), and the accessibility audit passes again.

**Commits:** this entry, the review panel change and the test are in the commit that
contains this entry; see `git log -- docs/WORK_JOURNAL.md`. Checkpoints reviewed:
`19da97a`, `1e3fdf9`.

**Failed attempt:** the first run of the change failed the browser check with one
serious accessibility violation (`scrollable-region-focusable`). Fixed as above.

**Checks (rerun here, with exit codes):** Rust formatting clean; Rust 136 unit tests
and all integration suites; 4 installer tests plus the Claude policy test, which also
passed against a real Claude Code 2.1.329 client; desktop 50 unit tests, type check
and build; Rust-backed browser check passes with zero accessibility violations; shell
19 tests.

**Also reviewed:** Codex's later commit `1ca9aec` (repeatable real-client tests). I
ran its new `codex_client_smoke.py` against the Codex client on this Mac: approval,
server stop, tool block, reapproval, provider call count and audit chain all pass.
It uses a temporary Codex home and does not touch system policy.

**DMG:** rebuilt from the commit above, so it includes the check mark fix and the
first-review view. The Desktop copy's checksum starts `39028704`; the previous copy
is at `/tmp/MCP-DriftGuard-Evaluation.v4.dmg`. It passed the image, signature and
Intel plus Apple silicon checks. I confirmed the fix is inside the packaged setup:
I extracted its `pilot_bundle` bytecode and called `connected()`, which returns True
for both check mark characters and False for a failed connection and for
"tools fetch failed". Not tested: an install on a real Mac.

**Correction:** my first attempt to confirm the fix searched the bundle's bytes for
the check mark characters, found none, and printed "files with fix: 0". That proved
nothing, because PyInstaller stores the code compressed. I did not report it as a
pass or a fail; the extraction above is the actual check.

**Not rechecked here:** Codex's reported run against Claude Code 2.1.78 and Codex CLI
0.154.0. I could not find that Claude Code binary on this Mac.

**Open:** a real install of both system policies and live blocking from fresh client
sessions (needs `sudo`, so it is for the owner); service-aware desktop controls
(needs a security design; see `docs/audit/uiux-blocking-2026-11-20/REPORT.md`);
clearer route labels; signing and notarization; the reviewer study.

## 2026-11-20 (night, follow-up): real Codex and Claude Code verification

**Done**
- Confirmed launchd reports the DriftGuard service running. The Codex requirements
  and defaults files and the Claude Code managed MCP file are absent on this Mac.
- Used Codex CLI 0.154.0 with a temporary Codex home and ephemeral app-server
  thread. A real local Rust gateway hid the pending sample tool, returned its
  result after approval, withheld the call after a shared block, denied the call
  after unblocking until reapproval, and returned the sample again after review.
  The Sentinel denial receipt and audit chain verified.
- Used Claude Code 2.1.78 with a temporary profile and loopback HTTPS gateway.
  The generated entry connected with the private CA and valid test credential.
  Discovery failed without the CA and with a wrong credential.
- Fixed the Claude health parser to accept both check mark characters used by
  the client. The regression failed before the change and the live smoke passed
  after it.

**Checks:** Codex client fixture, Claude live smoke, both policy files through
installer-to-status verification, Codex installer smoke, and real managed
command smoke. The managed command smoke covers list, approve, block and unblock.

**Open:** effectiveness of active system policy against a directly configured
server, installed service outage behavior and a live Claude tool invocation.
The client runs used disposable profiles, with system state inspected read-only.

## 2026-11-20 (night): independent recheck of the other agent's checkpoint

**Done**
- Reviewed Codex's checkpoint `3a1d410` (lock retry, `gateway_inactive` status,
  paired definition view, stricter enforcement status, `AGENTS.md`, journal
  entries) and reran its checks instead of relying on its reported numbers.
- Added an installer-to-status round trip to `rust-version/tests/claude_policy_smoke.py`.
  It installs the Codex and Claude Code policies with the real installer code,
  lays the files out where the engine reads them, and asks the real engine for
  `enforcement_status`. The status check became stricter in `3a1d410`, so this
  guards against the desktop note saying "not enforced" for a policy the installer
  actually wrote, and against the reverse.

**Commits:** the new test and this entry are committed together; see
`git log -- docs/WORK_JOURNAL.md`. The checkpoint reviewed is `3a1d410`.

**Failed attempt:** my first mutation check edited the installer in place with
`sed` and restored it from a backup in the same command. The command ended early,
the restore never ran, and the installer was left with `CLAUDE_SERVER = "gateway"`.
I found it with `git status`, restored it with `git checkout`, and reran the checks.
Mutation checks now change the file with a script, run the test, and restore from
git in separate steps.

**Checks (rerun here, all with exit codes):** Rust formatting clean; Rust 136 unit
tests and all integration suites pass; desktop 50 unit tests, type check and build
pass; Rust-backed browser check passes with zero accessibility violations on every
audited screen; desktop shell 19 tests pass; all 5 installer tests pass. The round
trip fails when the installer's server name is changed and when its transport type
is changed, and passes on the real installer.

**DMG:** rebuilt from the commit with the round-trip test, so it now contains the
lock retry, the offline-gateway label, the paired definition view and the stricter
enforcement status. It passed the image, signature and Intel plus Apple silicon
checks, its engine answers `enforcement_status`, and its setup tool lists
`enable-claude`. The Desktop copy's checksum starts `de53ced1`. The previous copy is
at `/tmp/MCP-DriftGuard-Evaluation.v3.dmg`. Not tested: an install on a real Mac.

**Not rechecked here:** the 100,000-call stress figures and the three-run lock-retry
comparison are Codex's reported results. I did not repeat them. The native keyboard
review of the packaged app is Codex's observation, not repeated here.

**Open:** VoiceOver review, Windows and Linux renderer checks, the reviewer study,
a decision on a Rune renderer, and a real-Mac install of the enforcement policy.

## 2026-11-20 (evening, audit): UI/UX and MCP blocking workflow

**Done**
- Reran real Rust gateway blocking tests, including manual and adaptive shared
  blocks across two concurrent client routes. Provider-counter assertions confirm
  denied attempts add no upstream invocations. Server stop/resume, asks, contract
  checks, output screening and transport recovery pass in their existing suites.
- Extended the browser flow to assert exact block and post-unblock denial reasons,
  reapprove through the UI, and verify successful dispatch after reapproval.
- Captured and inspected six fresh screenshots. Report, accepted screenshots,
  browser results and the blocking summary are in
  `docs/audit/uiux-blocking-2026-11-20/`.
- Read-only checks report both system policies absent on this Mac, confirmed by
  filesystem checks. Whole-client enforcement is still an installed-policy test.
- Identified collapsed first-review evidence and technical/duplicated route labels
  as usability improvements. Recorded service-connected approval/block controls,
  native accessibility/platform acceptance and release/research gates as remaining work.

**Commits:** this audit and its test additions are in the local checkpoint
containing this entry; see `git log -- docs/WORK_JOURNAL.md`.

**Checks:** all 136 Rust unit tests, all integration targets, 50 frontend unit
checks, the production UI build and all 51 browser checks pass. Automated browser
accessibility checks report zero violations. No production code changed.

**Experiment:** the first expanded browser test stalled after reusing RPC IDs
from earlier permission tests. Stopped only its known fixture processes, assigned
unique IDs, added a bounded response deadline and reran successfully.

**Open:** real installed Codex/Claude Code blocking and service-down verification,
service-aware desktop controls, clearer review evidence/scope, VoiceOver and native
cross-platform tests, signing/update trust and independent research evaluation.
This review used the browser frontend, real isolated gateways and synthetic tools.

## 2026-11-20 (evening, follow-up): native keyboard review and offline status

**Done**
- Loaded eight synthetic successful calls into the separate validation store,
  preserving its preceding database at `/tmp/driftguard-validation-original.sqlite3`.
  Opened the packaged validation app and inspected the native WebView.
- Verified graph navigation with Tab/Return, call selection, recorded approval and
  response evidence, both retained definitions, visible disclosure focus, Space
  collapse and Return expansion. A first selection timed out; scrolling into view
  and retrying succeeded. Quit was followed by a process check with no validation
  process remaining. Regular harness catalog discovery was visible during this
  launch; the separate identifier isolates the review store.
- Found and fixed misleading current eligibility. An approved version on an offline
  gateway now reports `gateway_inactive`, displayed as "Approved version · gateway
  not running". Historical receipts remain unchanged. The Rust authorizer and call
  admission checks retain their existing behavior. Rune uses the same label.
- Engine and UI regressions failed before the change and pass after. The native
  screenshot predates the label correction, which is covered by these regressions.
  Recorded the scope in `docs/audit/sentinel-native-interaction.json`.

**Commits:** this entry and the preceding verified follow-ups are included in
the local checkpoint containing this entry; see `git log -- docs/WORK_JOURNAL.md`.

**Checks:** all 136 Rust unit tests and integration targets pass; all 50 desktop
unit tests and the production UI build pass; all four Rune runtime tests and its
formatting check pass. Native observations are listed above. All 50 Rust-backed browser checks pass
with zero reported accessibility violations; the updated macOS app bundle
builds successfully (19.19 MiB). Formatting and `git diff --check` pass.

**Open:** VoiceOver audio and end-to-end tasks, Windows/Linux renderer checks,
long-run fairness/CPU measurement and the reviewer study. Native keyboard and
rendering observations apply to the separate validation build on this Mac.

## 2026-11-20 (evening): native startup check and paired definition view

**Done**
- Added a single comparison disclosure showing the human-approved definition and
  the definition evaluated for a call in paired panels. Panels stack in a narrow
  window, retain bounded previews and escaped text, and report missing history.
- Extended the native smoke helper with an explicit compiled app identifier and
  an isolated harness home. It clears the profile override from the environment.
- Built a validation app with identifier `io.driftguard.validation.v20261120` and
  launched it with the smoke helper. The native process initialized its bundled
  Rust engine and separate SQLite store. The helper stopped the test process.
- Tightened the smoke-check wording. SQLite creation demonstrates engine startup;
  it alone cannot prove visible rendering or screen-reader usability.

**Commits:** this follow-up remains uncommitted together with the preceding work.

**Checks:** comparison regression failed before implementation and passes after.
All 49 desktop unit tests and the UI production build pass. The updated standard
macOS app bundle rebuilt successfully (19.19 MiB). All 50 Rust-backed
browser checks pass with zero reported accessibility violations. The browser
asserts paired wide panels and vertically stacked narrow panels. Native startup
check passes with the separate validation identifier. Python syntax and
`git diff --check` pass. Rust engine source was unchanged in this follow-up.

**Open:** VoiceOver, native interactive comparison review, cross-platform renderer
validation, long-run fairness/CPU profiling and the reviewer study. The validation
app has its own store in the user Application Support folder; the helper retains
it, so a repeat isolated run needs a fresh compiled identifier or explicit cleanup.

## 2026-11-20 (late afternoon): 100,000-call stress and policy-status validation

**Done**
- Completed 100,000 measured successful stdio calls through four simultaneous
  gateway sessions using the one-millisecond lock retry. The provider received
  exactly 100,020 calls including warm-ups. No unexpected failures occurred;
  all 300,075 audit entries verified. The database occupied 214,843,392 bytes.
- Recorded p95 call latency of 21.99 ms and p95 selected-call detail including
  process startup of 5.18 ms. Background builds, tests and browser automation
  overlapped part of this run. Treat these as stress diagnostics on one Mac.
  Raw results and the binary hash are in `docs/audit/sentinel-stress-100000.json`.
- Fixed a false-positive enforcement notice. Static status now requires an
  exclusive DriftGuard server entry, the expected HTTP transport for Claude Code,
  disabled Codex apps/plugins, and the endpoint validation already used by the
  policy generator. Credential-bearing URLs and malformed policies produce an
  inactive status with no URL. Live gateway health still requires a connection.
- Added a regression covering extra servers, enabled apps, unsupported transport,
  embedded credentials and token query strings. It failed before the fix and
  passes after. Updated the browser policy fixture to match the generated policy.

**Commits:** this follow-up and the preceding lock-retry work remain uncommitted.

**Checks:** all 135 Rust unit tests and integration targets pass. Rust-backed
browser automation passes all 49 checks with zero reported accessibility violations.
The updated macOS app bundle builds successfully (19.19 MiB). An initial
suite overlapped a rebuild and invalidated a fixture executable's identity;
a sequential rerun passed. Formatting and `git diff --check` pass.

**Open:** native interactive and VoiceOver review, Windows/Linux renderer checks,
reviewer study, Rune adoption, and longer fairness/CPU profiling under contention.
The stress workload covers successful stdio calls and one machine.

## 2026-11-20 (later afternoon): shorter SQLite lock waits

**Done**
- Reviewed the other agent's committed Sentinel receipts, HTTP response-evidence
  fix, performance measurements, and system-enforcement notice through `6026941`.
- Replaced SQLite's default lock backoff with one-millisecond retries, bounded
  to 5,000 waits. Operating-system scheduling can add elapsed time beyond the
  five seconds requested for backoff. Journal mode and transaction boundaries
  retain their existing behavior.
- Added a regression test holding a write lock from a second connection. The
  waiting write returns `DatabaseBusy`, leaves no partial row, and succeeds on
  a subsequent operation once the lock is released.
- Saved six raw release-build benchmark results, engine hashes, invocation counts
  and audit checks in `docs/audit/sentinel-lock-retry.json`. Updated the build plan.
- Added the repository's `AGENTS.md` instruction to keep this journal current
  after substantive project work, including incomplete work and failed attempts.

**Commits:** this follow-up is currently uncommitted on `upgrade/two-day-release`.
The work reviewed above is in `e2700ac`, `a0de83e`, and `6026941`.

**Measured:** three paired runs of 2,000 successful stdio calls through four
concurrent gateway sessions, on this Mac. Median of run-level p95 latency fell
from 26.06 ms for the earlier receipt binary to 21.22 ms for the shorter retry,
a reduction of 18.6%. Every run verified provider invocation counts and the audit
chain. The earlier comparison binary and new binary are identified by SHA-256 in
the raw report. These measurements cover this workload and machine.

**Experiment:** a first retry variant increasing waits up to five milliseconds
recorded 32.64 ms p95 in a 10,000-call smoke run. It was replaced by the fixed
one-millisecond variant before the three paired comparisons.

**Checks:** full Rust suite passes, with 134 unit tests and all integration
suites, including the HTTP response/error/timeout tests and stdio/broker evidence
cases. All 48 desktop unit tests pass. Formatting and `git diff --check` pass.
The macOS app bundle rebuilt successfully, reported size 19.19 MiB. This
follow-up did not rerun browser automation or rebuild the DMG.

**Open:** repeat the 100,000-call test against the new retry policy; measure CPU
and fairness under longer contention; native interactive/VoiceOver review;
Windows/Linux renderer checks; the reviewer study and Rune adoption decision.
The app bundle has been built, and native interactive validation remains pending.

## 2026-11-20 (afternoon): Step 3, enforcement note in the app

**Done**
- New read-only engine action `enforcement_status`. It reads the Codex and Claude
  Code system policy files and reports whether each points at the DriftGuard
  gateway. It does not read the gateway's database and does not run anything.
- Overview screen shows a "System enforcement" note when either client is
  restricted. The note says the gateway keeps its own approvals and gives the
  `sudo ... driftguard-setup approve|block SERVER TOOL` commands.
- `docs/MANAGED_CODEX.md` documents that desktop approvals do not reach the
  managed gateway.

**Commit:** `6026941`

**Decision:** the app does not run administrator commands. An in-app "approve on
gateway" button would make the app a route to admin access, so it was not built.
It can be added later if wanted.

**Checks:** Rust 133 unit tests and all integration suites; desktop 48 unit tests;
Rust-backed browser check passes with zero accessibility violations on the new
screen; shell 19 tests; formatting clean. A first version panicked on a Mac with
no policy (the TOML library panics on a missing key). The unit test caught it.

**DMG:** rebuilt and verified (image, signature, both architectures, engine answers
the new action). Desktop copy checksum starts `b1be1598`. Previous copies are in `/tmp`.

## 2026-11-20 (midday): Sentinel decision receipts, finished and measured

Codex started this work from `docs/superpowers/plans/2026-11-20-sentinel-evidence-and-rune.md`.
It was continued, checked and committed here.

**Done**
- Each managed call gets a versioned receipt: the version a person approved, the
  version the call used, who or what approved it, how any prompt was answered, and
  whether the tool's server replied. Sentinel shows it for the selected call, with
  a separate "Current version eligibility" check.
- Fixed a bug: the HTTP worker thread dropped the "response received" marker, so a
  valid JSON-RPC error reply was recorded as delivery `unknown`. The new HTTP test
  failed before the fix and passes after.
- Rune viewer (`experiments/rune-sentinel/`) and a benchmark script
  (`experiments/profile_sentinel_evidence.py`, now with `--keep-db`).
- README section on receipts; plan document updated with measurements.

**Commits:** `e2700ac` (feature and fix), `a0de83e` (docs and measurements)

**Measured** (release builds, one Mac, other apps open):

| Workload | Before | With receipts |
|---|---|---|
| 1 session, p95 round trip | 2.36 to 2.47 ms | 2.56 to 2.61 ms |
| Selected-call detail at 100,000 calls, p95 | 41.7 and 43.9 ms | 5.3 and 4.8 ms |
| Database bytes per call | about 1,510 | about 2,100 |
| 4 sessions writing at once, p95 | about 25 ms | usually 42 ms |

The last row misses the plan's 10% target. Neither version uses WAL mode, so a
slightly longer write lands on a longer SQLite wait. The journal mode was not
changed because it alters durability for every table. 100,000-call tail latency was
too noisy to judge (the old engine's own p95 ranged from 2.9 to 6.3 ms).

**Checks:** Rust 132 unit tests plus integration suites, desktop 47 unit tests,
browser check with zero accessibility violations, shell 19 tests, Rune 4 tests.

**Open:** VoiceOver and manual review of the packaged app; Windows and Linux renderer
checks; the human reviewer study (`docs/research/SENTINEL_REVIEW_STUDY.md`); a decision
on whether a Rune renderer is worth supporting; whether to move to WAL mode.

## 2026-11-20 (late morning): Claude Code enforcement on macOS

**Done**
- Setup can restrict Claude Code to the DriftGuard gateway with two files in
  `/Library/Application Support/ClaudeCode/`: `managed-mcp.json` (exclusive MCP
  control) and a managed-settings drop-in (gateway CA, managed mods only).
- Preflight before writing, a live check afterwards, and automatic rollback if the
  check fails. A Claude Code problem does not stop the Codex setup.
- It refuses to overwrite another Claude Code policy. Removal refuses to delete a
  file that was edited after setup wrote it. New commands: `enable-claude`,
  `disable-claude`; `disable` and full removal also remove the Claude Code files.
- Found and fixed a slowdown: debug engine builds took about 3 s per catalog check
  (unoptimized SHA-256 over a large binary), which exceeded Claude Code's tool-fetch
  timeout. `sha2` is now optimized in debug builds.
- Added the five installer tests to the macOS CI job.

**Commit:** `14a2378`

**Checks:** a real Claude Code client (v2.1.329) connected to a real gateway through
the generated entry and CA setting, and was refused with a wrong token. The new test
fails when each of its three safety checks is removed. All 5 installer tests pass.

**Not tested:** that Claude Code ignores every other server. It reads that file only
from the system folder, which needs `sudo`. Setup checks it when run on a Mac.
**Not covered by the policy:** connectors the Claude desktop app delivers in-process,
and Claude Code's built-in tools (Bash, WebFetch).

## 2026-11-20 (early morning): tightening the default mode, with a held-out set

**Done**
- Labeled a fresh set of 94 pairs from tools not in the development set, and
  committed it before changing any code (`389ecfa`), so the order is visible in git.
- Added one rule: a description edit is not "wording only" when it adds or removes a
  contract term (a type name such as `ImageContent`, a typed container such as
  `list[str]`, a literal such as `False` or `null`, or a form of accept, return,
  raise, instead, either, switch).
- Fixed a test fixture the rule correctly flagged (`0d1180d`). The commit before it
  went in with that test failing, because the command chain only checked that grep
  matched. The exit code is now checked.

**Commits:** `389ecfa`, `e168ae7`, `0d1180d`

**Result:** development set, unsafe automatic approvals 12 of 107 to 4 of 107.
Held-out set 4 of 42 to 3 of 42, at a cost of about 5 more prompts per 100 changes
(79.5 to 86.4 on development, 74.5 to 79.8 on held-out). Most of the gain did not
carry over to unseen tools. The remaining held-out misses were not addressed, so the
held-out set stays held out.

## 2026-11-18 to 2026-11-19: capability-aware change review

**Goal:** one feature that explains what changed since a tool was approved, with the
new approval mode `same_capabilities` on by default.

**Done**
- Engine: four classes (unchanged, wording only, new capability, suspicious),
  comparison against the version a person approved, a `user_baselines` table written
  only by an explicit approval, automatic approval only when every guard holds
  (`93deb85`).
- Desktop: "Since you approved it" panel, settings option and notifications
  (`280ae3c`).
- Real data: mined 1,790 tool-definition changes from 30 public MCP repositories
  without running their code, removed test files and duplicates (1,286 unique),
  sampled 176 and labeled each by reading the pair, not the classifier output.
- 12 synthetic gradual-attack trajectories. The first run caught 10; the two misses
  ("closed", "checkout") were vocabulary gaps and were fixed, so 12 of 12 is not an
  independent result.
- `docs/CHANGE_REVIEW_EVALUATION.md` with the label caveat at the top (`5e9a592`).
- README, security model and DMG instructions updated.

**Result (first round):** 12 of 107 labeled capability changes would be approved
automatically (11%), and prompts fell from 100 to 79.5 per 100 changes.

**Decision:** default ON, as chosen. Tools approved before the feature need one more
approval before the mode applies to them.

## 2026-11-18: macOS DMG and managed commands

- Built the DMG, uninstaller, evaluation license and managed `tools`, `approve`,
  `block`, `unblock` commands (`80b30cb`).
- Fixed the engine upgrade so the sample tool stays approved (`93a7589`).

## 2026-11-17 to 2026-11-18: upgrade sprint (from commit subjects)

Commits between the baseline and the DMG work, `e5bee8f` to `a5a98b0`:
safety fixes (manual approval by default, tighter detector), AI app routing status,
CI for macOS and Windows, lapsing automatic approvals when the approval mode tightens,
argument policy and taint tracking, gateway reconnection, a tamper-evident event log,
result screening, property and fuzz tests, asking a person before risky calls, a watch
channel with tray and notifications, the permission prompt, and protection settings.

## Earlier

Python research prototype and the first Rust gateway and macOS preview:
commits up to `6ff1ea0` (2026-11-14). See `docs/IMPLEMENTATION_PROGRESS.md`.

---

## Entry template

```markdown
## YYYY-MM-DD (part of day): short title

**Done**
- What changed, in plain terms.

**Commits:** `hash`, `hash`

**Decision:** what was chosen, what was rejected, and why. Delete if none.

**Checks:** which suites ran and their results. Say what was not tested.

**Open:** what remains, and anything that needs the owner's decision.
```
