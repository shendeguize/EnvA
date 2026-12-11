# Configuration

Enva reads optional YAML configuration files plus a few environment variables.
All keys are optional; the defaults below are used when a key is absent. The
vault itself is self-describing (KDF parameters live in `_meta`), so
configuration never changes how an existing vault is decrypted.

Example files:

- [config/enva.example.yaml](../config/enva.example.yaml) — global config
- [config/enva.project.example.yaml](../config/enva.project.example.yaml) — project/app config

## Layer order

Later layers win:

| Order | Source | Location |
|-------|--------|----------|
| 1 (lowest) | Global config | `$ENVA_CONFIG_DIR/config.yaml` when `ENVA_CONFIG_DIR` is set; otherwise `~/.enva/config.yaml` if `~/.enva` exists; otherwise `$XDG_CONFIG_HOME/enva/config.yaml` if that file exists; otherwise `~/.enva/config.yaml` |
| 2 | Project config | `.enva.yaml` found by walking up from the current directory to the home directory |
| 3 | Environment overlay | `.enva.<env>.yaml` next to the discovered project config (only when `--env <name>` is passed) |
| 4 | Explicit file | `--config <PATH>` (or `ENVA_CONFIG`) |
| 5 (highest) | Environment | `ENVA_VAULT_PATH` |

Merge semantics: fields merge per key, and later layers overwrite earlier ones.
`defaults.kdf`, `web`, and `logging` merge field-by-field; `apps` entries merge
by app name (an overlay can set only `app_path` for an existing app).

Precedence for the vault path is: `--vault` flag / `ENVA_VAULT_PATH` →
top-level `vault_path` in config → built-in `~/.enva/vault.json`.

## Supported keys

### Top level

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `vault_path` | string | unset | Vault file path; `~` and relative paths are resolved |

### `defaults.kdf`

Only used when creating a **new** vault. Existing vaults use the parameters
stored in their own `_meta.kdf`.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `defaults.kdf.algorithm` | string | `"argon2id"` | KDF identifier |
| `defaults.kdf.memory_cost` | integer (KiB) | `65536` | Argon2id memory cost; loader floor for existing vaults is `8192` |
| `defaults.kdf.time_cost` | integer | `3` | Argon2id iterations |
| `defaults.kdf.parallelism` | integer | `4` | Argon2id lanes |

### `web`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `web.host` | string | `"127.0.0.1"` | Bind address for `enva` / `enva serve`. Keep loopback unless you deliberately want LAN access |
| `web.port` | integer | `8080` | Default bind port. Bare `enva` prefers the last used port (`~/.enva/last_port`); `serve --port` always wins |
| `web.session_timeout` | integer (seconds) | `1800` | Idle web session lifetime; expired sessions must sign in again (which re-derives the key) |

### `lan`

LAN discovery and peer sync are disabled by default. The Web UI stays on
`web.host`; the LAN listener uses its own port.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `lan.enabled` | bool | `false` | Enable the LAN listener and mDNS advertisement |
| `lan.device_name` | string | hostname | Name shown to nearby devices |
| `lan.port` | integer | `9018` | TCP port for paired peer sync |
| `lan.discovery` | bool | `true` | Advertise/browse via `_enva._tcp.local.`; set false for manual addresses |

LAN sync requires a one-time pairing code and pinned device keys. See
[lan-sync.md](lan-sync.md).

### `logging`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `logging.level` | string | `"warn"` | `tracing` filter level (`error`, `warn`, `info`, `debug`, `trace`). `--verbose` forces debug output |

### `apps`

Project config maps app names to definitions. There are no secret values here;
only aliases/bindings that must exist in the vault.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `apps.<name>.description` | string | `""` | Human-readable description |
| `apps.<name>.app_path` | string | `""` | Executable launched by `enva <name> [ARGS...]`; `~`/relative paths are resolved |
| `apps.<name>.override_system` | bool | `false` | When false, variables already present in the parent environment are not overwritten |

Assignments stored in the vault (via `enva vault assign` or the web UI) are
authoritative: they drive which secrets are injected and in what order. Config
`apps` entries only add `app_path` and `override_system`, which the CLI reads at
launch time. `app_path` is resolved from the vault first and falls back to
config. Use `enva vault assign <alias> --app <name> [--as <ENV_NAME>]` to
manage bindings and per-app injection names.

## Environment variables

| Variable | Applies to | Description |
|----------|------------|-------------|
| `ENVA_VAULT_PATH` | CLI | Vault path override (highest path precedence) |
| `ENVA_CONFIG` | CLI | Explicit config file, same as `--config` |
| `ENVA_CONFIG_DIR` | CLI | Directory containing the global `config.yaml` |

CLI-only bindings for flags: `ENVA_PASSWORD` (`-P/--password`),
`ENVA_SSH_PASSWORD` (`vault deploy/sync-from --ssh-password`), and
`ENVA_SSH_PASSPHRASE` (`--ssh-passphrase`).

## Removed / unsupported keys

Older drafts documented keys that the current binary does not implement. They
are ignored by the deserializer rather than honored:

- `shell` integration (`default_mode`, `auto_inject`, `history_protection`,
  hook paths)
- `defaults.password_timeout`, `defaults.password_cache`
- `web.cors_origins`, `web.rate_limit`
- `logging.audit_file`
- `default_app` / `ENVA_APP` (there is no implicit default app; always name the
  app explicitly)
- `apps.<name>.secrets` / `apps.<name>.overrides` (bindings live in the vault;
  use `enva vault assign`)

Use the example files as the supported surface. Unknown keys do not error, but
they have no effect.

## Minimal examples

Global (`~/.enva/config.yaml`):

```yaml
vault_path: "~/.enva/vault.json"

defaults:
  kdf:
    algorithm: argon2id
    memory_cost: 65536
    time_cost: 3
    parallelism: 4

web:
  host: "127.0.0.1"
  port: 8080
  session_timeout: 1800

lan:
  enabled: false
  device_name: "macbook"
  port: 9018
  discovery: true

logging:
  level: "warn"
```

Project (`.enva.yaml`):

```yaml
vault_path: "./vault/project.vault.json"

apps:
  backend:
    description: "Backend API"
    app_path: "./bin/backend"
    override_system: false
```

Environment overlay (`.enva.staging.yaml`):

```yaml
vault_path: "./vault/staging.vault.json"
apps:
  backend:
    app_path: "./bin/backend-staging"
```
