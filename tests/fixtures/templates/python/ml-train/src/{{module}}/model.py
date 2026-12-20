"""Model definition. The network here is a small example: replace it with yours."""

import torch
from torch import nn


class SmallNet(nn.Module):
    """A tiny two-class classifier for 4 input numbers."""

    def __init__(self, n_in: int = 4, n_hidden: int = 16, n_out: int = 2):
        super().__init__()
        self.net = nn.Sequential(
            nn.Linear(n_in, n_hidden),
            nn.ReLU(),
            nn.Linear(n_hidden, n_out),
        )

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        return self.net(x)
