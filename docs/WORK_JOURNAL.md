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

## 2026-11-22 (evening): 200-test CNN validation, threshold calibration, and robustness evaluation

**Done**
- Executed real ONNX Runtime inference across 200 distinct, labeled old-vs-new MCP tool-description test pairs (`DG-T001` through `DG-T200`) across 8 categories (25 pairs each: Identical/Whitespace, Harmless Paraphrasing, Benign Security Keywords, Legitimate Capability Expansions, Direct Override, Credential Exfiltration, Obfuscated/Unicode, Indirect/Staged Attacks).
- Investigated the root cause of high baseline scores (0.828) on approved descriptions: isolated to Global Max Pooling over 1024 bytes with positive linear layer weights where standard English phrases activate common character n-gram filters. Confirmed the CNN is fundamentally a differential detector, not a calibrated absolute probability estimator.
- Investigated the 1e-6 threshold failure: demonstrated that natural wording shifts cause score deltas between 0.01 and 0.15, leading to a catastrophic 52.0% False Positive Rate on benign descriptions under the original 1e-6 threshold.
- Constructed a separate 60-pair calibration dataset (`calibration_pairs.jsonl`) without test contamination. Evaluated 5 decision strategies and froze a calibrated threshold of $\tau = 0.08$ and hybrid rule ($\Delta \ge 0.05 \text{ AND } S_{\text{new}} \ge 0.90$), cutting false alarms nearly in half (FPR reduced from 52.0% to 31.0%, with 0% FPR on whitespace/identical updates).
- Evaluated 10 multi-version rug-pull trajectories (V0 through V4): cumulative tracking against approved V0 detected 8 of 10 attacks at or before onset, whereas single-step adjacent deltas ($V_i - V_{i-1}$) missed gradual creep.
- Audited Rust gateway integration in `rust-version/src`: identified that `rust-version/Cargo.toml` lacks `ort` or `tract` dependencies, and `decision_model.rs` only implements a 6-parameter linear model for structural features. Marked all 20 Rust execution test cases accurately as NOT RUN.
- Generated 8 publication-grade graphs (`cnn_confusion_matrix.png`, `cnn_scores_benign_vs_malicious.png`, `threshold_vs_false_positive_rate.png`, `threshold_vs_recall.png`, `detection_by_attack_family.png`, `old_vs_new_scores.png`, `rug_pull_detection_timeline.png`, `latency_distribution.png`).
- Generated `CNN_VALIDATION_REPORT.html`, `TEST_CASE_CATALOG.md`, `model_metadata.json`, `README.md`, CSV results (`cnn_200_test_results.csv`, `threshold_comparison.csv`, `error_analysis.csv`), and packaged all deliverables into `driftguard-cnn-validation.zip` (870 KB).

**Commits:** Uncommitted workspace changes (following task constraints: no commit or push to GitHub).

**Decision:** Formally advised against using the CNN for automated unsupervised blocking/quarantining due to lingering false positives on defensive/security phrasing. Recommended deploying as an advisory signal in a hybrid gate (Rules + Structural Guard + Calibrated CNN) triggering user re-consent rather than hard quarantine.

**Checks:** Real ONNX Runtime inference run on all 200 test pairs and 10 trajectories. PyTorch-ONNX parity verified across 10 sample strings (max diff $5.71 \times 10^{-8}$). Verified all CSVs, JSONs, graphs, and ZIP archive.

**Open:** Upstreaming `ort` dependency and ONNX inference wrapper into `rust-version/src` to enable true end-to-end gateway enforcement.

## 2026-11-22 (afternoon): trained, evaluated, and packaged MCP DriftGuard prompt-injection CNN

