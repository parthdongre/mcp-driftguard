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
