# Contributing to Enva

Thanks for contributing. Enva is a Rust workspace (`enva-core` for crypto and
the vault format, `enva` for the CLI and web server). This guide covers the
local setup and the checks CI enforces.

## Prerequisites

- [Rust](https://rustup.rs/) via `rustup`; the repository pins the toolchain
  (1.98.0) and required components in `rust-toolchain.toml`, so
  `cargo`/`rustc` are selected automatically inside the checkout.
- `clippy` and `rustfmt` components (installed by the toolchain file).
- `cargo-deny` for the dependency policy gate:

  ```bash
  cargo install cargo-deny --locked
  ```
- `cargo-llvm-cov` and the LLVM coverage tools for the coverage gate:

  ```bash
  rustup component add llvm-tools-preview
  cargo install cargo-llvm-cov --locked
  ```
- Node.js (for HTML linting with `npx htmlhint`); no project-level npm install
  is needed.
- Git.

## Setup

```bash
git clone https://github.com/shendeguize/EnvA.git
cd EnvA
cargo build
cargo test --workspace --all-targets
```

### Repository layout

| Path | Purpose |
|------|---------|
| `crates/enva-core/` | Library: Argon2id KDF, AES-256-GCM, HMAC-SHA256, vault format, known-answer tests and benches |
| `crates/enva/` | Binary: CLI, config, vault store, transfer, SSH sync, self-update, embedded Axum web UI |
| `crates/enva/web/` | Frontend source for the embedded single-file UI |
| `site/` | GitHub Pages landing page and static demo |
| `docs/` | Current product documentation |
| `scripts/` | CI/install/smoke/packaging scripts |
| `release-targets.json` | Single source of truth for the six release targets |

## Required checks

Run these before opening a pull request. They mirror the jobs in
[`.github/workflows/ci.yml`](.github/workflows/ci.yml):

```bash
# Formatting
cargo fmt --all -- --check

# The lockfile must stay in sync; CI runs with --locked.
cargo metadata --locked --format-version 1 > /dev/null

# Lints (all targets: lib, bins, tests, benches)
cargo clippy --workspace --all-targets -- -D warnings

# Tests (all targets)
cargo test --workspace --all-targets

# Dependency policy (advisories, licenses, sources)
cargo deny check

# Coverage floors (workspace + enva-core; thresholds in .coverage-thresholds)
./scripts/check-coverage.sh

# Benchmarks must compile even though CI does not run them on every PR
cargo bench --workspace --no-run

# End-to-end CLI + web API suite (CI runs this on Linux and macOS)
cargo build --release --locked -p enva
bash ./scripts/e2e.sh target/release/enva

# HTML lint for the Pages site and embedded UI sources
npx --yes htmlhint@1.7.1 'site/**/*.html'
```

Notes:

- `cargo deny check` reads `deny.toml`; only change that file with a rationale
  in the PR.
- `./scripts/check-coverage.sh` refuses to run without
  `.coverage-thresholds`. Refresh floors deliberately with
  `./scripts/check-coverage.sh --baseline` only when coverage scope changes,
  and explain why in the PR.
- If you touch crypto, the vault format, or import/export parsing, the
  known-answer tests (`crates/enva-core/tests/`) must stay green without
  rewriting expected bytes unless the format itself is intentionally versioned.
- If you touch release assets or installers, update `release-targets.json` and
  keep `scripts/install.sh`, `scripts/install.ps1`, npm packages, and the
  release workflow consistent. See [docs/deployment.md](docs/deployment.md).

### Local build storage

GitHub Actions is the authoritative build and release environment. Local
`cargo build` output is useful for development, but `target/`, `release/`, and `fuzz/target/`
are disposable; remove them before archiving the checkout or when disk pressure
appears:

```bash
./scripts/clean-local-builds.sh          # remove target/ and release/
./scripts/clean-local-builds.sh --dry-run
./scripts/clean-local-builds.sh --include-tmp --include-cargo-src --include-npm-cache
```

`--include-tmp` removes this repo's temporary Chrome/test artifacts,
`--include-cargo-src` removes extracted Cargo registry sources (skipped while
`cargo`/`rustc` is running; `--force` overrides), `--include-cargo-cache` also
removes downloaded crate archives, `--include-cargo-index` removes the Cargo
registry index, and `--include-npm-cache` removes npm's content-addressable cache
(skipped while npm is running; `--force` overrides). The script reports the
total reclaimed space in MiB, refuses to run outside an Enva checkout, and never
touches installed binaries or `~/.enva` data.

### Multi-OS CI

CI runs the lint/test matrix natively on Linux, macOS, and Windows
(`ubuntu-latest`, `macos-15`, `windows-latest`), plus `cargo fmt`, the dependency
policy, coverage, benchmark compilation, and Pages lint. A single `CI status`
job aggregates the required checks; GitHub Actions is the authoritative CI.

## Pull request process

1. Branch from `main`: `feat/<description>`, `fix/<description>`, or
   `docs/<description>`. Do not push directly to `main`.
2. Keep changes focused and add or update tests for behavior changes.
3. Run the required checks above locally.
4. Open a PR with a clear problem/solution description and the commands you ran.
5. Address review feedback; the PR template lists the checklist.

PR checklist:

- [ ] `cargo test --workspace --all-targets` passes
- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo deny check` passes
- [ ] `./scripts/check-coverage.sh` passes
- [ ] `cargo bench --workspace --no-run` passes
- [ ] HTML lint passes for changed UI/site files
- [ ] Documentation updated when behavior or configuration changes
- [ ] Changelog entry added under `[Unreleased]` for user-facing changes
- [ ] No secrets, vault files, or credentials in the diff

## Code style

### Rust

- Follow `rustfmt` (`cargo fmt --all`); do not hand-format.
- Workspace lints: `unsafe_code = "forbid"`, `unused_must_use = "deny"`,
  Clippy `all = "warn"` (CI turns warnings into errors).
- Use `thiserror` for error enums and `tracing` for diagnostics; never log
  secret values.
- Keep the crypto and vault-format modules dependency-light and documented; the
  invariants in [AGENTS.md](AGENTS.md) and
  [docs/vault-format.md](docs/vault-format.md) are not optional.
- Avoid process-global state in tests; environment-variable tests serialize
  through the existing lock helper.

### Web UI and site

- `crates/enva/web/index.html` is a single-file SPA embedded into the binary
  (inline styles/scripts, no external build toolchain).
- `site/` is static HTML/CSS/JS for GitHub Pages; keep the demo in parity with
  the embedded UI's import/export and selection hooks where practical.

## Commit messages

Use concise, imperative messages:

```text
add vault alias rename safety
fix HMAC verification error mapping
update install script checksum handling
```

## Tests

- Unit tests live next to the code in `#[cfg(test)]` modules.
- Integration tests live in `crates/enva/tests/` (CLI behavior, web routes,
  static pages, version consistency, release contract).
- Benchmarks: `crates/enva-core/benches/crypto_bench.rs` and
  `crates/enva/benches/vault_bench.rs`; run with `cargo bench`.
- Web tests use `tower::ServiceExt` against the router, not a real network
  listener.

## Reporting issues

Use the [issue templates](https://github.com/shendeguize/EnvA/issues/new/choose).
For security-sensitive reports, avoid public details in a regular issue; state
only that you have a security report so a private channel can be arranged.

## License

By contributing, you agree that your contributions are licensed under the MIT
License.