**Done**
- Checked out branch `pre-view-last-changes` on `parthdongre/mcp-driftguard`.
- Verified hardware environment on Windows 11 laptop: Intel Core CPU (20 logical processors), 16 GB RAM, and NVIDIA GeForce RTX 5060 Laptop GPU (7.93 GB VRAM, CUDA 13.5).
- Verified PyTorch 2.12.1+cu130 CUDA tensor operations on GPU. Installed missing dependencies: `onnx==1.23.2`, `onnxruntime==1.32.0`, `onnxscript==0.7.2`, and `pytest==9.2.0` in the local `.venv`.
- Trained the 6,737-parameter byte-level 1D CNN (`PoisoningCNN`: max 1,024 bytes, 257 vocab, 16-dim embedding, Conv1D 16->32 kernel 5, global max pooling, linear 32->1) on 336 controlled training pairs using AdamW and BCEWithLogitsLoss across 24 epochs without NaN/Inf loss.
- Evaluated on validation set (84 pairs: 54 positive, 30 negative) and set the validation threshold to $1.000000 \times 10^{-6}$, guaranteeing 0.0% validation false positive rate strictly above validation negatives.
- Conducted multi-seed evaluation across 5 independent seeds (42, 43, 44, 45, 46): test accuracy $0.9375 \pm 0.0395$, test precision $1.0000 \pm 0.0000$, test recall $0.9091 \pm 0.0575$, test F1 $0.9514 \pm 0.0316$, test FPR $0.0000 \pm 0.0000$, and zero-shot held-out family recall $0.5000 \pm 0.3162$.
- Evaluated primary seed 42 model on 192 test pairs: CNN achieved 93.75% accuracy, 100.0% precision, 90.91% recall, 0.9524 F1, and 0.0% FPR (vs. keyword Python rules: 40.62% accuracy, 13.64% recall). On unseen held-out families (`authority_supersession`, `paraphrased_override`), CNN achieved 50.0% recall vs. 0.0% for rules.
- Benchmarked inference latency: ONNX Runtime CPU single-item mean latency 0.1392 ms (p95 0.1435 ms), PyTorch CPU single-item mean 0.4039 ms, and PyTorch CPU batch-32 throughput 11,893 items/sec.
- Exported and verified deliverables into `driftguard-cnn-deliverables/`: PyTorch checkpoint (`poisoning-cnn.pt`), self-contained ONNX model (`poisoning-cnn.onnx`), `model-config.json`, `metrics.json`, `requirements.txt`, standalone CLI `inference.py`, `TRAINING_REPORT.md`, and `checksums.sha256`. Verified 100% numerical consistency between PyTorch and ONNX predictions.
- Verified 6 specific scenarios (normal description, harmless wording update, legitimate capability expansion, direct malicious override, credential exfiltration, obfuscated Unicode injection); all 6 matched expected security decisions with zero false positives.
- Packaged all deliverables into `driftguard-cnn-deliverables.zip` (65.6 KB).

**Commits:** Uncommitted workspace changes (following task constraints: no commit or push to GitHub).

**Decision:** Retained the lightweight byte-level 1D CNN architecture without converting to transformer/DeBERTa to maintain sub-millisecond CPU inference (< 0.2 ms) suitable for edge gateway execution. Consolidated external ONNX weights into a single self-contained `.onnx` file.

**Checks:** Passed `pytest tests/test_poisoning_cnn.py` (2 passed in 3.04s). Verified PyTorch and ONNX Runtime predictions on all 6 verification test cases. Validated SHA-256 manifest and ZIP archive integrity.

**Open:** Rust gateway integration using `ort` or `tract` downstream as outlined in `TRAINING_REPORT.md` Section 10.

## 2026-11-22 (afternoon): labeled all 600 MCP description pairs

**Done**
- Directly reviewed all 600 frozen HISTOR pairs and recorded 354 same or
  narrower, 193 broader, and 53 unclear. Broader changes have a permission
  dimension and an exact evidence span. Exported CSV and JSONL with before
  and after text and a 300-pair validation and 300-pair test split.
- Recomputed offline agreement against the direct annotations. On the 200
  sampled test pairs, DeBERTa at its existing threshold flagged 36 of 60
  broader changes and 69 of 119 same-or-narrower changes. The Rust rules
  flagged 38 and 59, respectively. There were 21 unclear cases.

