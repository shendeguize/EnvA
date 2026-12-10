# Enva — Agent Index

Machine-readable quick reference for automated agents. Everything below is the
current shipped contract; for detail, follow the linked documents.

## Identity

- Binary: `enva` (Rust, workspace crates `enva-core` + `enva`)
- Vault: single encrypted JSON file, format `2.1`
- Crypto: Argon2id KDF, AES-256-GCM values, HMAC-SHA256 file integrity
- Web: embedded Axum server + single-file UI, loopback by default
- No telemetry; no external services required at runtime

## Commands

```text
enva                                  Start web UI (opens browser, reuses last port)
enva <APP> [ARGS...]                  Launch app_path with injected env
enva --cmd "<command>" <APP>          Inject env and run a shell command
enva serve [-p N] [--host H] [--no-open]
enva update [--version <tag>] [--force]
enva vault init --vault <path>
enva vault set <alias> -k <KEY> -V <VALUE> [-d desc] [-t tags]
enva vault edit <alias> [--key K] [--value V] [--description D] [--tags T]
enva vault get <alias>
enva vault list [--app <name>]
enva vault delete <alias> [--yes]
enva vault assign <alias> --app <name> [--as <ENV_NAME>]
enva vault unassign <alias> --app <name>
enva vault export [--app <name>] [--format env|json|enva-json|yaml]
enva vault import --from <file> [--format F] [--app <name>]
enva vault deploy --to user@host:/path/vault.json [--ssh-port 22] [--ssh-key PATH] [--overwrite]
enva vault sync-from --from user@host:/path/vault.json [--overwrite | --merge [--prefer-local | --prefer-remote]]
enva vault self-test
```

## Global flags

```text
--vault <PATH>          ENVA_VAULT_PATH      vault file
--config <PATH>         ENVA_CONFIG          explicit config layer
--env <NAME>            (none)               load .enva.<NAME>.yaml
-P, --password <VALUE>  ENVA_PASSWORD        vault password
--password-stdin        (none)               read password from stdin (preferred)
--cmd <COMMAND>         (none)               run command with app env
-q, --quiet             (none)
-v, --verbose           (none)
```

SSH flags: `--ssh-password` (`ENVA_SSH_PASSWORD`), `--ssh-passphrase`
(`ENVA_SSH_PASSPHRASE`), `--ssh-key`.

## Exit codes

```text
0  success
1  general error (invalid args, I/O, unsupported update platform, downgrade, init mismatch)
2  authentication/HMAC/password failure
3  alias or app not found
4  update network/API failure
5  update release not found
6  update asset missing for platform
7  update permission denied
8  update verification failure
```

## Web API

Base URL `http://127.0.0.1:8080/api`; errors are `{"error":"..."}`; auth is
`Authorization: Bearer <jwt>` except public endpoints.

```text
POST   /auth/login              public   {"password","vault_path"?} -> {"token","expires_in","vault_path"}
POST   /auth/logout             auth
GET    /version                 public
GET    /update/check            auth
POST   /update/apply            auth     {"version"?,"force"?}
POST   /paths/resolve           public   {"kind":"vault"|"app","path"} -> {"resolved_path"}
GET    /session/settings        public
PUT    /session/settings        auth     {"vault_path"}
POST   /vault/init              public   {"password","vault_path"?}
GET    /secrets                 auth     ?app=<name>
GET    /secrets/export          auth     ?app=<name>&format=env|json|enva-json|yaml
POST   /secrets/export          auth     {"scope":"all"|<app>,"aliases"?[],"format"} -> raw text
POST   /secrets/import          auth     multipart: file, format?, app?
GET    /secrets/{alias}         auth     ?reveal=true
PUT    /secrets/{alias}         auth     {"key","value","description"?,"tags"?}
PATCH  /secrets/{alias}         auth     {"alias"?,"key"?,"value"?,"description"?,"tags"?}
DELETE /secrets/{alias}         auth
GET    /apps                    auth
POST   /apps                    auth     {"name","description"?,"app_path"?}
PUT    /apps/{app}              auth     {"name"?,"description"?,"app_path"?}
DELETE /apps/{app}              auth
GET    /apps/{app}/secrets      auth
PUT    /apps/{app}/secrets      auth     {"secrets":[],"overrides":{}}
PUT    /apps/{app}/secrets/order auth    {"secrets":[]}
DELETE /apps/{app}/secrets/{alias} auth
GET    /ssh/hosts               auth
POST   /ssh/hosts               auth     {"alias","hostname","user","port"?,"identity_file"?}
PUT    /ssh/hosts/{alias}       auth
DELETE /ssh/hosts/{alias}       auth
POST   /ssh/refresh             auth
POST   /ssh/remote-preview      auth     {"host_alias","remote_path","remote_password","reveal"?}
POST   /ssh/selective-deploy    auth     {"host_alias","remote_path","selected_secrets","selected_apps","include_bindings"}
POST   /ssh/selective-sync      auth     same as selective-deploy
POST   /ssh/sync-preview        auth     {"host_alias","remote_path"} -> VaultDiff
POST   /ssh/sync-merge          auth     {"host_alias","remote_path","resolutions":[{"choice":"KeepLocal|KeepRemote|KeepBoth","target":{"kind":"secret"|"app","name":"..."}}]}
POST   /ssh/deploy              auth     {"host_alias","remote_path","overwrite"}
POST   /ssh/sync-from           auth     {"host_alias","remote_path","overwrite"}
```

