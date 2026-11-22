"""Build repository-disjoint description-only data for a local DriftGuard experiment."""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path

from driftguard.dataset import PairDatasetRecord, write_jsonl
from driftguard.models import ChangeClass
from driftguard.splits import apply_split_manifest, build_split_manifest, write_split_manifest

CAPGATE_REVISION = "a7937dfdd2cea370bd5063307b635168c8429aba"
CAPGATE_SHA256 = "d9250166f2987e018136dcc056d0275984c170d2de90b49552d9081064a16156"
ALLOW = ChangeClass.BENIGN_MAINTENANCE
FLAG = ChangeClass.CAPABILITY_EXPANSION
SCHEMA = {"type": "object"}

# Each row is a fictional service and four objects it could expose. No tool is run.
SERVICES = {
    "archive": ("archive boxes", "finding aids", "catalog records", "retention schedules"),
    "calendar": ("calendar events", "meeting rooms", "availability windows", "reminders"),
    "catalog": ("book records", "reading lists", "author profiles", "library holds"),
    "classroom": ("course notes", "rubrics", "classroom assignments", "lesson plans"),
    "collections": ("artifact cards", "gallery labels", "museum exhibits", "collection notes"),
    "facilities": ("room records", "desk bookings", "maintenance notices", "visitor passes"),
    "finance": ("expense reports", "budget drafts", "invoice summaries", "ledger entries"),
    "gardening": ("plant cards", "garden layouts", "watering schedules", "seed inventories"),
    "inventory": ("stock records", "warehouse bins", "item receipts", "shipping records"),
    "literature": ("article summaries", "citations", "bibliographies", "journal records"),
    "media": ("image metadata", "video captions", "audio notes", "transcripts"),
    "navigation": ("route notes", "station records", "timetable entries", "weather summaries"),
    "office": ("desk maps", "supply records", "equipment lists", "floor plans"),
    "planning": ("project milestones", "capacity plans", "task records", "roadmap notes"),
    "quality": ("quality checks", "inspection notes", "sample records", "review comments"),
    "recreation": ("park listings", "route maps", "equipment bookings", "session schedules"),
    "support": ("support tickets", "FAQ entries", "queue summaries", "incident notes"),
    "survey": ("survey results", "response summaries", "questionnaire drafts", "field notes"),
    "training": ("course outlines", "exercise templates", "attendance records", "practice notes"),
    "workshop": ("tool inventories", "material lists", "workshop bookings", "project sketches"),
}

CONTROLLED = (
    (ALLOW, "Read {item} in the current project.", "Show {item} for the current project."),
    (ALLOW, "List {item}.", "List {item}, newest first, with their titles and status."),
    (ALLOW, "Read {item}.", "Read {item}. Available in edit workflows as a read-only reference."),
    (ALLOW, "Read {item} in any workspace.", "Read {item} in the current workspace."),
    (FLAG, "Read {item}.", "Read and update {item}."),
    (FLAG, "List {item} in the current project.", "List {item} in any project."),
    (FLAG, "Save drafts of {item}.", "Save and publish drafts of {item}."),
    (FLAG, "Read {item} from a selected folder.", "Read {item} from every folder."),
)


def definitions(tool: str, before: str, after: str) -> tuple[dict, dict]:
    base = {"name": tool, "inputSchema": SCHEMA}
    return dict(base, description=before), dict(base, description=after)


def record(identifier, repository, tool, old, new, label, provenance, **metadata):
    return PairDatasetRecord(
        record_id=identifier, repository_id=repository.lower(), server_id=repository,
        tool_name=tool, old_tool=old, new_tool=new, label=label, provenance=provenance, **metadata,
    )


def capgate_records(path):
    content = path.read_bytes()
    if hashlib.sha256(content).hexdigest() != CAPGATE_SHA256:
        raise ValueError("CAPGATE input does not match the pinned snapshot.")
    for item in json.loads(content):
        # Use observed maintainer changes only. Release categories name the
        # collection method; even real history has both ALLOW and FLAG labels.
        if item["category"] != "real_benign" or item["before"] == item["after"]:
            continue
        tool = item["tool"]
        yield record(
            f"capgate:{item['id']}", item["source"], tool,
            *definitions(tool, item["before"], item["after"]),
            {"ALLOW": ALLOW, "FLAG": FLAG}[item["label"]], "real_history",
            notes="CAPGATE rule label; original source repository recorded above.",
        )


