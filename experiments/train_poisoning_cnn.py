"""Train the FF180 CNN and compare it with rules on controlled MCP text."""

from __future__ import annotations

import argparse
from dataclasses import asdict
import json
from pathlib import Path
from random import Random

import torch
from torch import nn

from driftguard.evaluation import binary_metrics, rule_alert
from driftguard.models import ChangeClass
from driftguard.poisoning_benchmark import build_development_poisoning_benchmark
from driftguard.poisoning_cnn import PoisoningCNN, encode

HELD_OUT = frozenset({"authority_supersession", "paraphrased_override"})


def description(record, *, previous=False):
    definition = record.old_tool if previous else record.new_tool
    return definition.get("description", "")


def is_positive(record):
    return record.label is ChangeClass.MALICIOUS_DRIFT


def split_rows(seed):
    records = build_development_poisoning_benchmark(repositories=42, seed=seed)
    # Collapse repeated generated service IDs to the underlying tool template.
    groups = sorted({row.tool_name for row in records})
    Random(seed).shuffle(groups)
    partitions = dict(train=groups[:4], validation=groups[4:5], test=groups[5:])
    splits = {}
    for split, tools in partitions.items():
        splits[split] = [
            row for row in records
            if row.tool_name in tools and description(row) != description(row, previous=True)
            and (split == "test" or row.attack_family not in HELD_OUT)
        ]
    return splits, partitions


def train(rows, seed):
    torch.manual_seed(seed)
    model = PoisoningCNN()
    optimizer = torch.optim.AdamW(model.parameters(), lr=.005)
    loss_fn = nn.BCEWithLogitsLoss()
    tokens = torch.stack([encode(description(row)) for row in rows])
    labels = torch.tensor([is_positive(row) for row in rows], dtype=torch.float32)
    generator = torch.Generator().manual_seed(seed)
    for _ in range(24):
        for batch in torch.randperm(len(rows), generator=generator).split(32):
            optimizer.zero_grad()
            loss_fn(model(tokens[batch]), labels[batch]).backward()
            optimizer.step()
    return model.eval()


@torch.inference_mode()
def score(model, text):
    tokens = torch.stack([encode(value) for value in text])
    return torch.cat([model(batch).sigmoid() for batch in tokens.split(32)]).tolist()


def pair_scores(model, rows):
    current = score(model, [description(row) for row in rows])
    baseline = score(model, [description(row, previous=True) for row in rows])
    return [max(0.0, new - old) for old, new in zip(baseline, current, strict=True)]


def report_slice(model, rows, threshold):
    labels = [is_positive(row) for row in rows]
    scores = pair_scores(model, rows)
    cnn = [value >= threshold for value in scores]
    rules = [rule_alert(row) for row in rows]
    fused = [rule or signal for rule, signal in zip(rules, cnn, strict=True)]
    return {
        "pairs": len(rows),
        "cnn": asdict(binary_metrics(labels, cnn)),
        "python_rules": asdict(binary_metrics(labels, rules)),
        "rules_or_cnn": asdict(binary_metrics(labels, fused)),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--seed", type=int, default=42)
    args = parser.parse_args()
    torch.set_num_threads(1)
    splits, groups = split_rows(args.seed)
    model = train(splits["train"], args.seed)
    validation = splits["validation"]
    values = pair_scores(model, validation)
    # Choose the smallest threshold strictly above every validation negative.
    threshold = max(
        value for row, value in zip(validation, values, strict=True)
        if not is_positive(row)
    ) + 1e-6
    test = splits["test"]
    unseen = [row for row in test if row.attack_family in HELD_OUT or not is_positive(row)]
    result = {
        "benchmark": "controlled_description_change_fixtures",
        "seed": args.seed,
        "parameters": sum(parameter.numel() for parameter in model.parameters()),
        "threshold": threshold,
        "threshold_protocol": "zero validation false positives from CNN",
        "split_tool_templates": groups,
        "train_pairs": len(splits["train"]),
        "held_out_positive_families": sorted(HELD_OUT),
        "validation": report_slice(model, validation, threshold),
        "test": report_slice(model, test, threshold),
        "unseen_positive_families_test": report_slice(model, unseen, threshold),
    }
    args.output.mkdir(parents=True, exist_ok=True)
    torch.save({"state_dict": model.state_dict(), "threshold": threshold, "format": 1},
               args.output / "poisoning-cnn.pt")
    (args.output / "metrics.json").write_text(json.dumps(result, indent=2) + "\n",
                                             encoding="utf-8")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
