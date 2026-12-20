"""Load run settings from the TOML files in configs/. Standard library only."""

import tomllib
from dataclasses import dataclass
from pathlib import Path

# The project root is three folders up from this file: src/<module>/config.py
PROJECT_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_CONFIG = PROJECT_ROOT / "configs" / "default.toml"


@dataclass
class Config:
    epochs: int
    batch_size: int
    lr: float
    seed: int
    data_dir: str
    model_dir: str


def load_config(path: Path = DEFAULT_CONFIG) -> Config:
    """Read a TOML file and return its settings as a Config."""
    with open(path, "rb") as f:
        values = tomllib.load(f)
    return Config(**values)
