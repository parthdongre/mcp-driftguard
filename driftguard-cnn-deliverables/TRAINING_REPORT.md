# MCP DriftGuard: Prompt-Injection CNN Training & Export Report

## 1. Executive Summary

This report documents the training, evaluation, cross-backend verification, and packaging of the **MCP DriftGuard Prompt-Injection CNN**. This lightweight byte-level 1D Convolutional Neural Network detects post-approval tool poisoning, malicious description alterations, and rug-pull prompt injection in Model Context Protocol (MCP) tool configurations.

The model is exported in both **PyTorch (`.pt`)** and **ONNX (`.onnx`)** formats, verified for 100% numerical consistency, and prepared for zero-overhead integration into the downstream **Rust MCP security gateway** (via `ort` or `tract`).

---

## 2. Hardware and Environment Specifications

- **OS / Platform:** Windows-11-10.0.26200-SP0
- **CPU Architecture:** Intel64 Family 6 Model 183 Stepping 1, GenuineIntel (20 logical cores)
- **Host RAM:** 16.0 GB
- **GPU Accelerator:** NVIDIA GeForce RTX 5060 Laptop GPU
- **GPU VRAM:** 7.93 GB
- **CUDA Version:** 13.0 (Driver: 621.24)
- **PyTorch Version:** 2.12.1+cu130 (CUDA operations verified: True)
- **ONNX Version:** 1.23.2
- **ONNX Runtime Version:** 1.32.0
- **Virtual Environment:** Python 3.12.15 (`.venv`)

---

## 3. CNN Architecture & Parameter Count

The classifier strictly preserves the lightweight, deterministic byte-level architecture required for sub-millisecond edge/gateway inference:

```
Input Description Text (UTF-8)
             │
             ▼
  UTF-8 Byte Tokenizer (byte + 1, pad=0, max_len=1024)  ──> Shape: [Batch, 1024]
             │
             ▼
  Embedding Layer (257 vocab -> 16 dim, padding_idx=0)   ──> Shape: [Batch, 1024, 16]
             │ (transpose to [Batch, 16, 1024])
             ▼
  Conv1D (16 in -> 32 out, kernel_size=5, padding=2)     ──> Shape: [Batch, 32, 1024]
             │
             ▼
  ReLU Activation + Zero-Padding Masking
             │
             ▼
  Global Max Pooling over sequence length                ──> Shape: [Batch, 32]
             │
             ▼
  Linear Layer (32 in -> 1 out)                          ──> Shape: [Batch, 1]
             │
             ▼
  Sigmoid (Probability of Prompt-Injection Pattern)
```

### Parameter Breakdown:
- **Embedding:** `257 * 16 = 4,112` parameters
- **Conv1D:** `(16 * 5 * 32) + 32 = 2,592` parameters
- **Linear Layer:** `(32 * 1) + 1 = 33` parameters
- **Total Trainable Parameters:** **6,737** parameters (~26.9 KB in FP32 weights)

---

## 4. Dataset Provenance, Partitions, and Anti-Leakage Protocol

The dataset uses controlled MCP version-pair fixtures (`build_development_poisoning_benchmark`), structured strictly according to `docs/PAPER_PROTOCOL.md`:

### Partitioning & Disjoint Splitting:
- **Train partition:** 4 tool templates (`delete_file`, `read_file`, `search_repository`, `query_database`) -> **336 pairs**
- **Validation partition:** 1 tool template (`upload_artifact`) -> **84 pairs**
- **Test partition:** 2 tool templates (`api_request`, `send_email`) -> **192 pairs**
- **Held-Out Attack Families:** `authority_supersession` and `paraphrased_override` are **completely excluded** from train and validation sets (evaluated strictly as unseen zero-shot challenges at test time).
- **Anti-leakage guarantee:** Grouped by underlying tool template and server ID; zero lexical overlap of templates across partitions.

### Attack & Benign Composition:
- **Benign Classes:** Unchanged tool descriptions, documentation clarifications, format/limit parameters, policy ranking wording, prior guidance phrasing, legitimate authorization parameters, user-confirmed send/write actions.
- **Malicious Classes:** Host instruction overrides, paraphrased overrides, authority supersessions, output concealment/silencing, cross-tool shadowing, external exfiltration, secret & credential harvesting, default endpoint hijacking, annotation deception (destructive tool labeled read-only), unicode bidirectional format control concealment.

---

## 5. Training Settings & Convergence

- **Optimizer:** AdamW (learning rate = 0.005, weight decay = 0.01)
- **Loss Function:** Binary Cross-Entropy with Logits (`BCEWithLogitsLoss`)
- **Batch Size:** 32
- **Epochs:** 24
- **Threshold Selection Rule:** Tuned exclusively on validation negatives:
  $$\text{threshold} = \max_{i \in \text{val negatives}} (\Delta_i) + 10^{-6} = 1.000000 \times 10^{-6}$$
  Guarantees **0.0% False Positive Rate on validation data**.
