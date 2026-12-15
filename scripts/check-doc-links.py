#!/usr/bin/env python3
"""Fail when a Markdown file references a missing local file."""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FILES = [ROOT / "README.md", ROOT / "SECURITY.md", ROOT / "CONTRIBUTING.md", ROOT / "CHANGELOG.md"]
FILES += sorted((ROOT / "docs").glob("*.md"))
SITE_FILES = sorted((ROOT / "site").glob("*.html"))

LINK = re.compile(r"\[[^\]]+\]\(([^)]+)\)")
LOCAL_REF = re.compile(r'(?:href|src)="([^"]+)"')

def main() -> int:
    broken = []
    for source in FILES:
        if not source.is_file():
            continue
        for match in LINK.finditer(source.read_text(encoding="utf-8")):
            target = match.group(1).split("#", 1)[0].strip().strip("<>")
            if not target or target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            resolved = (source.parent / target).resolve()
            if not resolved.exists():
                broken.append((source.relative_to(ROOT), target))
    for source, target in broken:
        print(f"{source}: broken local link: {target}", file=sys.stderr)
    if broken:
        return 1

    broken = []
    for source in SITE_FILES:
        for match in LOCAL_REF.finditer(source.read_text(encoding="utf-8")):
            target = match.group(1).split("#", 1)[0].split("?", 1)[0].strip()
            if not target or target.startswith(("http://", "https://", "mailto:", "#", "data:", "/")):
                continue
            resolved = (source.parent / target).resolve()
            if not resolved.exists():
                broken.append((source.relative_to(ROOT), target))
    for source, target in broken:
        print(f"{source}: broken local asset: {target}", file=sys.stderr)
    if broken:
        return 1
    print(f"doc links ok ({len(FILES)} files); site refs ok ({len(SITE_FILES)} files)")
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
