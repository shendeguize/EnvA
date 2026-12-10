#!/usr/bin/env bash
# Build a local release rehearsal: assemble as many of the six native assets as
# the host can produce, generate SHA256SUMS, verify the installer end-to-end,
# and validate npm packaging. Nothing is published.
#
# Usage:
#   scripts/release-rehearsal.sh [options]
#
# Options:
#   --require-all     fail unless every locally buildable target was produced
#                      (all six except enva-windows-aarch64.exe, which only the
#                      native windows-11-arm runner can build)
#   --skip-docker     do not build Linux assets in Docker
#   --skip-windows    do not build the Windows x86_64 asset with cargo-xwin
#   --skip-install    do not run the local installer against the staged assets
#
# Environment:
#   ENVA_REHEARSAL_RUST_IMAGE  Linux build image (default: rust:1.98-bookworm)
#
# Targets built when the toolchain exists:
#   - host target (package-release.sh)
#   - macOS x86_64 (host macOS only)
#   - Linux aarch64/x86_64 (Docker)
#   - Windows x86_64 (cargo-xwin)
# Windows aarch64 is only produced on GitHub's native windows-11-arm runner.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

REQUIRE_ALL=false
SKIP_DOCKER=false
SKIP_WINDOWS=false
SKIP_INSTALL=false
for arg in "$@"; do
  case "$arg" in
    --require-all) REQUIRE_ALL=true ;;
    --skip-docker) SKIP_DOCKER=true ;;
    --skip-windows) SKIP_WINDOWS=true ;;
    --skip-install) SKIP_INSTALL=true ;;
    -h|--help) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

RUST_IMAGE="${ENVA_REHEARSAL_RUST_IMAGE:-rust:1.98-bookworm}"
STAGE="$ROOT/target/release-rehearsal"
ASSETS="$STAGE/release"
rm -rf "$ASSETS"
mkdir -p "$ASSETS"

BUILT=()
SKIPPED=()

host="$(rustc -vV | sed -n 's/^host: //p')"
case "$host" in
  aarch64-apple-darwin) host_asset="enva-macos-aarch64" ;;
  x86_64-apple-darwin) host_asset="enva-macos-x86_64" ;;
  x86_64-unknown-linux-gnu) host_asset="enva-linux-x86_64" ;;
  aarch64-unknown-linux-gnu) host_asset="enva-linux-aarch64" ;;
  x86_64-pc-windows-msvc) host_asset="enva-windows-x86_64.exe" ;;
  *) host_asset="" ;;
esac

echo "==> host target ($host)"
if [[ -n "$host_asset" ]]; then
  ./scripts/package-release.sh "$host" "$host_asset"
  cp "release/$host_asset" "$ASSETS/$host_asset"
  BUILT+=("$host_asset")
else
  echo "    skipping unknown host triple $host"
fi

if [[ "$(uname -s)" == "Darwin" && "$host" == "aarch64-apple-darwin" ]]; then
  echo "==> macOS x86_64"
  if cargo build --release --locked -p enva --target x86_64-apple-darwin; then
    cp "target/x86_64-apple-darwin/release/enva" "$ASSETS/enva-macos-x86_64"
    BUILT+=("enva-macos-x86_64")
  else
    SKIPPED+=("enva-macos-x86_64 (macOS x86_64 build failed)")
  fi
fi

if ! $SKIP_DOCKER && command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
  build_linux() { # platform, triple, asset, target-dir
    local platform="$1" triple="$2" asset="$3" target_dir="$4"
    echo "==> $asset (Docker $platform)"
    mkdir -p "$target_dir"
    if docker run --rm --platform "$platform" \
      -v "$ROOT:/work" -v "$target_dir:/target" -w /work \
      -e CARGO_TARGET_DIR=/target -e CARGO_TERM_COLOR=never \
      -e PATH=/usr/local/cargo/bin:/usr/local/rustup/bin:/usr/local/bin:/usr/bin:/bin \
      "$RUST_IMAGE" \
      bash -c "cargo build --release --locked -p enva --target $triple"; then
      cp "$target_dir/$triple/release/enva" "$ASSETS/$asset"
      BUILT+=("$asset")
    else
      SKIPPED+=("$asset (Docker build failed)")
    fi
  }
  build_linux linux/arm64 aarch64-unknown-linux-gnu enva-linux-aarch64 "$STAGE/linux-arm64"
  build_linux linux/amd64 x86_64-unknown-linux-gnu enva-linux-x86_64 "$STAGE/linux-amd64"
else
  SKIPPED+=("Linux assets (Docker unavailable)")
fi