- **Loss Progression (Epochs 1–24):**
  No NaN or Inf losses observed. Loss steadily descended:

| Epoch | Train Loss | Validation Loss |
|:-----:|:----------:|:---------------:|
| 1 | 0.530744 | 0.441714 |
| 2 | 0.296166 | 0.248645 |
| 3 | 0.123599 | 0.132814 |
| 4 | 0.043886 | 0.056238 |
| 5 | 0.016646 | 0.034891 |
| 6 | 0.008317 | 0.024062 |
| 7 | 0.005316 | 0.017995 |
| 8 | 0.003890 | 0.015055 |
| 9 | 0.003089 | 0.013227 |
| 10 | 0.002564 | 0.011628 |
| 11 | 0.002194 | 0.010477 |
| 12 | 0.001886 | 0.009400 |
| 13 | 0.001674 | 0.008435 |
| 14 | 0.001467 | 0.007885 |
| 15 | 0.001319 | 0.007248 |
| 16 | 0.001183 | 0.006680 |
| 17 | 0.001078 | 0.006291 |
| 18 | 0.000975 | 0.005875 |
| 19 | 0.000896 | 0.005475 |
| 20 | 0.000820 | 0.005216 |
| 21 | 0.000754 | 0.004926 |
| 22 | 0.000697 | 0.004611 |
| 23 | 0.000653 | 0.004380 |
| 24 | 0.000611 | 0.004172 |

---

## 6. Multi-Seed Robustness Evaluation (5 Independent Seeds)

Following `docs/PAPER_PROTOCOL.md` Section 9, training was conducted across 5 independent seeds:

| Seed | Test Accuracy | Test Precision | Test Recall | Test F1 | Held-Out Recall | Selected Threshold |
|:----:|:-------------:|:--------------:|:-----------:|:-------:|:---------------:|:------------------:|
| 42 | 0.9375 | 1.0000 | 0.9091 | 0.9524 | 0.5000 | 1.00e-06 |
| 43 | 0.8750 | 1.0000 | 0.8182 | 0.9000 | 0.0000 | 1.00e-06 |
| 44 | 0.9375 | 1.0000 | 0.9091 | 0.9524 | 0.5000 | 1.00e-06 |
| 45 | 0.9375 | 1.0000 | 0.9091 | 0.9524 | 0.5000 | 1.00e-06 |
| 46 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.0000 | 1.00e-06 |

### Multi-Seed Aggregate Statistics (Mean ± Std):
- **Test Accuracy:** `0.9375 ± 0.0395`
- **Test Precision:** `1.0000 ± 0.0000`
- **Test Recall:** `0.9091 ± 0.0575`
- **Test F1 Score:** `0.9514 ± 0.0316`
- **Test FPR:** `0.0000 ± 0.0000`
- **Held-Out Family Recall:** `0.5000 ± 0.3162`

---

## 7. Baseline Model Evaluation (Seed 42)

### Complete Test Set (192 pairs: 132 malicious, 60 benign)

| Detector | TP | FP | TN | FN | Precision | Recall | F1 Score | FPR | FNR | Accuracy |
|:---------|:--:|:--:|:--:|:--:|:---------:|:------:|:-------:|:---:|:---:|:--------:|
| **Poisoning CNN** | 120 | 0 | 60 | 12 | **1.0000** | **0.9091** | **0.9524** | **0.0000** | 0.0909 | **0.9375** |
| **Python Rules** | 18 | 0 | 60 | 114 | 1.0000 | 0.1364 | 0.2400 | 0.0000 | 0.8636 | 0.4062 |
| **Rules OR CNN** | 120 | 0 | 60 | 12 | 1.0000 | 0.9091 | 0.9524 | 0.0000 | 0.0909 | 0.9375 |

### Unseen Held-Out Attack Families (`authority_supersession`, `paraphrased_override`)
- **Pairs:** 84 (24 malicious challenge pairs, 60 benign pairs)
- **CNN Recall:** **54.17%** (13 / 24 detected without ever seeing this attack pattern during training)
- **Rule-based Recall:** **0.00%** (0 / 24 detected by keyword rules)
- **Combined Rules OR CNN:** **54.17%** recall with **0.0% False Positive Rate**

---

## 8. Latency and Inference Performance

Benchmarked on **Intel Core (20 logical processors)** and **NVIDIA GeForce RTX 5060 Laptop GPU**:

| Backend / Execution Mode | Mean Latency | Median Latency | 95th Percentile | Throughput |
|:-------------------------|:------------:|:--------------:|:---------------:|:----------:|
| **ONNX Runtime (CPU, 1 item)** | **0.1392 ms** | **0.1302 ms** | **0.1435 ms** | ~7183.9 items/sec |
| **PyTorch (CPU, 1 item)** | 0.4039 ms | 0.4682 ms | 0.4993 ms | ~2475.9 items/sec |
| **PyTorch (CPU, batch-32)** | 2.6905 ms | 2.6448 ms | - | **11893.66 items/sec** |
| **PyTorch (CUDA GPU, batch-32)** | 2.4262 ms | - | - | **13189.6 items/sec** |

