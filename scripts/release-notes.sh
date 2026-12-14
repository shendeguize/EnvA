#!/usr/bin/env bash
# Extract the GitHub Release body for a tag from CHANGELOG.md.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <tag>" >&2
  exit 2
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

TAG="$1"
VERSION="${TAG#v}"

python3 - "$VERSION" "$TAG" <<'PY'
import re
import sys
from pathlib import Path

version, tag = sys.argv[1], sys.argv[2]
changelog = Path("CHANGELOG.md").read_text()
pattern = re.compile(
    rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)",
    re.MULTILINE | re.DOTALL,
)
match = pattern.search(changelog)
if not match:
    raise SystemExit(f"CHANGELOG.md has no section for {version}")
body = match.group(1).strip()
if not body:
    raise SystemExit(f"CHANGELOG.md section for {version} is empty")
print(f"# Enva {tag}\n")
print(body)
PY
