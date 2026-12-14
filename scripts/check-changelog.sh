#!/usr/bin/env bash
# Reject duplicate change-type headings inside one CHANGELOG version section.
set -euo pipefail

CHANGELOG="${1:-CHANGELOG.md}"
if [[ ! -f "$CHANGELOG" ]]; then
  echo "error: changelog not found: $CHANGELOG" >&2
  exit 1
fi

awk '
  /^## / {
    section = $0
    delete seen_version
    delete heading
    next
  }
  /^### / {
    if ($0 in heading) {
      printf "duplicate heading %s in %s\n", $0, section > "/dev/stderr"
      failed = 1
    }
    heading[$0] = 1
  }
  END {
    if (failed) exit 1
    print "CHANGELOG headings are unique per version"
  }
' "$CHANGELOG"
