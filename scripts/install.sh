#!/usr/bin/env bash
# Enva installer -- downloads the correct binary for your platform.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/YoRHa-Agents/EnvA/main/scripts/install.sh | bash
#   # or
#   bash install.sh
#
# Windows uses a separate PowerShell installer:
#   irm https://raw.githubusercontent.com/YoRHa-Agents/EnvA/main/scripts/install.ps1 | iex
#
# Environment:
#   INSTALL_DIR            install directory (default: ~/.local/bin)
#   ENVA_RELEASE_TAG       pin a release tag such as v1.4.5 (default: latest)
#   ENVA_RELEASE_REPO      GitHub repository that publishes releases
#                          (default: YoRHa-Agents/EnvA; release builds from a
#                          fork pass the fork's owner/name)
#   ENVA_RELEASE_BASE_URL  local mirror/mock release directory URL; when set,
#                          install.sh downloads from it with curl and does not
#                          call the GitHub API/gh CLI (release rehearsal)
#   ENVA_POST_INSTALL_HOOK command run after install; receives
#                          ENVA_INSTALLED_BINARY, ENVA_INSTALL_ASSET, ENVA_INSTALL_DIR

set -euo pipefail

REPO="${ENVA_RELEASE_REPO:-YoRHa-Agents/EnvA}"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
BINARY_NAME="enva"
# Empty installs the latest release; set to a tag such as v1.4.5 to pin one.
RELEASE_TAG="${ENVA_RELEASE_TAG:-}"
BASE_URL_OVERRIDE="${ENVA_RELEASE_BASE_URL:-}"
if [[ -n "$BASE_URL_OVERRIDE" ]]; then
    RELEASE_BASE_URL="${BASE_URL_OVERRIDE%/}"
elif [[ -n "$RELEASE_TAG" ]]; then
    RELEASE_BASE_URL="https://github.com/$REPO/releases/download/$RELEASE_TAG"
else
    RELEASE_BASE_URL="https://github.com/$REPO/releases/latest/download"
fi
SUMS_URL="$RELEASE_BASE_URL/SHA256SUMS"
POST_INSTALL_HOOK="${ENVA_POST_INSTALL_HOOK:-}"

run_default_post_install_smoke() {
    local binary_path
    binary_path="$1"

    echo "Running self-test..."
    "$binary_path" vault self-test
    "$binary_path" update --help >/dev/null
}

run_post_install_hook() {
    local binary_path asset_name
    binary_path="$1"
    asset_name="$2"

    if [[ -z "$POST_INSTALL_HOOK" ]]; then
        run_default_post_install_smoke "$binary_path"
        return
    fi

    echo "Running post-install hook..."
    env \
        ENVA_INSTALLED_BINARY="$binary_path" \
        ENVA_INSTALL_ASSET="$asset_name" \
        ENVA_INSTALL_DIR="$INSTALL_DIR" \
        bash -lc "$POST_INSTALL_HOOK"
}

# Compares the download against the release's SHA256SUMS. Must run before the
# binary is made executable or ad-hoc signed, since signing rewrites the file
# and no longer matches the published digest.
verify_checksum() {
    local binary_path asset sums_path expected actual sum_tool

    binary_path="$1"
    asset="$2"
    sums_path="$(dirname "$binary_path")/.enva-SHA256SUMS"

    if command -v sha256sum >/dev/null 2>&1; then
        sum_tool="sha256sum"
    elif command -v shasum >/dev/null 2>&1; then
        sum_tool="shasum -a 256"
    else
        echo "Cannot verify the download: neither sha256sum nor shasum is available." >&2
        exit 1
    fi

    if [[ -z "$BASE_URL_OVERRIDE" ]] && command -v gh >/dev/null 2>&1; then
        for _ in 1 2 3; do
            gh release download ${RELEASE_TAG:+"$RELEASE_TAG"} --repo "$REPO" \
                --pattern SHA256SUMS --output "$sums_path" --clobber >/dev/null 2>&1 && break
            sleep 2
        done
        if [[ ! -s "$sums_path" ]]; then
            echo "Could not download SHA256SUMS for verification." >&2
            exit 1
        fi
    else
        curl -fsSL --retry 3 --retry-delay 2 "$SUMS_URL" -o "$sums_path" || {
            echo "Could not download SHA256SUMS from $SUMS_URL." >&2
            exit 1
        }
    fi

    expected="$(awk -v want="$asset" '$2 == want || $2 == "*" want { print $1 }' "$sums_path" | head -1)"
    rm -f "$sums_path"

    if [[ -z "$expected" ]]; then
        echo "SHA256SUMS has no entry for $asset; refusing to install." >&2
        exit 1
    fi

    actual="$($sum_tool "$binary_path" | awk '{ print $1 }')"

    if [[ "$actual" != "$expected" ]]; then
        echo "Checksum mismatch for $asset -- refusing to install." >&2
        echo "  expected: $expected" >&2
        echo "  actual:   $actual" >&2
        rm -f "$binary_path"
        exit 1
    fi

    echo "Checksum verified: $asset"
}

