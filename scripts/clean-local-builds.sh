#!/usr/bin/env bash
# Remove local Rust build output and packaged release artifacts.
# Installed binaries, vault data, and Cargo's shared registry are untouched.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ ! -f Cargo.toml || ! -d .git ]]; then
  echo "error: run this from an Enva checkout (Cargo.toml and .git required)" >&2
  exit 1
fi

DRY_RUN=false
case "${1:-}" in
  --dry-run) DRY_RUN=true ;;
  -h|--help)
    cat <<'USAGE'
Usage: scripts/clean-local-builds.sh [--dry-run]

Removes the repository-local `target/`, `release/`, and `fuzz/target/`
directories.
Release assets are built by GitHub Actions; local build output is disposable.
Installed Enva binaries, ~/.enva data, and the shared Cargo registry are kept.
USAGE
    exit 0
    ;;
  "")
    ;;
  *)
    echo "error: unknown option: $1 (try --help)" >&2
    exit 2
    ;;
esac

size_kb() {
  local total=0 path size
  for path in "$@"; do
    if [[ -e "$path" ]]; then
      size=$(du -sk "$path" | awk '{print $1}')
      total=$((total + size))
    fi
  done
  printf '%s' "$total"
}

before_kb=$(size_kb target release fuzz/target)
echo "Enva checkout: $REPO_ROOT"
echo "Local build output: $((before_kb / 1024)) MiB"

for path in target release fuzz/target; do
  if [[ -e "$path" ]]; then
    if [[ "$DRY_RUN" == true ]]; then
      echo "would remove: $path"
    else
      rm -rf -- "$path"
      echo "removed: $path"
    fi
  fi
done

after_kb=$(size_kb target release fuzz/target)
echo "Remaining local build output: $((after_kb / 1024)) MiB"
if [[ "$DRY_RUN" == true ]]; then
  echo "Dry run only; no files were removed."
fi
