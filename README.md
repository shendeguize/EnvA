<div align="center">
  <img src="site/assets/readme-banner.svg" alt="Enva — local-first secret system" width="100%">
  <br><br>
  <strong>ENVA / LOCAL-FIRST SECRET SYSTEM</strong><br>
  <sub>Encrypted environment variables. App-scoped injection. No cloud required.</sub>
  <br><br>
  <code>LOCAL ONLY</code> · <code>AES-256-GCM</code> · <code>ARGON2ID</code> · <code>6 TARGETS</code> · <code>CLI + WEB + LAN + SSH</code>
</div>

<br>

> **OPERATOR NOTE**
>
> A secret should not outlive its context. Enva keeps one encrypted vault on
> disk, gives an app only the variables assigned to it, and injects them into
> the exact child process that needs them.

<div align="center">
  <a href="https://github.com/shendeguize/EnvA/releases/latest">RELEASES</a>
  ·
  <a href="docs/README.md">DOCUMENTATION</a>
  ·
  <a href="https://shendeguize.github.io/EnvA/">PROJECT SITE</a>
  ·
  <a href="https://shendeguize.github.io/EnvA/demo.html">INTERACTIVE DEMO</a>
</div>

---

## 00 // WHY ENVA

Most local secret setups collapse into one of two failure modes: plaintext
`.env` files scattered across projects, or one broad environment exposed to
every process. Enva takes a narrower path.

| Problem | Enva response |
|---|---|
| Secrets live in plaintext files | One AES-256-GCM vault, Argon2id-derived key |
| Every app receives every variable | Per-app assignments and ordered injection |
| Values leak into shell history | Child-process injection via `enva --cmd` |
| Sync means a hosted service | LAN pairing with pinned Noise keys |
| A binary needs a runtime | One native executable: CLI, Web UI, LAN, SSH |

### Core properties

- **Encrypted at rest** — each value is sealed with AES-256-GCM and bound to
  its alias; the vault carries an HMAC-SHA256 integrity check.
- **App-scoped** — an app receives only its bindings, in order, with optional
  variable-name overrides.
- **Process-scoped** — injection targets a child process, not the parent shell.
- **Local-first** — the Web UI binds to `127.0.0.1`; no telemetry, no account,
  no external runtime.
- **Portable** — Linux, macOS, and Windows on x86_64 and arm64.

---

## 01 // BOOT SEQUENCE

### Install

**Linux / macOS**

```bash
curl -fsSL https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.sh | bash
```

Installs to `~/.local/bin/enva` by default. Set `INSTALL_DIR=/usr/local/bin`
to override, or `ENVA_RELEASE_TAG=vX.Y.Z` to pin a release. The installer
verifies `SHA256SUMS` before installing.

**Windows**

```powershell
irm https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.ps1 | iex
```

**npm**

```bash
npm install -g @shendeguize/enva
```

The launcher resolves the native package for the current platform.

**From source**

```bash
git clone https://github.com/shendeguize/EnvA.git
cd EnvA
cargo build --release
install -m 0755 target/release/enva ~/.local/bin/enva
```

### First contact

```bash
# create the vault
enva vault init --vault ~/.enva/vault.json

# store a secret: alias is stable, --key is the injected name
enva vault set db-url -k DATABASE_URL -V "postgres://user:pass@host/db"

# assign it to one app
enva vault assign db-url --app backend

# show the redacted variables backend would receive
enva backend

# run a child process with only backend's secrets
enva --cmd 'printenv DATABASE_URL' backend
```

For scripts and CI, keep the password out of argv:

```bash
printf '%s\n' "$VAULT_PW" | enva --password-stdin --cmd ./run-tests.sh backend
```

**Injection rules**

- Later assignments win when two bindings resolve to the same variable name.
- `$NAME` / `${NAME}` references resolve from earlier injected values; `\$`
  produces a literal dollar sign.
- Parent-environment variables are preserved unless
  `apps.<name>.override_system: true`.

---

## 02 // WEB TERMINAL

```bash
enva                         # reuse last port or config default, open browser
enva serve --port 3000       # explicit port
enva serve --no-open         # do not open a browser
```

The embedded UI is served from the binary and binds to `127.0.0.1` by default.
Sign in with the vault password; the derived key stays in the server session
for `web.session_timeout` (default 30 minutes).

| Surface | Capability |
|---|---|
| Secrets | CRUD, reveal/copy, search, tags, import/export |
| Batch | checkbox selection, export, assign, unassign, delete |
| Apps | create/edit/delete, ordered bindings, variable overrides |
| Remote | SSH host management, preview, deploy, pull, diff, merge |
| LAN | device name, pairing, vault preview/merge/push, portable config |
| System | theme, English/中文, self-update check/apply |

The LAN panel is **LAN Devices & Sync**. A normal vault merge has an explicit
**Push merged vault back to this peer** option; leaving it checked updates both
devices. A device name defaults to the hostname and can be changed in the panel
or with:

```bash
enva lan rename "studio-mac"
```

---

## 03 // LOCAL NETWORK

LAN sync is **off by default**. It uses a separate listener; the Web UI remains
loopback-only.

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
# one run without editing config:
enva serve --port 9019 --lan
```

### Pair once

```bash
# device A: show a one-time code
enva lan pair

