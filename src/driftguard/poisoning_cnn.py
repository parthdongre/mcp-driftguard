"""Compact byte-level classifier for suspicious MCP description text."""

from __future__ import annotations

import torch
from torch import nn

MAX_BYTES = 1024


def encode(description: str) -> torch.Tensor:
    # Zero is reserved for padding. UTF-8 retains format controls in the text.
    data = description.encode("utf-8")[:MAX_BYTES]
    tokens = [byte + 1 for byte in data]
    return torch.tensor(tokens + [0] * (MAX_BYTES - len(tokens)), dtype=torch.long)


class PoisoningCNN(nn.Module):
    def __init__(self) -> None:
        super().__init__()
        self.embedding = nn.Embedding(257, 16, padding_idx=0)
        self.conv = nn.Conv1d(16, 32, kernel_size=5, padding=2)
        self.output = nn.Linear(32, 1)

    def forward(self, tokens: torch.Tensor) -> torch.Tensor:
        features = self.conv(self.embedding(tokens).transpose(1, 2)).relu()
        features = features.masked_fill(tokens.unsqueeze(1) == 0, 0)
        return self.output(features.amax(dim=-1)).squeeze(-1)
