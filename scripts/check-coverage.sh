#!/usr/bin/env bash
# Enforce the line-coverage floors in .coverage-thresholds.
#
# Runs cargo llvm-cov exactly once (writing target/coverage/lcov.info) and parses
# LF/LH records from the lcov report: global coverage across the workspace and
# enva-core coverage for the per-crate floor. Running llvm-cov once instead of
# once per report keeps CI time and instrumentation noise down.
#
# Usage:
#   ./scripts/check-coverage.sh             # enforce the committed floors
#   ./scripts/check-coverage.sh --baseline  # rewrite the floors from this run
#
# The threshold file is never edited by the enforcing path.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

threshold_file="${COVERAGE_THRESHOLDS_FILE:-$ROOT/.coverage-thresholds}"
output_dir="${COVERAGE_OUTPUT_DIR:-$ROOT/target/coverage}"
baseline=false
if [[ "${1:-}" == "--baseline" ]]; then
  baseline=true
fi

mkdir -p "$output_dir"
lcov_path="$output_dir/lcov.info"

echo "Running cargo llvm-cov (single run, lcov output)..."
cargo llvm-cov --workspace --all-targets --lcov --output-path "$lcov_path"

python3 - "$lcov_path" "$threshold_file" "$output_dir" "$baseline" <<'PY'
import pathlib
import sys

lcov_path = pathlib.Path(sys.argv[1])
threshold_path = pathlib.Path(sys.argv[2])
output_dir = pathlib.Path(sys.argv[3])
baseline = sys.argv[4] == "true"

if not lcov_path.is_file():
    raise SystemExit(f"lcov report is missing: {lcov_path}")

records = []
source = None
line_found = 0
line_hit = 0
for raw in lcov_path.read_text(encoding="utf-8", errors="replace").splitlines():
    line = raw.strip()
    if line.startswith("SF:"):
        source = line[3:]
        line_found = 0
        line_hit = 0
    elif line.startswith("LF:"):
        line_found = int(line[3:])
    elif line.startswith("LH:"):
        line_hit = int(line[3:])
    elif line == "end_of_record":
        if source is not None:
            records.append((source.replace("\\", "/"), line_found, line_hit))
        source = None
        line_found = 0
        line_hit = 0

if not records:
    raise SystemExit(f"no source records found in {lcov_path}")

global_found = sum(found for _, found, _ in records)
global_hit = sum(hit for _, _, hit in records)
core_found = sum(found for path, found, _ in records if "crates/enva-core/" in path)
core_hit = sum(hit for path, _, hit in records if "crates/enva-core/" in path)

if global_found == 0:
    raise SystemExit("the lcov report contains no instrumented lines")
if core_found == 0:
    raise SystemExit("the lcov report contains no enva-core lines")

def percent(hit, found):
    return 100.0 * hit / found

global_percent = percent(global_hit, global_found)
core_percent = percent(core_hit, core_found)

(output_dir / "global-summary.txt").write_text(
    f"global line coverage: {global_percent:.2f}% ({global_hit}/{global_found})\n",
    encoding="utf-8",
)
(output_dir / "enva-core-summary.txt").write_text(
    f"enva-core line coverage: {core_percent:.2f}% ({core_hit}/{core_found})\n",
    encoding="utf-8",
)
print(f"Global line coverage: {global_percent:.2f}% ({global_hit}/{global_found})")
print(f"enva-core line coverage: {core_percent:.2f}% ({core_hit}/{core_found})")

if baseline:
    global_floor = max(0, int(global_percent) - 2)
    core_floor = max(0, int(core_percent))
    threshold_path.write_text(
        "# Generated from cargo llvm-cov baseline; review when coverage scope changes.\n"
        "# Refresh with:\n"
        "#   ./scripts/check-coverage.sh --baseline\n"
        f"global_lines={global_floor}\n"
        f"enva_core_lines={core_floor}\n",
        encoding="utf-8",
    )
    print(f"Wrote coverage floors to {threshold_path}")
    raise SystemExit(0)

if not threshold_path.is_file():
    raise SystemExit(
        f"coverage threshold file is missing: {threshold_path}\n"
        "Run ./scripts/check-coverage.sh --baseline and commit the reviewed result."
    )

floors = {}
for raw in threshold_path.read_text(encoding="utf-8").splitlines():
    line = raw.strip()
    if not line or line.startswith("#"):
        continue
    if "=" not in line:
        raise SystemExit(f"invalid line in {threshold_path}: {raw}")
    key, value = line.split("=", 1)
    floors[key.strip()] = float(value.strip())

for key in ("global_lines", "enva_core_lines"):
    if key not in floors:
        raise SystemExit(f"{threshold_path} is missing {key}")

failures = []
if global_percent < floors["global_lines"]:
    failures.append(
        f"Global line coverage {global_percent:.2f}% is below {floors['global_lines']:.0f}%."
    )
if core_percent < floors["enva_core_lines"]:
    failures.append(
        f"enva-core line coverage {core_percent:.2f}% is below {floors['enva_core_lines']:.0f}%."
    )

if failures:
    for failure in failures:
        print(f"error: {failure}", file=sys.stderr)
    raise SystemExit(1)

print(
    "Coverage floors passed: "
    f"global {global_percent:.2f}% >= {floors['global_lines']:.0f}%; "
    f"enva-core {core_percent:.2f}% >= {floors['enva_core_lines']:.0f}%"
)
PY
