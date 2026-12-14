# Deployment and Release Contract

Enva ships six prebuilt binaries from its own [GitHub Releases](https://github.com/shendeguize/EnvA/releases)
page. `release-targets.json` at the repository root is the single source of
truth for the target list; installers, npm packages, and CI all derive from it.

## Release assets

| OS | Arch | Rust triple | Asset | Native runner |
|----|------|-------------|-------|---------------|
| Linux | x86_64 | `x86_64-unknown-linux-gnu` | `enva-linux-x86_64` | `ubuntu-latest` |
| Linux | aarch64 | `aarch64-unknown-linux-gnu` | `enva-linux-aarch64` | `ubuntu-24.04-arm` |
| macOS | x86_64 | `x86_64-apple-darwin` | `enva-macos-x86_64` | `macos-15-intel` |
| macOS | aarch64 | `aarch64-apple-darwin` | `enva-macos-aarch64` | `macos-15` |
| Windows | x86_64 | `x86_64-pc-windows-msvc` | `enva-windows-x86_64.exe` | `windows-latest` |
| Windows | aarch64 | `aarch64-pc-windows-msvc` | `enva-windows-aarch64.exe` | `windows-11-arm` |

Additional release files:

- `SHA256SUMS` — one line per asset, bare basenames, generated once after every
  platform artifact is present. `shasum -a 256 -c SHA256SUMS` (or
  `sha256sum -c SHA256SUMS`) must pass in the download directory.
- Builds are native on each target runner; there is no cross-compilation step
  and no zig/cargo-zigbuild dependency. This keeps the macOS and Windows
  binaries native and lets each runner execute a smoke test of its own asset.

## Install options

### Linux / macOS — install script

```bash
curl -fsSL https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.sh | bash
```

- Detects `uname -s` / `uname -m` and downloads
  `enva-linux-x86_64`, `enva-linux-aarch64`, `enva-macos-x86_64`, or
  `enva-macos-aarch64`.
- Downloads `SHA256SUMS` first and refuses to install when the entry is missing
  or the digest does not match; verification happens before `chmod +x` and
  before any ad-hoc macOS signing.
- Installs to `~/.local/bin/enva` by default; override with
  `INSTALL_DIR=/usr/local/bin`. Pin a release with `ENVA_RELEASE_TAG=v1.4.5`.
- Prints a `PATH` hint, then runs `enva vault self-test` and
  `enva update --help` as a smoke check. A custom post-install command can be
  supplied with `ENVA_POST_INSTALL_HOOK` (the installed binary and asset name
  are exposed as `ENVA_INSTALLED_BINARY` / `ENVA_INSTALL_ASSET`).
- `ENVA_RELEASE_REPO` selects the publishing repository (default repository);
  `ENVA_RELEASE_BASE_URL` points at a local mirror/rehearsal directory and makes
  the installer use `curl` instead of the GitHub API/gh CLI.
- On Windows shells (MINGW/MSYS/CYGWIN) it stops and points at `install.ps1`.

### Windows — PowerShell script

```powershell
irm https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.ps1 | iex
```

- Selects `enva-windows-x86_64.exe` or `enva-windows-aarch64.exe`.
- Verifies the matching `SHA256SUMS` entry with `Get-FileHash`.
- Installs to `%LOCALAPPDATA%\Enva\bin\enva.exe`, prints a `PATH` hint, and runs
  `enva.exe vault self-test`.
- `ENVA_RELEASE_TAG` pins a release; `ENVA_RELEASE_REPO` and
  `ENVA_RELEASE_BASE_URL` behave as in `install.sh`.

### npm

```bash
npm install -g @shendeguize/enva
```

The main package is a thin launcher; the binary comes from a platform package
selected through `os`/`cpu` and `optionalDependencies`:

| Package | Platform |
|---------|----------|
| `@shendeguize/enva-linux-x64` | Linux x86_64 |
| `@shendeguize/enva-linux-arm64` | Linux aarch64 |
| `@shendeguize/enva-darwin-x64` | macOS x86_64 |
| `@shendeguize/enva-darwin-arm64` | macOS aarch64 |
| `@shendeguize/enva-win32-x64` | Windows x86_64 |
| `@shendeguize/enva-win32-arm64` | Windows aarch64 |

Upgrade an npm installation with `npm update -g @shendeguize/enva`. Running
`enva update` on an npm-managed binary warns and points at npm (use
`enva update --force` only if you intentionally want to replace the file in
place).

### From source

Requires the Rust toolchain pinned in `rust-toolchain.toml` (1.98.0, with
`clippy`, `rustfmt`, and `llvm-tools-preview`).

```bash
git clone https://github.com/shendeguize/EnvA.git
cd EnvA
cargo build --release
# Linux/macOS:
install -m 0755 target/release/enva ~/.local/bin/enva
# Windows (PowerShell):
# Copy-Item target\release\enva.exe "$env:LOCALAPPDATA\Enva\bin\enva.exe"
enva vault self-test
```

### Build a release package locally

```bash
./scripts/package-release.sh            # asset for the host target
./scripts/package-release.sh <target>   # one of the six triples
```

Artifacts are written to `release/` using the asset names above.

## Release process

See [releasing.md](releasing.md) for the tag-driven release runbook, the dry-run
mode, npm trusted-publishing setup, local release rehearsal, and failure
recovery. The short version:

```bash
./scripts/bump_version.sh 1.4.6   # every version surface + CHANGELOG
git commit -am "release: v1.4.6" && git push
# auto-tag-release.yml tags and dispatches release.yml (or push the tag manually)
```

## Self-update

`enva update` (and the web UI update panel) resolves the release for the current
platform, downloads the matching asset, verifies its size, verifies the digest
from the release's `SHA256SUMS` asset (falling back to GitHub's per-asset
`sha256:` digest or declared size for older releases), then atomically replaces
the running executable (preserving permissions). Release builds embed the
publishing repository; `ENVA_UPDATE_REPO=owner/name` and
`ENVA_UPDATE_API_BASE` override it for forks or GitHub Enterprise.

