# Verification

This page records the end-to-end verification performed for the 2026 refactor
and how to reproduce it. It lists only checks that were actually executed; items
that remain CI-only are called out explicitly.

## Environment

- Host: Apple M5 (arm64), macOS 27.2.1
- Toolchain: `rustc 1.98.0 (88d9e12ae 2026-08-18)` / `cargo 1.98.0`,
  pinned by `rust-toolchain.toml`
- Linux checks: Docker (`colima`) images
  `rust:1.98-bookworm` (native arm64 and emulated amd64)
- Windows checks: `cargo-xwin 0.24.2` with the MSVC CRT/SDK (x86_64 only)
- SSH checks: `linuxserver/openssh-server` container on `127.0.0.1:2222`

## Required local gates

Run from the repository root:

```bash
cargo fmt --all -- --check
cargo metadata --locked --format-version 1 > /dev/null
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh
cargo bench --workspace --no-run
```

Results on the host (macOS arm64):

| Gate | Result |
|------|--------|
| `cargo fmt --check` | pass |
| `cargo metadata --locked` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace --all-targets` | 337 passed, 0 failed |
| `cargo deny check` | advisories, bans, licenses, sources pass |
| `./scripts/check-coverage.sh` | global 83.57% (floor 80%), enva-core 95.42% (floor 90%) |
| `cargo bench --workspace --no-run` | pass |
| `node --check` on embedded UI scripts / npm launcher | pass |
| `ruby -ryaml` on workflows, config examples, dependabot | pass |
| `shellcheck -x scripts/*.sh` + `bash -n` | pass |

## End-to-end suite

`scripts/e2e.sh [binary] [port]` creates a throwaway vault in a temp directory,
uses a fast test KDF via an explicit config, and verifies:

- CLI: init, set/edit/get/list/delete, UTF-8 values, `${VAR}` interpolation,
  literal `\$`, app overrides, `--cmd` injection, redacted dry-run, ENV/JSON/
  enva-json/YAML export, bundle/YAML/ENV import, unassign, exit codes 2/3,
  self-test, `update --help`, configured KDF applied.
- Web API: static assets, version, login success/failure, bearer auth, secret
  create/reveal/patch/list, full and selected export, multipart import, app
  CRUD/bindings/override/reorder/unassign, vault-path change → relogin, session
  logout invalidation, 8 concurrent writes with a valid vault afterward, CORS
  allow-list (localhost allowed, look-alike host rejected), graceful SIGTERM
  shutdown.
- SSH transport (when `E2E_SSH_SPEC` is set): real deploy and sync-from over
  SFTP, plus a synced-value assertion.

| Environment | Scope | Result |
|-------------|-------|--------|
| macOS arm64 (host) | 48 checks | 48 passed |
| macOS arm64 + real SSH container (key auth) | 51 checks | 51 passed |
| macOS arm64 + real SSH container (password auth) | 51 checks | 51 passed |
| Linux arm64 container (native) | 48 checks | 48 passed |
| Linux x86_64 container (emulated) | 48 checks | 48 passed |

The SSH container also exercised the web SSH endpoints manually against a real
server: `GET /api/ssh/hosts`, `POST /api/ssh/deploy`, `POST
/api/ssh/remote-preview` (metadata and `reveal=true`), `POST
/api/ssh/sync-preview`, `POST /api/ssh/selective-deploy`, `POST
/api/ssh/sync-merge`, and `POST /api/ssh/sync-from` all returned 2xx and synced
the expected secret value. Key authentication takes precedence over a supplied
password when the managed host has an `identity_file`.

Reproduce the SSH run:

```bash
docker run -d --name enva-ssh -p 2222:2222 \
  -e PUID=1000 -e PGID=1000 -e USER_NAME=envatest \
  -e USER_PASSWORD=envapass -e PASSWORD_ACCESS=true -e SUDO_ACCESS=false \
  -e PUBLIC_KEY="$(cat ~/.ssh/id_ed25519.pub)" \
  linuxserver/openssh-server:latest

E2E_SSH_SPEC='envatest@127.0.0.1:/config/enva/vault.json' \
E2E_SSH_PORT=2222 E2E_SSH_KEY=$HOME/.ssh/id_ed25519 \
  ./scripts/e2e.sh target/release/enva
```

## Cross-platform build and test matrix

| Target | Method | Result |
|--------|--------|--------|
| macOS aarch64 | native build + full test suite | pass |
| macOS x86_64 | `cargo build --release --target x86_64-apple-darwin` + `cargo check --all-targets`; Mach-O x86_64 verified with `file` | pass (runtime delegated to CI `macos-15-intel`) |
| Linux aarch64 | `rust:1.98-bookworm` arm64 container: fmt, clippy, tests, E2E | pass |
| Linux x86_64 | `rust:1.98-bookworm` amd64 container under QEMU: fmt, clippy, tests, E2E | pass |
| Windows x86_64 | `cargo xwin build/clippy/check --all-targets` (MSVC CRT/SDK); `file` reports `PE32+ executable (console) x86-64` | pass |
| Windows aarch64 | CI native runner `windows-11-arm` | not executed locally: `cargo-xwin` cannot compile `ring`'s C code for `aarch64-pc-windows-msvc` from an Apple-clang host |

The Windows x86_64 check caught two real issues that were fixed in this round:
an ambiguous `TempPath::as_ref()` in the Windows self-update path, and test
helpers that were unused (and therefore `-D warnings` failures) on Windows.

## Fuzzing

Short fuzz sessions with `cargo +nightly fuzz` (30 s each):

| Target | Runs | Crashes |
|--------|------|---------|
| `vault_format_parse` | 2,324,893 | 0 |
| `import_parse` | 90,588 | 0 |

## Performance

Measured values, methodology, and reproduction commands are in
[performance.md](performance.md). Headline numbers on the host:

- `GET /api/secrets` p50: 78.92 ms → 0.25–0.29 ms (~270–317x); p95 81.69 → 0.29–0.36 ms.
- Login (one Argon2id derivation): 79.09 ms → 60.86 ms p50.
- 1,000-secret metadata snapshot: 18.55 ms → 1.08 ms.
- Release binary: 8,861,216 → 7,209,840 bytes.

## Release pipeline rehearsal

The tag-driven release pipeline was rehearsed locally (nothing was published):

- `scripts/release-rehearsal.sh` produced 5 of 6 assets on this host:
  `enva-macos-aarch64`, `enva-macos-x86_64`, `enva-linux-aarch64`,
  `enva-linux-x86_64`, and `enva-windows-x86_64.exe`; only
  `enva-windows-aarch64.exe` requires the native `windows-11-arm` runner.
- `scripts/generate-checksums.sh` and `scripts/verify-release-assets.sh`
  validated the staged directory (partial mode for the CI-only Windows ARM64
  asset, and a synthetic six-asset directory for the strict path).
- `scripts/install.sh` installed the staged assets through a local HTTP mirror
  on macOS and in Linux arm64/amd64 containers (file mirror); both installed
  binaries ran `--version` and `vault self-test`.
- `scripts/prepare-npm-packages.sh` assembled all seven npm packages from a
  six-asset directory, and `npm pack --dry-run` succeeded for each (including
  `bin/enva` vs `bin/enva.exe` layout and optionalDependencies).
- `scripts/bump_version.sh 9.9.9` was rehearsed in a temporary copy; it bumped
  Cargo.toml, the internal `enva-core` dependency pin, Cargo.lock, site pages,
  embedded UI, all npm manifests, and CHANGELOG, and
  `check-release-version.sh v9.9.9` passed.
- Self-update now verifies the release `SHA256SUMS` asset; integration tests
  cover matching and tampered manifests plus the runtime
  `ENVA_UPDATE_REPO` override.

The actual GitHub Actions release run (tag dispatch, publishing, npm OIDC) was
not executed here.

## Not executed in this environment

- GitHub Actions workflows were not run here (no push/remote execution). They
  were validated statically (`actionlint` from the CI audit, YAML parse,
  installer/smoke harness stubs) and are exercised by CI on push.
- Windows runtime behavior (including `.exe` self-update replacement) and
  macOS-Intel runtime behavior are covered by CI native runners, not this
  host.
- Linux release artifacts were built and E2E-tested, but the six-asset release
  workflow itself was not published from this environment.
