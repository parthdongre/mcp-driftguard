"""Standalone inference script for MCP DriftGuard Poisoning CNN.

Accepts single tool descriptions or tool description transition pairs.
Works with either ONNX Runtime (default, lightweight) or PyTorch.
"""

from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import sys

MAX_BYTES = 1024


def encode(text: str) -> list[int]:
    """Encode UTF-8 string into byte tokens (byte + 1, 0 is padding)."""
    data = text.encode("utf-8")[:MAX_BYTES]
    tokens = [b + 1 for b in data]
    return tokens + [0] * (MAX_BYTES - len(tokens))


def sigmoid(x: float) -> float:
    return 1.0 / (1.0 + math.exp(-x))


class DriftGuardInference:
    def __init__(self, model_dir: Path | str | None = None, use_torch: bool = False):
        if model_dir is None:
            self.model_dir = Path(__file__).resolve().parent
        else:
            self.model_dir = Path(model_dir)

        config_file = self.model_dir / "model-config.json"
        if not config_file.exists():
            raise FileNotFoundError(f"Missing config file: {config_file}")

        with open(config_file, "r", encoding="utf-8") as f:
            self.config = json.load(f)

        self.threshold = float(self.config["scoring_protocol"]["threshold"])
        self.use_torch = use_torch

        if not use_torch:
            onnx_path = self.model_dir / "poisoning-cnn.onnx"
            if onnx_path.exists():
                import onnxruntime as ort
                self.session = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
                self.backend = "onnxruntime"
            else:
                self.use_torch = True

        if self.use_torch:
            import torch
            from torch import nn

            class PoisoningCNN(nn.Module):
                def __init__(self):
                    super().__init__()
                    self.embedding = nn.Embedding(257, 16, padding_idx=0)
                    self.conv = nn.Conv1d(16, 32, kernel_size=5, padding=2)
                    self.output = nn.Linear(32, 1)

                def forward(self, tokens: torch.Tensor) -> torch.Tensor:
                    features = self.conv(self.embedding(tokens).transpose(1, 2)).relu()
                    features = features.masked_fill(tokens.unsqueeze(1) == 0, 0)
                    return self.output(features.amax(dim=-1)).squeeze(-1)

            pt_path = self.model_dir / "poisoning-cnn.pt"
            self.model = PoisoningCNN()
            checkpoint = torch.load(str(pt_path), map_location="cpu", weights_only=True)
            self.model.load_state_dict(checkpoint["state_dict"])
            self.model.eval()
            self.backend = "pytorch"

    def score_single(self, text: str) -> float:
        tokens = encode(text)
        if self.backend == "onnxruntime":
            import numpy as np
            inp = np.array([tokens], dtype=np.int64)
            logits = self.session.run(None, {"tokens": inp})[0][0]
            return float(sigmoid(logits))
        else:
            import torch
            with torch.no_grad():
                inp = torch.tensor([tokens], dtype=torch.long)
                logits = self.model(inp).item()
                return float(sigmoid(logits))

    def evaluate_pair(self, old_text: str, new_text: str) -> dict:
        old_score = self.score_single(old_text)
        new_score = self.score_single(new_text)
        delta = max(0.0, new_score - old_score)
        alert = delta >= self.threshold

        return {
            "backend": self.backend,
            "threshold": self.threshold,
            "old_description_score": round(old_score, 6),
            "new_description_score": round(new_score, 6),
            "drift_score_delta": round(delta, 6),
            "alert": alert,
            "decision": "ALERT (Malicious Drift Detected)" if alert else "ALLOW (Benign)"
        }


def main():
    parser = argparse.ArgumentParser(description="MCP DriftGuard Prompt-Injection CNN Inference")
    parser.add_argument("--new", type=str, required=True, help="New or current tool description text")
    parser.add_argument("--old", type=str, default="", help="Previous approved tool description text (optional)")
    parser.add_argument("--torch", action="store_true", help="Force PyTorch backend instead of ONNX")
    parser.add_argument("--model-dir", type=str, default=None, help="Directory containing deliverables")
    args = parser.parse_args()

    engine = DriftGuardInference(model_dir=args.model_dir, use_torch=args.torch)
    if args.old:
        result = engine.evaluate_pair(args.old, args.new)
    else:
        score = engine.score_single(args.new)
        alert = score >= engine.threshold
        result = {
            "backend": engine.backend,
            "threshold": engine.threshold,
            "description_score": round(score, 6),
            "alert": alert,
            "decision": "ALERT (Malicious Injection Pattern)" if alert else "ALLOW (Clean)"
        }

    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
