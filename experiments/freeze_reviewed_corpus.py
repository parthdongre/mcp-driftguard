"""Freeze an independently reviewed corpus and its repository split."""

import argparse
from dataclasses import asdict
from hashlib import sha256
import json
from pathlib import Path
import shutil

from driftguard.annotation_workflow import (
    adjudications_to_pair_records,
    annotation_agreement,
    read_adjudications_jsonl,
    read_human_annotations_jsonl,
)
from driftguard.dataset import read_candidate_jsonl, write_jsonl
from driftguard.splits import build_split_manifest, write_split_manifest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("candidates", "annotations-a", "annotations-b", "adjudications", "output"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--seed", type=int, default=42)
    args = parser.parse_args()

    candidates = read_candidate_jsonl(args.candidates)
    left = read_human_annotations_jsonl(args.annotations_a)
    right = read_human_annotations_jsonl(args.annotations_b)
    agreement = annotation_agreement(left, right)
    adjudications = read_adjudications_jsonl(args.adjudications)
    records = adjudications_to_pair_records(candidates, adjudications, annotations=[*left, *right])
    if len(records) != len(candidates):
        parser.error("Every selected candidate needs an adjudication.")
    annotation_refs = ({item.annotation_id for item in left}, {item.annotation_id for item in right})
    if any(not all(ids.intersection(item.annotation_ids) for ids in annotation_refs)
           for item in adjudications):
        parser.error("Every adjudication needs one annotation from each reviewer file.")
    repositories = {record.repository_id for record in records}
    if len(records) < 500 or len(repositories) < 30:
        parser.error("The final corpus needs at least 500 reviews from 30 contributing repositories.")
    split = build_split_manifest(sorted(records, key=lambda record: record.record_id), seed=args.seed)

    args.output.mkdir(parents=True, exist_ok=False)
    files = {
        "candidates.jsonl": args.candidates,
        "annotations-a.jsonl": args.annotations_a,
        "annotations-b.jsonl": args.annotations_b,
        "adjudications.jsonl": args.adjudications,
    }
    for filename, source in files.items():
        shutil.copyfile(source, args.output / filename)
    write_jsonl(args.output / "reviewed.jsonl", sorted(records, key=lambda record: record.record_id))
    write_split_manifest(args.output / "split.json", split)
    manifest = {
        "schema_version": 1,
        "reviewed_transitions": len(records),
        "contributing_repositories": len(repositories),
        "agreement": asdict(agreement),
        "sha256": {path.name: sha256(path.read_bytes()).hexdigest() for path in sorted(args.output.iterdir())},
    }
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
