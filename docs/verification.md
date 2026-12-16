# Verification

This page lists the gates that define a releasable build. Run them from the
repository root; CI runs the same commands natively on Linux, macOS, and
Windows.

## Required gates

```bash
cargo fmt --all -- --check
cargo metadata --locked --format-version 1 > /dev/null
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh
cargo bench --workspace --no-run
bash ./scripts/e2e.sh target/release/enva
```

Coverage floors are declared in `.coverage-thresholds` (80% global, 90% for
`enva-core`). `scripts/e2e.sh` runs 50 CLI and web API checks and additionally
covers real SSH deploy/sync when `E2E_SSH_SPEC` plus a password or key are set.

## CI matrix

`.github/workflows/ci.yml` runs:

- `fmt` — formatting, locked metadata, release manifest validation.
- `lint-test` — clippy and tests on Ubuntu, macOS 15, and Windows.
- `pages-lint` — `htmlhint` over `site/`.
- `deny` — advisories, licenses, bans, sources.
- `coverage` — `cargo-llvm-cov` thresholds.
- `e2e` — release build + end-to-end suite on Ubuntu and macOS.
- `bench-compile` — all criterion targets compile.
- `CI status` — required check aggregating the jobs above.

Release artifacts are built natively for Linux/macOS/Windows on x86_64 and
aarch64 by `.github/workflows/release.yml`; the release workflow also verifies
`SHA256SUMS`, downloads the published six assets back, and installs through both
installers on three platforms.

## Last recorded results

- Tests: 394 passed, 0 failed (host macOS arm64).
- Coverage: 80.20% global, 95.42% `enva-core`.
- E2E: 50/50 on macOS arm64, Linux arm64, and Linux x86_64 containers.
- Fuzzing: a manually dispatched `Fuzzing` workflow on v2.4.31 ran
  `vault_format_parse` and `import_parse` for 600 seconds each with no crash
  artifacts.
- Release v2.4.70: six assets + `SHA256SUMS` published; npm packages
  `@shendeguize/enva*` published at 2.4.70; all publish/verify/install jobs pass.
- npm availability gate: a manual `npm-publish.yml` run for v2.4.11 confirmed
  the launcher and all six platform tarballs were registry-available.
- Mobile layout: at a 500px viewport, the sidebar controls and topbar buttons
  remain reachable, the table scrolls inside the main area, and the document
  has no horizontal overflow.
- macOS self-update: a copy of the 2.4.70 release binary was force-updated from
  the published release, then `codesign --verify --strict` passed and the
  installed mode remained `0755`; `enva update --check` reported current and
  latest as v2.4.70.
- Update check JSON: `enva update --check --json` returned current/latest,
  `needs_update`, asset name, and release URL.
- CLI JSON: `enva vault list --json` on a throwaway vault returned metadata
  entries with alias/key/tags/apps/created_at and no secret value field.
- Doctor: `enva doctor --json` reports version, resolved vault path, existence,
  mode and owner-only permission check, vault size/readability/writability/format
  version/timestamps, config source/existence/schema validity, and web
  host/port with a TCP
  reachability flag (IPv4, IPv6, wildcard hosts, and multi-address fallback);
  `--strict` and `--strict --json` exit 1 when the vault is missing, a
  directory, invalid JSON, missing metadata, unreadable/unwritable, or has
  group/other permissions. An explicitly selected missing config and any invalid
  effective config (global, project, env, explicit) also fail strict mode;
  `config_files_valid` reports per-file validity. Invalid-config warnings go to
  stderr, leaving JSON stdout clean.
- Security headers: live responses include `Origin-Agent-Cluster: ?1` and
  `X-Permitted-Cross-Domain-Policies: none`.
- Session cleanup: a Headless Chrome test cleared batch rows, batch DOM, import
  data, remote selections/preview, secret fields, and open modals after a 401.
- Logout focus: after logout, Headless Chrome reported `loginPassword` as the
  active element with the login overlay visible and no stale error.
- npm metadata: the launcher package ships `README.md`, `homepage`, and `bugs`
  fields; `npm view` confirmed the published values.
- npm clean install: `npm install --prefix <tmp> @shendeguize/enva@2.4.34`
  installed the launcher and platform package; `enva --version` and
  `enva completions bash` worked from the temporary prefix.
- npm tarball contents: launcher, Darwin arm64, and Windows x64 tarballs each
  contain `LICENSE`, `README.md`, `package.json`, and the expected binary.
- Generic HTTP errors: status-only failures such as `HTTP 500` are rendered as
  a localized request-failed message.
- Web hardening headers: responses include CSP, Permissions-Policy, COOP, CORP,
  nosniff, frame denial, no-referrer, and no-store; a unit test asserts every
  header and coverage stayed above the 80% floor.
- CSP export: Headless Chrome downloaded an export blob with no CSP violation
  or runtime error, confirming the policy does not block the download path.
- Local storage cleanup: the maintenance script now removes `fuzz/target/`;
  the local checkout currently has no `target/`, `release/`, or `fuzz/target/`
  output.
- Pages deployment: after granting `actions: read` and polling for artifact
  metadata, the workflow deploys and smoke-tests the published `security.txt`.

Performance methodology and current numbers live in [performance.md](performance.md).
