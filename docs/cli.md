# CLI Reference

The `enva` binary is the only entry point. It covers vault management, app
launch/injection, the embedded web server, SSH vault transfer, and self-update.

## Invocation patterns

```text
enva                              # start the web UI, open the browser
enva <APP> [ARGS...]              # launch apps.<APP>.app_path with injected env
enva --cmd "<command>" <APP>      # inject env and run a shell command
enva serve [--host H] [--port N] [--no-open]
enva update [--version <tag>] [--force] [--check]
enva serve [--lan]
enva lan status|discover|peers|pair|accept|unpair|rename|sync
enva vault <subcommand> ...
```

- `--cmd` requires an app name and cannot be combined with forwarded launch
  arguments.
- When an app has no `app_path` and no `--cmd` is given, `enva <APP>` prints the
  redacted list of environment-variable names that would be injected.
- An app with `app_path` set launches that executable; launch arguments are
  forwarded as-is, including `--`.

## Global flags

All global flags are accepted before or after the subcommand.

| Flag | Env binding | Default | Description |
|------|-------------|---------|-------------|
| `--vault <PATH>` | `ENVA_VAULT_PATH` | config `vault_path` or `~/.enva/vault.json` | Vault file path; `~` is expanded |
| `--config <PATH>` | `ENVA_CONFIG` | layered discovery | Explicit config file (highest config-file layer) |
| `--env <NAME>` | — | unset | Loads `.enva.<NAME>.yaml` next to the discovered project config |
| `-P, --password <VALUE>` | `ENVA_PASSWORD` | prompt | Vault password supplied on the command line |
| `--password-stdin` | — | false | Read the vault password from stdin (preferred for scripts/CI) |
| `--cmd <COMMAND>` | — | unset | Run `<COMMAND>` through the platform shell with the app environment |
| `-q, --quiet` | — | false | Suppress non-essential output |
| `-v, --verbose` | — | false | Debug-level logging |

Password precedence: `--password` / `ENVA_PASSWORD`, then `--password-stdin`,
then an interactive prompt. `vault init` prompts twice (set + confirm) unless
the password is supplied by flag or stdin. When stdin is not a terminal and
neither password source is supplied, commands fail with a clear error instead
of attempting to prompt.

## Commands

### `enva serve`

Start the embedded web server. Aliased by running `enva` with no subcommand
(which also opens a browser and reuses the last used port).

| Flag | Default | Description |
|------|---------|-------------|
| `-p, --port <PORT>` | `8080` | Listen port |
| `--host <HOST>` | `127.0.0.1` | Listen address; do not expose without a deliberate decision |
| `--no-open` | false | Do not launch a browser |

### `enva doctor`

Prints local diagnostics without reading secret values:

```bash
enva doctor
enva doctor --json
```

Reports the resolved vault path, whether it exists and is readable/writable,
whether it parses as JSON, its size and format version, creation/update
timestamps, Unix mode and whether that mode is owner-only, the explicit config
path, the effective config files and their validity (`config_files` and
`config_files_valid`), and the Web UI host/port with a short TCP reachability
check. `--json` emits the same data for automation;
`--strict` exits non-zero when the vault file is missing, invalid JSON, missing
metadata, unreadable/unwritable, or has group/other permissions. It also fails
when an explicitly selected config file is missing or any effective config file
is invalid.

### `enva completions <shell>`

Prints a completion script for Bash, Zsh, Fish, PowerShell, or Elvish:

```bash
# Bash
enva completions bash > ~/.local/share/bash-completion/completions/enva
# Zsh (after fpath setup)
enva completions zsh > "${fpath[1]}/_enva"
# Fish
enva completions fish > ~/.config/fish/completions/enva.fish
```

The command writes to stdout and does not touch the vault or config.

### `enva update`

Download the matching release asset from GitHub Releases, verify its size and
SHA-256 digest, and atomically replace the running binary.

| Flag | Description |
|------|-------------|
| `--version <TAG>` | Target release tag (defaults to the latest release) |
| `--force` | Reinstall the current version or allow a downgrade |
| `--check` | Print current/latest versions, asset, and release URL without downloading |
| `--json` | With `--check`, emit the same update metadata as JSON |

`--check` is read-only: it never downloads an asset or replaces the binary.
`--json` requires `--check`.
Supported self-update platforms: Linux x86_64/aarch64, macOS x86_64/aarch64,
Windows x86_64/aarch64 (the Windows asset is the `.exe`). npm-managed binaries
print a warning pointing at `npm update -g @shendeguize/enva` unless `--force`
is used.

### `enva lan`

Named local-network peer operations. See [lan-sync.md](lan-sync.md) for the
pairing workflow.

```bash
enva lan status [--json]
enva lan discover [--timeout 5] [--json]
enva lan peers [--json]   # refreshes paired names from mDNS for ~1s
enva lan pair [--timeout 120]
enva lan rename <name>
enva lan accept <peer-id|host:port> --code <CODE>
enva lan unpair <peer-id>
enva lan sync <peer-id> --scope vault|config|all [--merge|--overwrite]   [--prefer-local|--prefer-remote] [--push] [--apply]
```

All sync commands preview by default. Vault changes require `--merge` or
`--overwrite`; config changes require `--apply` or `--push`. `--push` writes the
result back to the paired peer after a successful local change. Vault sync
requires the same vault password on both devices.

### `enva vault <subcommand>`

#### `init`

```bash
enva vault init --vault <PATH>
```

