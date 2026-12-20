"""Smoke test: every row is in exactly one validation fold. Standard library only."""

from {{module}}.validation import kfold_indices


def test_every_row_is_validated_once():
    n, k = 23, 5
    folds = kfold_indices(n, k, seed=1)
    assert len(folds) == k

    seen = []
    for train, val in folds:
        assert not set(train) & set(val)  # train and validation do not overlap
        seen.extend(val)
    assert sorted(seen) == list(range(n))
