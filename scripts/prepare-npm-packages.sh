#!/usr/bin/env bash
# Assemble the npm package tree for a release.
#
# Usage:
#   scripts/prepare-npm-packages.sh <version> <release-directory> <output-directory>
#
# The platform package list is derived from release-targets.json (the single
# release manifest), so adding or removing a target automatically adds or
# removes its npm package instead of relying on a hardcoded list. The release
# directory must contain the six published assets; the output directory is
# created from scratch.

set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "usage: $0 <version> <release-directory> <output-directory>" >&2
  exit 2
fi

version="${1#v}"
release_dir="$2"
output_dir="$3"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT VERSION="$version" RELEASE_DIR="$release_dir" OUTPUT_DIR="$output_dir"
# Optional owner/name override so fork releases publish metadata that matches
# the repository npm's trusted publisher is configured for.
export ENVA_NPM_REPOSITORY="${ENVA_NPM_REPOSITORY:-}"

if [[ ! -f "$ROOT/release-targets.json" ]]; then
  echo "error: release target manifest is missing: $ROOT/release-targets.json" >&2
  exit 1
fi

python3 <<'PY'
import json
import os
import pathlib
import shutil
import stat
import sys

root = pathlib.Path(os.environ["ROOT"])
version = os.environ["VERSION"]
release_dir = pathlib.Path(os.environ["RELEASE_DIR"])
output_dir = pathlib.Path(os.environ["OUTPUT_DIR"])
repository = os.environ.get("ENVA_NPM_REPOSITORY", "").strip()

# Node's process.platform / process.arch values for each manifest platform.
node_platforms = {
    ("linux", "x86_64"): ("linux", "x64"),
    ("linux", "aarch64"): ("linux", "arm64"),
    ("macos", "x86_64"): ("darwin", "x64"),
    ("macos", "aarch64"): ("darwin", "arm64"),
    ("windows", "x86_64"): ("win32", "x64"),
    ("windows", "aarch64"): ("win32", "arm64"),
}

targets = json.loads((root / "release-targets.json").read_text(encoding="utf-8"))["targets"]
if len(targets) != 6:
    raise SystemExit(f"release-targets.json must contain 6 targets, found {len(targets)}")
assets = [target["asset"] for target in targets]
if len(set(assets)) != len(assets):
    raise SystemExit("release-targets.json contains duplicate asset names")

if output_dir.exists():
    shutil.rmtree(output_dir)
output_dir.mkdir(parents=True)

# Main package: JS shim that resolves the platform package for the host.
main_source = root / "npm" / "enva"
main_destination = output_dir / "enva"
(main_destination / "bin").mkdir(parents=True)
shutil.copyfile(main_source / "package.json", main_destination / "package.json")
shutil.copyfile(main_source / "bin" / "enva.js", main_destination / "bin" / "enva.js")
for extra in ("README.md", "LICENSE"):
    source_file = main_source / extra
    if not source_file.is_file() and extra == "LICENSE":
        source_file = root / extra
    if not source_file.is_file():
        raise SystemExit(f"missing npm package file: {source_file}")
    shutil.copyfile(source_file, main_destination / extra)

main_package = json.loads((main_destination / "package.json").read_text(encoding="utf-8"))
if repository:
    main_package["repository"] = {
        "type": "git",
        "url": f"https://github.com/{repository}.git",
    }
expected_dependencies = {}

for target in targets:
    key = (target["os"], target["arch"])
    if key not in node_platforms:
        raise SystemExit(f"no npm mapping for {target['os']}/{target['arch']}")
    node_platform, node_arch = node_platforms[key]
    package_name = f"enva-{node_platform}-{node_arch}"

    source = root / "npm" / package_name
    if not (source / "package.json").is_file():
        raise SystemExit(f"missing npm platform package directory: {source}")

    asset = release_dir / target["asset"]
    if not asset.is_file():
        raise SystemExit(f"missing release asset: {asset}")

    destination = output_dir / package_name
    (destination / "bin").mkdir(parents=True)
    shutil.copyfile(source / "package.json", destination / "package.json")
    license_file = root / "LICENSE"
    if not license_file.is_file():
        raise SystemExit(f"missing license file: {license_file}")
    shutil.copyfile(license_file, destination / "LICENSE")
    shutil.copyfile(main_source / "README.md", destination / "README.md")

    package = json.loads((destination / "package.json").read_text(encoding="utf-8"))
    if repository:
        package["repository"] = {
            "type": "git",
            "url": f"https://github.com/{repository}.git",
        }
    if package.get("version") != version:
        raise SystemExit(
            f"{destination}/package.json has version {package.get('version')}, expected {version}"
        )
    if package.get("os") != [node_platform] or package.get("cpu") != [node_arch]:
        raise SystemExit(f"{destination}/package.json has unexpected os/cpu selectors")

    binary_name = "enva.exe" if target["os"] == "windows" else "enva"
    binary = destination / "bin" / binary_name
    shutil.copyfile(asset, binary)
    if binary_name == "enva":
        binary.chmod(binary.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

    if repository:
        (destination / "package.json").write_text(
            json.dumps(package, indent=2) + "\n", encoding="utf-8"
        )
    expected_dependencies[package["name"]] = version

if main_package.get("version") != version:
    raise SystemExit(f"npm/enva/package.json has version {main_package.get('version')}, expected {version}")

declared = main_package.get("optionalDependencies", {})
if declared != expected_dependencies:
    missing = sorted(set(expected_dependencies) - set(declared))
    extra = sorted(set(declared) - set(expected_dependencies))
    raise SystemExit(
        f"npm/enva optionalDependencies are out of sync with release-targets.json "
        f"(missing: {missing}, extra: {extra})"
    )

if repository:
    (main_destination / "package.json").write_text(
        json.dumps(main_package, indent=2) + "\n", encoding="utf-8"
    )
print(f"Prepared {len(targets)} platform packages plus the main package in {output_dir}")
PY
