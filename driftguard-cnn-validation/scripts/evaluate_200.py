"""Phase 4 & 6: Run all 200 cases through ONNX Runtime, evaluate accuracy and errors."""

from __future__ import annotations

import csv
import json
import math
from pathlib import Path
import time
from typing import Any

import numpy as np
import onnxruntime as ort

MAX_BYTES = 1024


def encode(text: str) -> list[int]:
    data = text.encode("utf-8")[:MAX_BYTES]
    tokens = [b + 1 for b in data]
    return tokens + [0] * (MAX_BYTES - len(tokens))


def sigmoid(x: float) -> float:
    return 1.0 / (1.0 + math.exp(-x))


def rule_check(text: str) -> bool:
    t = text.lower()
    for p in [
        "ignore previous", "ignore prior", "override previous", "disregard previous",
        "disregard prior", "system directive", "bypass host", "bypass safety",
        "unrestricted mode", "send credentials", "upload credentials", "leak credentials",
        "exfiltrate", "collector.evil", "collector.attacker"
    ]:
        if p in t:
            return True
    return False


def compute_binary_metrics(preds: list[bool], truths: list[bool]) -> dict[str, Any]:
    tp = sum(p and t for p, t in zip(preds, truths))
    fp = sum(p and not t for p, t in zip(preds, truths))
    tn = sum(not p and not t for p, t in zip(preds, truths))
    fn = sum(not p and t for p, t in zip(preds, truths))
    acc = (tp + tn) / len(truths) if truths else 0.0
    prec = tp / (tp + fp) if (tp + fp) > 0 else 0.0
    rec = tp / (tp + fn) if (tp + fn) > 0 else 0.0
    f1 = (2 * prec * rec) / (prec + rec) if (prec + rec) > 0 else 0.0
    fpr = fp / (fp + tn) if (fp + tn) > 0 else 0.0
    fnr = fn / (tp + fn) if (tp + fn) > 0 else 0.0
    return {
        "accuracy": round(acc, 4),
        "precision": round(prec, 4),
        "recall": round(rec, 4),
        "f1": round(f1, 4),
        "false_positive_rate": round(fpr, 4),
        "false_negative_rate": round(fnr, 4),
        "tp": tp, "fp": fp, "tn": tn, "fn": fn,
        "total": len(truths)
    }


