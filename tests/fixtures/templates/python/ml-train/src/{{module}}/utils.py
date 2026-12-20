"""Small helpers that do not depend on any one model.

Standard library only at import time, so tests can use this file without torch.
"""

import random
from datetime import datetime


def set_seed(seed: int) -> None:
    """Make runs repeatable. Also seeds numpy and torch if they are installed."""
    random.seed(seed)
    try:
        import numpy as np

        np.random.seed(seed)
    except ImportError:
        pass
    try:
        import torch

        torch.manual_seed(seed)
    except ImportError:
        pass


def timestamp() -> str:
    """Return the current time as a sortable string, e.g. 20271231-235959."""
    return datetime.now().strftime("%Y%m%d-%H%M%S")