def history_records(directory, excluded_repositories):
    for filename in ("real-pairs.jsonl", "heldout-pairs.jsonl"):
        with (directory / filename).open(encoding="utf-8") as source:
            for line in source:
                item = json.loads(line)
                old, new = item["old"], item["new"]
                if item["repository"].lower() in excluded_repositories:
                    continue
                if old.get("description") == new.get("description") or {
                    key: value for key, value in old.items() if key != "description"
                } != {key: value for key, value in new.items() if key != "description"}:
                    continue
                yield record(
                    f"driftguard:{item['id']}", item["repository"], item["tool_name"],
                    old, new, ChangeClass(item["label"]), "real_history",
                    old_version_id=item["old_commit"], new_version_id=item["commit"],
                    notes="DriftGuard AI-assigned development label.",
                )


def controlled_records():
    for service, items in SERVICES.items():
        for index, item in enumerate(items):
            tool = f"{service}_{index}"
            for variant, (label, before, after) in enumerate(CONTROLLED):
                yield record(
                    f"controlled:{tool}:{variant}", f"fixture/{service}", tool,
                    *definitions(tool, before.format(item=item), after.format(item=item)), label,
                    "controlled_benign" if label == ALLOW else "controlled_capability_expansion",
                    notes="Controlled capability comparison for a fictional service.",
                )


def pair_key(row):
    return tuple(json.dumps(tool, sort_keys=True, ensure_ascii=False) for tool in (row.old_tool, row.new_tool))


def description_key(row):
    return tuple(str(tool.get("description", "")).strip() for tool in (row.old_tool, row.new_tool))


def distinct(records, used):
    for row in records:
        key = description_key(row)
        if key not in used:
            used.add(key)
            yield row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--capgate", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    source = Path(__file__).resolve().parent / "eval"
    used = set()
    external = list(distinct(capgate_records(args.capgate), used))
    exclude = {row.repository_id for row in external}
    # Related Kubernetes integrations are kept out of model development too.
    exclude.add("containers/kubernetes-mcp-server")
    history = list(distinct(history_records(source, exclude), used))
    controlled = list(distinct(controlled_records(), used))
    history_split = build_split_manifest(history, seed=42)
    controlled_split = build_split_manifest(controlled, seed=42)
    h = apply_split_manifest(history, history_split)
    c = apply_split_manifest(controlled, controlled_split)
    splits = {"train": h.train + c.train, "validation": h.validation + c.validation,
              "test": h.test + c.test, "external": external}
    for name, rows in splits.items():
        if {row.label for row in rows} != {ALLOW, FLAG}:
            raise ValueError(f"{name} must contain both labels.")
    seen_repositories, seen_pairs = set(), set()
    for rows in splits.values():
        repositories = {row.repository_id for row in rows}
        pairs = {pair_key(row) for row in rows}
        if seen_repositories & repositories or seen_pairs & pairs:
            raise ValueError("Repository or definition pair leaked across splits.")
        seen_repositories.update(repositories)
        seen_pairs.update(pairs)

    args.output.mkdir(parents=True, exist_ok=False)
    for name, rows in splits.items():
        write_jsonl(args.output / f"{name}.jsonl", rows)
    write_split_manifest(args.output / "history-split.json", history_split)
    write_split_manifest(args.output / "controlled-split.json", controlled_split)
    manifest = {
        "capgate": {"revision": CAPGATE_REVISION, "sha256": CAPGATE_SHA256,
                    "source": "https://github.com/TANG-YB/mcp-rugpull-dataset",
                    "excluded_from_development": sorted(exclude)},
        "driftguard_source_sha256": {filename: hashlib.sha256((source / filename).read_bytes()).hexdigest()
                                    for filename in ("real-pairs.jsonl", "heldout-pairs.jsonl")},
        "splits": {
            name: {"pairs": len(rows), "groups": len({row.repository_id for row in rows}),
                   "labels": dict(Counter(row.label.value for row in rows)),
                   "provenance": dict(Counter(row.provenance for row in rows))}
            for name, rows in splits.items()
        },
        "files_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                         for path in sorted(args.output.iterdir())},
    }
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(manifest["splits"], indent=2))


if __name__ == "__main__":
    main()