| Platform | Asset consumed by `enva update` |
|----------|---------------------------------|
| Linux x86_64 | `enva-linux-x86_64` |
| Linux aarch64 | `enva-linux-aarch64` |
| macOS x86_64 | `enva-macos-x86_64` |
| macOS aarch64 | `enva-macos-aarch64` |
| Windows x86_64 | `enva-windows-x86_64.exe` |
| Windows aarch64 | `enva-windows-aarch64.exe` |

```bash
enva update                    # latest release
enva update --version v1.4.5   # specific tag
enva update --force            # reinstall current / allow downgrade
```

Exit codes: `4` network/API failure, `5` release not found, `6` asset missing,
`7` permission denied replacing the binary, `8` verification failure. Windows
cannot overwrite a running executable, so there the updater renames the running
image to `enva.exe.old-<pid>`, moves the verified binary into place, and removes
the backup; the new version takes effect on the next start. On macOS, the
updater ad-hoc signs the downloaded Mach-O before atomically replacing the
binary; a fresh signature avoids a launchd code-signing failure when the
service is respawned. In the web UI, "Check for updates" then "Apply update"
performs the same download/verify sequence and reports that a server restart is
required. The CLI update command prints a restart reminder after a successful
replacement.

## CI and release automation

- **CI** (`.github/workflows/ci.yml`) runs `fmt`, locked dependency metadata,
  `clippy --workspace --all-targets -- -D warnings`, and
  `test --workspace --all-targets` on a native matrix
  (`ubuntu-latest`, `macos-15`, `windows-latest`), plus `cargo deny check`,
  coverage (`cargo-llvm-cov`, floors in `.coverage-thresholds`), benchmark
  compilation, and HTML lint. A single `CI status` check aggregates them.
- **Release** (`.github/workflows/release.yml`) validates the tag, builds each
  of the six targets natively on its runner, runs the platform smoke test
  (`scripts/smoke.sh` on POSIX, `scripts/smoke.ps1` on Windows), generates
  `SHA256SUMS` from the complete artifact set, publishes the GitHub Release, and
  then dispatches npm publishing (trusted publishing/OIDC) for all platform
  packages.
- **Benchmarks** run weekly and are archived as workflow artifacts.

The version surfaces (workspace `Cargo.toml`, `site/index.html`,
`site/demo.html`, `crates/enva/web/index.html`, and the npm manifests) are kept
in sync; `crates/enva/tests/version_consistency.rs` fails CI when they drift.

## Verifying an installation

```bash
enva --version
enva vault self-test
enva update --help >/dev/null
```

The release smoke scripts run the same core checks against each built asset;
package maintainers should run `scripts/smoke.sh <path-to-binary>` (POSIX) or
`scripts/smoke.ps1 <path-to-exe>` (Windows) after packaging.