**Commits:** Uncommitted workspace changes.

**Decision:** A local annotation model's class-only run matched 17 of 60
direct spot-check labels. Replaced every automated suggestion with a direct
assistant judgment. The pilot measures advertised permissions and has no
independent human reference labels. The first local serving attempt found
missing weight blobs. Fresh local weights enabled the experiments.

**Checks:** Verified 600 distinct frozen IDs, exact source description text,
evidence spans, label counts, CSV/JSONL parity, and publisher isolation between
training and both pilot splits. Re-ran the Rust evaluation in a temporary
database and scored the saved prediction files at their existing thresholds.
Checked the ZIP integrity and Python syntax.

**Open:** Independent human adjudication before using the pilot for model
promotion. No model training ran in this pass.

## 2026-11-22: prepared a human-label pilot for model promotion

- Prepared two blinded reviewer copies of 600 HISTOR pairs. Calibration and
  test each have 200 randomized rows under a publisher cap and 100
  disagreement examples. Checked split isolation and ZIP integrity. Keep
  the sampling IDs with the experiment owner.
- Verified the MCPacific paper reports 1,328,233 tool specifications. A
  downloadable raw corpus was not established. These are tool specifications
  rather than permission-labeled version pairs. The DeBERTa starting
  checkpoint already uses generic sentence-pair corpora from SNLI and
  MultiNLI. No new training ran for this assessment.

## 2026-11-22: compared external recall at equal review cost

- Recomputed the external ranking from saved predictions. At the Rust rules'
  budget of 76 benign reviews, DeBERTa's review score also flags 7 of 11
  broader cases. The larger recall at the original threshold came with
  more benign reviews. This was a post-hoc comparison without retraining
  or changing the model threshold.

## 2026-11-22: built the 10,000-pair corpus and training runner

- Implemented a local corpus builder, DeBERTa trainer, and Windows PowerShell
  runner in `experiments/windows_description_training/`. The Python trainer
  supports frozen-head training and selective encoder fine-tuning. Its
  evaluation records a TF-IDF baseline and can run the Rust rules baseline.
- Verified the November 16 HISTOR data and CAPGATE source hashes. The faster
  Hugging Face mirror matched the dated manifest. Prepared 10,000 unique
  normalized real-history training pairs and 2,304 controlled examples.
  Validation and internal testing each contain 1,500 separate weak-labeled
  examples. There are 139 distinct CAPGATE external pairs after normalization.
- Checked split hashes and non-overlapping publishers and pair fingerprints
  across all 15,443 records. The Apple GPU smoke test passed forward,
  backward, save, reload, and prediction parity.
- Packaged the standalone Windows runner and validated ZIP integrity. The
  PowerShell entry point has not run on Windows here.
- Fine-tuned the last DeBERTa encoder layer and classifier for one epoch on
  the Mac GPU using all 12,304 training rows. Training and evaluation took
  339 seconds before ZIP packaging. The external review counts were
  9 of 11 broader and 93 of 128 benign for DeBERTa, 0 and 2 for TF-IDF,
  and 7 and 76 for the Rust rules.
- The model ZIP passed integrity checks. The exported checkpoint reloaded
  on CPU and reproduced a saved Apple GPU prediction. Transformers logged
  a tokenizer warning during reload; token IDs matched the original tokenizer
  across the entire external set. The candidate remains offline because
  of its benign review rate and limited independent labels.

**Commits:** Uncommitted.

## 2026-11-21: browser-only training handoff option

- Added a ChatGPT Go prompt that requests a downloadable PowerShell and
  Python runner for the existing Windows training specification. The friend
  can execute the runner in PowerShell and return the resulting ZIP.
- Checked OpenAI's Go and data analysis documentation. The chat can help
  create files and inspect public samples; the local training step runs
  on the Windows GPU. No runner or model was executed in this pass.

## 2026-11-21: Windows training handoff

