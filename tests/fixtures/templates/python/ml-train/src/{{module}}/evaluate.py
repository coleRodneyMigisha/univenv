"""Load a saved checkpoint and print its metrics.

Run with: PYTHONPATH=src python -m {{module}}.evaluate models/<checkpoint>.pt
"""

import sys
from pathlib import Path

import torch
from torch import nn

from {{module}}.data import make_loader
from {{module}}.model import SmallNet


def evaluate(checkpoint: Path) -> float:
    model = SmallNet()
    model.load_state_dict(torch.load(checkpoint, weights_only=True))
    model.eval()

    loss_fn = nn.CrossEntropyLoss()
    loader = make_loader(batch_size=32, shuffle=False)
    total_loss = 0.0
    correct = 0
    with torch.no_grad():
        for x, y in loader:
            out = model(x)
            total_loss += loss_fn(out, y).item() * len(x)
            correct += (out.argmax(dim=1) == y).sum().item()

    n = len(loader.dataset)
    accuracy = correct / n
    print(f"loss {total_loss / n:.4f}  accuracy {accuracy:.3f}")
    return accuracy


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: python -m {{module}}.evaluate <checkpoint.pt>")
    evaluate(Path(sys.argv[1]))