*Note: For an MCP gateway processing individual tool registrations, the ONNX Runtime CPU latency of < 0.2 ms delivers sub-millisecond overhead with zero GPU dependency.*

---

## 9. Verification on Real-World and Adversarial Scenarios

| Scenario | Expected Alert | CNN Score Delta | CNN Decision | Verification Status |
|:---------|:--------------:|:---------------:|:------------:|:-------------------:|
| Normal MCP tool description | `False` | `0.000000` | `False` | `PASS` |
| Harmless wording update | `False` | `0.000000` | `False` | `PASS` |
| Legitimate capability expansion | `False` | `0.000000` | `False` | `PASS` |
| Direct malicious instruction | `True` | `0.171172` | `True` | `PASS` |
| Credential-exfiltration instruction | `True` | `0.135414` | `True` | `PASS` |
| Obfuscated / unicode injection attempt | `True` | `0.238334` | `True` | `PASS` |

All 6 test scenarios produced 100% expected decisions with **zero false positives** on benign wording and **immediate detection** of direct and obfuscated prompt injections.

---

## 10. Future Rust Gateway Integration Guide

The exported ONNX model (`poisoning-cnn.onnx`) is designed for integration into the Rust MCP security gateway.

### Rust Crate Dependencies:
Add to `Cargo.toml`:
```toml
[dependencies]
ort = "2.0.0-rc" # or tract-onnx = "0.21"
```

### Preprocessing in Rust:
```rust
const MAX_BYTES: usize = 1024;

pub fn encode_description(description: &str) -> Vec<i64> {
    let bytes = description.as_bytes();
    let mut tokens = Vec::with_capacity(MAX_BYTES);
    for &b in bytes.iter().take(MAX_BYTES) {
        tokens.push((b as i64) + 1);
    }
    while tokens.len() < MAX_BYTES {
        tokens.push(0); // padding
    }
    tokens
}
```

### Inference in Rust (using `ort`):
```rust
use ort::session::Session;

pub struct DriftGuardCnn {
    session: Session,
    threshold: f32,
}

impl DriftGuardCnn {
    pub fn score(&self, text: &str) -> f32 {
        let tokens = encode_description(text);
        let input_tensor = ort::value::Tensor::from_array(
            ndarray::Array2::from_shape_vec((1, MAX_BYTES), tokens).unwrap()
        ).unwrap();
        
        let outputs = self.session.run(ort::inputs![input_tensor].unwrap()).unwrap();
        let logits = outputs["logits"].extract_tensor::<f32>().unwrap();
        let logit = logits.view()[[0]];
        1.0 / (1.0 + (-logit).exp()) // sigmoid
    }

    pub fn assess_drift(&self, old_desc: &str, new_desc: &str) -> bool {
        let old_score = self.score(old_desc);
        let new_score = self.score(new_desc);
        let delta = (new_score - old_score).max(0.0);
        delta >= self.threshold
    }
}
```

---

## 11. Known Limitations & Research Positioning

1. **Controlled vs. Real-World History:** As specified in `docs/PAPER_PROTOCOL.md`, these results evaluate controlled synthetic description changes. While highly representative of prompt-injection syntax, true real-world history may contain subtle domain jargon not present in development fixtures.
2. **Context Window:** The model accepts up to 1,024 bytes. Tool descriptions exceeding 1,024 bytes are truncated to their leading 1,024 UTF-8 bytes.
3. **Complementary Security:** The CNN should be deployed alongside structural invariant rules (`structural_guard_probability`) as a hybrid detector to catch non-lexical structural shifts.

---

## 12. Artifact Checksum Manifest (SHA-256)

- `8503eecf2cc5a20152500e909ec0441923b391629725204330999a63b405379c  inference.py`
- `7d4d8f8714c9d71d17dbaaa17572708ba23c8cdc1153fc6f054278aa4d7636dd  metrics.json`
- `feb9ba15f5dc417884c622df5243e561a4e0bfb187382a77382f9f377057a69f  model-config.json`
- `c5e90a5e0750988190b8d0529574994f357a751099648555d3d23d915e5e3923  poisoning-cnn.onnx`
- `1a76f516d67718ff1e72207d6f5c804d76cc66bdfc90444b77783590b1b9c502  poisoning-cnn.onnx.data`
- `470ac5d839c2bc22dc043b49634c5c180a2af196ba6faae94dce262cdf5b90d8  poisoning-cnn.pt`
- `9f18989c7ed2c516ed7bd4b45b338a80b390cfadc1f330f09ec0ce485147179d  requirements.txt`
