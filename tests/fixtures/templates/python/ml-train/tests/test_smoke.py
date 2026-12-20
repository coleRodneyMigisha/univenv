"""Smoke test: the default config loads and timestamps look right.

This file does not import torch, so it runs in a venv that only has pytest.
"""

import re

from {{module}}.config import load_config
from {{module}}.utils import timestamp


def test_config_and_timestamp():
    cfg = load_config()
    assert cfg.epochs > 0
    assert cfg.batch_size > 0
    assert re.fullmatch(r"\d{8}-\d{6}", timestamp())
