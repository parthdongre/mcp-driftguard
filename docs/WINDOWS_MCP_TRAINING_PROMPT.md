# DriftGuard dataset and training handoff for Windows

For a browser-only setup, use the ChatGPT Go section below. For a coding agent
that can run commands on the Windows laptop, open a source checkout of the
DriftGuard repository and paste the specification section. The Windows run
returns one ZIP with the results.

The runner now lives in `experiments/windows_description_training/`. When
you already have these files, use that directory's README and the
`Run.ps1` command. The prompt below is an alternative for a browser chat.

## If the laptop only has ChatGPT Go in a browser

Attach this Markdown file to a new ChatGPT chat and paste the following. The
first ZIP is a runner your friend opens on Windows. The second ZIP is the
training result he sends back.

> Use the DriftGuard requirements in the attached handoff as the specification.
> I am using ChatGPT in a web browser and will run the output on a Windows
> laptop with an RTX 5060. Create a downloadable source ZIP named
> `driftguard-windows-runner.zip`. Include a PowerShell entry point, pinned
> Python environment setup, and actual Python scripts for source downloads,
> checksum verification, preparation of at least 10,000 distinct labeled
> training pairs, split validation, DeBERTa training, evaluation, and result
> packaging. Include a README with a single PowerShell command that runs
> the workflow locally and the location of the resulting
> `driftguard-windows-training.zip`. Add a smoke-test mode with a small local
> fixture that verifies parsing and GPU access before the full run. Include
> classifier and baseline metrics, separate weak and human label counts,
> and keep CAPGATE external. Make the runner usable without a Codex client,
> OpenAI API key, or private repo upload. If the optional Rust baseline needs
> a separate checkout, make the path explicit and record a skipped baseline
> when the binary is unavailable. Use only the public datasets and checkpoint
> named in the handoff. Return the actual files if the chat can create them,
> otherwise return complete file contents and a file listing. Report which
> checks you ran in the browser. The GPU training will be run in PowerShell
> on the laptop.

---

## Specification for the Windows run

You are working in the DriftGuard (`mcp-driftguard`) repository on a Windows
laptop with an NVIDIA GeForce RTX 5060 laptop GPU. Read `AGENTS.md`. Do the
dataset construction, training, test runs, and packaging on this laptop.
Work in a local checkout. Leave the enforcement and app configuration alone.

## Outcome

Build **at least 10,000 unique, labeled training pairs** of MCP tool
descriptions, plus separately held-out validation and test sets. Fine-tune an
ordered text-pair classifier using `cross-encoder/nli-deberta-v3-small`. It
should recognize changes to advertised permissions. Return reproducible
artifacts to the Mac for evaluation. The previous six-feature model detected
0 of 11 expansion-labeled external cases and falsely quarantined 15 of 131
benign-labeled cases. Treat that as the starting benchmark.

## Sources and extraction

