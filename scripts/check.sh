#!/usr/bin/env bash
# Run every check (unit tests + the integration checks in tests/) with the fixtures they need.
# Usage: scripts/check.sh [cargo test arguments, e.g. --test check_night3]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FX="$ROOT/tests/fixtures"
command -v uv >/dev/null || { echo "uv is not on your PATH"; exit 2; }
[ -x "$HOME/univenv/pnpm/pnpm" ] || { echo "pnpm is missing: run 'univenv --lang javascript new' once online, or see README"; exit 2; }
export UNIVENV_PNPM="$HOME/univenv/pnpm/pnpm"
export UNIVENV_CS="$HOME/univenv/coursier/cs"
export UNIVENV_CHECK_WHEELS="$FX/wheels"
export UNIVENV_CHECK_NPM="$FX/npm"
export UNIVENV_CHECK_TEMPLATES="$FX/templates"
# The checks hard-link this cache into a throwaway home, so it must be on the same disk as TMPDIR.
export UNIVENV_CHECK_COURSIER_CACHE="$HOME/univenv/coursier-cache"
export TMPDIR="$ROOT/target/univenv-check-tmp"
mkdir -p "$TMPDIR"
cd "$ROOT"
cargo test "$@"