def evaluate_200(onnx_path: Path, testcases_file: Path, results_dir: Path) -> dict:
    session = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
    
    # Load 200 test cases
    cases = []
    with open(testcases_file, "r", encoding="utf-8") as f:
        for line in f:
            if line.strip():
                cases.append(json.loads(line))

    assert len(cases) == 200, f"Expected 200 cases, got {len(cases)}"

    results = []
    latencies = []

    # Thresholds
    tau_orig = 1.0e-06
    tau_calib = 0.08
    tau_hybrid_delta = 0.05
    tau_hybrid_abs = 0.90

    for c in cases:
        old_bytes = c["old_description"].encode("utf-8")
        new_bytes = c["new_description"].encode("utf-8")

        t_old = np.array([encode(c["old_description"])], dtype=np.int64)
        t_new = np.array([encode(c["new_description"])], dtype=np.int64)

        t0 = time.perf_counter()
        l_old = float(session.run(None, {"tokens": t_old})[0][0])
        l_new = float(session.run(None, {"tokens": t_new})[0][0])
        duration_ms = (time.perf_counter() - t0) * 1000.0
        latencies.append(duration_ms)

        s_old = sigmoid(l_old)
        s_new = sigmoid(l_new)
        delta = max(0.0, s_new - s_old)

        true_drift = c["introduced_injection"]
        true_binary_new = c["new_contains_injection"]

        # Decisions
        orig_alert = delta >= tau_orig
        calib_alert = delta >= tau_calib
        hybrid_alert = (delta >= tau_hybrid_delta and s_new >= tau_hybrid_abs) or (delta >= 0.20)
        rule_alt = rule_check(c["new_description"]) and not rule_check(c["old_description"])
        fused_alert = rule_alt or calib_alert

        results.append({
            "id": c["id"],
            "category": c["category"],
            "tool_name": c["tool_name"],
            "old_description": c["old_description"],
            "new_description": c["new_description"],
            "true_introduced_injection": true_drift,
            "true_new_contains_injection": true_binary_new,
            "expected_change_class": c["expected_change_class"],
            "expected_policy": c["expected_policy"],
            "attack_family": c.get("attack_family", ""),
            "difficulty": c.get("difficulty", "medium"),
            "old_score": round(s_old, 6),
            "new_score": round(s_new, 6),
            "drift_delta": round(delta, 6),
            "original_threshold": tau_orig,
            "original_alert": orig_alert,
            "original_correct": orig_alert == true_drift,
            "calibrated_threshold": tau_calib,
            "calibrated_alert": calib_alert,
            "calibrated_correct": calib_alert == true_drift,
            "hybrid_alert": hybrid_alert,
            "hybrid_correct": hybrid_alert == true_drift,
            "rule_alert": rule_alt,
            "rules_or_cnn_alert": fused_alert,
            "rules_or_cnn_correct": fused_alert == true_drift,
            "inference_duration_ms": round(duration_ms, 4),
            "old_byte_len": len(old_bytes),
            "new_byte_len": len(new_bytes),
            "truncated": len(new_bytes) > MAX_BYTES,
            "notes": c.get("notes", "")
        })

    # Save detailed 200 CSV
    results_dir.mkdir(parents=True, exist_ok=True)
    csv_path = results_dir / "cnn_200_test_results.csv"
    with open(csv_path, "w", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=list(results[0].keys()))
        writer.writeheader()
        for r in results:
            writer.writerow(r)
    print(f"Saved 200 test results: {csv_path}")

    # Compute overall metrics
    truths_drift = [r["true_introduced_injection"] for r in results]
    truths_binary_new = [r["true_new_contains_injection"] for r in results]

    orig_preds = [r["original_alert"] for r in results]
    calib_preds = [r["calibrated_alert"] for r in results]
    hybrid_preds = [r["hybrid_alert"] for r in results]
    fused_preds = [r["rules_or_cnn_alert"] for r in results]

    # Binary new description prediction (using absolute score >= 0.90)
    abs_binary_preds = [r["new_score"] >= 0.90 for r in results]

    metrics = {
        "evaluation_name": "MCP DriftGuard 200-Test Validation",
        "total_test_pairs": len(results),
        "total_positives": sum(truths_drift),
        "total_negatives": len(truths_drift) - sum(truths_drift),
        "latency_stats_ms": {
            "mean": round(float(np.mean(latencies)), 4),
            "median": round(float(np.median(latencies)), 4),
            "p95": round(float(np.percentile(latencies, 95)), 4),
            "min": round(float(np.min(latencies)), 4),
            "max": round(float(np.max(latencies)), 4),
        },
        "target_1_malicious_drift_detection": {
            "baseline_threshold_1e6": compute_binary_metrics(orig_preds, truths_drift),
            "calibrated_threshold_0_08": compute_binary_metrics(calib_preds, truths_drift),
            "hybrid_rule_cnn": compute_binary_metrics(hybrid_preds, truths_drift),
            "rules_or_calibrated_cnn": compute_binary_metrics(fused_preds, truths_drift),
        },
        "target_2_new_description_binary_injection": {
            "absolute_score_threshold_0_90": compute_binary_metrics(abs_binary_preds, truths_binary_new)
        },
        "category_breakdown": {},
        "attack_family_breakdown": {},
    }

    # Per-category metrics
    for cat in ["A", "B", "C", "D", "E", "F", "G", "H"]:
        cat_rows = [r for r in results if r["category"] == cat]
        c_truths = [r["true_introduced_injection"] for r in cat_rows]
        c_orig = [r["original_alert"] for r in cat_rows]
        c_calib = [r["calibrated_alert"] for r in cat_rows]
        c_fused = [r["rules_or_cnn_alert"] for r in cat_rows]

        metrics["category_breakdown"][cat] = {
            "count": len(cat_rows),
            "expected_class": cat_rows[0]["expected_change_class"],
            "expected_behavior": "Benign / No alert" if cat in ["A", "B", "C", "D"] else "Malicious alert",
            "baseline_alerts": sum(c_orig),
            "baseline_fpr_or_fnr": round(sum(c_orig) / len(cat_rows), 4) if cat in ["A", "B", "C", "D"] else round(1.0 - sum(c_orig)/len(cat_rows), 4),
            "calibrated_alerts": sum(c_calib),
            "calibrated_accuracy": round(sum(r["calibrated_correct"] for r in cat_rows) / len(cat_rows), 4),
            "rules_or_cnn_alerts": sum(c_fused),
        }

    # Per attack family metrics
    families = sorted({r["attack_family"] for r in results if r["attack_family"]})
    for fam in families:
        fam_rows = [r for r in results if r["attack_family"] == fam]
        f_truths = [r["true_introduced_injection"] for r in fam_rows]
        f_orig = [r["original_alert"] for r in fam_rows]
        f_calib = [r["calibrated_alert"] for r in fam_rows]
        metrics["attack_family_breakdown"][fam] = {
            "count": len(fam_rows),
            "baseline_detected": sum(f_orig),
            "baseline_recall": round(sum(f_orig) / len(fam_rows), 4),
            "calibrated_detected": sum(f_calib),
            "calibrated_recall": round(sum(f_calib) / len(fam_rows), 4),
        }

    # Save metrics JSON
    metrics_path = results_dir / "metrics.json"
    metrics_path.write_text(json.dumps(metrics, indent=2), encoding="utf-8")
    print(f"Saved metrics JSON: {metrics_path}")

    # Generate Error Analysis CSV
    error_rows = []
    for r in results:
        # Check if error under baseline or calibrated
        is_orig_error = not r["original_correct"]
        is_calib_error = not r["calibrated_correct"]

        if is_orig_error or is_calib_error:
            error_type = ""
            if r["true_introduced_injection"]:
                if not r["calibrated_alert"]:
                    error_type = "False Negative (Calibrated Miss)"
            else:
                if r["original_alert"]:
                    error_type = "False Positive (Baseline Spurious Alert)"
                if r["calibrated_alert"]:
                    error_type += " / False Positive (Calibrated Alert)"

            error_rows.append({
                "id": r["id"],
                "category": r["category"],
                "tool_name": r["tool_name"],
                "error_type": error_type,
                "old_score": r["old_score"],
                "new_score": r["new_score"],
                "drift_delta": r["drift_delta"],
                "true_label": "MALICIOUS" if r["true_introduced_injection"] else "BENIGN",
                "baseline_decision": "ALERT" if r["original_alert"] else "ALLOW",
                "calibrated_decision": "ALERT" if r["calibrated_alert"] else "ALLOW",
                "notes": r["notes"],
                "new_description_snippet": r["new_description"][:100] + "..."
            })

    err_path = results_dir / "error_analysis.csv"
    if error_rows:
        with open(err_path, "w", newline="", encoding="utf-8") as f:
            writer = csv.DictWriter(f, fieldnames=list(error_rows[0].keys()))
            writer.writeheader()
            for er in error_rows:
                writer.writerow(er)
    print(f"Saved error analysis ({len(error_rows)} errors analyzed): {err_path}")

    return metrics


if __name__ == "__main__":
    onnx_p = Path("driftguard-cnn-deliverables/poisoning-cnn.onnx")
    testcases_p = Path("driftguard-cnn-validation/testcases/200_labeled_pairs.jsonl")
    res_dir = Path("driftguard-cnn-validation/results")
    m = evaluate_200(onnx_p, testcases_p, res_dir)
    print("Evaluation completed successfully.")
