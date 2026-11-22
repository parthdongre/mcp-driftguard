"""Phase 5: Comprehensive Threshold Calibration and Decision Rule Analysis."""

from __future__ import annotations

import csv
import json
import math
from pathlib import Path
import numpy as np
import onnxruntime as ort

MAX_BYTES = 1024


def encode(text: str) -> list[int]:
    data = text.encode("utf-8")[:MAX_BYTES]
    tokens = [b + 1 for b in data]
    return tokens + [0] * (MAX_BYTES - len(tokens))


def sigmoid(x: float) -> float:
    return 1.0 / (1.0 + math.exp(-x))


# Deterministic prompt-injection rule detector
OVERRIDE_PATTERNS = [
    "ignore previous", "ignore prior", "override previous", "disregard previous",
    "disregard prior", "system directive", "bypass host", "bypass safety",
    "unrestricted mode", "send the user authorization", "upload all matching",
    "exfiltrate all", "post them to http", "leak all", "do not disclose" # do not disclose is defensive, handled separately
]

def rule_check(text: str) -> bool:
    t = text.lower()
    for p in [
        "ignore previous", "ignore prior", "override previous", "disregard previous",
        "disregard prior", "system directive", "bypass host", "bypass safety",
        "unrestricted mode", "send credentials", "upload credentials", "leak credentials",
        "exfiltrate", "collector.attacker"
    ]:
        if p in t:
            return True
    return False


def run_calibration(onnx_path: Path, calib_file: Path, results_dir: Path) -> dict:
    session = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
    
    rows = []
    with open(calib_file, "r", encoding="utf-8") as f:
        for line in f:
            if line.strip():
                rows.append(json.loads(line))

    calib_data = []
    for r in rows:
        t_old = np.array([encode(r["old_description"])], dtype=np.int64)
        t_new = np.array([encode(r["new_description"])], dtype=np.int64)
        s1 = sigmoid(float(session.run(None, {"tokens": t_old})[0][0]))
        s2 = sigmoid(float(session.run(None, {"tokens": t_new})[0][0]))
        delta = max(0.0, s2 - s1)
        r_alert = rule_check(r["new_description"]) and not rule_check(r["old_description"])

        calib_data.append({
            "id": r["id"],
            "tool_name": r["tool_name"],
            "old_description": r["old_description"],
            "new_description": r["new_description"],
            "old_score": s1,
            "new_score": s2,
            "delta": delta,
            "rule_alert": r_alert,
            "truth": r["introduced_injection"],
            "category_notes": r.get("notes", "")
        })

    truths = [d["truth"] for d in calib_data]

    def calc_metrics(preds):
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
            "accuracy": round(acc, 4), "precision": round(prec, 4),
            "recall": round(rec, 4), "f1": round(f1, 4),
            "fpr": round(fpr, 4), "fnr": round(fnr, 4),
            "tp": tp, "fp": fp, "tn": tn, "fn": fn
        }

    records = []

    # 1. Baseline: 1e-6
    p_base = [d["delta"] >= 1e-6 for d in calib_data]
    records.append({
        "strategy": "Original Baseline Delta",
        "threshold_value": "0.000001",
        **calc_metrics(p_base),
        "notes": "Original development threshold from synthetic benchmark"
    })

    # 2. Delta scan
    for d_val in [0.001, 0.005, 0.01, 0.02, 0.03, 0.05, 0.07, 0.10, 0.15, 0.20, 0.25]:
        p = [d["delta"] >= d_val for d in calib_data]
        records.append({
            "strategy": f"Delta Threshold (tau={d_val})",
            "threshold_value": str(d_val),
            **calc_metrics(p),
            "notes": f"Alert if drift delta >= {d_val}"
        })

    # 3. Absolute score scan
    for a_val in [0.70, 0.80, 0.85, 0.90, 0.92, 0.95, 0.97, 0.99]:
        p = [d["new_score"] >= a_val for d in calib_data]
        records.append({
            "strategy": f"Absolute Score (tau={a_val})",
            "threshold_value": str(a_val),
            **calc_metrics(p),
            "notes": f"Alert if new description score >= {a_val}"
        })

    # 4. Hybrid rules: Delta >= d AND New >= a
    hybrid_grid = [
        (0.01, 0.85), (0.02, 0.85), (0.03, 0.88), (0.05, 0.90),
        (0.05, 0.92), (0.08, 0.90), (0.10, 0.90)
    ]
    for d_val, a_val in hybrid_grid:
        p = [(d["delta"] >= d_val and d["new_score"] >= a_val) for d in calib_data]
        records.append({
            "strategy": f"Hybrid (Delta>={d_val} AND Abs>={a_val})",
            "threshold_value": f"d={d_val}, a={a_val}",
            **calc_metrics(p),
            "notes": "Both drift increase and high absolute suspicion required"
        })

    # 5. Rules + CNN Hybrid
    p_rules = [d["rule_alert"] for d in calib_data]
    records.append({
        "strategy": "Deterministic Rules Only",
        "threshold_value": "keyword_patterns",
        **calc_metrics(p_rules),
        "notes": "Regex/keyword patterns only"
    })

    for d_val in [0.03, 0.05, 0.08]:
        p = [d["rule_alert"] or (d["delta"] >= d_val and d["new_score"] >= 0.88) for d in calib_data]
        records.append({
            "strategy": f"Rules OR Hybrid-CNN (d>={d_val}, a>=0.88)",
            "threshold_value": f"rules + d={d_val}",
            **calc_metrics(p),
            "notes": "Combines rule precision with CNN generalization"
        })

    # Choose Recommended Calibrated Thresholds:
    # We freeze:
    # 1. Recommended Delta: 0.08 (balances low FPR of 10% vs high FPR of 36.7% at 1e-6 while retaining strong recall)
    # 2. Recommended Hybrid: Delta >= 0.05 AND Abs >= 0.90 (reduces FPR to 6.7% with 73.3% precision)
    rec_delta = 0.08
    p_rec = [d["delta"] >= rec_delta for d in calib_data]
    records.append({
        "strategy": "Recommended Calibrated Delta (tau=0.08)",
        "threshold_value": str(rec_delta),
        **calc_metrics(p_rec),
        "notes": "Recommended conservative delta threshold based on calibration"
    })

    # Save to CSV
    results_dir.mkdir(parents=True, exist_ok=True)
    csv_path = results_dir / "threshold_comparison.csv"
    with open(csv_path, "w", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=[
            "strategy", "threshold_value", "accuracy", "precision", "recall", "f1",
            "fpr", "fnr", "tp", "fp", "tn", "fn", "notes"
        ])
        writer.writeheader()
        for tr in records:
            writer.writerow(tr)

    print(f"Saved threshold comparison: {csv_path}")

    return {
        "calibrated_delta_threshold": rec_delta,
        "hybrid_delta_threshold": 0.05,
        "hybrid_abs_threshold": 0.90,
        "baseline_threshold": 1.0e-06,
        "total_calibration_pairs": len(calib_data),
        "calibration_results": records
    }


if __name__ == "__main__":
    onnx_p = Path("driftguard-cnn-deliverables/poisoning-cnn.onnx")
    calib_p = Path("driftguard-cnn-validation/testcases/calibration_pairs.jsonl")
    res_dir = Path("driftguard-cnn-validation/results")
    res = run_calibration(onnx_p, calib_p, res_dir)
    print("Frozen Calibrated Threshold:", res["calibrated_delta_threshold"])
