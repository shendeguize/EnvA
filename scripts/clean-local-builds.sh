#!/usr/bin/env bash
# Remove local Rust build output and packaged release artifacts.
# Installed binaries and vault data are untouched. Cargo/npm caches are removed
# only when their --include-* flags are passed.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

if [[ ! -f Cargo.toml || ! -d .git ]]; then
  echo "error: run this from an Enva checkout (Cargo.toml and .git required)" >&2
  exit 1
fi

DRY_RUN=false
CLEAN_TMP=false
CLEAN_CARGO_SRC=false
CLEAN_CARGO_CACHE=false
CLEAN_CARGO_INDEX=false
CLEAN_NPM_CACHE=false
FORCE=false
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=true ;;
    --force) FORCE=true ;;
    --include-tmp) CLEAN_TMP=true ;;
    --include-cargo-src) CLEAN_CARGO_SRC=true ;;
    --include-cargo-cache) CLEAN_CARGO_CACHE=true ;;
    --include-cargo-index) CLEAN_CARGO_INDEX=true ;;
    --include-npm-cache) CLEAN_NPM_CACHE=true ;;
    -h|--help)
      cat <<'USAGE'
Usage: scripts/clean-local-builds.sh [--dry-run] [--force] [--include-tmp] [--include-cargo-src] [--include-cargo-cache] [--include-cargo-index] [--include-npm-cache]

Removes the repository-local `target/`, `release/`, and `fuzz/target/`
directories. With --include-tmp, also removes this repo's Headless Chrome and
temporary test artifacts under /tmp. With --include-cargo-src, removes Cargo's
extracted registry sources (`~/.cargo/registry/src`); with --include-cargo-cache,
removes the crate archive cache; with --include-cargo-index, removes the registry
index. With --include-npm-cache, removes npm's content-addressable cache.
--force bypasses the active Cargo/Rust build check for the Cargo flags.
USAGE
      exit 0
      ;;
    *)
      echo "error: unknown option: $arg (try --help)" >&2
      exit 2
      ;;
  esac
done


FREED_KB=0

remove_path() {
  local path="$1"
  local before_kb=0
  if [[ -e "$path" ]]; then
    before_kb=$(size_kb "$path")
  fi
  if rm -rf -- "$path"; then
    echo "removed: $path"
    FREED_KB=$((FREED_KB + before_kb))
  else
    echo "warning: could not fully remove $path (files may be in use)" >&2
  fi
}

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
      remove_path "$path"
    fi
  fi
done

after_kb=$(size_kb target release fuzz/target)
echo "Remaining local build output: $((after_kb / 1024)) MiB"
if [[ "$CLEAN_CARGO_SRC" == true ]]; then
  cargo_src="${CARGO_HOME:-$HOME/.cargo}/registry/src"
  if [[ -d "$cargo_src" ]]; then
    cargo_active=false
    if [[ "$FORCE" == true ]]; then
      cargo_active=false
    elif command -v pgrep >/dev/null 2>&1; then
      if pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; then
        cargo_active=true
      fi
    fi
    if [[ "$cargo_active" == true ]]; then
      echo "skip: Cargo/Rust build is running; not removing $cargo_src" >&2
    elif [[ "$DRY_RUN" == true ]]; then
      echo "would remove: $cargo_src"
    else
      remove_path "$cargo_src"
    fi
  fi
fi
if [[ "$CLEAN_CARGO_CACHE" == true ]]; then
  cargo_cache="${CARGO_HOME:-$HOME/.cargo}/registry/cache"
  if [[ -d "$cargo_cache" ]]; then
    cargo_active=false
    if [[ "$FORCE" != true ]] && command -v pgrep >/dev/null 2>&1; then
      if pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; then
        cargo_active=true
      fi
    fi
    if [[ "$cargo_active" == true ]]; then
      echo "skip: Cargo/Rust build is running; not removing $cargo_cache" >&2
    elif [[ "$DRY_RUN" == true ]]; then
      echo "would remove: $cargo_cache"
    else
      remove_path "$cargo_cache"
    fi
  fi
fi

if [[ "$CLEAN_CARGO_INDEX" == true ]]; then
  cargo_index="${CARGO_HOME:-$HOME/.cargo}/registry/index"
  if [[ -d "$cargo_index" ]]; then
    cargo_active=false
    if [[ "$FORCE" != true ]] && command -v pgrep >/dev/null 2>&1; then
      if pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; then
        cargo_active=true
      fi
    fi
    if [[ "$cargo_active" == true ]]; then
      echo "skip: Cargo/Rust build is running; not removing $cargo_index" >&2
    elif [[ "$DRY_RUN" == true ]]; then
      echo "would remove: $cargo_index"
    else
      remove_path "$cargo_index"
    fi
  fi
fi

if [[ "$CLEAN_NPM_CACHE" == true ]]; then
  npm_cache="${NPM_CONFIG_CACHE:-$HOME/.npm}/_cacache"
  if [[ -d "$npm_cache" ]]; then
    npm_active=false
    if [[ "$FORCE" != true ]] && command -v pgrep >/dev/null 2>&1 && \
      pgrep -f 'npm-cli\.js' >/dev/null 2>&1; then
      npm_active=true
    fi
    if [[ "$npm_active" == true ]]; then
      echo "skip: npm is running; not removing $npm_cache" >&2
    elif [[ "$DRY_RUN" == true ]]; then
      echo "would remove: $npm_cache"
    else
      remove_path "$npm_cache"
    fi
  fi
fi
if [[ "$CLEAN_TMP" == true ]]; then
  shopt -s nullglob
  for path in /tmp/enva-round* /tmp/enva-chrome-profile* /tmp/enva-chrome*.log \
    /tmp/enva-chrome*.pid /tmp/enva-tests-*.log; do
    [[ -e "$path" ]] || continue
    if [[ "$FORCE" != true && "$path" == /tmp/enva-chrome-profile* ]] && \
      command -v pgrep >/dev/null 2>&1 && \
      pgrep -f "user-data-dir=$path" >/dev/null 2>&1; then
      echo "skip: Chrome is using $path" >&2
      continue
    fi
    if [[ "$DRY_RUN" == true ]]; then
      echo "would remove: $path"
    else
      remove_path "$path"
    fi
  done
fi
if [[ "$DRY_RUN" != true && "$FREED_KB" -gt 0 ]]; then
  echo "Reclaimed: $((FREED_KB / 1024)) MiB"
fi
if [[ "$DRY_RUN" == true ]]; then
  echo "Dry run only; no files were removed."
fi
