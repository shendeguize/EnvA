#!/usr/bin/env bash
# Verify a built release directory against release-targets.json and SHA256SUMS.
#
# Usage:
#   scripts/verify-release-assets.sh <release-dir> [--allow-missing]
#
# Checks:
#   - every expected asset exists (unless --allow-missing) and no unexpected
#     files exist;
#   - SHA256SUMS has exactly one correct entry per present asset;
#   - executables are non-empty and Windows assets end in .exe.
#
# This is the same check CI runs before publishing; local release rehearsals use
# --allow-missing when a target cannot be built on the host.

set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
  echo "usage: $0 <release-dir> [--allow-missing]" >&2
  exit 2
fi

release_dir="$1"
allow_missing=false
if [[ "${2:-}" == "--allow-missing" ]]; then
  allow_missing=true
elif [[ -n "${2:-}" ]]; then
  echo "unknown option: $2" >&2
  exit 2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
python_bin="$(command -v python3 || command -v python || true)"
if [[ -z "$python_bin" ]]; then
  echo "error: python3 is required for release verification" >&2
  exit 1
fi

"$python_bin" - "$ROOT/release-targets.json" "$release_dir" "$allow_missing" <<'PY'
import hashlib
import json
import pathlib
import sys

manifest_path, release_path, allow_missing = sys.argv[1], sys.argv[2], sys.argv[3] == "true"
targets = json.loads(pathlib.Path(manifest_path).read_text(encoding="utf-8"))["targets"]
expected = {target["asset"]: target for target in targets}
if not expected:
    raise SystemExit("release-targets.json is empty")

release_dir = pathlib.Path(release_path)
if not release_dir.is_dir():
    raise SystemExit(f"release directory not found: {release_dir}")

present = {path.name for path in release_dir.iterdir() if path.is_file()}
missing = sorted(set(expected) - present)
unexpected = sorted(present - set(expected) - {"SHA256SUMS"})
if unexpected:
    raise SystemExit(f"unexpected files in release directory: {unexpected}")
if missing and not allow_missing:
    raise SystemExit(f"release assets are incomplete (missing: {missing})")
if missing:
    print(f"warning: partial release directory (missing: {', '.join(missing)})")

sums_path = release_dir / "SHA256SUMS"
if not sums_path.is_file():
    raise SystemExit("SHA256SUMS is missing; run scripts/generate-checksums.sh first")

entries = {}
for line in sums_path.read_text(encoding="utf-8").splitlines():
    fields = line.split()
    if not fields:
        continue
    if len(fields) != 2 or len(fields[0]) != 64:
        raise SystemExit(f"malformed SHA256SUMS line: {line!r}")
    name = fields[1].lstrip("*")
    if name in entries:
        raise SystemExit(f"duplicate SHA256SUMS entry for {name}")
    entries[name] = fields[0].lower()

for asset in expected:
    path = release_dir / asset
    if not path.is_file():
        continue
    if asset not in entries:
        raise SystemExit(f"SHA256SUMS has no entry for {asset}")
    actual = hashlib.sha256(path.read_bytes()).hexdigest()
    if actual != entries[asset]:
        raise SystemExit(f"checksum mismatch for {asset}")
    if path.stat().st_size == 0:
        raise SystemExit(f"asset is empty: {asset}")
    if asset.endswith(".exe") != (expected[asset]["os"] == "windows"):
        raise SystemExit(f"asset suffix does not match target OS: {asset}")

extra = sorted(set(entries) - set(expected))
if extra:
    raise SystemExit(f"SHA256SUMS has unknown entries: {extra}")

print(f"release assets verified: {len(expected) - len(missing)}/{len(expected)} present, checksums OK")
PY