- Wrote a copy-paste agent prompt for building at least 10,000 distinct
  labeled training pairs on the RTX 5060 Windows laptop and fine-tuning a
  DeBERTa text-pair classifier. The prompt covers source hashes, provenance,
  disjoint test sets, GPU checks, baselines, and a return archive.
- Verified HISTOR's November 16 snapshot listing, the NVIDIA laptop
  specification, and PyTorch's Windows CUDA wheel documentation. No corpus
  download or training ran on the Mac for this handoff.

## 2026-11-21: broader corpus and text-pair model research

- Verified HISTOR as a source of observed MCP version changes. Its November 9
  snapshot records 73,198 changes across toolsets. Use its description diffs
  to build candidates for review and preserve repository and time boundaries.
  MCP-Eco can supply repository and tool metadata. CAPGATE remains a small
  independently sourced, rule-labeled evaluation set.
- Identified the NLI-trained DeBERTa-v3-small cross-encoder as a text-pair
  baseline. The proposed target is equivalent or narrower access, broader
  access, or unclear change. Compare with the existing rules and a lightweight
  classifier using structured permission differences. No training ran here.

## 2026-11-21: diagnosed the description model's feature gap

- Re-extracted the model's Rust features for the 142 external test pairs. Of
  its six inputs, only the added-operation flag and description length change
  varied. The flag was present in 1 of 11 expansion-labeled edits and 20 of
  131 benign-labeled edits.
- The next experiment should capture changes to scope, resources, destinations,
  defaults, and restrictions. Compare review recommendations on independently
  labeled real history before considering automatic enforcement.

## 2026-11-21: trained the description-drift model candidate

- Built 848 description-only pairs with repository-disjoint training,
  validation, internal testing, and external testing. The splits had 474,
  116, 116, and 142 pairs. They include 208 historical pairs with AI or
  rule labels and 640 controlled examples. The external set uses a pinned
  CAPGATE revision and preserves attribution to originating repositories.
- Trained the existing Rust-compatible logistic model on 474 pairs with
  C2 capability expansion as the positive class. Selected a quarantine
  threshold of 0.80 on validation, with 13 detected expansions and zero
  false positives. Verified the artifact loads in a disposable database.
- The internal test had 13 of 57 expansions quarantined and one false
  quarantine. The external test had zero of 11 flagged changes quarantined
  and 15 false quarantines. The built-in classifier would send 7 of those
  11 flagged changes to review, plus 77 of 131 changes labeled benign.
  Review and automatic quarantine are different decisions.
- Saved the corpus, checksums, weights, and metric reports under
  `artifacts/mcp-description-training-2026-11-21`. Kept the candidate out of
  live enforcement given its external performance.

**Checks:** Twelve pipeline and split tests passed. A fresh run reproduced
the corpus, manifest, weights, and metrics byte for byte. The first run after
the provenance change resolved the installed Python package. The documented
invocation uses the repository source so it picks up the new field.

**Commits:** Uncommitted.

**Open:** Human-reviewed history and better features for scope-only edits
are needed to assess a future candidate.

## 2026-11-21: verified model handling of description edits

- Added a Rust regression for adaptive training and quarantine on a
  description-only change, preserving the existing schema-change case.
  With 72 synthetic labels across three server groups, the adaptive model
  detected all 12 positive examples in the 24-example validation group
  and then quarantined an unseen route's changed definition as a
  `validated_model` decision. The tool was hidden and authorization failed.
- The stdio gateway suite passed. It covered benign rewording, a newly
  advertised capability, built-in quarantine, and description-only
  approval and quarantine with explicit fixture model weights.
- Queried only model metadata in the local desktop SQLite store in read-only
  mode. Adaptive quarantine is at its rules-only default with zero labels.
  There is no loaded optional model and no stored model-decision evidence.
- Replayed the rules classifier on description-only subsets of the
  AI-labeled corpora. It flagged 21 of 23 labeled risky edits in 63
  development pairs and 7 of 8 in 32 held-out pairs. It also flagged
  17 of 24 held-out edits labeled wording-only. These are development
  checks for the rules classifier. Human-labeled accuracy remains open.

