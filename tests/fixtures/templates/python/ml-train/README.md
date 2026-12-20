# {{name}}

A PyTorch training project. Change settings in `configs/default.toml`, not in the code.

## Folders

- `data/raw/` original data, never edited by hand
- `data/processed/` data after cleaning or feature steps
- `models/` saved checkpoints (`best_<time>.pt`)
- `runs/` one folder per training run with a `log.jsonl` file
- `results/` metrics and plots you want to keep
- `notebooks/` exploration

## Train, then evaluate

    PYTHONPATH=src python -m {{module}}.train
    PYTHONPATH=src python -m {{module}}.evaluate models/<checkpoint>.pt

## Test it

    python -m pytest

Author: {{author}}, {{year}}
