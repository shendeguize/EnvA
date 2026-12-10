#!/usr/bin/env bash
# Verify every release version surface agrees with the tag being released.
#
# Usage: scripts/check-release-version.sh <tag>
#
# Checks Cargo.toml, CHANGELOG.md, the 6 target release manifest, and the npm
# platform packages (main package plus one package per release target).

set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <tag>" >&2
  exit 2
fi

tag="${1#v}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT EXPECTED_VERSION="$tag"

python3 <<'PY'
import json
import os
import pathlib
import re

root = pathlib.Path(os.environ["ROOT"])
expected = os.environ["EXPECTED_VERSION"]

manifest = (root / "Cargo.toml").read_text()
match = re.search(r'(?m)^version = "([^"]+)"$', manifest)
if not match or match.group(1) != expected:
    raise SystemExit(
        f"Cargo.toml version is {match.group(1) if match else 'missing'}, expected {expected}"
    )

changelog = (root / "CHANGELOG.md").read_text()
if f"## [{expected}]" not in changelog:
    raise SystemExit(f"CHANGELOG.md has no entry for {expected}")

# Node's process.platform / process.arch values for each manifest platform.
node_platforms = {
    ("linux", "x86_64"): ("linux", "x64"),
    ("linux", "aarch64"): ("linux", "arm64"),
    ("macos", "x86_64"): ("darwin", "x64"),
    ("macos", "aarch64"): ("darwin", "arm64"),
    ("windows", "x86_64"): ("win32", "x64"),
    ("windows", "aarch64"): ("win32", "arm64"),
}

target_manifest_path = root / "release-targets.json"
if not target_manifest_path.is_file():
    raise SystemExit("release-targets.json is missing")
targets = json.loads(target_manifest_path.read_text())["targets"]
if len(targets) != 6:
    raise SystemExit(f"release-targets.json must contain 6 targets, found {len(targets)}")

platform_package_names = {}
for target in targets:
    pair = (target["os"], target["arch"])
    if pair not in node_platforms:
        raise SystemExit(f"release-targets.json has no npm mapping for {pair[0]}/{pair[1]}")
    node_platform, node_arch = node_platforms[pair]
    package_name = f"enva-{node_platform}-{node_arch}"
    package_path = root / "npm" / package_name / "package.json"
    if not package_path.is_file():
        raise SystemExit(f"missing npm platform package: {package_path}")
    package = json.loads(package_path.read_text())
    if package.get("version") != expected:
        raise SystemExit(f"{package_path} version is {package.get('version')}, expected {expected}")
    platform_package_names[package["name"]] = expected

main_path = root / "npm" / "enva" / "package.json"
main_package = json.loads(main_path.read_text())
if main_package.get("version") != expected:
    raise SystemExit(f"{main_path} version is {main_package.get('version')}, expected {expected}")
declared = main_package.get("optionalDependencies", {})
if declared != platform_package_names:
    missing = sorted(set(platform_package_names) - set(declared))
    extra = sorted(set(declared) - set(platform_package_names))
    raise SystemExit(
        f"{main_path} optionalDependencies are out of sync with release-targets.json "
        f"(missing: {missing}, extra: {extra})"
    )

print(f"Release version check passed: v{expected} ({len(targets)} targets, {len(platform_package_names)} npm platform packages)")
PY
