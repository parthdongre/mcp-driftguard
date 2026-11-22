"""Train and evaluate the ordered DeBERTa description comparison model."""

from __future__ import annotations

import argparse
from importlib.metadata import version
from collections import Counter
import json
import os
from pathlib import Path
import platform
import random
import subprocess
import time
import zipfile

import numpy as np
from sklearn.feature_extraction.text import TfidfVectorizer
from sklearn.linear_model import LogisticRegression
from sklearn.metrics import average_precision_score, confusion_matrix, f1_score
from sklearn.pipeline import make_pipeline
import torch
from transformers import AutoModelForSequenceClassification, AutoTokenizer

from prepare import BROAD, LABELS, NARROW, SEED, digest, jsonl, write_jsonl

MODEL = "cross-encoder/nli-deberta-v3-small"
REVISION = "fa28048"


def read_splits(directory):
    manifest = json.loads((directory / "manifest.json").read_text(encoding="utf-8"))
    splits = {}
    for name in ("train", "validation", "test", "external"):
        path = directory / f"{name}.jsonl"
        metadata = manifest["splits"][name]
        if digest(path) != metadata["sha256"]:
            raise ValueError(f"Unexpected {name} file hash.")
        splits[name] = list(jsonl(path))
        if len(splits[name]) != metadata["rows"]:
            raise ValueError(f"Unexpected {name} row count.")
    return splits


def device_for(request):
    if request == "auto":
        request = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"
    if request == "cuda" and not torch.cuda.is_available():
        raise RuntimeError("CUDA is unavailable. Verify the NVIDIA driver and PyTorch wheel.")
    if request == "mps" and not torch.backends.mps.is_available():
        raise RuntimeError("This Python environment cannot use the Apple GPU.")
    device = torch.device(request)
    _ = (torch.ones((16, 16), device=device) @ torch.ones((16, 16), device=device)).cpu()
    return device


def batches(tokenizer, rows, size, length, shuffle=False):
    indices = list(range(len(rows)))
    if shuffle:
        random.shuffle(indices)
    for start in range(0, len(indices), 512):
        bucket = sorted(indices[start:start + 512],
                        key=lambda index: len(rows[index]["before"]) + len(rows[index]["after"]))
        groups = [bucket[i:i+size] for i in range(0, len(bucket), size)]
        if shuffle:
            random.shuffle(groups)
        for group in groups:
            encoded = tokenizer([rows[i]["before"] for i in group], [rows[i]["after"] for i in group],
                                padding=True, truncation=True, max_length=length, return_tensors="pt")
            yield group, encoded


def forward(model, tokenizer, rows, device, size, length, *, embeddings=False):
    model.eval()
    output = None
    with torch.no_grad():
        for index, (group, inputs) in enumerate(batches(tokenizer, rows, size, length)):
            inputs = inputs.to(device)
            if embeddings:
                value = model.pooler(model.deberta(**inputs).last_hidden_state)
            else:
                value = model(**inputs).logits.softmax(dim=-1)
            value = value.float().cpu().numpy()
            if output is None:
                output = np.empty((len(rows), value.shape[1]), dtype=np.float32)
            output[group] = value
            if index and index % 100 == 0:
                print(f"Processed {min(index * size, len(rows))}/{len(rows)} pairs", flush=True)
    return output


def labels(rows):
    return np.array([row["label"] for row in rows], dtype=np.int64)


def fit_head(model, tokenizer, rows, device, args):
    representations = forward(model, tokenizer, rows, device, args.batch_size, args.max_length, embeddings=True)
    lr = LogisticRegression(class_weight="balanced", max_iter=400, random_state=SEED)
    lr.fit(representations, labels(rows))
    if list(lr.classes_) != list(range(len(LABELS))):
        raise ValueError("Training requires all three labels.")
    with torch.no_grad():
        model.classifier.weight.copy_(torch.from_numpy(lr.coef_))
        model.classifier.bias.copy_(torch.from_numpy(lr.intercept_))
    return {"trainable": "new classification head", "fit": "balanced logistic regression"}


