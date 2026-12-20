"""Training loop: set the seed, train, keep the best checkpoint, log to runs/.

Run with: PYTHONPATH=src python -m {{module}}.train
"""

import json
from pathlib import Path

import torch
from torch import nn

from {{module}}.config import load_config
from {{module}}.data import make_loader
from {{module}}.model import SmallNet
from {{module}}.utils import set_seed, timestamp


def train() -> Path:
    cfg = load_config()
    set_seed(cfg.seed)

    model = SmallNet()
    optimizer = torch.optim.Adam(model.parameters(), lr=cfg.lr)
    loss_fn = nn.CrossEntropyLoss()
    loader = make_loader(cfg.batch_size)

    run_id = timestamp()
    run_dir = Path("runs") / run_id
    run_dir.mkdir(parents=True, exist_ok=True)
    model_dir = Path(cfg.model_dir)
    model_dir.mkdir(parents=True, exist_ok=True)
    best_path = model_dir / f"best_{run_id}.pt"
    best_loss = float("inf")

    for epoch in range(cfg.epochs):
        total = 0.0
        for x, y in loader:
            optimizer.zero_grad()
            loss = loss_fn(model(x), y)
            loss.backward()
            optimizer.step()
            total += loss.item() * len(x)
        epoch_loss = total / len(loader.dataset)
        print(f"epoch {epoch + 1}/{cfg.epochs}  loss {epoch_loss:.4f}")

        # One line per epoch in the run's log file.
        with open(run_dir / "log.jsonl", "a") as f:
            f.write(json.dumps({"epoch": epoch + 1, "loss": epoch_loss}) + "\n")

        # Keep only the checkpoint with the lowest loss so far.
        if epoch_loss < best_loss:
            best_loss = epoch_loss
            torch.save(model.state_dict(), best_path)

    print(f"best checkpoint: {best_path}")
    return best_path


if __name__ == "__main__":
    train()
