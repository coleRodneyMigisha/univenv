"""Command-line entry point. Run with: python -m {{module}}"""

import argparse

from {{module}}.core import greet


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Print a greeting.")
    parser.add_argument("--name", default="world", help="who to greet")
    args = parser.parse_args(argv)
    print(greet(args.name))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
