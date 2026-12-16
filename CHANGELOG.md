# Changelog

All notable changes to [Enva](https://github.com/shendeguize/EnvA) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.4.70] - 2026-12-17

### Changed

- Non-interactive commands now report a clear error when a vault password is
  required, instead of a terminal "Device not configured" failure.

## [2.4.69] - 2026-12-17

### Fixed

- `doctor` no longer lists the same config file twice when `--config` points at
  the global or project config.

## [2.4.68] - 2026-12-17

### Changed

- Release smoke tests assert doctor reports effective config files and their
  validity.

## [2.4.67] - 2026-12-16

### Added

- `enva doctor` reports validity for each effective config file
  (`config_files_valid` and `(valid: ...)` in human output).

## [2.4.66] - 2026-12-16

### Added

- `enva doctor` reports the effective config files, and `--strict` validates all
  of them, including global and project config files.

## [2.4.65] - 2026-12-16

### Changed

- `enva doctor --strict` fails when an explicitly selected config file is
  missing, as well as when it is invalid.

## [2.4.64] - 2026-12-16

### Changed

- `enva doctor --strict` fails when an explicitly selected config file exists
  but does not parse or validate.

## [2.4.63] - 2026-12-16

### Security

- Release workflow jobs now use least-privilege permissions.

### Added

- The cleanup script accepts `--include-cargo-index` to remove Cargo's registry
  index, and reports total reclaimed space.

## [2.4.62] - 2026-12-16

### Security

- Release workflow checkouts no longer persist GitHub credentials in the
  workspace.

## [2.4.61] - 2026-12-16

### Changed

- Release smoke tests assert vault JSON parseability.

## [2.4.60] - 2026-12-16

### Fixed

- `enva doctor --strict` fails when a JSON file lacks vault metadata.

## [2.4.59] - 2026-12-16

### Added

- `enva doctor` reports whether the vault file parses as JSON; `--strict` fails
  for a corrupt vault.

### Changed

- The cleanup script reports the total reclaimed space in MiB.

## [2.4.58] - 2026-12-16

### Changed

- Release smoke tests assert doctor vault metadata, strict-mode success, and
  Unix owner-only permissions.

## [2.4.57] - 2026-12-16

### Changed

- `enva doctor --strict` now fails when the Unix vault mode grants group/other
  permissions.

## [2.4.56] - 2026-12-16

### Added

- `enva doctor` reports whether the Unix vault mode is owner-only.

## [2.4.55] - 2026-12-16

### Added

- `enva doctor` reports whether the vault file is writable; `--strict` fails
  when it is not.

## [2.4.54] - 2026-12-16

### Added

- `enva doctor` reports whether the vault file is readable; `--strict` fails
  when it is not.

## [2.4.53] - 2026-12-16

### Added

- `enva doctor` reports the vault creation and update timestamps.

## [2.4.52] - 2026-12-16

### Added

- `enva doctor` reports the vault format version.

## [2.4.51] - 2026-12-16

### Added

- `enva doctor` reports the vault file size in bytes.

### Changed

- CLI tests cover a missing explicit config file in `enva doctor`.

## [2.4.50] - 2026-12-16

### Added

- `enva vault list --json` includes each secret's `created_at` timestamp.

### Fixed

- The cleanup script reports a warning and continues when a path changes during
  removal instead of aborting with a bare `rm` error.

### Security

- Read-only workflows disable persisted checkout credentials.

## [2.4.49] - 2026-12-16

### Changed

- Updated the russh/ssh-key/ssh-cipher/ssh-encoding dependency family to the
  latest compatible releases.

## [2.4.48] - 2026-12-16

### Changed

- `enva doctor` validates the explicit config against the config layer schema,
  not only generic YAML syntax.
- CLI tests cover JSON stdout remaining clean while an invalid config warning is
  emitted on stderr.

## [2.4.47] - 2026-12-16

### Fixed

- CLI tracing output now goes to stderr, so warnings from an invalid config do
  not corrupt JSON output on stdout.

### Added

- `enva doctor` reports whether the explicit config file parses as YAML.

### Changed

- CLI tests cover an older update target reported via `update --check --json`.

## [2.4.46] - 2026-12-16

### Fixed

- `enva doctor` treats a vault path that is a directory as a missing vault.

## [2.4.45] - 2026-12-16

### Fixed

- `enva doctor` tries every resolved Web host address before reporting the port
  unreachable.

### Changed

- The Pages smoke step avoids the `grep -q` pipefail race reported by
  actionlint.
- CLI tests cover the `update --json` requires-`--check` error.
- CI runs actionlint on the workflow files with a checksum-verified binary.

## [2.4.44] - 2026-12-16

### Added

- `enva update --check --json` emits current/latest versions, update availability,
  asset name, and release URL.

### Changed

- Windows CI parses `scripts/*.ps1` with the PowerShell parser before release.

## [2.4.43] - 2026-12-16

### Fixed

- `enva doctor` handles IPv6 Web hosts and wildcard `::` reachability checks.
- The Windows release smoke script uses PowerShell-safe quoting for the
  temporary doctor config.

### Changed

- CLI tests cover an unreachable Web port in `enva doctor`.

## [2.4.41] - 2026-12-16

### Added

- `enva doctor` reports whether the configured Web UI host/port is reachable.

## [2.4.40] - 2026-12-15

### Fixed

- `enva doctor --strict --json` now exits non-zero for a missing vault instead
  of returning success.

### Changed

- Release smoke tests assert the Web UI security headers, doctor --strict success
  and failure, vault JSON parseability, format/size/readability/writability/mode
  security, and doctor reachability of the running server on Linux/macOS and
  Windows.
- CI checks local Markdown links and site asset references for broken targets.
- npm cache cleanup is skipped while npm is running; `--force` overrides.
- `--include-cargo-cache` removes downloaded Cargo crate archives in addition to
  extracted sources.

## [2.4.39] - 2026-12-15

### Security

- The Web UI/API now sends `Origin-Agent-Cluster: ?1` and
  `X-Permitted-Cross-Domain-Policies: none`.

## [2.4.38] - 2026-12-15

### Changed

- `enva doctor` reports whether the explicit config file exists.
- CLI tests cover the human-readable `enva doctor` output.

## [2.4.37] - 2026-12-15

### Added

- `enva doctor --strict` exits non-zero when the vault file is missing.

### Changed

- Release smoke tests exercise `enva doctor --json` on Linux/macOS and Windows.

## [2.4.36] - 2026-12-15

### Added

- `enva doctor` reports the resolved vault path, file mode, config source, and
  Web UI host/port, with a `--json` mode for automation.

### Changed

- CLI tests cover empty and app-filtered `vault list --json` output.
- Release smoke tests assert `vault list --json` includes metadata and no
  secret value on Linux/macOS and Windows.

## [2.4.35] - 2026-12-15

### Added

- `enva vault list --json` emits secret metadata (alias, key, tags, apps,
  timestamps) without secret values.

## [2.4.34] - 2026-12-15

### Fixed

- npm release packaging now copies `README.md` and `LICENSE` into the launcher
  and platform packages; previously only `package.json` and the binary were
  published.

## [2.4.33] - 2026-12-15

### Changed

- Release smoke tests exercise `enva completions` on Linux/macOS and Windows.

### Fixed

- Temporary Chrome-profile cleanup is skipped while Chrome references the
  profile; `--force` overrides.
- The cleanup script parses all flags (previously only the first argument was
  honored) and accepts `--force` to override the active Cargo build guard.
- The Cargo source cleanup guard matches actual `cargo`/`rustc` processes
  instead of any command line containing the Cargo path, avoiding false skips.

## [2.4.32] - 2026-12-15

### Changed

- The npm launcher package now ships a README and declares homepage/bug URLs.
- Static-page tests guard the session cleanup and `sessionEpoch` hooks in the
  embedded UI.
- An end-to-end CLI test covers `enva completions` for all five shells.
- Static-page tests assert the site CSP/referrer policies and the published
  `security.txt` contact.

## [2.4.31] - 2026-12-15

### Changed

- `--help` lists `enva completions <shell>` and the completion test covers all
  five supported shells.

## [2.4.30] - 2026-12-15

### Added

- `enva completions <shell>` generates Bash, Zsh, Fish, PowerShell, or Elvish
  completion scripts.

## [2.4.29] - 2026-12-15

### Fixed

- Late reveal/copy responses are ignored after logout, preventing plaintext
  values from being written into the cleared table or edit form.

## [2.4.28] - 2026-12-15

### Fixed

- LAN and remote SSH preview responses that arrive after logout are ignored,
  so they cannot repopulate cleared preview state.

## [2.4.27] - 2026-12-15

### Fixed

- In-flight secret and app list requests are ignored after logout or session
  expiry, preventing late responses from repopulating the cleared UI state.

## [2.4.26] - 2026-12-15

### Fixed

- Logout and session expiry now clear the plaintext export preview state and
  the LAN sync preview, not just the modal visibility.

## [2.4.25] - 2026-12-15

### Changed

- Updated compatible patch versions of Rust dependencies, including rustls,
  tokio, tracing, and ml-dsa.
- CI rejects duplicate change-type headings inside a single `CHANGELOG.md`
  version section, and the historical duplicates were merged.

## [2.4.24] - 2026-12-15

### Security

- Web responses now disable camera, microphone, geolocation, payment, and USB
  permissions, and enforce same-origin opener/resource isolation.

## [2.4.23] - 2026-12-15

### Security

- Web responses now include a Content-Security-Policy restricting resources to
  same-origin scripts/styles plus same-origin/data images, and forbidding
  framing, objects, base-uri changes, and cross-origin form posts.

## [2.4.22] - 2026-12-15

### Security

- Web responses now send `X-Content-Type-Options: nosniff`,
  `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, and
  `Cache-Control: no-store`.

## [2.4.21] - 2026-12-15

### Fixed

- Generic HTTP status failures such as `HTTP 500` now render a localized
  request-failed message.

## [2.4.20] - 2026-12-15

### Fixed

- Logout now actually focuses the password field, matching the documented
  behavior; 401 handling focuses it after displaying the localized error.

## [2.4.19] - 2026-12-15

### Fixed

- Logout clears any stale login error; 401 handling shows its localized error
  on the login overlay.
- The local build cleanup script now removes `fuzz/target/` as well as the
  root `target/` and `release/` directories.

## [2.4.18] - 2026-12-15

### Fixed

- Logout/session expiry resets the active view to All Secrets and clears the
  search field and in-memory tag filters.

## [2.4.17] - 2026-12-15

### Fixed

- Logout/session expiry also clears batch rows, import data, remote preview
  selections, and their rendered table DOM.

## [2.4.16] - 2026-12-15

### Fixed

- Logout and session expiry now close open overlays and clear secret-bearing
  form fields, quick-paste input, batch paste, remote password, file input, and
  import preview before returning to login.

## [2.4.15] - 2026-12-15

### Fixed

- Session expiry now uses the normal logout path, clearing in-memory secrets,
  app metadata, and rendered table/app-list DOM before returning to login.

## [2.4.14] - 2026-12-14

### Fixed

- Session-expired fallbacks and common browser network failures now show
  localized connection/re-login messages instead of raw English.

## [2.4.13] - 2026-12-14

### Fixed

- Web UI API calls that return 401 now clear the session, return to the login
  overlay, and show a localized re-login error instead of leaving the app
  visible with only a toast.

## [2.4.12] - 2026-12-14

### Fixed

- Malformed-token and malformed-token-header/signature/payload errors now show
  a localized re-login message instead of raw English.

## [2.4.11] - 2026-12-14

### Fixed

- Import validation and vault-path-required errors are localized in the Web UI.

## [2.4.10] - 2026-12-14

### Fixed

- Mobile layouts now contain the secrets table in its own horizontal scroll
  area, removing page-level horizontal overflow below 820px.

## [2.4.9] - 2026-12-14

### Fixed

- Mobile layouts now keep the sidebar navigation accessible as a horizontal
  strip, so app switching, settings, theme, language, add-app, and lock remain
  usable when the viewport is below 820px.

## [2.4.8] - 2026-12-14

### Fixed

- Remaining main-view strings are localized: theme toggle, bulk selection
  count, empty-state Add Secret, assign-modal empty state, secret modal titles,
  and secret value placeholder.

## [2.4.7] - 2026-12-14

### Fixed

- Web UI import dropzone/formats, remote SSH host headings, batch row count,
  and LAN checking status now follow the selected language.

### Changed

- The release workflow retries failed npm-publish jobs once before failing the
  release; registry propagation or transient npm failures no longer require a
  manual rerun.

## [2.4.6] - 2026-12-14

### Fixed

- macOS self-update now verifies the ad-hoc signature with
  `codesign --verify --strict` before persisting the replacement; an invalid
  signature aborts the update and leaves the existing binary intact.
- npm publish verification now allows up to 10 minutes for registry
  propagation; the previous 5-minute window was too short for a real release
  and could mark the release workflow failed after all tarballs were valid.

## [2.4.5] - 2026-12-14

### Fixed

- Web UI self-update status, check/apply buttons, failure text, and restart
  guidance now follow the selected language.
- The LAN service test reserves two distinct ephemeral ports, removing a
  same-port flake that could fail one platform in CI.

### Changed

- GitHub Release notes are now extracted from the matching `CHANGELOG.md`
  section by the release workflow instead of GitHub's generated notes.
- The npm publish workflow waits for every platform and launcher tarball to be
  registry-available before reporting success.
- CI validates that the current workspace version has extractable release
  notes and lints every shell script with `shellcheck`.

## [2.4.4] - 2026-12-14

### Fixed

- `enva lan peers` now waits briefly for mDNS when discovery is enabled, so a
  paired device renamed after pairing shows its current name instead of the
  name captured at pairing time.

### Changed

- CI uploads now declare explicit artifact retention: benchmark, coverage, and
  fuzz evidence for 14 days; intermediate release artifacts for 7 days.

## [2.4.3] - 2026-12-14

### Changed

- `enva update` now reminds the operator to restart a running Enva server after
  a successful binary replacement. macOS replacements are re-signed before the
  atomic swap.

## [2.4.2] - 2026-12-14

### Fixed

- macOS self-update now ad-hoc signs the downloaded Mach-O before atomically
  replacing the running binary, preventing a launchd code-signing spawn failure
  after the service restarts.
- Self-update assigns `0755` when installing a replacement for an absent target
  instead of inheriting a temporary file's restrictive mode.

## [2.4.1] - 2026-12-14

### Changed

- CI artifact upload/download actions refreshed to their current pinned
  releases across the benchmark, CI, fuzz, and release workflows.

### Dependencies

- Updated `dirs` from 6.0.0 to 7.0.0.

## [2.4.0] - 2026-12-13

### Changed

- **Unified YoRHa-terminal design language**: the README, project site, and
  embedded Web UI share a black/ivory/gold visual system, serif display type,
  monospace telemetry labels, square geometry, grid/scanline atmosphere, and
  restrained gold accents.
- **README and docs intro rewrite**: new boot-sequence structure, operator
  framing, LAN/config scope, security matrix, platform matrix, and command
  index. Added a repository banner asset.
- **Project homepage**: new hero, status strip, doctrine, LAN workflow,
  operator sequence, and archive links matching the product.

## [2.3.7] - 2026-12-13

### Fixed

- Paired-device names now refresh from current mDNS advertisements, and sync
  handshakes carry the local device name so the responder updates its stored
  peer name. Renaming a device no longer leaves the other side showing the
  name captured at pairing time.

## [2.3.6] - 2026-12-13

### Fixed

- Config push now gives explicit peer-specific confirmation that the remote
  `config.yaml` was updated, and explains which settings are portable. Vault
  app assignments are documented as a Vault sync concern; remote logging-level
  changes require a restart.

- Portable config diffs render logging levels as plain values instead of Rust
  `Option` debug output.

## [2.3.5] - 2026-12-12

### Fixed

- Login password errors are localized, including the initial wrong-password
  state.
- Table headers and the All Secrets view title follow the selected language.

## [2.3.4] - 2026-12-12

### Fixed

- Success/action toasts now follow the selected language, including dynamic
  messages for secrets, apps, SSH hosts, imports/exports, pairing, device names,
  and LAN operations. Relative timestamps use Chinese units.

## [2.3.3] - 2026-12-12

### Fixed

- Remaining Chinese dialog strings: assignment titles, secret helper hints,
  import format/table labels, export warnings and counts, remote empty state,
  settings path/version text, and merge empty states.
- Modal language switching now updates dynamic summaries and path previews
  without losing icons or code formatting.

## [2.3.2] - 2026-12-12

### Fixed

- Confirmation-dialog body text (delete secret/app/SSH, bulk delete, unassign)
  is localized when Chinese is selected.

## [2.3.1] - 2026-12-12

### Fixed

- **Chinese modal localization**: dialogs, buttons, placeholders, helper text,
  dynamic LAN sync states, import/export summaries, and confirmation actions
  now switch language with the rest of the UI. Translated hints keep their
  inline code formatting, and SVG icons are preserved when labels change.

## [2.3.0] - 2026-12-12

### Changed

- **Web UI redesign**: refreshed visual system, responsive shell, rounded table
  and cards, clearer status states, and a two-column **LAN Devices & Sync**
  panel with device naming, pairing, vault push, config sync, and recovery
  controls.
- **README rewrite**: product-focused overview, quick start, explicit security
  model, LAN workflow, and concise documentation links.

## [2.2.5] - 2026-12-12

### Changed

- **Vault sync defaults to push**: the Web UI's merged-vault push option is
  checked by default, and a single paired device is selected automatically so
  preview/merge can start immediately. The option remains user-uncheckable for
  local-only merges.

## [2.2.4] - 2026-12-12

### Fixed

- **Vault sync from the Web UI** now reloads secrets and apps immediately after
  a merge, offers an explicit **Push merged vault** option, and explains when a
  merge was local-only. Remote vault decryption failures now say that both
  devices must use the same vault password.

- **Config sync feedback** now refreshes the app list and re-previews after
  applying or pushing portable configuration.

## [2.2.3] - 2026-12-12



## [2.2.2] - 2026-12-12

### Added

- **Editable LAN device name**: the name defaults to the hostname and can be
  changed from the LAN panel or `enva lan rename <name>`; the new name is
  persisted and re-advertised immediately.
- **LAN recovery controls**: the LAN panel can rebuild mDNS discovery and add
  a peer by private IP/port when automatic discovery is unavailable.
- **Bulk secret selection**: checkbox selection in the secrets table, select-all
  for visible rows, and bulk Export, Assign to app, Unassign, and Delete actions.

### Changed

- **Shorter pairing codes**: LAN pairing now uses an eight-character
  `XXXX-XXXX` Crockford Base32 code instead of a 24-character token. The code is
  still single-use, two-minute, and rate-limited; paired keys remain pinned.

## [2.2.1] - 2026-12-12

### Fixed

- **LAN status counts**: `nearby_peers` now excludes already-paired devices, so
  the status text matches the nearby list.
- **LAN config freshness**: the running LAN service re-reads its config file, so
  config changes applied by a CLI process are visible to the Web UI/API; the
  service now honors the same `--config` / `ENVA_CONFIG` path as the server.
- **LAN merge feedback**: the Web UI clears the stale diff summary after a vault
  merge and asks for a fresh preview.

## [2.2.0] - 2026-12-11

### Added

- **LAN peer discovery and sync**: mDNS discovery, one-time-code pairing with
  pinned Noise keys, encrypted vault preview/merge/push, and portable config
  sync. Disabled by default; the Web UI exposes a LAN panel and the CLI adds
  `enva lan status|discover|peers|pair|accept|unpair|sync`.
- **`enva serve --lan`**: enable the LAN listener for one run without editing
  config.

### Security

- LAN sync binds a separate port, accepts only private/link-local peers, keeps
  the loopback Web UI/API closed, transfers only encrypted vault bytes, and
  requires an explicit confirmation before applying changes.

## [2.1.3] - 2026-12-11

### Added

- **`enva update --check`**: print the current and latest versions, selected
  asset, and release URL without downloading or replacing the binary.

### Changed

- **Smaller release binary**: trimmed unused axum default features, the
  `tower-http` `fs` feature, the `rust-embed` axum responder, and the
  tracing-log/default `tracing-subscriber` features. The stripped binary drops
  from 6,398,464 to 6,199,536 bytes (-3.1%).

## [2.1.2] - 2026-12-11

### Added

- **Export file downloads**: the web export modal can download the selected
  format as a file with format-aware names, and `enva vault export -o FILE`
  writes plaintext exports with `0600` permissions on Unix (refusing silent
  overwrites without `--force`).

### Changed

- Export previews now protect against stale responses, disable the download
  action when nothing is selected, and warn that downloads are unencrypted.

## [2.1.1] - 2026-12-10

### Changed

- **Smaller, faster binary**: removed the tracing `env-filter`/regex machinery,
  `secrecy`, `mime_guess`, and unused SSH compression; replaced the blocking
  `reqwest` self-update client with `ureq`. The stripped release binary shrank
  from 7,226,368 to 6,398,464 bytes (-11.5%) and peak RSS from 2.80 to 2.70 MiB.
- **Faster metadata snapshots**: borrow secret ids/aliases in the reference
  index and pre-size binding vectors; the 100-app snapshot dropped from 1.13 to
  1.03 ms in the recorded benchmark run.
- **Docs and rules cleanup**: removed the historical branding assets, condensed
  the verification/agent-index references, deleted the redundant macOS E2E
  workflow, and adopted canonical `shendeguize` URLs and default repository.

## [2.1.0] - 2026-12-10

### Changed

- **Independent npm scope**: npm packages are now published as `@shendeguize/enva`
  plus `@shendeguize/enva-{platform}` packages instead of depending on the
  `@yorha-agents` organization. The launcher, optional dependencies,
  npm-managed update warning, release tooling, and documentation use the new
  scope.
- **Persistent npm publishing token**: the npm publish workflow now uses the
  `NPM_TOKEN` repository secret when present (falling back to OIDC trusted
  publishing otherwise), so releases do not depend on an interactive 2FA
  trusted-publisher update. Tokens are rotated before their npm expiry.

### Fixed

- **npm repository metadata**: all npm packages now point `repository.url` at the current repository, and the release workflow aligns it with `${{ github.repository }}` before publishing. npm trusted publishing requires this field to match the GitHub repository exactly; the old `YoRHa-Agents/EnvA` metadata caused `ENEEDAUTH` after the repository moved to `shendeguize/EnvA`.

## [2.0.0] - 2026-12-10

### Added

- **Six native release targets**: macOS x86_64 (`enva-macos-x86_64`) and Windows x86_64/aarch64 (`enva-windows-x86_64.exe`, `enva-windows-aarch64.exe`) join the existing Linux and macOS aarch64 assets. `release-targets.json` is the single source of truth, and CI builds each target natively (no cross-compilation or zig step).
- **Windows installer and self-update**: `scripts/install.ps1` verifies `SHA256SUMS` with `Get-FileHash`, installs to `%LOCALAPPDATA%\Enva\bin`, and runs `enva vault self-test`; `enva update` now resolves the Windows `.exe` assets. npm gains `darwin-x64`, `win32-x64`, and `win32-arm64` platform packages.
- **Web session cache**: the vault key is derived once at login; authenticated requests reuse the cached store instead of re-running Argon2id and reloading the vault on every request. The cache reloads on vault mtime/size changes and is cleared on logout or vault-path change.
- **`POST /api/secrets/export`**: server-side export of a selected scope (`scope`, optional `aliases`, `format`) returning `env`, `json`, `enva-json`, or `yaml` text; the UI no longer assembles export bundles client-side.
- **Vault benchmarks**: criterion benches for vault load/export, listing, indexed app-binding resolution, metadata snapshots, selection cloning, and merge alongside the existing crypto benches.
- **Release pipeline rehearsal and verification**: `scripts/release-rehearsal.sh` builds/packages every locally buildable target, generates and verifies `SHA256SUMS`, installs through a local HTTP mirror, and validates npm packaging; `scripts/generate-checksums.sh` / `scripts/verify-release-assets.sh` are shared by CI and local rehearsals. `release.yml` gains a `dry_run` dispatch input and a post-publish `verify-install` matrix that installs the published release through both installers. `enva update` now verifies the release `SHA256SUMS` asset, and release binaries embed the publishing repository (`ENVA_RELEASE_REPO`) so forks self-update from their own releases; installers accept `ENVA_RELEASE_REPO` and `ENVA_RELEASE_BASE_URL`. The full runbook is in `docs/releasing.md`.
- **`vault set/edit --value-stdin`**: read a secret value from stdin instead of argv, preserving it verbatim apart from one trailing newline. This avoids OS command-line length limits (notably Windows `CreateProcess` ~32K) for large secrets.
- **End-to-end verification suite**: `scripts/e2e.sh` exercises 48 CLI + web API checks (including UTF-8 interpolation, export/import formats, session-cache behavior, concurrent writes, CORS and graceful shutdown) and optionally a real SSH deploy/sync transport. It runs in CI on Linux/macOS and against release artifacts; `docs/verification.md` records the executed macOS/Linux/Windows build and test matrix plus fuzz runs.

### Performance

- **Web requests no longer derive the vault key**: one Argon2id derivation per login instead of one per request. Measured `GET /api/secrets` p50 on the benchmark machine: 78.92 ms → 0.25 ms (~317x), p95 81.69 ms → 0.29 ms.
- **Single-pass vault indexing**: `list`, app-binding resolution, ordered injection, `clone_selected`, and `list_all_metadata` build the id/alias and app-usage indexes once per call instead of rescanning secrets per app/reference. The 100-app metadata snapshot dropped from 18.55 ms to 1.08 ms on a 1,000-secret fixture.
- **Faster release profile**: `opt-level = 3` with fat LTO (from `opt-level = "s"`); measured crypto primitives became 1.5x–2.9x faster and the stripped binary shrank 8.86 MB → 7.21 MB because unused dependency stacks were removed.
- **Dependency removal**: `jsonwebtoken`/RSA/ECDSA, `chrono`, `regex`, `shellexpand`, and the `ssh2`/libssh2/OpenSSL stack were replaced with a small HS256 implementation, `jiff`, hand-written validators, and pure-Rust `russh`. `cargo deny check` now passes advisories, bans, licenses, and sources.

### Changed

- **Breaking: `enva-core` public API**: unused modules (`crypto`, `profile`, `resolver`, `store`, `file_backend`, `audit`, `types`) were removed; vault-file types, canonical HMAC input, and in-place migration now live in `enva_core::vault_format`; `vault_crypto` keeps the KDF/value/HMAC primitives. Canonical HMAC bytes are pinned by new known-answer tests.
- **Breaking: web conflict-resolution body**: `POST /api/ssh/sync-merge` now takes `{"host_alias","remote_path","resolutions":[{"choice":"KeepLocal|KeepRemote|KeepBoth","target":{"kind":"secret"|"app","name":"…"}}]}` so same-named secrets and apps resolve unambiguously.
- **Breaking: JWT lifetime follows configuration**: `expires_in` and the token expiry now equal `web.session_timeout` (default 1800s) instead of a fixed 30 minutes; tokens remain bound to the vault path and are invalidated when it changes.
- **Breaking: configuration surface narrowed to implemented keys**: documentation and examples now cover only `vault_path`, `defaults.kdf`, `web.{host,port,session_timeout}`, `logging.level`, and `apps.{description,app_path,override_system}`. Previously documented but unimplemented settings (shell integration and hook paths, password cache/timeout, CORS/rate-limit overrides, audit log path, default app / `ENVA_APP`, and per-app `secrets`/`overrides` in config) are no longer part of the supported surface and have no effect — bindings and injection names live in the vault.
- **SSH rate limiting**: login attempts are now limited by the TCP peer address rather than `X-Forwarded-For`/`X-Real-IP` headers, and the web error envelope is produced by one centralized mapping.
- **Release tooling**: `build.sh`, `scripts/test-macos.sh`, and the Apple SDK shim were replaced by `scripts/package-release.sh` (host/target packaging), `scripts/smoke.sh`, and `scripts/smoke.ps1`; `SHA256SUMS` is generated from `release-targets.json`; `RWC_POST_INSTALL_HOOK` / `RWC_*` installer aliases were dropped in favor of `ENVA_*`.
- **Documentation**: design drafts, screenshots, and upstream-base alignment notes were removed; `docs/` now documents the current CLI, API, vault format 2.1, configuration, deployment, performance methodology, and security model. `AGENTS.md` is hand-maintained, and the generated `.rules/` directory was deleted.

### Removed

- `crates/enva/tests/reimplementation_oracle.rs` and its references to deleted design documents, replaced by `crates/enva/tests/release_contract.rs`, which checks documentation links, release-target consistency, installer coverage, and the real CI gates.

## [1.4.5] - 2026-09-01

### Fixed

- **npm publishing now succeeds without a manual re-dispatch**: `release.yml` reached npm through `workflow_call`, and npm's trusted publishing validates the *calling* workflow, so the registry saw `release.yml` while the registered publisher names `npm-publish.yml` and rejected every automated publish with `ENEEDAUTH`. The release now dispatches `npm-publish.yml` as its own run — matching the identity the publisher expects — and watches it for the exit status, so a failed publish still turns the release red. `npm-publish.yml` no longer exposes a `workflow_call` trigger, and the run it dispatches is located by correlation id rather than by timestamp so a concurrent publish cannot be mistaken for it.

## [1.4.4] - 2026-09-01

### Changed

- **Crypto stack upgraded to the RustCrypto `digest` 0.11 generation**: `aes-gcm` 0.11, `argon2` 0.6, `hkdf` and `hmac` 0.13, `sha2` 0.11, and `rand` 0.10. The vault's on-disk format is unchanged — vaults written by earlier releases decrypt as-is, and values written by this release are still readable by 1.4.3, so downgrading stays safe.
- **Dependencies**: `criterion` 0.8, `jsonwebtoken` 11, `tower-http` 0.7, `base64` 0.23, and all GitHub Actions repinned to current releases.

### Added

- **Crypto known-answer vectors**: Argon2id key derivation, alias-bound AES-256-GCM ciphertexts, HMAC-SHA256 integrity tags, and HKDF-SHA256 payloads are now asserted byte-for-byte against vectors captured from a previous release. A dependency upgrade that would silently orphan existing vaults now fails CI instead.

### Fixed

- **Malformed vault IV**: A stored `ENC[...]` entry whose IV is the wrong length now reports an invalid ENC format instead of relying on a helper that panics.
- **v1.4.2 checksum manifest**: The published `SHA256SUMS` for v1.4.2 listed only one of the three binaries, under a stale `release/` path prefix. It has been regenerated in place; the binaries themselves are untouched.

## [1.4.3] - 2026-09-01

### Fixed

- **Release checksum manifest**: `SHA256SUMS` is now generated once after every platform binary is present, instead of separately by each build job where the second artifact download overwrote the first. The v1.4.2 manifest listed only one binary and prefixed it with a stale `release/` path; entries now use bare filenames so `shasum -a 256 -c SHA256SUMS` works directly in the download directory.
- **npm packaging on macOS**: `scripts/prepare-npm-packages.sh` no longer relies on a bash 4 associative array, which aborted on the macOS runner's bash 3.2.
- **Release automation permissions**: `auto-tag-release.yml` now requests the `actions: write` scope it needs to dispatch the release workflow, and `release-prep.yml` degrades to a manual compare link where organization policy forbids Actions from opening pull requests instead of failing the run.
- **Changelog ordering**: `scripts/bump_version.sh` inserts new release sections below `[Unreleased]` rather than above the file's introductory prose.

## [1.4.2] - 2026-08-31

### Added

- **npm distribution**: Enva is now installable with `npm install -g @yorha-agents/enva`. The main package is a thin shim that resolves a platform package (`@yorha-agents/enva-linux-x64`, `@yorha-agents/enva-linux-arm64`, `@yorha-agents/enva-darwin-arm64`) declared through `os`/`cpu` and `optionalDependencies`. Publishing runs on npm trusted publishing (OIDC) with build provenance.
- **GitHub Actions CI**: PR and `main` gates for `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `cargo deny`, HTML lint, coverage floors, and benchmark compilation, aggregated behind a single `CI status` check. GitHub is now the sole authoritative CI; `.gitlab-ci.yml` was removed.
- **Three-stage release pipeline**: `release-prep.yml` bumps every version surface and opens a release branch, `auto-tag-release.yml` tags once the version lands on `main`, and `release.yml` cross-compiles all three targets, runs the macOS end-to-end suite against the real binary, publishes the GitHub Release, then hands off to `npm-publish.yml`.
- **Coverage, fuzz, and benchmark gates**: Blocking coverage floors for the workspace and `enva-core`, three `cargo-fuzz` targets (vault JSON parsing, import formats, key material), and a weekly benchmark run that archives criterion output.
- **Supply-chain policy**: `deny.toml` advisory/license/source policy, Dependabot for `cargo` and `github-actions`, and SHA-pinned third-party actions.
- **Version consistency test**: A Rust test asserts the crate version matches the marketing site, the embedded web UI, and all four npm manifests.

### Changed

- **Toolchain pinned to Rust 1.98.0** via `rust-toolchain.toml`, with workspace-level lints (`unsafe_code = "forbid"`) inherited by both crates, and MSRV documentation updated to match.
- **`jsonwebtoken` now uses the `aws_lc_rs` backend** instead of `rust_crypto`, dropping the vulnerable `rsa` dependency.

### Fixed

- **`enva update` under npm**: Updating a binary installed through npm now warns and points at `npm update -g @yorha-agents/enva` rather than silently replacing a package-managed file. `--force` bypasses the guard.
- **Environment-dependent config tests** no longer race on process-global environment variables when the suite runs in parallel.
- **Single-platform builds**: `build.sh` resolves one explicitly requested target instead of failing on an empty deduplication result.

## [1.4.1] - 2026-04-12

### Fixed

- **Sticky table headers**: All column headers now remain visible while scrolling. A CSS specificity bug (`position: relative` on sortable headers overriding `position: sticky`) caused sortable columns to scroll away while non-sortable ones stayed pinned.
- **Export modal layout**: Relocated the tag filter control to the Select All / Clear All row and made the search box full-width standalone, eliminating horizontal overflow on narrow viewports.

### Added

- **Copy value button**: Each secret row now has a clipboard icon that copies the decrypted value without needing to reveal it first. Uses Clipboard API with textarea fallback.
- **Responsive modal handling**: Added `@media (max-width: 640px)` breakpoint constraining modals to 95vw with tighter action row gaps.
- **Accessibility improvements**: Eye toggle buttons now carry dynamic `title` attributes ("Reveal value" / "Hide value"); added missing `filterTags` i18n key to both EN and ZH locales.

## [1.4.0] - 2026-04-08

### Added

- **Export tag filter**: The export modal now includes tag-based filtering with Any/All matching so operators can isolate the subset they want to export without scrolling the full scope.
- **Export keyword search**: The export modal now supports keyword search across aliases, injected keys, descriptions, and tags to locate export targets faster.

### Changed

- **Filtered export bulk actions**: Select/Clear All now applies to the visible filtered export list while preserving any selections outside the current filter, and the GitHub Pages demo keeps the same control surface as the embedded UI.

## [1.3.0] - 2026-04-07

### Added

- **Column sorting**: Click any column header (Alias, Key, Tags, Used By, Updated) in the All Secrets view to sort ascending/descending. Sort state persists across sessions via localStorage. Includes keyboard accessibility (Enter/Space to toggle) and ARIA sort attributes.
- **Tag checkbox filter**: New "Tags" filter button in the toolbar opens a dropdown with checkboxes for each tag. Supports AND/OR mode toggle. Filter state persists across sessions. Shows active filter count badge. Close with Escape or outside click.

### Changed

- **UI-Pro polish**: Sort headers show animated arrow indicators, tag filter dropdown has smooth open/close transitions, all interactive elements have visible focus states per WCAG guidelines.

## [1.2.0] - 2026-04-07

### Added

- **Environment variable interpolation**: Secret values can now reference earlier secrets using `$VAR` or `${VAR}` syntax. Variables are resolved in the app's secret list order during injection — if A=aaa and B=$A, then B resolves to aaa. Unknown references resolve to empty string; `\$` escapes a literal dollar sign. Falls back to OS environment variables.
- **Secret reordering**: New `PUT /api/apps/{app}/secrets/order` endpoint to reorder secrets within an app. The web UI app view now includes drag handles for reordering secrets via drag-and-drop — order is saved automatically.
- **Drag-and-drop UI**: When viewing a specific app's secrets, a grip handle appears on each row. Drag rows to reorder; the new order is persisted immediately via the API.

### Fixed

- **Table header spacing**: Removed extra top padding on the secrets table container so the column headers sit flush against the toolbar.

## [1.1.0] - 2026-04-06

### Added

- **Version display**: The static GitHub Pages site and the embedded web UI now show the current release version. A public `/api/version` endpoint returns the compiled version without authentication.
- **Port persistence**: `enva` (no subcommand) reads the last successfully used port from `~/.enva/last_port`, falling back to `web.port` in config (default 8080). Every serve invocation saves the port for next time.
- **Auto-open browser**: `enva` and `enva serve` now open the default browser automatically on startup. Use `enva serve --no-open` to suppress.
- **Web UI self-update**: The Settings panel can now check for updates *and* apply them directly (`POST /api/update/apply`), replacing the previous "run `enva update` in your shell" message.

### Changed

- **Documentation sync**: README, English and Chinese user guides, API specs, config references, deployment guides, agent index, and GitHub Pages site updated to reflect port persistence, `--no-open`, web UI update flow, and corrected `enva vault self-test` command references.

## [1.0.0] - 2026-04-02

### Added

- **Tracked migration adoption guide**: Added `docs/design/en/migration_adoption.md` so Enva's downstream adoption of `RustWebAppCommon` validation seams has a tracked, portable handoff instead of relying on `.local/` notes.
- **Post-install smoke script**: Added `scripts/post_install_smoke.sh` as the canonical Enva product smoke entry point for installed binaries.
- **Product validation oracle coverage**: Expanded `reimplementation_oracle.rs` to cover tracked migration adoption docs, installer hook compatibility, and product CI gate expectations.

### Changed

- **Web shell alignment**: Restyled the GitHub Pages landing, live demo, embedded web UI, and design demo to use the neutral shell language shared with `RustWebAppCommon` while preserving Enva-specific workflows and parity hooks.
- **Installer hook compatibility**: `scripts/install.sh` now accepts `ENVA_POST_INSTALL_HOOK` and `RWC_POST_INSTALL_HOOK`, running product smoke through a unified post-install seam.
- **Product gate alignment**: Tightened GitHub Pages and GitLab validation so Rust tests, HTML validation, and tracked oracle expectations stay closer to the release validation bar.
- **Documentation front door**: Refreshed README, docs index, agent index, and common-alignment docs to describe the shared shell, tracked adoption notes, and portable truth sources.

### Fixed

- **Local-only oracle dependency**: Replaced `.local` as the only compatibility-oracle source in tracked tests with a checked-in migration adoption document so clean clones and CI do not depend on ignored workspace notes.

## [0.6.1] - 2026-04-01

### Fixed

- **Remote action modal alignment**: Fixed the remote deploy/sync option checkboxes so labels align correctly in the embedded web UI instead of being pushed to the far edge of the modal.
- **Inline remote validation**: Added an in-modal remote action error area so host/path/password validation stays visually aligned with the remote action form.

## [0.6.0] - 2026-04-01

### Added

- **Dedicated command mode**: Added `enva --cmd "<command>" <app>` so arbitrary command injection stays available while direct app launches use a clearer argv-forwarding path.
- **Static page coverage**: Added `static_pages.rs` smoke tests to keep the embedded web UI and browser demo import/export selection controls in sync.
- **Release branding exports**: Added PNG project icon, social preview, and YoRHa avatar assets for GitHub/social release surfaces.

### Changed

- **App launch argv**: `enva <APP> [ARGS...]` now forwards trailing arguments directly to the configured `app_path`, including flag-like args and a literal `--`.
- **Bundle import merge behavior**: Portable bundle imports now preserve existing app bindings instead of clearing them before applying imported bindings.
- **Import/export UX**: Expanded the embedded web UI and demo with row selection, conflict summaries, and replace-existing controls before import/export actions.
- **Documentation**: Updated the README, agent index, and EN/ZH design docs to reflect the new launch contract and release-facing workflows.

### Fixed

- **Launch mode argument passing**: Direct application launches no longer misinterpret trailing arguments as a replacement command.

## [0.5.0] - 2026-04-01

### Added

- **Portable bundle formats**: Added `enva-json` and `yaml` bundle import/export formats so Enva data can be moved between instances without manual conversion.
- **Shared transfer layer**: Added a centralized import/export module to keep CLI, API, web UI, and demo format handling aligned.
- **Import/export coverage**: Added CLI and web route regression tests for bundle round-trips, unsupported format validation, and cross-surface format behavior.

### Changed

- **CLI import/export**: `enva vault export` now supports `env`, flat `json`, `enva-json`, and `yaml`; `enva vault import` now imports flat env/json files or bundle files with inferred or explicit formats.
- **Web UI and demo**: Expanded import/export selectors and previews to cover `.env`, flat JSON, Enva JSON bundles, and YAML bundles with matching terminology across both surfaces.
- **Documentation**: Updated README, agent index, API specs, and user guides to reflect the new format matrix and command vocabulary.

## [0.4.0] - 2026-03-31

### Added

- **GitHub Pages site**: Static landing page at `yorha-agents.github.io/EnvA/` with feature overview, installation guide, and quickstart — built with NieR:Automata design language.
- **Interactive demo**: Browser-based vault simulation at `demo.html` with full CRUD workflow, localStorage persistence, pre-seeded example data, and simulated CLI output.
- **NieR:Automata branding**: New SVG logo, icon, and banner in YoRHa military style (gold/black/ivory palette, lock motif, corner brackets, diamond decorations).
- **Design language**: palette, typography, and decoration rules live in `site/css/style.css` and the embedded UI styles.
- **GitHub Actions**: `deploy-pages.yml` workflow for automatic site deployment with HTML validation.
- **Community files**: `CONTRIBUTING.md`, issue templates (bug report, feature request), and PR template.

### Changed

- **Web UI restyle**: Migrated the embedded product web UI from indigo/Outfit to NieR:Automata gold/Jost design language — CSS-only changes with zero JavaScript modifications. Dark theme uses black/gold/ivory; light theme uses parchment/amber.
- **README rewrite**: Updated with NieR narrative style, new banner, demo links, SVG mock screenshots, and restructured documentation links.
- **Favicon**: Updated `icon.svg` to NieR-style lock icon with corner brackets.
- **Border radius**: Reduced from 8px/12px to 2px/4px across all UI components for sharper NieR aesthetic.

## [0.3.0] - 2026-03-31

### Added

- **Self-update CLI**: Added `enva update [--version <tag>] [--force]` to download the matching release binary from GitHub Releases, verify the asset size / SHA256 digest, and atomically replace the installed executable.
- **Remote vault preview**: Added `POST /api/ssh/remote-preview` plus web UI support for inspecting remote secrets, apps, and bindings before running sync/deploy actions.
- **Selective remote actions**: Added `POST /api/ssh/selective-sync` and `POST /api/ssh/selective-deploy` so the web UI can merge only selected secrets/apps (and optional bindings) instead of replacing the whole vault.
- **Web-managed SSH hosts**: Added `POST` / `PUT` / `DELETE /api/ssh/hosts` backed by `~/.enva/ssh_hosts.json`, merged with parsed `~/.ssh/config` entries for a single host list.
- **Vault diff/merge endpoints**: Added `POST /api/ssh/sync-preview` and `POST /api/ssh/sync-merge` to support the diff/merge review workflow from the web UI.
- **Update check endpoint**: Added `GET /api/update/check` returning current/target version and platform asset information.

### Changed

- **Web remote UX**: Expanded the `Remote` modal to support host CRUD, remote preview, selective sync/deploy, and diff/merge review without leaving the dashboard.
- **Settings UX**: Added a settings-panel update check powered by `/api/update/check` so operators can see when a newer release is available for the current platform.
- **Vault merge API**: Extended `merge_from` with optional `selected_secret_aliases` and `selected_app_names` filter parameters; `None` preserves existing full-merge behavior.
- **Dependencies**: Added `reqwest` (rustls-tls), `semver`, `sha2`, and `mockito` (dev) to the `enva` crate.

## [0.2.0] - 2026-03-31

### Added

- **Web SSH management**: Added browser-driven SSH host discovery from `~/.ssh/config`, explicit host-list refresh, and web `deploy` / `sync-from` flows that reuse the existing validated SSH/SFTP transport.
- **Rename-safe identity**: Added immutable internal ids for secrets and applications so aliases and app names can be edited without breaking assignments, overrides, or env injection.
- **Release coverage**: Added migration, rename, SSH route, and CLI injection regressions to cover the new release surface end to end.

### Changed

- **Vault format**: Upgraded the runtime vault format to `2.1`, preserving alias- and app-name keyed UX while normalizing internal app secret references to stable ids on save.
- **Web UX**: Expanded the built-in web UI with a `Remote` modal for SSH actions plus editable secret aliases and application names.
- **Documentation**: Updated the README and vault format specifications to document the SSH workflow, stable-id migration model, and rename semantics.

### Fixed

- **Alias rename safety**: Secret alias renames now re-encrypt the ciphertext with the new alias-bound AAD so decrypted values remain valid after save.
- **Binding persistence**: Secret and app renames now preserve override mappings, assigned secret references, and command injection behavior instead of orphaning them.

## [0.1.2] - 2026-03-30

### Added

- **Vault sync**: Added `enva vault deploy --to user@host:/path` and `enva vault sync-from --from user@host:/path` for SSH/SFTP-based whole-vault transfer, with explicit overwrite handling and post-transfer validation.
- **Path UX**: Added absolute-path toggles and resolved-path previews in the web login, settings, and app edit flows so vault and application paths can be reviewed before saving.

### Changed

- **Path resolution**: Unified `--vault`, config `vault_path`, `vault init --vault`, and direct app launch `app_path` handling so `~`, relative, and absolute paths resolve consistently from the current working directory.
- **App launch fallback**: `apps.<name>.app_path` in `.enva.yaml` now serves as a direct-launch fallback when the vault-stored app path is empty.
- **Web settings**: Changing the selected vault path in the web UI now updates the backend session state and forces re-authentication so tokens stay bound to the active vault file.
- **Documentation**: Updated README, config references, API specs, and project config examples to match the implemented vault and app path semantics.

### Fixed

- **CLI flags**: Removed the `serve -p` short-flag collision with the global password flag so debug and release builds can start the web server consistently.

## [0.1.1] - 2026-03-30

### Added

- **Branding**: Added SVG logo/icon assets for documentation and the embedded web UI favicon.
- **Demo media**: Added real web UI screenshots for login, dashboard overview, secret editing, and light theme presentation.

### Changed

- **README**: Refreshed the project landing section with a centered hero, spotlight summary, release badges, screenshot gallery, and build script guidance while keeping the technical reference sections intact.
- **Web UI**: Exposed `icon.svg` as an embedded static asset and added a focused test to ensure the favicon ships with the bundled web files.

## [0.1.0] - 2026-03-30

First stable release of the Enva CLI and vault tooling.

### Added

- **Vault**: Encrypted local vault (AES-256-GCM, Argon2id KDF, HMAC-SHA256 integrity) with alias-based secrets, per-app bindings, import/export, and `vault edit` for partial updates (key, value, description, tags).
- **CLI**: `enva` command-line interface for vault lifecycle, app injection (`enva <app> -- <cmd>`), and configuration under `~/.enva/`.
- **Web UI**: Built-in Axum web UI for vault management; authenticated HTTP API for apps, secrets (list/get/upsert/edit/delete), assignments, and login/session flow.
- **Core library**: `enva-core` crate for crypto, file store, and credential resolution.
- **Distribution**: `scripts/install.sh` for GitHub release binaries; root `build.sh` for parallel multi-platform release builds into `release/` (Linux x86_64/aarch64, macOS Apple Silicon).

### Notes

- Prebuilt binaries for this release: `enva-linux-x86_64`, `enva-linux-aarch64`, `enva-macos-aarch64`. Verify with `SHA256SUMS` attached to the GitHub release.

[Unreleased]: https://github.com/shendeguize/EnvA/compare/v2.4.70...HEAD
[2.4.70]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.70
[2.4.69]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.69
[2.4.68]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.68
[2.4.67]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.67
[2.4.66]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.66
[2.4.65]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.65
[2.4.64]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.64
[2.4.63]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.63
[2.4.62]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.62
[2.4.61]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.61
[2.4.60]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.60
[2.4.59]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.59
[2.4.58]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.58
[2.4.57]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.57
[2.4.56]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.56
[2.4.55]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.55
[2.4.54]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.54
[2.4.53]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.53
[2.4.52]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.52
[2.4.51]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.51
[2.4.50]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.50
[2.4.49]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.49
[2.4.48]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.48
[2.4.47]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.47
[2.4.46]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.46
[2.4.45]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.45
[2.4.44]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.44
[2.4.43]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.43
[2.4.41]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.41
[2.4.40]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.40
[2.4.39]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.39
[2.4.38]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.38
[2.4.37]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.37
[2.4.36]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.36
[2.4.35]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.35
[2.4.34]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.34
[2.4.33]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.33
[2.4.32]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.32
[2.4.31]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.31
[2.4.30]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.30
[2.4.29]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.29
[2.4.28]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.28
[2.4.27]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.27
[2.4.26]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.26
[2.4.25]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.25
[2.4.24]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.24
[2.4.23]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.23
[2.4.22]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.22
[2.4.21]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.21
[2.4.20]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.20
[2.4.19]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.19
[2.4.18]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.18
[2.4.17]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.17
[2.4.16]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.16
[2.4.15]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.15
[2.4.14]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.14
[2.4.13]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.13
[2.4.12]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.12
[2.4.11]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.11
[2.4.10]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.10
[2.4.9]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.9
[2.4.8]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.8
[2.4.7]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.7
[2.4.6]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.6
[2.4.5]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.5
[2.4.4]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.4
[2.4.3]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.3
[2.4.2]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.2
[2.4.1]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.1
[2.4.0]: https://github.com/shendeguize/EnvA/releases/tag/v2.4.0
[2.3.7]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.7
[2.3.6]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.6
[2.3.5]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.5
[2.3.4]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.4
[2.3.3]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.3
[2.3.2]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.2
[2.3.1]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.1
[2.3.0]: https://github.com/shendeguize/EnvA/releases/tag/v2.3.0
[2.2.5]: https://github.com/shendeguize/EnvA/releases/tag/v2.2.5
[2.2.4]: https://github.com/shendeguize/EnvA/releases/tag/v2.2.4
[2.2.3]: https://github.com/shendeguize/EnvA/releases/tag/v2.2.3
[2.2.2]: https://github.com/shendeguize/EnvA/releases/tag/v2.2.2
[2.2.1]: https://github.com/shendeguize/EnvA/releases/tag/v2.2.1
[2.2.0]: https://github.com/shendeguize/EnvA/releases/tag/v2.2.0
[2.1.3]: https://github.com/shendeguize/EnvA/releases/tag/v2.1.3
[2.1.2]: https://github.com/shendeguize/EnvA/releases/tag/v2.1.2
[2.1.1]: https://github.com/shendeguize/EnvA/releases/tag/v2.1.1
[2.1.0]: https://github.com/shendeguize/EnvA/releases/tag/v2.1.0
[2.0.0]: https://github.com/shendeguize/EnvA/releases/tag/v2.0.0
[1.4.5]: https://github.com/shendeguize/EnvA/releases/tag/v1.4.5
[1.4.4]: https://github.com/shendeguize/EnvA/releases/tag/v1.4.4
[1.4.3]: https://github.com/shendeguize/EnvA/releases/tag/v1.4.3
[1.4.2]: https://github.com/shendeguize/EnvA/releases/tag/v1.4.2
[1.4.1]: https://github.com/shendeguize/EnvA/releases/tag/v1.4.1
[1.4.0]: https://github.com/shendeguize/EnvA/releases/tag/v1.4.0
[1.3.0]: https://github.com/shendeguize/EnvA/releases/tag/v1.3.0
[1.2.0]: https://github.com/shendeguize/EnvA/releases/tag/v1.2.0
[1.1.0]: https://github.com/shendeguize/EnvA/releases/tag/v1.1.0
[1.0.0]: https://github.com/shendeguize/EnvA/releases/tag/v1.0.0
[0.6.1]: https://github.com/shendeguize/EnvA/releases/tag/v0.6.1
[0.6.0]: https://github.com/shendeguize/EnvA/releases/tag/v0.6.0
[0.5.0]: https://github.com/shendeguize/EnvA/releases/tag/v0.5.0
[0.4.0]: https://github.com/shendeguize/EnvA/releases/tag/v0.4.0
[0.3.0]: https://github.com/shendeguize/EnvA/releases/tag/v0.3.0
[0.2.0]: https://github.com/shendeguize/EnvA/releases/tag/v0.2.0
[0.1.2]: https://github.com/shendeguize/EnvA/releases/tag/v0.1.2
[0.1.1]: https://github.com/shendeguize/EnvA/releases/tag/v0.1.1
[0.1.0]: https://github.com/shendeguize/EnvA/releases/tag/v0.1.0