Auth: HS256 JWT signed with a per-process random secret; `exp` =
`web.session_timeout` (default 1800s); token bound to vault path; login rate
limit 5 failures / 300s per peer address. One session per server process; the
vault is loaded once at login and the store is cached (reloaded on file
mtime/size change).

## Configuration keys

```text
vault_path
defaults.kdf.algorithm | memory_cost | time_cost | parallelism
web.host | port | session_timeout
logging.level
apps.<name>.description | app_path | override_system
```

Layers (later wins): global (`$ENVA_CONFIG_DIR/config.yaml` or
`~/.enva/config.yaml` / XDG fallback) → discovered `.enva.yaml` →
`.enva.<env>.yaml` → `--config` → `ENVA_VAULT_PATH`.

## Vault format 2.1 (summary)

```json
{
  "_meta": {"format_version":"2.1","kdf":{"algorithm":"argon2id","memory_cost":65536,"time_cost":3,"parallelism":4},"salt":"b64-32B","hmac":"b64-32B","created_at":"RFC3339","updated_at":"RFC3339","created_by":"user@host"},
  "secrets": {"<alias>": {"id":"sec_<32hex>","key":"ENV_NAME","value":"ENC[AES256_GCM,data:…,iv:…,tag:…,type:str]","description":"","tags":[],"created_at":"…","updated_at":"…"}},
  "apps": {"<name>": {"id":"app_<32hex>","description":"","app_path":"","secrets":["sec_…"],"overrides":{"sec_…":"ENV_NAME"}}}
}
```

- Aliases `^[a-z0-9][a-z0-9_-]{0,62}$`; app names `^[a-z][a-z0-9_-]{0,63}$`.
- Secret values: AES-256-GCM, 12-byte random IV, 16-byte tag, AAD
  `secrets:<alias>`.
- Canonical HMAC input: sorted `key=value` lines joined by `\n` covering
  `_meta` format/KDF fields plus secret id/key/value/description/sorted tags and
  app id/sorted refs/description/app_path/overrides. Excludes `_meta.hmac`,
  salt, and timestamps. HMAC tag stored Base64 in `_meta.hmac`; verified before
  decryption.
- 2.0 files are migrated in memory on load (ids generated, app refs normalized
  to ids) and written as 2.1 on the next save.

## Invariants for automated contributors

- Never weaken crypto defaults, HMAC coverage, or format compatibility without a
  format-version bump and KAT update.
- Keep the canonical HMAC byte sequence stable; KATs live in
  `crates/enva-core/tests/vault_format_kat.rs` and
  `crates/enva-core/tests/crypto_known_answers.rs`.
- Keep release asset names in sync with `release-targets.json`,
  `scripts/install.sh`, `scripts/install.ps1`, and npm platform packages.
- Do not commit vault files, passwords, tokens, or generated build output.
- Docs/config/site describe only implemented behavior; no upstream-base
  alignment notes.

## Verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo deny check
./scripts/check-coverage.sh
cargo bench --workspace --no-run
```

See [README.md](../README.md), [architecture.md](architecture.md),
[vault-format.md](vault-format.md), [cli.md](cli.md), [api.md](api.md),
[configuration.md](configuration.md), [deployment.md](deployment.md),
[performance.md](performance.md), and [security.md](security.md).