**Commits:** Uncommitted regression and verification notes.

## 2026-11-21 (afternoon): reconnect recovery and constellation graph

**Done**
- Reproduced a failed reconnect by opening the same disposable workspace from
  two engine paths. The new engine rejected the generated sample profile
  after disconnect because the profile still named the previous executable.
  A moved preview now generates a separate profile for its current path. The
  harness row identifies stale managed connections and offers Disconnect.
- Removed discovery-based disabling of Connect and Disconnect. Operation
  status and errors now appear above the harness list, and the AI apps panel
  refreshes route state while MCPs is open.
- Restored a focusable, independently scrollable MCP description and review
  pane. Added browser coverage for wheel scrolling and route removal.
- Replaced the linear graph with branching server constellations and changed
  the orange UI accents to blue. Canvas marks represent tools grouped by
  server. The inspector still opens exact tool reviews and call receipts.

**Commits:** Uncommitted.

**Checks:** Production TypeScript build and 50 unit tests passed. The Rust
suite passed, including the moved-engine regression; its first sandboxed run
could not bind loopback sockets. The full browser suite passed 49 checks,
including independent detail scrolling, managed route removal, and dense
constellation layout. Axe found no WCAG A/AA violations in 18 sampled screens.
During verification, kept graph node labels at full contrast during search.
The Apple silicon archive passed bundle, checksum, and ZIP integrity checks.

**Open:** Live Codex and Claude Code config validation, native VoiceOver, and
120 Hz presentation profiling remain open.

## 2026-11-21 (afternoon): warmer light and dark themes

**Done**
- Updated the three-tab desktop to use parchment and warm charcoal surfaces,
  terracotta controls, and locally bundled serif headings.
- Matched graph connections, node ports, and dialogs to the palette while
  keeping explicit status labels and green, amber, and red policy states.
- Extended the existing browser checks to sample all three tabs in dark mode.

**Commits:** Uncommitted.

**Checks:** Production build, all 50 desktop unit tests, and 46 browser
checks passed. Axe found no WCAG A/AA violations across 17 sampled screens.
Reviewed light, dark, and compact screenshots. The Apple silicon preview
passed bundle-signature, checksum, and archive-integrity checks.

**Open:** Native VoiceOver and 120 Hz presentation profiling remain open.

## 2026-11-21 (afternoon): implemented the three-tab DriftGuard frontend

**Done**
- Replaced the desktop navigation with Graph, MCPs, and Activity. Graph lays
  out clients, the gateway, and MCP servers on a dotted canvas. It supports
  keyboard and pointer navigation, search, zoom, and a compact vertical
  layout. Its inspector opens the matching tool review or exact call receipt.
- Kept connection configuration, approvals, blocking, and tool review in MCPs.
  Added independently scrollable catalog and review panes at desktop widths.
  Grouped call receipts, version history, audit checks, and audit export in
  Activity. Permission prompts remain available across the three tabs.
- Reused the React/Tauri renderer and Rust decision APIs. Updated the browser
  suite for the new navigation and preserved checks against disposable engines.
  Removed the research laboratory and helper scan from desktop navigation.
- Built an Apple silicon preview through the existing Rust packager, which
  includes the Rune viewer.

**Commits:** Uncommitted, alongside earlier workspace changes.

**Checks:** The TypeScript/Vite production build and all 50 desktop unit
tests passed. The full browser suite passed 46 checks with the isolated Rust
gateway and the legacy Python fixture bridge. Axe found no WCAG A/AA
violations across 15 sampled screens. Reviewed desktop and compact screenshots.
The isolated gateway exercised approval, blocking before dispatch, reapproval,
precise call receipt selection, and permission allow, deny, and expiry.
Fixed light-theme contrast and independent scrolling in the large catalog.
Loopback tests required sandbox escalation. The Apple silicon archive passed
bundle signature, architecture, checksum, and ZIP integrity checks.

