#!/usr/bin/env bash
# Generate release/SHA256SUMS for the assets described by release-targets.json.
#
# Usage:
#   scripts/generate-checksums.sh <release-dir> [--allow-missing]
#
# The release directory must contain exactly the six assets from the manifest
# unless --allow-missing is passed (used by local release rehearsals where a
# native runner for one target is unavailable). SHA256SUMS is written with bare
# basenames and two spaces so both `shasum -a 256 -c` and `sha256sum -c` accept
# it from the download directory.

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
  echo "error: python3 is required to generate checksums" >&2
  exit 1
fi

"$python_bin" - "$ROOT/release-targets.json" "$release_dir" "$allow_missing" <<'PY'
import hashlib
import json
import pathlib
import sys

manifest_path, release_path, allow_missing = sys.argv[1], sys.argv[2], sys.argv[3] == "true"
targets = json.loads(pathlib.Path(manifest_path).read_text(encoding="utf-8"))["targets"]
expected = sorted(target["asset"] for target in targets)
if len(expected) != len(set(expected)):
    raise SystemExit("release-targets.json contains duplicate asset names")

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
    print(f"warning: generating partial SHA256SUMS (missing: {', '.join(missing)})")

lines = []
for asset in expected:
    path = release_dir / asset
    if not path.is_file():
        continue
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    lines.append(f"{digest}  {asset}")
    print(f"{digest}  {asset}")

(release_dir / "SHA256SUMS").write_text("\n".join(lines) + "\n", encoding="utf-8")
print(f"wrote {release_dir / 'SHA256SUMS'} ({len(lines)} entries)")
PY
