#!/usr/bin/env bash
# Build the Enva release binary for one native target and copy it to
# release/<asset>, where <asset> is the published GitHub release asset name.
#
# Usage:
#   scripts/package-release.sh [triple] [asset]
#
# With no arguments the host triple is packaged. Asset names are resolved from
# release-targets.json so the release workflow, installers, npm packages and
# self-updater all agree on one manifest; the second argument is an escape hatch
# for environments without python, and must match the manifest.
#
# The target must already be installed (rustup target add <triple>); this script
# only builds. Cross-compilation is intentionally out of scope: each release
# target is built on its own native runner.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

triple="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
asset="${2:-}"

if [[ -z "$triple" ]]; then
  echo "error: could not determine the host target triple" >&2
  exit 1
fi

manifest="$ROOT/release-targets.json"
if [[ ! -f "$manifest" ]]; then
  echo "error: release target manifest is missing: $manifest" >&2
  exit 1
fi

if [[ -z "$asset" ]]; then
  python_bin="$(command -v python3 || command -v python || true)"
  if [[ -z "$python_bin" ]]; then
    echo "error: python3 is required to resolve $triple; pass the asset name as the second argument" >&2
    exit 1
  fi
  asset="$("$python_bin" - "$manifest" "$triple" <<'PY'
import json
import sys

manifest_path, triple = sys.argv[1], sys.argv[2]
targets = json.load(open(manifest_path, encoding="utf-8"))["targets"]
for target in targets:
    if target["triple"] == triple:
        print(target["asset"])
        break
else:
    known = ", ".join(target["triple"] for target in targets)
    raise SystemExit(f"error: {triple} is not a release target (known: {known})")
PY
)"
fi

windows_target=false
case "$triple" in
  *-pc-windows-msvc) windows_target=true ;;
esac

case "$asset" in
  *.exe) asset_exe=true ;;
  *) asset_exe=false ;;
esac

if [[ "$windows_target" != "$asset_exe" ]]; then
  echo "error: asset '$asset' does not match Windows target '$triple'" >&2
  exit 1
fi

echo "Building enva for $triple ..."
cargo build --release --locked --target "$triple" -p enva

binary="target/$triple/release/enva"
if $windows_target; then
  binary="$binary.exe"
fi

if [[ ! -f "$binary" ]]; then
  echo "error: expected build output is missing: $binary" >&2
  exit 1
fi

mkdir -p "$ROOT/release"
cp "$binary" "$ROOT/release/$asset"
if ! $windows_target; then
  chmod +x "$ROOT/release/$asset"
fi

echo "Packaged release/$asset"