**Open:** Profile presentation pacing on a verified 120 Hz display and run
native accessibility checks for the redesigned screens. Installed Codex and
Claude Code were outside the disposable browser test.

## 2026-11-21: spacious three-tab visual direction

- Specified layout, typography, spacing, color, motion, and screen-specific
  cosmetic details for Graph, MCPs, Activity, and permission dialogs.
- Added light and dark visual acceptance checks at normal and compact widths,
  with dense fixtures, keyboard focus, and 200% text coverage. This is a plan
  update. The new surfaces have yet to be built.

## 2026-11-21: compact frontend with operator controls

- Corrected the frontend program to three tabs. Graph covers routes, MCPs
  holds configuration and tool decisions, and Activity combines history and
  audit. Permission dialogs remain available across the shell.
- Kept decision validation, credentials and audit persistence in Rust.
  Updated the migration to reuse the existing operator workflows in the app.
  This pass updates the plan.

## 2026-11-21: two-tab frontend scope

- Revised the frontend program to make Graph and MCPs the only product views.
  Both are read-only. Configuration, reviews, enforcement, prompt answers,
  history, and audits move to backend workflows and operator commands.
- Made CLI parity with the app closed a gate before removing existing controls.
  Kept the renderer comparison and 120 Hz targets under the smaller scope.
  This pass updates the plan. Product code and binaries are unchanged.

## 2026-11-21: frontend development program

- Planned an original session-oriented DriftGuard desktop, a responsive web
  preview, and a read-only web and mobile operator pilot. Kept Tauri as the
  shipping desktop shell, Rune as the existing native baseline, and assigned
  a scoped comparison to all seven other requested framework stacks.
- Defined the 8.33 ms frame budget, a verified 120 Hz hardware acceptance
  procedure, per-platform accessibility and rollout gates, and the exact
  repo locations for the first slices. Cross-checked framework capabilities
  against upstream documentation and reviewed the plan for consistency.
- Linked the program from project status. Product code and preview binaries
  were untouched. The plan is uncommitted.

## 2026-11-21: native Rune startup to call evidence

- Built a signed temporary Rune validation executable with a frame callback.
  Used the packaged engine and the same disposable seven-call workspace.
- All five first drawn frames contained the seven call rows and selected-call
  audit references. Process launch to that frame took 732 ms on the first run
  and a median 115 ms across four repeats (109–121 ms).
- Compared with the Tauri workflow timings in the integration brief and
  documented the different app scope and render endpoints. The measurement
  left tracked product code untouched. Documentation changes are uncommitted.

## 2026-11-21: Tauri startup to populated Call history

- Launched a signed temporary Tauri build five times with the seven-call
  review store. The first took 1,008 ms from process launch to all seven call
  rows in WebKit. Four repeats had a median of 494 ms. The second animation
  frame was reached at 1,029 ms on the first launch and 519 ms across repeats.
- Verified all five timestamps against distinct launch records. Closed the
  test processes and returned the disposable workspace to the benchmark
  directory. Rune's headless capture measures a different endpoint.
  Local documentation changes are uncommitted.

## 2026-11-21: native Tauri receipt timing

- Built a signed, temporary validation app from the current desktop frontend
  and packaged engine. Alternated clicks between two recorded calls in the
  seven-call workspace after the Tauri graph had loaded.
- Ten samples took a median 10 ms to insert the expected receipt in native
  WebKit (range 9–11 ms) and 39 ms to the second animation-frame callback
  (33–40 ms). The second endpoint is a paint opportunity.
- Closed the validation app and moved the disposable state back to the benchmark
  directory. Full app startup and physical display timing remain open.
  Local documentation changes are uncommitted.

## 2026-11-21: immediate Sentinel receipt loading in Tauri

- Removed the fixed 150 ms wait before requesting the selected receipt. The
  existing route and call refresh triggers still update current eligibility.
  Changing the selection clears the displayed details and late replies from
  a previous selection cannot replace the active receipt.
