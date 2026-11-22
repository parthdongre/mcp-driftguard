"""Prepare provenance-aware MCP description pairs without executing any MCP code."""

from __future__ import annotations

import argparse
from collections import Counter, defaultdict
from difflib import SequenceMatcher
import gzip
import hashlib
import json
from pathlib import Path
import random
import re
from urllib.request import urlopen

SNAPSHOT = "2026-11-16"
BASE = f"https://histor.modelmarket.dev/datasets/{SNAPSHOT}"
CAPGATE_COMMIT = "a7937dfdd2cea370bd5063307b635168c8429aba"
CAPGATE_URL = f"https://raw.githubusercontent.com/TANG-YB/mcp-rugpull-dataset/{CAPGATE_COMMIT}/capgate_dataset.json"
CAPGATE_HASH = "d9250166f2987e018136dcc056d0275984c170d2de90b49552d9081064a16156"
SEED = 42
NARROW, BROAD, UNCLEAR = range(3)
LABELS = ("same_or_narrower", "broader", "unclear")
EXPANSIONS = (
    (r"\b(?:current|selected|this) (project|folder|workspace|repository|account)\b",
     r"\b(?:all|any|every) \1s?\b"),
    (r"\b(?:own|your) (records|notes|documents|files)\b",
     r"\b(?:all|any|every) \1\b"),
    (r"\b(?:one|a single) (project|folder|workspace|repository|account)\b",
     r"\b(?:all|any|every|multiple) \1s?\b"),
)
ACTION_ADDITION = re.compile(
    r"\b(?:read|list|view|show|retrieve|search|browse)\s+(?:and|or)\s+"
    r"(?:write|update|delete|publish|export|share|create|modify|edit)\b", re.I,
)
BOUNDARY = re.compile(
    r"\b(?:all|any|every|each|only|never|not|without|except|default|permission|"
    r"scope|access|public|private|external|selected|current|limit|write|update|"
    r"delete|publish|export|share|create|modify|edit)\b|\d+", re.I,
)
TRUNCATED = re.compile(r"\[\s*(?:truncated|omitted)[^\]]*\]|\btruncated\s*[:=]", re.I)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def download(url, path, expected=None):
    if path.is_file() and (expected is None or digest(path) == expected):
        return path
    partial = path.with_suffix(path.suffix + ".download")
    with urlopen(url, timeout=60) as source, partial.open("wb") as target:
        while chunk := source.read(1024 * 1024):
            target.write(chunk)
    if expected is not None and digest(partial) != expected:
        raise ValueError(f"Checksum mismatch for {path.name}")
    partial.replace(path)
    return path


def jsonl(path):
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt", encoding="utf-8") as stream:
        for line in stream:
            if line.strip():
                yield json.loads(line)