# device B: accept it, by peer id or direct address
enva lan accept <A-id-or-host:port> --code ABCD-EFGH
```

Codes are eight Crockford Base32 characters in `XXXX-XXXX` form: single-use,
two-minute, and rate-limited. After pairing, each side pins the other's static
Noise key; a changed key is rejected.

### Sync

```bash
enva lan sync <peer> --scope vault
enva lan sync <peer> --scope vault --merge --prefer-remote --push
enva lan sync <peer> --scope config --apply
```

Vault sync transfers the encrypted vault and uses the local password for
diff/merge; **both devices must use the same vault password**. Config sync is
portable and covers `logging.level`, `defaults.kdf`, and app path/metadata.
Secret assignments travel with the vault, not the portable config. A pushed
logging-level change takes effect after the remote service restarts.

When mDNS is blocked, use **Add address** with a private `host:port`, or
`enva lan accept <host:port> --code <code>`.

---

## 04 // SECURITY MODEL

| Layer | Primitive |
|---|---|
| Value encryption | AES-256-GCM, unique nonce, `secrets:<alias>` AAD |
| Key derivation | Argon2id |
| File integrity | HMAC-SHA256 over canonical vault bytes |
| Persistence | atomic replace; `0600` on Unix / ACL on Windows |
| Web UI | loopback-only, Bearer JWT, login rate limiting |
| LAN | private/link-local only, Noise, pinned peer keys |
| Pairing | 4-4 one-time code, TTL, source rate limit |

Enva is a local tool, not a hosted service. Protect the vault password and the
`~/.enva` directory, and keep backups of the vault. See
[docs/security.md](docs/security.md) for the full threat model.

---

## 05 // PLATFORM MATRIX

Six native release assets, built on their target OS/architecture and published
with `SHA256SUMS`:

| OS | Architecture | Asset |
|---|---|---|
| Linux | x86_64 | `enva-linux-x86_64` |
| Linux | aarch64 | `enva-linux-aarch64` |
| macOS | x86_64 | `enva-macos-x86_64` |
| macOS | Apple Silicon | `enva-macos-aarch64` |
| Windows | x86_64 | `enva-windows-x86_64.exe` |
| Windows | arm64 | `enva-windows-aarch64.exe` |

`release-targets.json` is the single source of truth for asset names and
runners. `enva update` verifies the matching asset and replaces the binary
atomically.

---

## 06 // COMMAND INDEX

```text
enva vault init|set|get|list|edit|delete|assign|unassign|export|import
enva vault list --json             secret metadata without values
enva <app> [args...]                 launch an app with injected secrets
enva --cmd "<command>" <app>         inject into a child shell
enva serve [--port N] [--lan]        embedded Web UI
enva lan status|discover|peers|pair|accept|unpair|rename|sync
enva vault deploy|sync-from          SSH transfer
enva doctor [--json] [--strict]       vault/config/web diagnostics
enva completions bash|zsh|fish|powershell|elvish
enva update [--version TAG] [--force] [--check] [--json]  verified self-update
```

Full reference: [docs/cli.md](docs/cli.md). Configuration:
[docs/configuration.md](docs/configuration.md). HTTP API:
[docs/api.md](docs/api.md).

---

## 07 // DOCUMENTATION

| Entry | Contents |
|---|---|
| [docs/README.md](docs/README.md) | Documentation index and core concepts |
| [docs/architecture.md](docs/architecture.md) | Crates, data flows, session cache |
| [docs/vault-format.md](docs/vault-format.md) | Vault 2.1, crypto, canonical HMAC |
| [docs/cli.md](docs/cli.md) | Commands, flags, exit codes |
| [docs/api.md](docs/api.md) | HTTP endpoints, auth, errors |
| [docs/configuration.md](docs/configuration.md) | Config layers and keys |
| [docs/lan-sync.md](docs/lan-sync.md) | Discovery, pairing, vault/config sync |
| [docs/security.md](docs/security.md) | Crypto, permissions, threat model |
| [SECURITY.md](SECURITY.md) | How to report a vulnerability |
| [docs/deployment.md](docs/deployment.md) | Assets, installers, self-update |
| [docs/verification.md](docs/verification.md) | Required gates and results |
| [docs/agent-index.md](docs/agent-index.md) | Machine-oriented orientation |

---

## 08 // DEVELOPMENT

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh
cargo bench --workspace --no-run
bash ./scripts/e2e.sh target/release/enva
```

CI runs the lint/test matrix natively on Linux, macOS, and Windows. Release
assets are built and published by GitHub Actions, not by a local packaging
step. Local `target/`, `release/`, and `fuzz/target/` output is disposable; add
`--include-tmp` to also remove the repo's temporary Chrome/test artifacts
(skipped if Chrome is using a profile; `--force` overrides), or
`--include-cargo-src` to drop extracted Cargo registry sources while keeping the
crate cache (skipped while a Cargo/Rust build is running; `--force` overrides),
`--include-cargo-cache` to also drop downloaded crate archives,
`--include-cargo-index` to drop the Cargo registry index, or
`--include-npm-cache` to drop npm's content-addressable cache. The script reports
the total reclaimed space in MiB:

```bash
./scripts/clean-local-builds.sh
```

Read [CONTRIBUTING.md](CONTRIBUTING.md) before changing the vault format,
crypto, release pipeline, or shared Web UI hooks. Automated contributors must
follow [AGENTS.md](AGENTS.md).

---

<div align="center">
  <sub>ENVA // LOCAL-FIRST // NO CLOUD // MIT</sub><br>
  <sub>“A secret should not outlive its context.”</sub>
</div>
