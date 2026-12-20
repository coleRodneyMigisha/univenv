"""Cross-validation splits. Standard library only, so it is easy to test."""

import random


def kfold_indices(n: int, k: int, seed: int) -> list[tuple[list[int], list[int]]]:
    """Split the row numbers 0..n-1 into k folds.

    Returns one (train_idx, val_idx) pair per fold. The same n, k and seed
    always give the same split. Every row is in exactly one validation fold.
    """
    if not 2 <= k <= n:
        raise ValueError("need 2 <= k <= n")

    idx = list(range(n))
    random.Random(seed).shuffle(idx)
    folds = [idx[i::k] for i in range(k)]

    splits = []
    for i in range(k):
        val = sorted(folds[i])
        train = sorted(j for f in range(k) if f != i for j in folds[f])
        splits.append((train, val))
    return splits