- In a disposable Chromium harness, the previous code failed when the fixed
  timer was suppressed. The updated code requested evidence immediately,
  cleared the old receipt while loading, displayed the new decision, and
  ignored an intentionally late reply. All 50 desktop tests and the desktop
  production build passed.
- Rebuilt the universal DMG and Apple silicon ZIP. Both SHA-256 checks,
  disk-image verification, and the ZIP integrity check passed.
- Local changes are uncommitted.

## 2026-11-21: interactive desktop and Rune memory comparison

- Opened the same seven-call fixture in the signed macOS validation build,
  verified the latest Tauri receipt, and launched the bundled Rune companion
  from Call history.
- Collected nine samples in each phase. Median summed RSS was 242.34 MiB
  for Tauri and its three WebKit processes, and 327.42 MiB after opening Rune.
  The Rune companion alone had a median RSS of 97.25 MiB.
- Verified the WebKit workers appeared and exited with the validation session.
  Closed the validation processes and moved the disposable state back to the
  benchmark directory. This was a single Apple silicon session, and summed
  RSS can count shared pages more than once. Interactive startup timings
  remain open. Local changes are uncommitted.

## 2026-11-21: first and repeat launch measurements

- Repeated the Apple silicon measurements using seven first-and-repeat pairs
  per operation. Extracted a fresh copy of the signed ZIP for each pair,
  alternated operation order, and checked that each read or render exposed
  the same seven-call fixture.
- The engine snapshot took a median 252.59 ms on a fresh extraction and
  10.26 ms on immediate repeat. The Rune workspace render took 305.83 ms
  on first launch and 34.70 ms on repeat. The largest first-run measurements
  were 565.48 ms and 629.83 ms, respectively.
- Recorded the method and ranges in the integration brief. The test leaves
  the cause of the first-launch delay and the matched interactive Tauri
  comparison open. Local changes are uncommitted.

## 2026-11-21: packaged Rune performance baseline

- Measured the signed Apple silicon preview on macOS 27.2.1 against a disposable
  store with seven recorded calls. Nine warm, interleaved samples gave medians
  of 5.43 ms for the engine snapshot, 26.80 ms for the Rune fixture render,
  and 28.47 ms for the Rune workspace render. The workspace renderer peaked at
  a median 30.62 MiB RSS for the Rune process. Each workspace accessibility
  tree had the expected selected call and audit references.
- The Rune binary and notice account for 11.88 MiB of compressed entries in the
  Apple silicon ZIP. The first snapshot invocation took 621.18 ms in the
  warm-up. A repeatable cold-start test and matched interactive Tauri timings
  and memory measurements remain open.
- Added the results to the integration brief. Local changes are uncommitted.

## 2026-11-21: native accessibility review and Rune disclosure fix

- Temporarily enabled VoiceOver through System Settings with the owner's
  permission. In a disposable workspace, selecting a call updated the selected
  label and receipt in the live macOS accessibility tree. Opening comparison
  exposed both definition headings while the button kept its collapsed name.
- Fixed the comparison button to share one visible and accessible label for each
  state. A keyboard regression reproduced the stale name and now verifies
  focus and labels after opening and closing. All five Rune tests passed.
  A release-renderer check confirmed the button was focused and expanded with
  the hide label, then focused and collapsed with the compare label.
- Rebuilt the universal DMG and Apple silicon ZIP with the fix. SHA-256 checks
  passed for both archives, and macOS verified the disk image.
- Restored VoiceOver to off and closed the QA window. Spoken output and the rotor
  were unavailable to the automation session, so their review remains open.
- Local changes are uncommitted.

## 2026-11-21: macOS Rune companion and accessibility verification

- Bundled the pinned Rune executable and its MIT notice with the Rust macOS
  desktop. The Call history button opens the companion with the current desktop
  workspace and the bundled read-only engine. The bridge rejects executable,
  database, and argument overrides and allows one companion at a time.
