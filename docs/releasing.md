# Release Runbook

This is the operator runbook for publishing Enva. The pipeline is tag-driven:
one annotated tag produces all six native assets, `SHA256SUMS`, a GitHub
Release, npm packages, and an install verification run.

## What a release contains

`release-targets.json` is the single source of truth. The release matrix is
built natively on each target runner (no cross-compilation, no zig):

| OS | Arch | Rust triple | Asset | Runner |
|----|------|-------------|-------|--------|
| Linux | x86_64 | `x86_64-unknown-linux-gnu` | `enva-linux-x86_64` | `ubuntu-latest` |
| Linux | aarch64 | `aarch64-unknown-linux-gnu` | `enva-linux-aarch64` | `ubuntu-24.04-arm` |
| macOS | x86_64 | `x86_64-apple-darwin` | `enva-macos-x86_64` | `macos-15-intel` |
| macOS | aarch64 | `aarch64-apple-darwin` | `enva-macos-aarch64` | `macos-15` |
| Windows | x86_64 | `x86_64-pc-windows-msvc` | `enva-windows-x86_64.exe` | `windows-latest` |
| Windows | aarch64 | `aarch64-pc-windows-msvc` | `enva-windows-aarch64.exe` | `windows-11-arm` |

Additional release files: `SHA256SUMS` (one line per asset, bare basenames,
verified by both installers and `enva update`).

## Pipeline jobs

`.github/workflows/release.yml` runs:

1. **validate** — tag format, tag reachable from `main`, version surfaces
   (`Cargo.toml`, `CHANGELOG.md`, npm manifests), and manifest consistency.
2. **build** (matrix) — native release build with `scripts/package-release.sh`,
   `scripts/smoke.sh`/`smoke.ps1`, and `scripts/e2e.sh` on Linux/macOS.
   Binaries are compiled with `ENVA_RELEASE_REPO=${{ github.repository }}` so
   `enva update` targets the repository that published them.
3. **checksums** — `scripts/generate-checksums.sh`, then `sha256sum -c`.
4. **publish-release** — creates or updates the GitHub Release (assets are
   clobbered on re-runs, so recovery is safe).
5. **verify-download** — downloads the six assets plus `SHA256SUMS` back from
   the published release and re-runs `scripts/verify-release-assets.sh`.
6. **verify-install** — installs the published release through
   `scripts/install.sh` (Linux/macOS) and `scripts/install.ps1` (Windows), then
   runs `enva --version` and `enva vault self-test`.
7. **npm-publish** — dispatches `.github/workflows/npm-publish.yml` as its own
   OIDC run and waits for it (trusted publishing must see that workflow as the
   caller).

### Dry run

The tag must already exist; dry run builds and verifies all six assets without
creating a release or publishing npm:

```bash
gh workflow run release.yml --repo <owner>/EnvA \
  -f tag=v1.4.6 -f dry_run=true
```

Then inspect the `release-assets` artifact and job summary.

## Publishing a version

1. Bump every version surface and add a `CHANGELOG.md` section:

   ```bash
   ./scripts/bump_version.sh 1.4.6
   ```

   This updates `Cargo.toml`, `Cargo.lock`, site pages, the embedded UI, all npm
   manifests, and `CHANGELOG.md`, then runs `check-release-version.sh`.

2. Edit the generated `CHANGELOG.md` entry with real notes and commit.
3. Merge to `main`. `auto-tag-release.yml` creates the annotated tag and
   dispatches `release.yml`.
4. Or tag manually:

   ```bash
   git tag -a v1.4.6 -m "release: v1.4.6"
   git push origin v1.4.6
   ```

5. Watch the run, then verify the published release:

   ```bash
   gh release download v1.4.6 --repo <owner>/EnvA --pattern SHA256SUMS
   gh release download v1.4.6 --repo <owner>/EnvA --pattern 'enva-*'
   shasum -a 256 -c SHA256SUMS     # or sha256sum -c
   ```

## Repository settings required

- Actions workflow permissions must allow read/write for `contents` (the
  workflow requests `contents: write` for release upload).
- npm authentication: add an `NPM_TOKEN` repository secret with publish access
  to the `@shendeguize` scope. `npm-publish.yml` writes it to `.npmrc` and
  publishes directly; without the secret it falls back to OIDC trusted
  publishing and `--provenance` when a matching trusted publisher is configured.
  Bypass-2FA publish tokens expire (90 days maximum for granular write tokens),
  so rotate the secret before it expires.
- The `windows-11-arm` runner is a GitHub-hosted ARM64 Windows image. It is
  required for native Windows ARM64; if the repository cannot use it, remove
  that target from `release-targets.json` and the npm platform list rather than
  shipping a mislabeled asset.
