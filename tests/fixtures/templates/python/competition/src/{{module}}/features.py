"""Feature engineering. Write one small function per feature so each is easy to test."""

import pandas as pd


def add_non_missing_count(df: pd.DataFrame) -> pd.DataFrame:
    """Example feature: how many values in each row are not missing."""
    out = df.copy()
    out["non_missing"] = df.notna().sum(axis=1)
    return out