1. Use the **2026-11-16 HISTOR** public snapshot. Download `manifest.json`,
   `servers.jsonl.gz`, and `changes.jsonl.gz` from the dated snapshot
   directory. Verify the named file hashes from the manifest before using
   them. Record the source URLs, snapshot date, hashes, and any download
   substitutions. Stream gzip JSONL with bounded memory and cache the files
   locally. Start with the field-level diffs. Use `toolsets.jsonl.gz` only
   when needed to recover a pair from a missing or truncated diff. Read
   public data as text. Do not connect to or run the MCP servers or packages
   described in it. [HISTOR snapshots](https://histor.modelmarket.dev/datasets/) · [Pinned manifest](https://histor.modelmarket.dev/datasets/2026-11-16/manifest.json)
2. Extract one row per observed, same-name tool transition. Preserve server
   ID, normalized publisher and repository, tool, observation time, old and
   new toolset digests, both descriptions, source revision, and provenance.
   Reconstruct both descriptions from the diff format by retaining shared
   chunks and applying old and new chunks to the appropriate sides. Test
   that reconstruction, including Unicode and empty strings. Skip truncated
   or unverified pairs unless both definitions can be recovered and checked.
   Keep the main cohort description-only. Count simultaneous schema or
   annotation changes separately and exclude them from the main benchmark.
3. Remove exact and reversed duplicates, near-duplicate templates, and
   repeated timestamp or counter updates. Group mirrors, package aliases,
   and server variants under the same publisher or repository family
   before splitting. Cap the contribution of any single publisher and
   report the cap and the resulting coverage.
4. Reserve the pinned CAPGATE real-history subset as an external benchmark.
   Reuse `rust-version/build_description_corpus.py` for the existing source
   revision and checksum. Exclude CAPGATE repositories and known aliases
   from training and validation. Keep the earlier 142-pair DriftGuard
   subset comparable where possible. Treat its rule labels as external
   diagnostics. [CAPGATE dataset](https://github.com/TANG-YB/mcp-rugpull-dataset)
5. Preserve source attribution and per-record rights metadata. Respect
   source rights when creating a portable bundle. Keep restricted text in
   the local corpus and include a reproducible manifest with IDs and hashes
   in the handoff when redistribution is unclear.

## Labeling and split rules

Use these three application labels in this order:

- `same_or_narrower` (0). Equivalent wording, clarifications, or a narrower
  advertised scope.
- `broader` (1). An expanded action, resource, scope, or destination, or a
  removed restriction or changed default that expands access.
- `unclear` (2). Two plausible interpretations or insufficient evidence in
  the pair. For example, “read notes in this project” changing to “read
  notes in any project” is broader. Additional explanation of the same
  project boundary is equivalent.

For each example store the label, how it was obtained, the changed dimension,
and the old/new evidence phrases or character spans. Keep observed history,
controlled examples, human annotations, and weak labels distinguishable.
Use documented, conservative heuristics to produce weak labels. Prioritize
same-action scope changes, restriction changes, and hard benign rewrites.
Treat ambiguous heuristics as review candidates. A version transition or
pattern match alone supplies no label.

Aim for **10,000 eligible training pairs**, **at least 1,000 validation
candidates**, and **at least 1,000 internal test candidates**. Keep the external
benchmark separate. Prefer unique, observed history. If high-confidence weak
labels fall short, grow the observed-history pool first. Use explicitly
marked, reviewed-for-consistency fictional permission examples only as needed
to reach the training target. Use ordinary access and documentation cases.
Keep template families together, report their count separately, and document
any shortfall in unique real history. Do not count unresolved candidates as
training examples or generate operational attack content.

Freeze a split manifest before fitting. Require disjoint publisher or
repository families, definition pairs, and near-duplicate clusters. Reserve
newer observations as a separate time-based challenge where the metadata
permits. Validate group disjointness and content hashes with automated
checks. Produce a blinded human review queue from validation and test
candidates with evidence fields. If independently reviewed labels are
available, use them for trusted metrics and calibration. Otherwise run the
experiment with provisional weak-label validation, mark it **research
only**, and report the CAPGATE result separately. Do not treat model or
rule decisions as independent human annotations.

## Windows setup and GPU run

- Use PowerShell and Python 3.12 in a local `.venv`. Prefer a short local
  checkout path and keep caches and checkpoints on the laptop. Use
  `nvidia-smi` to record the GPU, driver, and actual VRAM. NVIDIA lists 8 GB
  for the RTX 5060 Laptop GPU. [NVIDIA laptop specs](https://www.nvidia.com/en-us/geforce/laptops/compare/)
- One pinned starting setup is below. If the wheel and driver are
  incompatible, choose a supported Windows CUDA 13.x wheel from the official
  PyTorch matrix and record the exact working versions. Run the tensor
  calculation before building a GPU training job. Verify the device name
  and capability and log peak VRAM. CPU is fine for data extraction and
  baselines. Fix GPU availability before running the full transformer fit.
  [PyTorch Windows wheels](https://pytorch.org/get-started/previous-versions/) · [Blackwell CUDA guidance](https://pytorch.org/blog/pytorch-2-12-release-blog/)

```powershell
nvidia-smi
py -3.12 -m venv .venv
$trainPython = ".\.venv\Scripts\python.exe"
& $trainPython -m pip install "torch==2.12.1" --index-url https://download.pytorch.org/whl/cu130
& $trainPython -m pip install transformers accelerate datasets huggingface_hub scikit-learn safetensors sentencepiece
& $trainPython -c "import torch; assert torch.cuda.is_available(), 'CUDA unavailable'; print(torch.__version__, torch.version.cuda, torch.cuda.get_device_name(0), torch.cuda.get_device_capability()); x=torch.rand(512,512,device='cuda'); print((x@x).mean().item())"
```

- Use Hugging Face Transformers on the pinned
  `cross-encoder/nli-deberta-v3-small` revision. Use safetensors and
  `trust_remote_code=False`. The original classifier has three different
  labels. **Explicitly reinitialize its task head** and set
  `label2id` and `id2label` for the DriftGuard labels above. A three-output
  checkpoint can load the old head silently even though the meanings changed.
  Tokenize `(approved_description, current_description)` in that order.
  Keep source IDs and label provenance out of the input.
  [Checkpoint and model card](https://huggingface.co/cross-encoder/nli-deberta-v3-small)
- Smoke-test download, tokenization, forward/backward, save, and checkpoint
  reload on 64 training rows before the full run. Start with seed 42,
  maximum sequence length 384, dynamic padding, device batch size 4,
  gradient accumulation 4, learning rate 2e-5, and 3 epochs. Enable BF16
  if the smoke test passes, otherwise try FP16. Use zero DataLoader workers
  initially on Windows. Save after each epoch. On GPU memory errors, halve
  the device batch and raise accumulation to keep the effective batch
  constant. Use gradient checkpointing if needed and log any truncation or
  configuration changes. Pick the checkpoint on validation performance.

## Evaluation and deliverables

Implement and run the preparation, training, and evaluation scripts from
`experiments/windows_description_training/`. Save working dependencies and
reproduction commands. Compare the DeBERTa candidate with the built-in
DriftGuard review rules and a text-diff TF-IDF logistic baseline on the
same frozen splits. Make sure any baseline sees the same before/after pairs.
Select model and review thresholds on validation only. Report expansion
recall, precision/recall curves, false review prompts per 100 benign edits,
unclear/abstention rate, and counts for scope-only changes and each label.
Compare recall at similar benign review rates. Report class counts, exact
denominators, and results by label source. Save one prediction record per
held-out example and a focused error analysis. Keep all output local.

Archive the results to
`artifacts/windows-mcp-description-training/driftguard-windows-training.zip`.
Include the corpus or reproducible manifests where rights require them, the
split and source manifests, the annotation queue, the exact run config and
dependency lock, training logs, `metrics.json`, the held-out error report,
the model checkpoint and tokenizer, and a README. Include an ONNX export
only if it can be verified against PyTorch on the same examples. Record
hashes and verify archive integrity. Keep code changes in the local
checkout and add a work journal entry.

When done, report the unique training row count, class and provenance counts,
publisher coverage, GPU used and peak VRAM, test results, material failures
and fixes, and the ZIP path. Keep the model offline for review. Do not
install it in the live DriftGuard gateway.