- If `main` is protected, allow the release workflow to upload assets (the
  workflow only writes releases, not branches).

## Fork / self-hosted releases

- Binaries compiled by the release workflow embed the publishing repository
  (`ENVA_RELEASE_REPO` build env, default `shendeguize/EnvA`).
- `enva update` honors the runtime override `ENVA_UPDATE_REPO=owner/name` and
  `ENVA_UPDATE_API_BASE` (for GitHub Enterprise).
- Installers accept `ENVA_RELEASE_REPO` (default repository), `ENVA_RELEASE_TAG`,
  and `ENVA_RELEASE_BASE_URL` (a local mirror or rehearsal directory).
- npm packages use the independent `@shendeguize` scope
  (`@shendeguize/enva` plus six platform packages). A fork must rename the
  package names in `npm/*/package.json` and the optionalDependencies in
  `npm/enva/package.json`; `prepare-npm-packages.sh` and
  `check-release-version.sh` derive their dependency lists from those manifests.

## Local release rehearsal

Before tagging, run the same packaging logic locally:

```bash
./scripts/release-rehearsal.sh
```

It builds the host asset, plus (when Docker/cargo-xwin are available) Linux
aarch64/x86_64 and Windows x86_64; stages them under
`target/release-rehearsal/release`; generates and verifies `SHA256SUMS`; installs
the staged binary through a local HTTP mirror using `scripts/install.sh`; and
validates npm packaging. Windows ARM64 is only built by the native runner in CI.

Useful flags: `--skip-docker`, `--skip-windows`, `--skip-install`,
`--require-all` (fails unless every locally buildable target was produced; Windows ARM64 is CI-native only). For Linux builds,
set `ENVA_REHEARSAL_RUST_IMAGE` to a Rust image your environment can pull.

Standalone helpers:

```bash
./scripts/generate-checksums.sh <release-dir> [--allow-missing]
./scripts/verify-release-assets.sh <release-dir> [--allow-missing]
```

## Automated release gates

The release workflow enforces these gates in addition to the build matrix:

- Release notes are extracted from the `[X.Y.Z]` section of `CHANGELOG.md`; a
  missing or empty section fails the publish job.
- After npm publishing, the launcher and every platform tarball must be
  downloadable from the registry. The gate waits up to 10 minutes for
  propagation.
- A failed npm-publish run is retried once before the release job fails.
- Intermediate GitHub Actions artifacts are retained for 7 days; benchmark,
  coverage, and fuzz evidence for 14 days.

## Failure recovery

- Build failure: fix and re-run the failed matrix job; artifact upload is
  idempotent.
- Publish failure after assets were built: re-run `publish-release`; existing
  assets are clobbered with the same verified bytes.
- Install verification failure: the release is published but install is broken.
  Fix the installer, re-run `verify-install`, and publish a patch release if the
  assets themselves are wrong.
- npm failure: the release workflow retries the failed npm job once; if it
  still fails, fix the npm workflow and re-dispatch `npm-publish.yml`; the
  publish script skips versions that already exist.
- Tag not on `main`: validation fails before any build; merge/cherry-pick first
  or delete and recreate the tag.

## Release checklist

- [ ] Version bumped on every surface (`./scripts/bump_version.sh X.Y.Z`)
- [ ] `CHANGELOG.md` has real notes under `[X.Y.Z]`
- [ ] Local gates pass (`fmt`, `clippy`, `test`, `deny`, coverage, e2e)
- [ ] `./scripts/release-rehearsal.sh` passes for locally buildable targets
- [ ] CI on `main` is green
- [ ] Tag pushed (or `auto-tag-release` fired)
- [ ] `validate`, `build` (6/6), `checksums`, `publish-release`,
      `verify-download`, `verify-install` (3/3), `npm-publish` all green
- [ ] `SHA256SUMS` verification works from a clean download directory
- [ ] `enva update --version <tag>` works on at least one platform
- [ ] npm platform and launcher tarballs are registry-available (the workflow
      waits for them)
- [ ] Release notes match the `[X.Y.Z]` section of `CHANGELOG.md` (the
      workflow extracts them automatically)

## GitHub Pages retries

The Pages deployment endpoint expects the default `github-pages` artifact name.
If a Pages deployment fails, dispatch a fresh workflow run instead of
re-running the completed run: reruns can leave two `github-pages` artifacts and
make `actions/deploy-pages` fail with "Multiple artifacts named github-pages".
A custom artifact name is not accepted by the Pages deployment endpoint. The
workflow waits briefly after upload so the artifact metadata is visible before
deployment starts. After deployment, the workflow fetches the published
`security.txt` and fails if the site is not serving it.