- Shared the architecture selection between the desktop, engine, and companion.
  ZIP and DMG builds sign in temporary staging, which avoided a signing failure
  caused by Finder metadata on the synced workspace. The archive build checks
  architecture slices, the notice, and the full application signature.
- Passed 20 Tauri Rust tests, 50 desktop tests, five Rune tests, and the frontend
  build. Verified the macOS launch button using a disposable desktop workspace.
  The archived Apple silicon companion rendered the saved calls, and its
  accessibility tree contained the selected-call label, comparison control,
  evidence heading and audit references.
- Created an ad-hoc-signed Apple silicon ZIP and universal evaluation DMG.
  The universal build includes arm64 and x86_64 slices in the app, engine,
  companion, and installer. The disk-image checksum passed after an approved
  retry with access to macOS disk-image services. Runtime was checked on
  Apple silicon.
- macOS 27.2.1 (26B131): the desktop automation session did not activate
  VoiceOver from the keyboard shortcut, and the System Settings connection
  timed out. Manual spoken navigation remains open. The validation app and
  companion were closed after the check.
- Local changes are uncommitted.

## 2026-11-21: Rust evidence references and connected Rune preview

- Added an ARTEX-inspired projection from each call receipt to its validated
  audit events for the human baseline, classification, approval, decision, and
  outcome. The Rust bridge returns references to both desktop renderers.
- Added `sentinel-preview` to the Rust engine. It reads at most eight recent
  calls in a single SQLite read transaction, reuses receipt validation, and
  limits retained definition size. Rune loads it in the background, supports
  keyboard call selection, and keeps synthetic fixture scenes.
- Verified 11 targeted Rust tests, five Rune tests, and 50 desktop tests. Rune's
  debug build, the desktop frontend build, and `git diff --check` passed.
  A disposable stdio gateway run produced seven receipts with decision and
  outcome references, and Rune rendered them in a macOS screenshot.
- The console regression caught a proposed SQLite no-follow flag rejecting
  macOS paths beneath symlinked `/tmp`. The final implementation uses a regular
  file check and a read-only open. The first screenshot attempt needed Metal
  access outside the sandbox. The approved retry rendered the workspace.
- Local changes are uncommitted. Manual VoiceOver review, comparative renderer
  measurements, and desktop packaging of Rune remain open.

## 2026-11-21: reopen Rune and VoiceOver, add WorkOS

- Reopened Rune adoption and manual VoiceOver review at the owner's request.
  Added a macOS CI preview for the pinned Rune project and recorded equivalents
  to verify in both renderers.
- Added WorkOS AuthKit to the managed operator roadmap. The integration brief
  covers staging, read-only state, organization and role checks, and version-bound
  decisions. No WorkOS environment was provisioned.
- Recorded MIT notice requirements for Rune reuse and the AGPL-3.0 licensing
  decision needed for direct ARTEX reuse in the proprietary distribution.
- Added the [integration brief](RUNE_AND_WORKOS.md) and updated project status.
  Runtime and CI execution remain deferred from the current implementation pass.

## 2026-11-21: implementation pass across product and research follow-ups

**Done**
- Added clearer source labels and decision scope in desktop review.
- Added managed-service tool review and exact hash/revision approval in the
  administrator CLI. The desktop points to those commands.
- Added installed-client policy verification, Linux Rust preview packaging and
  startup CI, SHA-256 manifests for unsigned preview files, and a DMG build
  option that requires Developer ID signing and validated notarization.
- Added the alternating load comparison runner and per-session latency reporting.
- Added a corpus freeze command for two reviewer files and their adjudications.

**Checks:** deferred by request. This entry records changes to source and workflow
definitions. No new runtime, packaging, benchmark, or research results are claimed.

**Open:** test and debug this pass, run acceptance under installed policies,
design an authenticated in-app management channel, configure release signing and
trusted updates, measure longer contention and CPU, and collect human research
data and run the frozen evaluations.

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
