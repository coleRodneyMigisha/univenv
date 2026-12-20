"""Write predictions to a timestamped CSV in submissions/. Standard library only.

Example:
    rows = [{"id": 1, "target": 0.4}, {"id": 2, "target": 0.9}]
    write_submission(rows, columns=["id", "target"])
    # the column names must match SampleSubmission.csv
"""

import csv
from datetime import datetime
from pathlib import Path

SUBMISSIONS_DIR = Path(__file__).resolve().parents[2] / "submissions"


def write_submission(rows: list[dict], columns: list[str], out_dir: Path = SUBMISSIONS_DIR) -> Path:
    """Write rows to submissions/submission_<time>.csv and return the path."""
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    path = out_dir / f"submission_{stamp}.csv"
    with open(path, "w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=columns)
        writer.writeheader()
        writer.writerows(rows)
    return path