if ! $SKIP_WINDOWS && command -v cargo-xwin >/dev/null 2>&1; then
  echo "==> Windows x86_64 (cargo-xwin)"
  if cargo xwin build --release --locked -p enva --target x86_64-pc-windows-msvc; then
    cp "target/x86_64-pc-windows-msvc/release/enva.exe" "$ASSETS/enva-windows-x86_64.exe"
    BUILT+=("enva-windows-x86_64.exe")
  else
    SKIPPED+=("enva-windows-x86_64.exe (cargo-xwin build failed)")
  fi
else
  SKIPPED+=("Windows x86_64 (cargo-xwin unavailable)")
fi

# Native Windows ARM64 is only built on windows-11-arm; never fake it locally.
SKIPPED+=("enva-windows-aarch64.exe (native windows-11-arm runner required)")

echo
echo "==> staged assets"
printf '  built:   %s\n' "${BUILT[*]:-none}"
printf '  skipped: %s\n' "${SKIPPED[*]:-none}"

echo "==> checksums"
./scripts/generate-checksums.sh "$ASSETS" --allow-missing
./scripts/verify-release-assets.sh "$ASSETS" --allow-missing

if ! $SKIP_INSTALL; then
  echo "==> installer rehearsal (local HTTP mirror)"
  python_bin="$(command -v python3 || command -v python)"
  server_port=$((30000 + (RANDOM % 20000)))
  ENVA_SERVER_PORT="$server_port" "$python_bin" - "$ASSETS" <<'PY' &
import http.server
import os
import socketserver
import sys

directory, port = sys.argv[1], int(os.environ["ENVA_SERVER_PORT"])


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=directory, **kwargs)


with socketserver.TCPServer(("127.0.0.1", port), Handler) as httpd:
    httpd.serve_forever()
PY
  server_pid=$!
  trap 'kill "$server_pid" 2>/dev/null || true' EXIT
  for _ in $(seq 1 40); do
    if curl -fsS "http://127.0.0.1:$server_port/SHA256SUMS" -o /dev/null 2>/dev/null; then
      break
    fi
    sleep 0.1
  done
  install_dir="$STAGE/install"
  if ENVA_RELEASE_BASE_URL="http://127.0.0.1:$server_port" \
    INSTALL_DIR="$install_dir" \
    ENVA_POST_INSTALL_HOOK='true' \
    bash "$ROOT/scripts/install.sh"; then
    "$install_dir/enva" --version
    "$install_dir/enva" vault self-test >/dev/null
    echo "    installer rehearsal passed"
  else
    echo "error: installer rehearsal failed" >&2
    exit 1
  fi
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
  trap - EXIT
fi

echo "==> npm package validation"
if command -v npm >/dev/null 2>&1; then
  for package in npm/enva npm/enva-*; do
    (cd "$package" && npm pack --dry-run >/dev/null)
    echo "    npm pack --dry-run ok: $package"
  done
  if [[ ${#BUILT[@]} -eq 6 ]]; then
    output="$STAGE/npm"
    ./scripts/prepare-npm-packages.sh "$(node -p "require('./npm/enva/package.json').version")" "$ASSETS" "$output"
    for package in "$output"/enva*; do
      (cd "$package" && npm pack --dry-run >/dev/null)
    done
    echo "    assembled npm packages validate"
  else
    echo "    skipping assembled npm packages (need all six assets; built ${#BUILT[@]}/6)"
  fi
else
  echo "    npm not found; skipped"
fi

echo
if [[ ${#BUILT[@]} -eq 6 ]]; then
  echo "Release rehearsal passed with all six assets."
  exit 0
fi
if $REQUIRE_ALL; then
  missing_required=0
  while IFS= read -r asset; do
    found=false
    for built in "${BUILT[@]}"; do
      if [[ "$built" == "$asset" ]]; then
        found=true
        break
      fi
    done
    if ! $found; then
      echo "error: required local target was not produced: $asset" >&2
      missing_required=1
    fi
  done < <("$(command -v python3 || command -v python)" - "$ROOT/release-targets.json" <<'PY'
import json
import pathlib
import sys

targets = json.loads(pathlib.Path(sys.argv[1]).read_text())["targets"]
for target in targets:
    if not (target["os"] == "windows" and target["arch"] == "aarch64"):
        print(target["asset"])
PY
)
  if ((missing_required)); then
    exit 1
  fi
  echo "Release rehearsal passed for every locally buildable target; Windows ARM64 remains CI-native."
else
  echo "Release rehearsal finished with ${#BUILT[@]}/6 assets (partial; Windows ARM64 is CI-native only)."
fi
