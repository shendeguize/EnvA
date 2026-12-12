# Enva

**Local-first secrets for the apps that need them.** Enva keeps encrypted
environment variables in one vault, gives each app only the values assigned to
it, and injects them into the exact child process you launch.

[CI](https://github.com/shendeguize/EnvA/actions/workflows/ci.yml) ·
[Latest release](https://github.com/shendeguize/EnvA/releases/latest) ·
[Documentation](docs/README.md) · [Project site](https://shendeguize.github.io/EnvA/) ·
[Interactive demo](https://shendeguize.github.io/EnvA/demo.html)

```bash
enva vault init
enva vault set db-url -k DATABASE_URL -V "postgres://user:pass@host/db"
enva vault assign db-url --app backend
enva --cmd 'printenv DATABASE_URL' backend
```

No plaintext `.env` files, no shell-history leaks, no “all secrets to every
process” shortcuts.

## Why Enva

- **One encrypted vault** — AES-256-GCM per value with alias-bound AAD,
  Argon2id key derivation, and a file-wide HMAC-SHA256 integrity check.
- **Per-app isolation** — an app receives only its assigned secrets, in binding
  order, with per-app variable-name overrides.
- **Child-process injection** — values are injected into `enva --cmd … <APP>`
  or an app launch, never into the parent shell.
- **Local network sync** — discover paired devices over mDNS, preview and merge
  vaults, and sync portable config without a cloud account.
- **One self-contained binary** — CLI, embedded Web UI, SSH transfer, LAN sync,
  and self-update in a single native executable.

## Install

### Linux / macOS

```bash
curl -fsSL https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.sh | bash
```

Installs to `~/.local/bin/enva` (`INSTALL_DIR=/usr/local/bin` to override),
verifies `SHA256SUMS`, and runs the vault self-test.

### Windows

```powershell
irm https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.ps1 | iex
```

Installs to `%LOCALAPPDATA%\Enva\bin\enva.exe` and verifies `SHA256SUMS`.

### npm

```bash
npm install -g @shendeguize/enva
```

The launcher selects a native package for Linux, macOS, or Windows on x64/arm64.
Running `enva update` on an npm-managed binary warns and points at npm.

### From source

Requires the Rust toolchain pinned in `rust-toolchain.toml`.

```bash
git clone https://github.com/shendeguize/EnvA.git
cd EnvA
cargo build --release
install -m 0755 target/release/enva ~/.local/bin/enva
enva vault self-test
```

## Quick start

```bash
# Create an encrypted vault (password prompted twice)
enva vault init --vault ~/.enva/vault.json

# Store a secret: alias is stable; --key is the injected variable name
enva vault set db-url -k DATABASE_URL -V "postgres://user:pass@host/db"

# Assign it to one app
enva vault assign db-url --app backend

# Dry run: show the redacted variables backend would receive
enva backend

# Run a command in a child process with only backend's secrets
enva --cmd 'printenv DATABASE_URL' backend
```

Use `--password-stdin` or `ENVA_PASSWORD` for scripts and CI:

```bash
printf '%s\n' "$VAULT_PW" | enva --password-stdin --cmd ./run-tests.sh backend
```

### Injection rules

- Assignments are ordered; when two bindings resolve to the same variable name,
  the later one wins.
- `$NAME` / `${NAME}` references in values resolve from earlier injected values;
  use `\$` for a literal dollar sign.
- Existing parent-environment variables are preserved unless
  `apps.<name>.override_system: true`.

## Web UI

```bash
enva                         # reuse last port or config default, open browser
enva serve --port 3000       # explicit port
enva serve --no-open         # do not open a browser
```

The UI is embedded in the binary and binds to `127.0.0.1` by default. It includes:

- secret CRUD, search, tag filters, reveal/copy, import/export
- English / 中文 interface, including dialogs and sync status
- checkbox selection with bulk export, assign, unassign, and delete
- app management and ordered secret assignment
- SSH host management and remote vault preview/merge
- LAN devices, pairing, vault preview/merge/push, and portable config sync
- self-update check/apply

Sign in with the vault password; the derived key is cached for
`web.session_timeout` (default 30 minutes).

## LAN sync

Enable the separate LAN listener:

```yaml
# ~/.enva/config.yaml
lan:
  enabled: true
  port: 9018
  discovery: true
  # device_name: optional; hostname is used when omitted
```

```bash
enva serve --port 9019
# or for one run without editing config:
enva serve --port 9019 --lan
```

Pair once:

```bash
# Device A shows a one-time code
enva lan pair

# Device B accepts it
enva lan accept <A-id-or-host:port> --code ABCD-EFGH
```

Pairing codes are eight Crockford Base32 characters in a `XXXX-XXXX` layout,
single-use, valid for two minutes, and rate-limited. Both devices pin each
other's static keys after pairing; a changed key is rejected.

Vault and config sync:

```bash
enva lan sync <peer> --scope vault
enva lan sync <peer> --scope vault --merge --prefer-remote --push
enva lan sync <peer> --scope config --apply
```

In the Web UI, open **LAN Devices & Sync**, select a paired device, preview the
vault, then merge. **Push merged vault** is enabled by default so both devices
are updated; uncheck it for a local-only merge. Both vaults must use the same
vault password. Portable config excludes machine paths, the Web UI host/port,
and LAN identity.

Change the advertised device name in the LAN panel or with:

```bash
enva lan rename "studio-mac"
```

If multicast is blocked, use **Add address** with a private `host:port`.

See [docs/lan-sync.md](docs/lan-sync.md) for the threat model and workflow.

## Security model

| Layer | Choice |
|-------|--------|
| Value encryption | AES-256-GCM, unique nonce, `secrets:<alias>` AAD |
| Key derivation | Argon2id (configurable cost; secure defaults) |
| File integrity | HMAC-SHA256 over canonical vault bytes |
| Vault persistence | atomic replace, `0600` on Unix / ACL on Windows |
| Web UI | loopback-only, Bearer JWT, login rate limiting |
| LAN | private/link-local peers only, Noise handshake, pinned keys |

Enva is a local tool, not a hosted service. Back up the vault and protect the
vault password and `~/.enva` directory. See [docs/security.md](docs/security.md).

## CLI at a glance

```bash
enva vault init|set|get|list|edit|delete|assign|unassign|export|import
enva <app> [args...]                 # launch an app with injected env
enva --cmd "<command>" <app>         # inject into a child shell
enva serve [--port N] [--lan]        # embedded Web UI
enva lan status|discover|peers|pair|accept|unpair|rename|sync
enva vault deploy|sync-from          # SSH transfer
enva update [--version TAG]          # verified self-update
```

Full command reference: [docs/cli.md](docs/cli.md). Config keys:
[docs/configuration.md](docs/configuration.md). HTTP API: [docs/api.md](docs/api.md).

## Supported platforms

Six native release assets, built on their target OS/architecture and shipped
with `SHA256SUMS`:

| OS | Architecture | Asset |
|----|--------------|-------|
| Linux | x86_64 | `enva-linux-x86_64` |
| Linux | aarch64 | `enva-linux-aarch64` |
| macOS | x86_64 | `enva-macos-x86_64` |
| macOS | Apple Silicon | `enva-macos-aarch64` |
| Windows | x86_64 | `enva-windows-x86_64.exe` |
| Windows | arm64 | `enva-windows-aarch64.exe` |

See [docs/deployment.md](docs/deployment.md).

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh
cargo bench --workspace --no-run
bash ./scripts/e2e.sh target/release/enva
```

CI runs the lint/test matrix natively on Linux, macOS, and Windows. Start with
[CONTRIBUTING.md](CONTRIBUTING.md); automated contributors must follow
[AGENTS.md](AGENTS.md).

## Documentation

| Document | Contents |
|----------|----------|
| [docs/README.md](docs/README.md) | Documentation index and concepts |
| [docs/architecture.md](docs/architecture.md) | Crate layout, data flows, session cache |
| [docs/vault-format.md](docs/vault-format.md) | Vault 2.1 format, crypto, canonical HMAC |
| [docs/cli.md](docs/cli.md) | Commands, flags, exit codes |
| [docs/api.md](docs/api.md) | HTTP endpoints, auth, errors |
| [docs/configuration.md](docs/configuration.md) | Config layers and keys |
| [docs/lan-sync.md](docs/lan-sync.md) | Discovery, pairing, vault/config sync |
| [docs/security.md](docs/security.md) | Crypto, permissions, threat model |
| [docs/deployment.md](docs/deployment.md) | Assets, installers, self-update |
| [docs/verification.md](docs/verification.md) | Required gates and recorded results |

## License

MIT
