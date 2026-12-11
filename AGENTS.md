# Enva engineering contract

Hand-maintained. This is the short contract for humans and automated
contributors; the authoritative details live in [docs/](docs/README.md).

## What must not regress

- **Crypto**: AES-256-GCM per value with `secrets:<alias>` AAD, Argon2id KDF,
  HMAC-SHA256 file integrity verified before decryption. Never weaken defaults
  or skip verification.
- **Vault format**: current format is `2.1`; 2.0 files must keep loading and
  migrating to 2.1 on save. The canonical HMAC byte sequence must stay
  byte-identical for a given vault content. Frozen vectors live in
  `crates/enva-core/tests/vault_format_kat.rs` and
  `crates/enva-core/tests/crypto_known_answers.rs`; changing them requires an
  intentional format change with a version bump.
- **Atomic persistence**: vault saves are temp-file + atomic persist with
  `0600` on Unix (ACL on Windows). Keep it that way.
- **App isolation**: an app receives only its assigned secrets, in binding
  order, honoring per-app overrides and `override_system`.
- **No plaintext leakage**: never write secret values to disk, logs, errors, or
  test fixtures.
- **LAN boundary**: keep LAN sync default-off, Noise-authenticated, pinned to
  paired keys, limited to private addresses, and never expose the loopback Web
  UI/API on the LAN socket.

## Verification (must pass)

```bash
cargo fmt --all -- --check
cargo metadata --locked --format-version 1 > /dev/null
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh        # requires cargo-llvm-cov + llvm-tools-preview
cargo bench --workspace --no-run
bash ./scripts/e2e.sh target/release/enva   # Linux/macOS end-to-end
```

CI runs the lint/test matrix natively on Linux, macOS, and Windows. Fix root
causes; do not silence clippy or delete tests to get green.

## Release asset contract

`release-targets.json` (repo root) is the single source of truth: six targets,
exact asset names, native runners. Keep it consistent with:

- `scripts/install.sh` (Linux/macOS assets, `SHA256SUMS` verified before
  `chmod`, Windows redirects to `install.ps1`)
- `scripts/install.ps1` (Windows `.exe` assets, `Get-FileHash` against
  `SHA256SUMS`)
- npm platform packages (`npm/enva-*`) and the main launcher
- `.github/workflows/release.yml` + `scripts/package-release.sh` /
  `scripts/smoke.sh` / `scripts/smoke.ps1`
- `scripts/generate-checksums.sh` / `scripts/verify-release-assets.sh` and
  `scripts/release-rehearsal.sh` (run the runbook in `docs/releasing.md`)

Assets: `enva-linux-x86_64`, `enva-linux-aarch64`, `enva-macos-x86_64`,
`enva-macos-aarch64`, `enva-windows-x86_64.exe`, `enva-windows-aarch64.exe`.
Release builds are native per target; no cross-compilation/zig step.

## Docs, config, site

- Docs (`README.md`, `docs/`, `site/`, `config/`) describe only implemented
  behavior. No invented flags/fields, no benchmark numbers without a recorded
  run.
- Configuration examples contain only supported keys (see
  `docs/configuration.md`).
- User-facing changes need a `CHANGELOG.md` entry under `[Unreleased]`.
- The web UI (`crates/enva/web/index.html`) and the static demo
  (`site/demo.html`) keep their shared interaction hooks unless deliberately
  retired.

## Repository hygiene

- Do not commit secrets, vault files, credentials, tokens, or generated build
  output (`target/`, `release/`).
- Keep the version surfaces aligned (workspace `Cargo.toml`, site pages,
  embedded UI, npm manifests); `version_consistency` enforces it.
- Respect scope: crypto/format changes and release/CI changes touch the
  contracts above, so update docs and tests in the same change.