Creates a new encrypted vault. Fails if the file already exists or the password
is empty / the two prompts do not match.

#### `set`

```bash
enva vault set <alias> --key <KEY> (--value <VALUE> | --value-stdin) [--description <TEXT>] [--tags a,b]
# short forms: -k -V -d -t
```

Creates or replaces a secret. The alias is the stable handle; `--key` is the
injected environment-variable name. `--value-stdin` reads the value from stdin,
preserves it verbatim apart from one trailing newline, and avoids OS argv length
limits for large secrets.

#### `edit`

```bash
enva vault edit <alias> [--key <KEY>] [--value <VALUE> | --value-stdin] [--description <TEXT>] [--tags a,b]
```

Updates only the fields given; at least one field is required. Editing the value
re-encrypts it; the id is preserved.

#### `get`

```bash
enva vault get <alias>
```

Decrypts and prints the value to stdout (no other decoration), suitable for
command substitution.

#### `list`

```bash
enva vault list [--app <NAME>] [--json]
```

Prints a table of alias, key, apps, and updated time. `--app` filters to one
app's assignments. `--json` emits the same metadata as a JSON array, including
`created_at` and `updated_at`; secret values are never included.

#### `delete`

```bash
enva vault delete <alias> [--yes]
```

Removes the secret from the pool and from every app binding. Prompts for
confirmation unless `--yes` is given.

#### `assign`

```bash
enva vault assign <alias> --app <NAME> [--as <OVERRIDE_KEY>]
```

Adds a secret to an app (creating the app if needed). `--as` overrides the
injected variable name for this app only.

#### `unassign`

```bash
enva vault unassign <alias> --app <NAME>
```

Removes the binding; the secret stays in the pool.

#### `export`

```bash
enva vault export [--app <NAME>] [--format env|json|enva-json|yaml] [-o FILE] [--force]
```

- `env` (default): resolved `KEY=value` lines, with `export ` prefixes.
- `-o, --output <FILE>`: write the plaintext export to a file instead of
  stdout. New files are created with `0600` permissions on Unix; an existing
  file is only replaced with `--force`. The confirmation goes to stderr.
- `--force`: overwrite an existing `--output` file.
- `json`: flat object of resolved key/value strings.
- `enva-json` / `yaml`: portable `enva-bundle` document (secrets + apps +
  bindings) for backup or transfer.

#### `import` (alias: `import-env`)

```bash
enva vault import --from <FILE> [--format env|json|enva-json|yaml] [--app <NAME>]
```

Imports `.env`, flat JSON, or portable bundles. The format is inferred from the
file extension when omitted. `--app` assigns flat imports directly to an app;
bundle imports already carry bindings and reject `--app`.

#### `deploy`

```bash
enva vault deploy --to user@host:/path/to/vault.json [--ssh-port 22] \
  [--ssh-key ~/.ssh/id_ed25519] [--overwrite]
```

Uploads the current vault to a remote path over SSH. SSH auth flags:
`--ssh-password` (`ENVA_SSH_PASSWORD`), `--ssh-key`, `--ssh-passphrase`
(`ENVA_SSH_PASSPHRASE`). Without a password or key, the SSH agent is used. An
existing remote file is only replaced with `--overwrite`.

#### `sync-from`

```bash
enva vault sync-from --from user@host:/path/to/vault.json [--ssh-port 22] \
  [--overwrite | --merge [--prefer-local | --prefer-remote]]
```

Downloads a remote vault. `--overwrite` replaces the local file. `--merge`
computes a diff and resolves conflicts interactively (`l` keep local, `r` keep
remote, `b` keep both); `--prefer-local` / `--prefer-remote` resolve every
conflict automatically. `--overwrite` and `--merge` are mutually exclusive.

#### `self-test`

```bash
enva vault self-test
```

Runs Argon2id derivation, AES-256-GCM encrypt/decrypt, and HMAC-SHA256
compute/verify checks using throwaway inputs. Exits non-zero on failure. Useful
as an install smoke test.

## Exit codes

| Code | Meaning |
|------|---------|
| `0` | Success |
| `1` | General failure: invalid arguments, I/O error, unsupported update platform, downgrade without `--force`, invalid release payload, init password mismatch |
| `2` | Authentication failure: wrong password, HMAC verification failure, missing HMAC |
| `3` | Not found: alias or app does not exist |
| `4` | Self-update network or GitHub API failure |
| `5` | Self-update release not found |
| `6` | Self-update release is missing the asset for this platform |
| `7` | Self-update cannot replace the binary (permission denied) |
| `8` | Self-update verification failed (size or SHA-256 digest mismatch) |

Codes `4`–`8` are only produced by `enva update` (CLI and web `/api/update/apply`
map the same failures to HTTP statuses).

## Scripting examples

```bash
# Non-interactive vault creation and population
printf '%s\n' "$VAULT_PW" | enva --password-stdin vault init --vault ./ci.vault.json
printf '%s\n' "$VAULT_PW" | enva --password-stdin vault set db-url -k DATABASE_URL -V "$DB_URL"
printf '%s\n' "$VAULT_PW" | enva --password-stdin vault assign db-url --app backend

# Run a command with the app environment
printf '%s\n' "$VAULT_PW" | enva --password-stdin --cmd "./run-tests.sh" backend

# Export for a deployment step
printf '%s\n' "$VAULT_PW" | enva --password-stdin vault export --app backend --format env

# Verify an installed binary
enva vault self-test && enva update --help >/dev/null
```