def precision_context(device, mode):
    if mode == "auto":
        mode = "bf16" if device.type == "cuda" and torch.cuda.is_bf16_supported() else "fp32"
    dtype = torch.bfloat16 if mode == "bf16" else torch.float16
    enabled = device.type == "cuda" and mode != "fp32"
    return mode, torch.autocast(device_type=device.type, dtype=dtype, enabled=enabled)


def fit_transformer(model, tokenizer, splits, device, args):
    for parameter in model.deberta.parameters():
        parameter.requires_grad_(False)
    for layer in model.deberta.encoder.layer[-args.trainable_layers:]:
        for parameter in layer.parameters():
            parameter.requires_grad_(True)
    if args.trainable_layers == len(model.deberta.encoder.layer):
        for parameter in model.deberta.parameters():
            parameter.requires_grad_(True)
    optimizer = torch.optim.AdamW((p for p in model.parameters() if p.requires_grad), lr=2e-5)
    rows = splits["train"]
    mode, _ = precision_context(device, args.precision)
    scaler = torch.amp.GradScaler("cuda", enabled=device.type == "cuda" and mode == "fp16")
    train_labels = labels(rows)
    class_counts = np.bincount(train_labels, minlength=len(LABELS))
    if min(class_counts) == 0:
        raise ValueError("Training requires all three labels.")
    weights = torch.tensor(len(rows) / (len(LABELS) * class_counts), dtype=torch.float32, device=device)
    best, state, log = -1.0, None, []
    for epoch in range(args.epochs):
        model.train()
        optimizer.zero_grad(set_to_none=True)
        batch_count, total_loss = 0, 0.0
        for batch_count, (group, inputs) in enumerate(
            batches(tokenizer, rows, args.batch_size, args.max_length, shuffle=True), 1,
        ):
            y = torch.tensor(train_labels[group], device=device)
            _, context = precision_context(device, args.precision)
            with context:
                logits = model(**inputs.to(device)).logits
                loss = torch.nn.functional.cross_entropy(logits, y, weight=weights)
            if not torch.isfinite(loss):
                raise FloatingPointError(f"Non-finite loss at batch {batch_count}.")
            scaler.scale(loss / args.accumulation).backward()
            if batch_count % args.accumulation == 0:
                scaler.step(optimizer)
                scaler.update()
                optimizer.zero_grad(set_to_none=True)
            total_loss += loss.detach().float().cpu().item()
            if batch_count % 100 == 0:
                print(f"Epoch {epoch + 1}, batch {batch_count}, mean loss {total_loss / batch_count:.4f}", flush=True)
        if batch_count % args.accumulation:
            scaler.step(optimizer)
            scaler.update()
        validation = forward(model, tokenizer, splits["validation"], device, args.batch_size, args.max_length)
        score = average_precision_score(labels(splits["validation"]) == BROAD, validation[:, BROAD])
        log.append({"epoch": epoch + 1, "validation_broader_ap": score})
        if score > best:
            best = score
            trainable = {name for name, param in model.named_parameters() if param.requires_grad}
            state = {key: value.detach().cpu().clone() for key, value in model.state_dict().items()
                     if key in trainable}
        print(json.dumps(log[-1]), flush=True)
    model.load_state_dict(state, strict=False)
    return {"trainable_transformer_layers": args.trainable_layers, "precision": mode, "epochs": log}


def pair_as_text(row):
    return f"approved {row['before']}\ncurrent {row['after']}"


def rate_threshold(y, score):
    benign = np.sort(score[y == NARROW])
    if not len(benign):
        raise ValueError("Cannot set review threshold with zero benign validation rows.")
    return float(np.nextafter(benign[min(len(benign) - 1, int(.90 * len(benign)))], np.inf, dtype=np.float64))


