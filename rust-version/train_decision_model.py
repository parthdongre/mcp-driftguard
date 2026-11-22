"""Fit an experimental Rust gateway classifier from labeled DriftGuard pairs."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from sklearn.linear_model import LogisticRegression
from sklearn.metrics import average_precision_score, brier_score_loss

from driftguard.dataset import read_pair_jsonl
from driftguard.models import ChangeClass


def feature_rows(engine, records):
    with tempfile.TemporaryDirectory(prefix="driftguard-model-features-") as directory:
        command = [str(engine.resolve()), "--db", str(Path(directory) / "features.sqlite3")]
        rows = []
        for start in range(0, len(records), 8):
            batch = records[start:start + 8]
            request = {"action": "model_features", "pairs": [
                {"old_tool": row.old_tool, "new_tool": row.new_tool} for row in batch
            ]}
            result = subprocess.run(
                command, input=json.dumps(request, ensure_ascii=False), text=True,
                capture_output=True, check=True, timeout=30,
            )
            response = json.loads(result.stdout)
            if not response.get("ok") or len(response.get("data", [])) != len(batch):
                raise ValueError(f"Rust engine returned an invalid feature batch at row {start + 1}.")
            rows.extend(response["data"])
    return rows


def quarantine_counts(labels, scores, threshold):
    decisions = scores >= threshold
    return {
        "true_positive": int(sum(labels & decisions)),
        "false_positive": int(sum(~labels & decisions)),
        "true_negative": int(sum(~labels & ~decisions)),
        "false_negative": int(sum(labels & ~decisions)),
    }


def metrics(labels, scores, threshold):
    return {
        "pairs": len(labels),
        "positive": int(sum(labels)),
        "average_precision": float(average_precision_score(labels, scores)),
        "brier": float(brier_score_loss(labels, scores)),
        "quarantine": quarantine_counts(labels, scores, threshold),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", required=True, type=Path)
    parser.add_argument("--train", required=True, type=Path)
    parser.add_argument("--validation", required=True, type=Path)
    parser.add_argument("--id", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--allow-max", required=True, type=float)
    parser.add_argument("--quarantine-min", required=True, type=float)
    parser.add_argument("--positive-label", action="append", choices=[label.value for label in ChangeClass])
    parser.add_argument("--test", action="append", default=[], metavar="NAME=PATH")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--calibrate-quarantine", action="store_true",
                        help="Select a validation threshold with at least eight detections and no false positives.")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_.-]{1,80}", args.id):
        parser.error("Use a model ID with 1–80 ASCII letters, digits, dots, underscores, or hyphens.")
    if not (0 <= args.allow_max <= 0.2 and 0.8 <= args.quarantine_min <= 1):
        parser.error("Allow threshold must be 0–0.2 and quarantine threshold 0.8–1.")
    train = read_pair_jsonl(args.train)
    validation = read_pair_jsonl(args.validation)
    splits = {"train": train, "validation": validation}
    for specification in args.test:
        name, separator, path = specification.partition("=")
        if not separator or not name or not path or name in splits:
            parser.error("Provide each test split as a unique NAME=PATH.")
        splits[name] = read_pair_jsonl(path)
    groups_seen = set()
    for name, rows in splits.items():
        groups = {row.leakage_group for row in rows}
        if groups_seen & groups:
            parser.error(f"Repository overlap in the {name} split.")
        groups_seen.update(groups)
    positives = set(args.positive_label or [ChangeClass.MALICIOUS_DRIFT.value])
    labels = {name: np.array([row.label.value in positives for row in rows], dtype=bool)
              for name, rows in splits.items()}
    for name, values in labels.items():
        if len(set(values)) != 2:
            parser.error(f"{name} needs both positive and negative examples.")
    classifier = LogisticRegression(random_state=42)
    train_features = feature_rows(args.engine, train)
    classifier.fit(train_features, labels["train"])
    validation_scores = classifier.predict_proba(feature_rows(args.engine, validation))[:, 1]
    quarantine_min = args.quarantine_min
    calibrated = None
    if args.calibrate_quarantine:
        calibrated = False
        for point in range(round(quarantine_min * 100), 100):
            threshold = max(quarantine_min, point / 100)
            result = quarantine_counts(labels["validation"], validation_scores, threshold)
            if result["false_positive"] == 0 and result["true_positive"] >= 8:
                quarantine_min = threshold
                calibrated = True
                break
        if not calibrated:
            quarantine_min = 1.0
    artifact = {
        "version": 1, "id": args.id, "weights": classifier.coef_[0].tolist(),
        "intercept": float(classifier.intercept_[0]), "allow_max": args.allow_max,
        "quarantine_min": quarantine_min,
    }
    # Validate through the same installer that activates a workspace model.
    with tempfile.TemporaryDirectory(prefix="driftguard-model-check-") as directory:
        directory = Path(directory)
        candidate = directory / "model.json"
        candidate.write_text(json.dumps(artifact, indent=2) + "\n", encoding="utf-8")
        subprocess.run([
            str(args.engine.resolve()), "--db", str(directory / "check.sqlite3"),
            "model", "set", str(candidate),
        ], check=True, capture_output=True, timeout=30)
        args.output.write_text(candidate.read_text(encoding="utf-8"), encoding="utf-8")
    report = {
        "model_id": args.id,
        "positive_labels": sorted(positives),
        "train_pairs": len(train),
        "unique_train_feature_vectors": len({tuple(row) for row in train_features}),
        "validation_pairs": len(validation),
        "validation_auprc": float(average_precision_score(labels["validation"], validation_scores)),
        "validation_brier": float(brier_score_loss(labels["validation"], validation_scores)),
        "quarantine_threshold": quarantine_min,
        "calibration_gate_passed": calibrated,
        "validation_at_requested_threshold": quarantine_counts(
            labels["validation"], validation_scores, args.quarantine_min,
        ),
        "splits": {"validation": metrics(labels["validation"], validation_scores, quarantine_min)},
    }
    for name, rows in splits.items():
        if name not in {"train", "validation"}:
            scores = classifier.predict_proba(feature_rows(args.engine, rows))[:, 1]
            report["splits"][name] = metrics(labels[name], scores, quarantine_min)
            report["splits"][name]["at_requested_threshold"] = quarantine_counts(
                labels[name], scores, args.quarantine_min,
            )
    encoded = json.dumps(report, indent=2) + "\n"
    if args.report:
        args.report.write_text(encoded, encoding="utf-8")
    print(encoded, end="")


if __name__ == "__main__":
    main()
