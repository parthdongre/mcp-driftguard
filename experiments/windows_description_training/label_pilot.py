"""Validate direct annotations and export the frozen DriftGuard pilot."""

from __future__ import annotations

import argparse
from collections import Counter
import csv
import json
from pathlib import Path

from prepare import jsonl

LABELS = ("same_or_narrower", "broader", "unclear")
DIMENSIONS = ("action", "resource", "scope", "destination", "restriction", "default", "none")


def read_pilot(corpus, manifest):
    sampling = json.loads(manifest.read_text(encoding="utf-8"))
    rows = {}
    for split, groups in sampling.items():
        ids = set(groups["random_ids"] + groups["challenge_ids"])
        random_ids = set(groups["random_ids"])
        selected = {row["id"]: {**row, "split": split,
                                "sample_group": "random" if row["id"] in random_ids else "challenge"}
                    for row in jsonl(corpus / f"{split}.jsonl") if row["id"] in ids}
        if selected.keys() != ids or set(rows) & ids:
            raise ValueError("Pilot IDs do not match the frozen corpus.")
        rows.update(selected)
    return rows


def export(labels, rows, target):
    def formula_safe(value):
        return "'" + value if str(value).lstrip().startswith(("=", "+", "-", "@")) else value

    fields = ["id", "split", "sample_group", "tool", "before", "after", "label", "review_status", "dimension",
              "earlier_evidence", "later_evidence", "label_source", "label_model", "rubric_version"]
    with (target / "labeled-pairs.csv").open("w", encoding="utf-8-sig", newline="") as csv_stream, \
         (target / "labeled-pairs.jsonl").open("w", encoding="utf-8") as json_stream:
        writer = csv.DictWriter(csv_stream, fieldnames=fields)
        writer.writeheader()
        for row in sorted(labels, key=lambda row: (row["split"], row["id"])):
            source = rows[row["id"]]
            values = {**source, **row, "review_status": "assistant_reviewed"}
            record = {field: values[field] for field in fields}
            json_stream.write(json.dumps(record, ensure_ascii=False) + "\n")
            writer.writerow({key: formula_safe(value) for key, value in record.items()})
    summary = {"rows": len(labels), "labels": dict(Counter(row["label"] for row in labels)),
               "label_sources": dict(Counter(row["label_source"] for row in labels)),
               "label_models": dict(Counter(row["label_model"] for row in labels)),
               "splits": {split: dict(Counter(row["label"] for row in labels if row["split"] == split))
                          for split in sorted({row["split"] for row in labels})}}
    (target / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, indent=2), flush=True)


def read_audit(rows, path):
    annotations = json.loads(path.read_text(encoding="utf-8"))
    audit = {}
    for row in annotations:
        if row["id"] in audit or row["id"] not in rows:
            raise ValueError("Audit IDs do not match the pilot.")
        source = rows[row["id"]]
        if (row["label"] not in LABELS or row["dimension"] not in DIMENSIONS
                or row["earlier_evidence"] not in source["before"]
                or row["later_evidence"] not in source["after"]
                or row["label"] == "broader" and (row["dimension"] == "none" or not (
                    row["later_evidence"] or row["dimension"] == "restriction" and row["earlier_evidence"]
                ))):
            raise ValueError(f"Invalid audit annotation for {row['id']}.")
        audit[row["id"]] = {**row, "split": source["split"], "label_source": "assistant_review",
                            "label_model": "codex", "rubric_version": 1}
    return audit


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, required=True)
    parser.add_argument("--pilot", type=Path, required=True)
    parser.add_argument("--annotations", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    rows = read_pilot(args.corpus, args.pilot)
    annotations = read_audit(rows, args.annotations)
    missing = rows.keys() - annotations.keys()
    if missing:
        raise ValueError(f"Direct annotations are missing for {len(missing)} pilot pairs.")
    args.output.mkdir(parents=True, exist_ok=True)
    export(list(annotations.values()), rows, args.output)


if __name__ == "__main__":
    main()
