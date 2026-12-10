## Summary

Brief description of the change and why it is needed.

## Changes

- ...
- ...

## Testing

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace --all-targets` passes
- [ ] `cargo deny check` passes
- [ ] `./scripts/check-coverage.sh` passes (requires `cargo-llvm-cov` and `llvm-tools-preview`)
- [ ] `cargo bench --workspace --no-run` passes
- [ ] `bash ./scripts/e2e.sh target/release/enva` passes (Linux/macOS)
- [ ] HTML lint passes for changed `site/` / embedded UI files
- [ ] CI matrix (Linux, macOS, Windows) considered if platform-specific code changed
- [ ] Manual verification described below

Manual verification:

```text

```

## Checklist

- [ ] Tests added or updated
- [ ] Documentation updated (README/docs/config/site) when behavior changed
- [ ] `CHANGELOG.md` entry added under `[Unreleased]` for user-facing changes
- [ ] Release asset/installer changes keep `release-targets.json`, installers, npm packages, and release workflow in sync
- [ ] Crypto/vault-format changes preserve 2.x compatibility and known-answer tests
- [ ] No secrets, vault files, credentials, or generated build output in the diff