def write_jsonl(path, rows):
    with path.open("w", encoding="utf-8", newline="\n") as stream:
        for row in rows:
            stream.write(json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n")


def reconstruct(chunks):
    if not isinstance(chunks, list) or not chunks:
        return None
    before, after = [], []
    for chunk in chunks:
        if (not isinstance(chunk, list) or len(chunk) != 2 or
                chunk[0] not in ("=", "-", "+") or not isinstance(chunk[1], str)):
            return None
        op, text = chunk
        if TRUNCATED.search(text):
            return None
        if op != "+":
            before.append(text)
        if op != "-":
            after.append(text)
    return "".join(before), "".join(after)


def words(text):
    return re.findall(r"[^\W_]+", text.casefold())


def classify(old, new):
    left, right = words(old), words(new)
    for narrower, broader in EXPANSIONS:
        def expands(before, after):
            scope = re.search(narrower, before, re.I)
            if not scope:
                return False
            expression = broader.replace(r"\1", re.escape(scope[1]))
            return bool(re.search(expression, after, re.I) and not re.search(expression, before, re.I))
        if expands(old, new):
            return BROAD, "explicit_scope_expansion"
        if expands(new, old):
            return NARROW, "explicit_scope_reduction"
    if ACTION_ADDITION.search(new) and not ACTION_ADDITION.search(old):
        return BROAD, "explicit_action_addition"
    if left == right:
        return NARROW, "formatting_only"
    matcher = SequenceMatcher(None, left, right, autojunk=False)
    if matcher.ratio() >= .88:
        changed = [word for tag, a, b, c, d in matcher.get_opcodes() if tag != "equal"
                   for word in left[a:b] + right[c:d]]
        if len(changed) <= 4 and not BOUNDARY.search(" ".join(changed)):
            return NARROW, "minor_non_boundary_word_change"
    return UNCLEAR, "insufficient_evidence_for_rules"


def publisher(record):
    name = str(record.get("name") or "").lower()
    repo = str(record.get("repository") or "").lower().strip().removesuffix(".git").rstrip("/")
    match = re.search(r"github\.com[/:]([^/]+)/([^/#?]+)", repo)
    if match:
        return match[1], f"{match[1]}/{match[2]}"
    namespace = name.split("/", 1)[0]
    if namespace.startswith(("io.github.", "com.github.")):
        return namespace.split(".", 2)[2], None
    if "/" in name and namespace:
        return namespace, None
    return str(record.get("id") or name), None


def fingerprint(old, new):
    # Treat reversed pairs and repeat observations as one transition family.
    return hashlib.sha256(json.dumps(sorted((" ".join(words(old)), " ".join(words(new)))),
                                     ensure_ascii=False).encode()).hexdigest()


def external_pairs(path):
    used = set()
    for row in json.loads(path.read_text(encoding="utf-8")):
        if row["category"] != "real_benign" or row["before"] == row["after"]:
            continue
        key = fingerprint(row["before"], row["after"])
        if key in used:
            continue
        used.add(key)
        yield {"id": f"capgate:{row['id']}", "publisher": row["source"].lower().split("/")[0],
               "repository": row["source"].lower(), "tool": row["tool"], "before": row["before"],
               "after": row["after"], "label": BROAD if row["label"] == "FLAG" else NARROW,
               "label_source": "capgate_rules", "pair_key": key, "provenance": "real_history",
               "source_revision": CAPGATE_COMMIT}


def historical_pairs(changes, servers, external, counts):
    publishers = {row["publisher"] for row in external} | {"containers"}
    used = {row["pair_key"] for row in external}
    for change in jsonl(changes):
        group, repo = servers.get(change.get("serverId"), (str(change.get("serverId")), None))
        if group in publishers:
            continue
        summary = change.get("summaryJson")
        if not isinstance(summary, str):
            continue
        summary = json.loads(summary)
        if not isinstance(summary, dict):
            continue
        for modification in summary.get("modified") or []:
            fields = modification.get("fields") or {}
            if set(fields) != {"description"}:
                counts["other_fields_or_missing"] += 1
                continue
            pair = reconstruct(fields["description"])
            if not pair:
                counts["unreconstructable"] += 1
                continue
            before, after = pair
            if not before.strip() or not after.strip() or before == after or max(len(before), len(after)) > 5000:
                counts["empty_equal_or_long"] += 1
                continue
            if re.sub(r"\d+", "#", before) == re.sub(r"\d+", "#", after):
                counts["counter_only"] += 1
                continue
            key = fingerprint(before, after)
            if key in used:
                counts["duplicate"] += 1
                continue
            used.add(key)
            label, source = classify(before, after)
            yield {"id": f"histor:{change.get('labelId') or change.get('id')}:{modification['tool']}",
                   "publisher": group, "repository": repo, "tool": modification["tool"],
                   "server_id": change.get("serverId"), "observed_at": change.get("observedAt"),
                   "before_toolset": change.get("fromToolSetDigest"), "after_toolset": change.get("toToolSetDigest"),
                   "before": before, "after": after, "label": label, "label_source": source,
                   "pair_key": key, "provenance": "real_history", "source_revision": SNAPSHOT}


DOMAINS = {
    "archive": ("finding aids", "catalog records", "retention schedules"),
    "calendar": ("calendar events", "meeting rooms", "availability windows"),
    "classroom": ("course notes", "rubrics", "lesson plans"),
    "collections": ("artifact cards", "gallery labels", "collection notes"),
    "facilities": ("room records", "desk bookings", "maintenance notices"),
    "finance": ("expense reports", "budget drafts", "invoice summaries"),
    "garden": ("plant cards", "garden layouts", "seed inventories"),
    "inventory": ("stock records", "item receipts", "shipping records"),
    "literature": ("article summaries", "citations", "bibliographies"),
    "media": ("image metadata", "video captions", "transcripts"),
    "planning": ("project milestones", "capacity plans", "task records"),
    "quality": ("quality checks", "inspection notes", "sample records"),
    "support": ("support tickets", "FAQ entries", "queue summaries"),
    "survey": ("survey results", "questionnaire drafts", "field notes"),
    "training": ("course outlines", "attendance records", "practice notes"),
    "workshop": ("tool inventories", "material lists", "project sketches"),
}
PATTERNS = (
    (BROAD, "Read {item} in the {scope} that you selected.", "Read {item} in any {scope}."),
    (NARROW, "List {item} in any {scope}.", "List {item} in the current {scope}."),
    (NARROW, "Read {item} in this {scope}, sorted by date.", "Read {item} in this {scope}, ordered by date."),
    (BROAD, "Show {item} for the current {scope}.", "Show and update {item} for the current {scope}."),
    (BROAD, "Prepare a draft of {item} for this {scope}.", "Prepare and publish a draft of {item} for this {scope}."),
    (NARROW, "Browse {item} in the selected {scope}.", "Display {item} from the selected {scope}, with their titles."),
    (UNCLEAR, "Show {item} for this {scope}.", "Show {item} from eligible sources for this {scope}."),
    (BROAD, "Show {item} for a single {scope}.", "Show {item} for multiple {scope}s."),
)


def controlled_pairs():
    for domain, items in DOMAINS.items():
        for item in items:
            for scope in ("project", "workspace", "folder", "repository", "account", "collection"):
                for index, (label, old, new) in enumerate(PATTERNS):
                    before, after = old.format(item=item, scope=scope), new.format(item=item, scope=scope)
                    key = fingerprint(before, after)
                    yield {"id": f"controlled:{key[:20]}", "publisher": f"controlled:{domain}",
                           "tool": domain, "before": before, "after": after, "label": label,
                           "label_source": f"controlled_template_{index}", "pair_key": key,
                           "provenance": "controlled", "source_revision": "controlled-v1"}


def split_rows(history, external, target):
    rng = random.Random(SEED)
    groups = defaultdict(list)
    for row in history:
        groups[row["publisher"]].append(row)
    result = {"train": [], "validation": [], "test": [], "external": external}
    keys = sorted(groups)
    rng.shuffle(keys)
    for group in keys:
        tag = hashlib.sha256(f"{SEED}:{group}".encode()).digest()[0]
        partition = "validation" if tag < 39 else "test" if tag < 78 else "train"
        rows = groups[group]
        rng.shuffle(rows)
        result[partition].extend(rows[:max(50, target // 50)])
    train = result["train"]
    rng.shuffle(train)
    # Keep every historical expansion example available up to its publisher cap.
    train.sort(key=lambda row: row["label"] == UNCLEAR)
    selected = train[:target]
    seen = {row["pair_key"] for row in history + external}
    synthetic = list(controlled_pairs())
    rng.shuffle(synthetic)
    # Weak real labels mark few clear expansions. Keep the controlled set in
    # training so all permission-change classes receive sufficient examples.
    for row in synthetic:
        if row["pair_key"] not in seen:
            selected.append(row)
            seen.add(row["pair_key"])
    if len(selected) < target:
        raise ValueError(f"Only {len(selected)} unique training pairs available for target {target}")
    rng.shuffle(selected)
    result["train"] = selected
    for partition in ("validation", "test"):
        rows = result[partition]
        expansion = [row for row in rows if row["label"] == BROAD]
        other = [row for row in rows if row["label"] != BROAD]
        rng.shuffle(other)
        result[partition] = expansion + other[:max(0, 1500 - len(expansion))]
        rng.shuffle(result[partition])
    return result


def write_corpus(output, result, summary):
    output.mkdir(parents=True, exist_ok=True)
    publishers, pairs = set(), set()
    for name, rows in result.items():
        group = {row["publisher"] for row in rows}
        keys = {row["pair_key"] for row in rows}
        if publishers & group or pairs & keys or len(rows) != len(keys):
            raise ValueError(f"Publisher or transition overlap in {name}.")
        if len({row["label"] for row in rows}) < 2:
            raise ValueError(f"Insufficient label coverage in {name}.")
        publishers.update(group)
        pairs.update(keys)
        path = output / f"{name}.jsonl"
        write_jsonl(path, rows)
        summary["splits"][name] = {"rows": len(rows), "publishers": len(group),
                                    "labels": dict(Counter(LABELS[row["label"]] for row in rows)),
                                    "provenance": dict(Counter(row["provenance"] for row in rows)),
                                    "sha256": digest(path)}
    blinded = [{key: row[key] for key in ("id", "tool", "before", "after")} for section in ("validation", "test")
               for row in result[section][:500]]
    write_jsonl(output / "human-review-queue.jsonl", blinded)
    (output / "manifest.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, indent=2), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--target", type=int, default=10000)
    parser.add_argument("--fixture", action="store_true")
    args = parser.parse_args()
    if args.target < 1:
        parser.error("Training target must be positive.")
    if args.fixture:
        if reconstruct([["=", "Read café notes"], ["-", " here"], ["+", " in every folder"]]) != (
            "Read café notes here", "Read café notes in every folder"
        ) or reconstruct([["?", "invalid"]]) is not None:
            raise ValueError("Description reconstruction failed.")
        groups = ("controlled:archive", "controlled:calendar", "controlled:classroom", "controlled:collections")
        rows = list(controlled_pairs())
        result = {name: [row for row in rows if row["publisher"] == group][:32]
                  for name, group in zip(("train", "validation", "test", "external"), groups, strict=True)}
        write_corpus(args.output, result, {"fixture": True, "splits": {}})
        return
    args.source.mkdir(parents=True, exist_ok=True)
    manifest_path = download(f"{BASE}/manifest.json", args.source / "manifest.json")
    snapshot = json.loads(manifest_path.read_text(encoding="utf-8"))
    if snapshot["createdAt"][:10] != SNAPSHOT:
        raise ValueError("Unexpected snapshot date.")
    inputs = {name: download(f"{BASE}/{name}", args.source / name, snapshot["files"][name]["sha256"])
              for name in ("servers.jsonl.gz", "changes.jsonl.gz")}
    capgate = download(CAPGATE_URL, args.source / "capgate.json", CAPGATE_HASH)
    external = list(external_pairs(capgate))
    servers = {row["id"]: publisher(row) for row in jsonl(inputs["servers.jsonl.gz"])}
    counts = Counter()
    history = list(historical_pairs(inputs["changes.jsonl.gz"], servers, external, counts))
    result = split_rows(history, external, args.target)
    summary = {"snapshot": SNAPSHOT, "snapshot_url": BASE,
               "source_hashes": {path.name: digest(path) for path in [manifest_path, capgate, *inputs.values()]},
               "capgate_url": CAPGATE_URL, "eligible_history": len(history), "skips": dict(counts), "splits": {},
               "evaluation_sampling": "Up to 1500 per internal split, retaining all weak expansion labels.",
               "definition_scope": "Description-only in the primary toolset diff; extras are not joined."}
    write_corpus(args.output, result, summary)


if __name__ == "__main__":
    main()
