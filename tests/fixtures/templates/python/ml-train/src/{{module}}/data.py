"""Data loading. The dataset here is a placeholder: replace it with your own."""

import torch
from torch.utils.data import DataLoader, Dataset


class ExampleDataset(Dataset):
    """Random inputs and labels. Swap this for your real data."""

    def __init__(self, size: int = 100):
        g = torch.Generator().manual_seed(0)
        self.x = torch.randn(size, 4, generator=g)
        self.y = torch.randint(0, 2, (size,), generator=g)

    def __len__(self) -> int:
        return len(self.x)

    def __getitem__(self, i: int):
        return self.x[i], self.y[i]


def make_loader(batch_size: int, shuffle: bool = True) -> DataLoader:
    """Wrap the dataset in a DataLoader."""
    return DataLoader(ExampleDataset(), batch_size=batch_size, shuffle=shuffle)
