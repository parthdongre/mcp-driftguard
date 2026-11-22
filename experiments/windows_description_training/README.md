# DriftGuard description model runner

Train a classifier on ordered before and after MCP descriptions. The three
labels describe equivalent or narrower access, broader access, and unclear
change. The runner reads public historical text. The checkpoint and its test
results are for offline review.

## Run on Windows

Open PowerShell in this directory. With Python 3.12 and a compatible NVIDIA
driver installed, run `./Run.ps1 -Smoke` to test the complete workflow on
generated fixtures, then `./Run.ps1` for the full corpus and model. The
PowerShell script creates its own virtual environment and tests a CUDA tensor
computation before preparing the data.

The full run uses batch size 4 with gradient accumulation, maximum sequence
length 384, and three epochs. For a smaller VRAM budget, run
`./Run.ps1 -BatchSize 2 -TrainableLayers 1` to train the classification head and
final transformer layer. Set `-Engine` to the absolute path to a compiled
DriftGuard executable to add the built-in Rust review-rule baseline.

If the CUDA wheel installation or smoke test fails, check the official driver
and PyTorch Windows compatibility documentation for your GPU.
[PyTorch wheels](https://pytorch.org/get-started/previous-versions/)

## Data and results

The full run fetches the November 16 HISTOR snapshot and verifies the manifest
checksums. It takes up to 10,000 unique observed pairs for the training split
and adds controlled examples to cover permission classes rarely identified by
the weak labeler. The internal splits are publisher-disjoint, weakly labeled
samples. CAPGATE is separate and retains its rule labels. Review the generated
human annotation queue and the provenance breakdown before making quality
claims. History extraction uses the primary toolset diff. Optional annotation
and metadata changes from the extra-fields log are outside this corpus.
[HISTOR snapshot](https://histor.modelmarket.dev/datasets/) · [CAPGATE](https://github.com/TANG-YB/mcp-rugpull-dataset)

The results ZIP includes the model, metrics, predictions by identifier, and
the corpus manifest. The corpus and blinded review queue remain in the local
artifact directory. Follow the source terms for transferring raw tool text.

On macOS, run the two Python entry points directly in an isolated environment
with PyTorch. Use `--device mps` if its GPU smoke test succeeds. The training
entry point defaults to fitting the classifier on frozen DeBERTa
representations. Use `--trainable-layers 1` to update the final encoder layer
as well.

## Export the labeled pilot

`label_pilot.py` checks the direct annotations against the frozen pilot. It
requires one label per pair and verifies any evidence quote against the
corresponding description. Pass the corpus, the frozen sampling manifest, and
the saved annotations.

```sh
python3 label_pilot.py --corpus /path/to/corpus \
  --pilot /path/to/evaluation-sample-ids.json \
  --annotations /path/to/assistant-audit.json \
  --output /path/to/labeled-pilot
```

The CSV and JSONL include the description pairs, labels, and annotation
provenance. The labels reflect direct assistant review of advertised
permissions. Use the validation and test splits for offline evaluation.
Independent human review is needed before model promotion.