detect_platform() {
    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"

    case "$os" in
        Linux)
            case "$arch" in
                x86_64) echo "enva-linux-x86_64" ;;
                aarch64|arm64) echo "enva-linux-aarch64" ;;
                *) echo "Unsupported Linux architecture: $arch" >&2; exit 1 ;;
            esac
            ;;
        Darwin)
            case "$arch" in
                x86_64) echo "enva-macos-x86_64" ;;
                arm64|aarch64) echo "enva-macos-aarch64" ;;
                *) echo "Unsupported macOS architecture: $arch" >&2; exit 1 ;;
            esac
            ;;
        MINGW*|MSYS*|CYGWIN*)
            echo "Windows is not supported by install.sh." >&2
            echo "Use the PowerShell installer instead:" >&2
            echo "  irm https://raw.githubusercontent.com/YoRHa-Agents/EnvA/main/scripts/install.ps1 | iex" >&2
            exit 1
            ;;
        *) echo "Unsupported OS: $os" >&2; exit 1 ;;
    esac
}

main() {
    local asset
    asset="$(detect_platform)"

    echo "Detected platform: $asset"
    echo "Install directory: $INSTALL_DIR"

    mkdir -p "$INSTALL_DIR"

    if [[ -z "$BASE_URL_OVERRIDE" ]] && command -v gh >/dev/null 2>&1; then
        echo "Downloading via gh CLI..."
        for _ in 1 2 3; do
            gh release download ${RELEASE_TAG:+"$RELEASE_TAG"} --repo "$REPO" \
                --pattern "$asset" --dir "$INSTALL_DIR" --clobber && break
            sleep 2
        done
        if [[ ! -s "$INSTALL_DIR/$asset" ]]; then
            echo "Could not download $asset via gh." >&2
            exit 1
        fi
        mv "$INSTALL_DIR/$asset" "$INSTALL_DIR/$BINARY_NAME"
    else
        local url
        url="$RELEASE_BASE_URL/$asset"
        echo "Downloading from $url ..."
        curl -fsSL --retry 3 --retry-delay 2 "$url" -o "$INSTALL_DIR/$BINARY_NAME"
    fi

    verify_checksum "$INSTALL_DIR/$BINARY_NAME" "$asset"

    chmod +x "$INSTALL_DIR/$BINARY_NAME"

    if [ "$(uname -s)" = "Darwin" ]; then
        xattr -d com.apple.quarantine "$INSTALL_DIR/$BINARY_NAME" 2>/dev/null || true
        codesign -s - "$INSTALL_DIR/$BINARY_NAME" 2>/dev/null || true
    fi

    echo ""
    echo "Installed: $INSTALL_DIR/$BINARY_NAME"
    echo ""

    if ! grep -qxF -- "$INSTALL_DIR" <<<"$(printf '%s\n' "$PATH" | tr ':' '\n')"; then
        echo "Add to your PATH:"
        echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
        echo ""
    fi

    run_post_install_hook "$INSTALL_DIR/$BINARY_NAME" "$asset"
    echo ""
    echo "Installation complete. Run 'enva --help' to get started."
}

main "$@"