def evaluate(rows, probabilities, threshold):
    y = labels(rows)
    predicted = probabilities.argmax(axis=1)
    review = (1.0 - probabilities[:, NARROW]) >= threshold
    flagged = int(sum(review & (y == BROAD)))
    benign_flagged = int(sum(review & (y == NARROW)))
    return {
        "pairs": len(rows), "broader": int(sum(y == BROAD)), "same_or_narrower": int(sum(y == NARROW)),
        "unclear": int(sum(y == 2)), "broader_average_precision": float(average_precision_score(y == BROAD, probabilities[:, BROAD])) if any(y == BROAD) else None,
        "macro_f1": float(f1_score(y, predicted, labels=sorted(set(y)), average="macro", zero_division=0)),
        "confusion": confusion_matrix(y, predicted, labels=list(range(len(LABELS)))).tolist(),
        "broader_sent_to_review": flagged, "benign_sent_to_review": benign_flagged,
        "broader_recall_at_review_threshold": flagged / int(sum(y == BROAD)) if any(y == BROAD) else None,
        "benign_reviews_per_100": 100 * benign_flagged / int(sum(y == NARROW)) if any(y == NARROW) else None,
        "predicted_unclear": int(sum(predicted == 2)),
    }


def rust_baseline(engine, rows, output):
    labeled = [row for row in rows if row["label"] != 2]
    path = output / "rules-input.jsonl"
    write_jsonl(path, ({"id": row["id"], "label": "C2" if row["label"] == BROAD else "C1",
                        "old": {"description": row["before"]}, "new": {"description": row["after"]}}
                       for row in labeled))
    result = subprocess.run([str(engine.resolve()), "--db", str(output / "rules-fixture.sqlite3"),
                             "eval-changes", str(path)], capture_output=True, text=True, check=True)
    response = json.loads(result.stdout)
    if not response.get("ok"):
        raise ValueError("Rust rules evaluation returned an error.")
    _, benign, broader, _ = response["data"]["confusion"]["matrix"]
    return {"pairs": len(labeled), "broader_sent_to_review": sum(broader[2:]),
            "broader": sum(broader), "benign_sent_to_review": sum(benign[2:]),
            "same_or_narrower": sum(benign)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--corpus", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--checkpoint", default=MODEL)
    parser.add_argument("--device", choices=("auto", "cpu", "mps", "cuda"), default="auto")
    parser.add_argument("--precision", choices=("auto", "bf16", "fp16", "fp32"), default="auto")
    parser.add_argument("--batch-size", type=int, default=8)
    parser.add_argument("--accumulation", type=int, default=2)
    parser.add_argument("--max-length", type=int, default=256)
    parser.add_argument("--epochs", type=int, default=3)
    parser.add_argument("--trainable-layers", type=int, choices=range(7), default=0)
    parser.add_argument("--engine", type=Path)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    if min(args.batch_size, args.accumulation, args.epochs) < 1 or not 16 <= args.max_length <= 512:
        parser.error("Batch size, accumulation and epochs must be positive, and max length must be 16–512.")
    if args.precision in ("bf16", "fp16") and args.device in ("cpu", "mps"):
        parser.error("Use fp32 for CPU or MPS.")
    random.seed(SEED)
    torch.manual_seed(SEED)
    device = device_for(args.device)
    if device.type == "cpu":
        torch.set_num_threads(min(6, os.cpu_count() or 1))
    print(f"Training device: {device}", flush=True)
    started = time.monotonic()
    splits = read_splits(args.corpus)
    if args.smoke:
        splits = {name: [row for label in sorted(set(labels(rows))) for row in
                         [item for item in rows if item["label"] == label][:12]]
                  for name, rows in splits.items()}
        args.epochs = 1
    args.output.mkdir(parents=True, exist_ok=True)
    local_checkpoint = Path(args.checkpoint).is_dir()
    load = {"trust_remote_code": False}
    if not local_checkpoint:
        load["revision"] = REVISION
    tokenizer = AutoTokenizer.from_pretrained(args.checkpoint, **load)
    model = AutoModelForSequenceClassification.from_pretrained(args.checkpoint, use_safetensors=True, **load)
    model.classifier.reset_parameters()
    model.config.label2id = {name: index for index, name in enumerate(LABELS)}
    model.config.id2label = dict(enumerate(LABELS))
    model.to(device)
    fit = (fit_transformer(model, tokenizer, splits, device, args) if args.trainable_layers
           else fit_head(model, tokenizer, splits["train"], device, args))
    export = args.output / "checkpoint"
    model.save_pretrained(export, safe_serialization=True)
    tokenizer.save_pretrained(export)
    if args.smoke:
        prior = forward(model, tokenizer, splits["test"][:3], device, args.batch_size, args.max_length)
        reloaded = AutoModelForSequenceClassification.from_pretrained(export, use_safetensors=True).to(device)
        actual = forward(reloaded, tokenizer, splits["test"][:3], device, args.batch_size, args.max_length)
        np.testing.assert_allclose(prior, actual, rtol=1e-5, atol=1e-6)
        del reloaded
    baseline = make_pipeline(TfidfVectorizer(ngram_range=(1, 2), max_features=30000, sublinear_tf=True),
                             LogisticRegression(max_iter=400, class_weight="balanced", random_state=SEED))
    baseline.fit([pair_as_text(row) for row in splits["train"]], labels(splits["train"]))
    report = {
        "base_model": MODEL, "base_revision": REVISION,
        "checkpoint_source": str(args.checkpoint), "device": str(device), "torch": torch.__version__,
        "platform": platform.platform(), "smoke": args.smoke, "fit": fit,
        "arguments": {key: str(value) if isinstance(value, Path) else value for key, value in vars(args).items()},
        "train_pairs": len(splits["train"]), "validation_label_source": "weak", "splits": {},
    }
    dev = splits["validation"]
    neural_threshold = rate_threshold(labels(dev), 1 - forward(
        model, tokenizer, dev, device, args.batch_size, args.max_length,
    )[:, NARROW])
    lexical_threshold = rate_threshold(labels(dev), 1 - baseline.predict_proba([pair_as_text(row) for row in dev])[:, NARROW])
    report["thresholds"] = {"deberta": neural_threshold, "tfidf": lexical_threshold}
    for name in ("validation", "test", "external"):
        rows = splits[name]
        neural = forward(model, tokenizer, rows, device, args.batch_size, args.max_length)
        lexical = baseline.predict_proba([pair_as_text(row) for row in rows])
        report["splits"][name] = {"provenance": dict(Counter(row["label_source"] for row in rows)),
                                  "deberta": evaluate(rows, neural, neural_threshold),
                                  "tfidf": evaluate(rows, lexical, lexical_threshold)}
        write_jsonl(args.output / f"{name}-predictions.jsonl",
                    ({"id": row["id"], "label": row["label"], "deberta": n.tolist(), "tfidf": b.tolist()}
                     for row, n, b in zip(rows, neural, lexical, strict=True)))
    if args.engine:
        report["rust_external"] = rust_baseline(args.engine, splits["external"], args.output)
    if device.type == "cuda":
        report["cuda_peak_allocated_bytes"] = torch.cuda.max_memory_allocated()
    report["elapsed_seconds"] = round(time.monotonic() - started, 1)
    runtime = ["torch", "transformers", "scikit-learn", "numpy", "sentencepiece", "safetensors", "tokenizers", "protobuf"]
    (args.output / "runtime-versions.txt").write_text(
        "".join(f"{name}=={version(name)}\n" for name in runtime), encoding="utf-8",
    )
    (args.output / "metrics.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if not args.smoke:
        with zipfile.ZipFile(args.output / "driftguard-windows-training.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=1) as archive:
            for path in sorted(export.rglob("*")):
                if path.is_file():
                    archive.write(path, path.relative_to(args.output))
            for path in [args.output / "metrics.json", args.output / "runtime-versions.txt",
                         *args.output.glob("*-predictions.jsonl")]:
                archive.write(path, path.name)
            archive.write(args.corpus / "manifest.json", "corpus-manifest.json")
    print(json.dumps(report, indent=2), flush=True)


if __name__ == "__main__":
    main()
