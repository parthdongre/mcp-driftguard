# MCP DriftGuard CNN 200-Test Validation Package

This package contains the complete 200-test validation, threshold calibration, multi-version rug-pull analysis, and Rust gateway integration audit for the MCP DriftGuard Prompt-Injection CNN.

## Directory Structure
- `testcases/`: 200 labeled pairs (`200_labeled_pairs.jsonl`), calibration dataset (`calibration_pairs.jsonl`), and 10 rug-pull trajectories (`10_rugpull_trajectories.jsonl`).
- `results/`: Complete 200-test result CSV (`cnn_200_test_results.csv`), metrics (`metrics.json`), threshold comparison (`threshold_comparison.csv`), error analysis (`error_analysis.csv`), and Rust audit (`rust_gateway_results.json`).
- `graphs/`: 8 publication-grade visualization PNGs.
- `scripts/`: Modular Python scripts (`calibrate_threshold.py`, `evaluate_200.py`, `verify_onnx.py`, `generate_report.py`).
- `model_metadata.json`: Architecture, tokenization, and model SHA-256 hashes.
- `CNN_VALIDATION_REPORT.html`: Comprehensive visual technical report.
- `TEST_CASE_CATALOG.md`: Catalog of all 200 test cases and categories.

## Running the Evaluation
```bash
python scripts/verify_onnx.py
python scripts/calibrate_threshold.py
python scripts/evaluate_200.py
python scripts/generate_report.py
```
