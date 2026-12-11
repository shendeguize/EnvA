# Enva

Enva is a local-first encrypted environment-variable manager. Secrets live in
one AES-256-GCM vault on disk; apps receive only the secrets assigned to them,
injected into the exact child process that needs them.

- **Encrypted vault** — AES-256-GCM values, Argon2id key derivation,
  HMAC-SHA256 integrity check over the whole file, alias-bound ciphertexts.
- **App-aware injection** — each app gets only its assigned secrets; per-app
  overrides change the injected variable name without touching the secret.
- **LAN peer sync** — discover paired Enva devices on the local network, sync
  encrypted vaults, and apply portable config after explicit confirmation.
- **Embedded web UI** — browse, edit, batch-select/assign/export/delete, import/export with copy or file download, manage SSH hosts,
  and run remote SSH or paired same-LAN vault/config sync from a single
  self-contained executable.
- **SSH transfer** — deploy or pull a vault over SSH, preview diffs, and merge
  changes from the CLI or the web UI.
- **Self-update** — `enva update` verifies and atomically replaces the binary;
  the web UI has the same update flow.
- **Six native release targets** — Linux and macOS on x86_64/aarch64, Windows on
  x86_64/aarch64.

Front door: [project site](https://shendeguize.github.io/EnvA/) ·
[interactive demo](https://shendeguize.github.io/EnvA/demo.html) ·
[docs](docs/README.md) · [agent index](docs/agent-index.md)

---

## Supported platforms

Prebuilt release assets (see [docs/deployment.md](docs/deployment.md)):

| OS | Architecture | Asset |
|----|--------------|-------|
| Linux | x86_64 | `enva-linux-x86_64` |
| Linux | aarch64 | `enva-linux-aarch64` |
| macOS | x86_64 (Intel) | `enva-macos-x86_64` |
| macOS | aarch64 (Apple Silicon) | `enva-macos-aarch64` |
| Windows | x86_64 | `enva-windows-x86_64.exe` |
| Windows | aarch64 | `enva-windows-aarch64.exe` |

Assets are built natively on their target OS/architecture, shipped with a
`SHA256SUMS` manifest, and verified by the installers and by `enva update`.

## Installation

### Linux / macOS: install script

```bash
curl -fsSL https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.sh | bash
```

Installs to `~/.local/bin/enva` (override with `INSTALL_DIR=/usr/local/bin`),
verifies `SHA256SUMS`, and runs `enva vault self-test`. Pin a release with
`ENVA_RELEASE_TAG=<tag>`.

### Windows: PowerShell script

```powershell
irm https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.ps1 | iex
```

Installs to `%LOCALAPPDATA%\Enva\bin\enva.exe`, verifies `SHA256SUMS` with
`Get-FileHash`, and runs `enva vault self-test`.

Releases published from a fork: set `ENVA_RELEASE_REPO=owner/EnvA` (and
optionally `ENVA_RELEASE_TAG=vX.Y.Z`) before running either installer.

### npm

```bash
npm install -g @shendeguize/enva
```

The launcher resolves a platform package for all six targets (Linux, macOS, and
Windows on x64/arm64). Upgrade with `npm update -g @shendeguize/enva`; running
`enva update` on an npm-managed binary warns and points at npm.

### From source

Requires the Rust toolchain pinned in `rust-toolchain.toml` (1.98.0 with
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

### Build release packages

```bash
./scripts/package-release.sh            # host target
./scripts/package-release.sh <triple>   # one of the six release triples
```

Artifacts land in `release/` under the asset names above.

### Verify

```bash
enva --version
enva vault self-test
enva update --help
```

## Quick start

```bash
# 1. Create a vault (password prompted twice)
enva vault init --vault ~/.enva/vault.json

# 2. Store a secret: alias is stable, --key is the injected variable name
enva vault set db-url -k DATABASE_URL -V "postgres://user:pass@host/db"

# 3. Assign it to an app
enva vault assign db-url --app backend

# 4. Run a command with the app environment injected
enva --cmd "printenv DATABASE_URL" backend

# 5. Dry run: show the redacted variables an app would receive
enva backend
```

If the app has an `app_path` configured (in the vault or project config),
`enva backend [ARGS...]` launches it directly with the environment injected and
arguments forwarded.

For scripts and CI, pipe the password instead of using a flag:

```bash
printf '%s\n' "$VAULT_PW" | enva --password-stdin --cmd "./run-tests.sh" backend
```

`--cmd` injects into a child shell only; the parent shell and its history never
see the plaintext values.

### App injection notes

- Assignment order matters: when two bindings resolve to the same environment
  variable name, the later binding in the app's list wins.
- `$NAME` / `${NAME}` references inside secret values are interpolated from
  earlier injected values (use `\$` for a literal dollar sign).
- By default an existing parent-environment variable is not overwritten; set
  `apps.<name>.override_system: true` to force the vault value.

## Web UI

```bash
enva                        # start server, reuse last port or config default, open browser
enva serve --port 3000      # explicit port, open browser
enva serve --no-open        # do not open a browser
```

The UI is embedded in the binary and served on `127.0.0.1:8080` by default. It
manages secrets and apps, imports/exports, manages SSH hosts, previews remote
vault diffs, and applies updates. Sign in with the vault password; the session
lasts `web.session_timeout` (default 30 minutes) and the key is derived once at
login, so requests are fast.

## SSH remote vaults

```bash
# Upload the vault to a remote path
enva vault deploy --to user@host:/srv/enva/vault.json --ssh-key ~/.ssh/id_ed25519

# Pull a remote vault (replace local)
enva vault sync-from --from user@host:/srv/enva/vault.json --overwrite

# Pull and merge with conflict resolution
enva vault sync-from --from user@host:/srv/enva/vault.json --merge
```

The web UI reads `~/.ssh/config` and a web-managed host list, supports remote
preview, selective deploy/sync, diff preview, and merge. See
[docs/cli.md](docs/cli.md) and [docs/api.md](docs/api.md).

## Self-update

```bash
enva update                    # latest release
enva update --version <tag>    # a specific tag
enva update --force            # reinstall current version / allow downgrade
```

`enva update` downloads the asset for the current OS/architecture (including the
Windows `.exe`), verifies size and the release-provided SHA-256 digest, and
replaces the running binary atomically. The web UI exposes the same check/apply
flow under Settings. Exit codes for update failures are documented in
[docs/cli.md](docs/cli.md#exit-codes).

## Configuration

Configuration is optional layered YAML plus a few environment variables.

- Global: `~/.enva/config.yaml` (or `$ENVA_CONFIG_DIR/config.yaml`)
- Project: `.enva.yaml` discovered upward from the current directory
- Environment overlay: `.enva.<env>.yaml` selected with `--env <name>`
- Explicit: `--config <path>` / `ENVA_CONFIG`
- Vault override: `--vault` / `ENVA_VAULT_PATH`

Supported keys: `vault_path`, `defaults.kdf`, `web.{host,port,session_timeout}`,
`logging.level`, and `apps.{description,app_path,override_system}`. Secret
bindings and per-app injection names live in the vault (`enva vault assign`),
not in config. See [docs/configuration.md](docs/configuration.md) and the example files
[config/enva.example.yaml](config/enva.example.yaml) and
[config/enva.project.example.yaml](config/enva.project.example.yaml).

## Architecture

| Crate | Responsibility |
|-------|----------------|
| `enva-core` | Library: Argon2id KDF, AES-256-GCM value crypto, HMAC-SHA256, vault format 2.1 types and canonical HMAC input |
| `enva` | Binary: clap CLI, layered config, `VaultStore`, import/export, SSH transfer, self-update, embedded Axum web UI |

One executable provides both the CLI and the web server; the UI is compiled into
the binary. See [docs/architecture.md](docs/architecture.md) for module layout,
the session cache, and vault/transfer data flows.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh
cargo bench --workspace --no-run
```

CI runs these gates on Linux, macOS, and Windows. See
[CONTRIBUTING.md](CONTRIBUTING.md) for prerequisites and the full workflow, and
[AGENTS.md](AGENTS.md) for the engineering contract.

## Documentation

| Document | Contents |
|----------|----------|
| [docs/README.md](docs/README.md) | Documentation index and quick start |
| [docs/architecture.md](docs/architecture.md) | Crate/module layout, data flows, web session cache |
| [docs/vault-format.md](docs/vault-format.md) | Vault format 2.1, ENC encoding, KDF, canonical HMAC, migration, KATs |
| [docs/cli.md](docs/cli.md) | Commands, flags, exit codes |
| [docs/api.md](docs/api.md) | HTTP endpoints, auth, rate limiting, error shape |
| [docs/configuration.md](docs/configuration.md) | Config layers, keys, environment variables |
| [docs/deployment.md](docs/deployment.md) | Six assets, installers, SHA256SUMS, self-update, CI |
| [docs/releasing.md](docs/releasing.md) | Release runbook, dry run, npm publishing, recovery |
| [docs/performance.md](docs/performance.md) | Benchmark methodology and result tables |
| [docs/verification.md](docs/verification.md) | Required gates, CI matrix, and last recorded results |
| [docs/security.md](docs/security.md) | Crypto, file permissions, hardening, limitations |
| [docs/agent-index.md](docs/agent-index.md) | Short machine-readable orientation and links |

## License

MIT

Last updated: 2026-12-10
