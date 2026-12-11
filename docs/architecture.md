# Architecture

Enva is a Rust workspace with two crates: `enva-core` (cryptography and the
on-disk vault format) and `enva` (CLI, configuration, vault store operations, and
the embedded web server). There are no external services and no telemetry; the
vault is a local JSON file and the web UI is embedded in the binary.

## Workspace layout

```text
crates/
├── enva-core/                  # library: crypto + vault file format
│   ├── src/
│   │   ├── lib.rs              # re-exports vault_crypto and vault_format
│   │   ├── vault_crypto.rs     # Argon2id KDF, AES-256-GCM values, HMAC-SHA256
│   │   └── vault_format.rs     # VaultFile/VaultMeta/KdfParams/SecretEntry/AppEntry,
│   │                           # canonical HMAC input, in-place 2.0 -> 2.1 migration
│   ├── benches/crypto_bench.rs # criterion: KDF, encrypt/decrypt, HMAC
│   └── tests/
│       ├── crypto_known_answers.rs   # primitive known-answer tests
│       └── vault_format_kat.rs       # frozen canonical HMAC input + HMAC KAT
└── enva/                       # binary + library: CLI + web
    ├── src/
    │   ├── main.rs             # thin entry point -> cli::Cli::parse + commands::run
    │   ├── lib.rs              # library surface used by main and tests
    │   ├── cli.rs              # clap command tree, global flags, exit-code mapping
    │   ├── commands.rs         # command implementations (vault, serve, update, app launch)
    │   ├── inject.rs           # $VAR / ${VAR} interpolation for injected env
    │   ├── vault.rs            # VaultStore: load/save, index, diff/merge, export
    │   ├── config.rs           # layered YAML config loading and resolution
    │   ├── paths.rs            # ~ and relative path resolution
    │   ├── transfer.rs         # env/json/enva-json/yaml import & export
    │   ├── sync.rs             # SSH deploy / download of vault files
    │   ├── lan/                # mDNS discovery, Noise pairing, LAN vault/config sync
    │   ├── ssh_config.rs       # ~/.ssh/config parser
    │   ├── ssh_hosts.rs        # web-managed SSH host list
    │   ├── update.rs           # GitHub Releases self-update (incl. Windows replace)
    │   └── web/
    │       ├── mod.rs          # axum server, CORS, embedded static assets
    │       ├── auth.rs         # HS256 JWT, require_auth middleware, rate limiter
    │       ├── state.rs        # AppState and the session cache
    │       ├── error.rs        # ApiError -> JSON error responses
    │       ├── json.rs         # shared JSON request/response shapes
    │       ├── routes/
    │       │   ├── mod.rs      # router assembly under /api, public/protected split
    │       │   ├── session.rs  # login/logout, session settings, version, paths
    │       │   ├── secrets.rs  # secret and app CRUD
    │       │   ├── ssh.rs      # SSH host management and remote vault actions
    │       │   ├── transfer.rs # HTTP export/import handlers
    │       │   └── update.rs   # update check/apply
    │       └── tests/          # in-crate web tests (session cache, helpers)
    ├── benches/vault_bench.rs
    ├── tests/                  # integration tests (CLI, web routes, static pages,
    │                           # version consistency, release contract)
    └── web/                    # frontend source embedded with rust-embed
        ├── index.html          # single-file SPA
        └── icon.svg
```

Dependency direction is strictly one-way: `enva` depends on `enva-core`;
`enva-core` knows nothing about the CLI, configuration, or HTTP layer.

## Vault read/write flow

```text
password ──Argon2id(salt, kdf params)──▶ 64 bytes ─┬─ [0:32] encryption key
                                                   └─ [32:64] HMAC key
vault.json ──JSON parse──▶ VaultFile ──canonical_data()──▶ HMAC-SHA256
                                         │
                                         ├─ compare with _meta.hmac (constant time)
                                         └─ reject on mismatch ("authentication failed")
```

1. `VaultStore::load` reads the file, validates `format_version` (2.x) and
   `_meta.kdf.memory_cost >= 8192`, then derives both keys from `_meta.salt` and
   the embedded KDF parameters.
2. The canonical byte string is recomputed and compared with the stored HMAC.
   A wrong password and a tampered file both fail here; the CLI maps this to exit
   code 2.
3. `migrate_in_place` adds missing ids, normalizes app references from aliases
   to ids, deduplicates references, and stamps `format_version` as `2.1`.
4. Mutations happen in memory. `save` recomputes the HMAC over the canonical
   input and writes pretty-printed JSON through a temporary file in the same
   directory, then atomically persists it and syncs it to disk (mode `0600` on
   Unix; ACL-restricted on Windows).

Values are encrypted individually with AES-256-GCM using `secrets:<alias>` as
AAD, so ciphertexts cannot be moved between aliases. See
[vault-format.md](vault-format.md) for the exact format and canonical input.

## CLI injection flow

```text
enva --cmd "<command>" <APP>
        │
        ├─ resolve vault path (global --vault → config layers)
        ├─ obtain password (--password-stdin / ENVA_PASSWORD / prompt)
        ├─ load and verify vault
        ├─ resolve app bindings in assignment order (ids → aliases → keys)
        ├─ interpolate $VAR references between injected values
        ├─ unless apps.<name>.override_system: drop names already in the parent env
        └─ exec child shell with the filtered environment
```

`enva <APP> [ARGS...]` uses the same environment resolution but launches the
configured `app_path` with forwarded arguments. Without `app_path` and without
`--cmd`, it prints the redacted key list (dry run). Secrets never touch disk or
shell history; only the child process environment carries plaintext.

## Web session cache data flow

The web server keeps one in-memory session instead of re-deriving keys on every
request:

```text
POST /api/auth/login {password, vault_path}
        │  Argon2id + HMAC verification (once)
        ▼
AppState session: tokio::sync::Mutex<Option<Session>> {
    vault_path, password, store, stamp (mtime + file length)
}
        │
        ├─ read helper: reuse store; if the file's mtime/len changed on disk,
        │               reload once (external edit or another process)
        ├─ write helper: serialize mutating requests, mutate, save, refresh stamp
        └─ logout / vault-path change: drop the session and clear the password
```

Consequences:

- Exactly one KDF evaluation per login, not one per HTTP request. This dominates
  the latency win for the web UI.
- The session is process-local and lost on restart. `web.session_timeout` bounds
  how long an idle session is retained; an expired code is rejected with `401`
  and the user signs in again.
- Reload is mtime/size based. A file replaced with identical size and a stale
  mtime (unusual, e.g. restored backup) may not be noticed until the next
  login; see [security.md](security.md#known-limitations).

## Import / export flow

Server-side export builds the response body from the cached store:

```text
GET  /api/secrets/export?app=<app>&format=env|json|enva-json|yaml
POST /api/secrets/export {scope, aliases?, format}
        └─ transfer::export_text(store, options) → text/plain | application/json | application/yaml
```

- `env` resolves app bindings and prints `KEY=value` lines (references are
  interpolated in assignment order).
- `json` is a flat key/value object.
- `enva-json` / `yaml` are portable `enva-bundle` documents containing secrets,
  apps, and injection overrides, re-importable by the CLI or
  `POST /api/secrets/import` (multipart).
- The web UI no longer assembles bundles in the browser; it requests the export
  body from the server and previews the returned text.

## Remote vault transfer (SSH)

Remote operations run on the server (or CLI) through the `ssh2` crate:

```text
deploy:      local VaultStore ──export_bytes()──▶ SCP-style upload ──▶ remote vault.json
sync-from:   remote vault.json ──SSH read──▶ VaultStore::load_from_bytes ──▶ local file
sync-preview: download remote bytes ──▶ diff(local, remote) ──▶ JSON diff (no values)
sync-merge:  download remote bytes ──▶ diff ──▶ apply resolutions ──▶ save local
```

Hosts come from `~/.ssh/config` (read-only) and from a web-managed list
(`~/.enva/ssh_hosts.json`, writable from the UI). Authentication uses the
configured identity file, the SSH agent, or a password supplied in the web
request; nothing is persisted by the server.

## Web server

- Axum router mounted at `/api`; everything else is served from the embedded
  `crates/enva/web/index.html` and assets (rust-embed), so a single binary serves
  both API and UI.
- Auth is `Authorization: Bearer <JWT>`, HS256, with a random 32-byte secret
  generated per process and 30-minute expiry. Tokens are bound to the vault path;
  changing the path invalidates the session.
- CORS allows only `http://localhost*` and `http://127.0.0.1*` origins.
- Errors are always `{"error": "..."}` with an appropriate HTTP status.
- A login rate limiter allows 5 failures per client per 300 seconds.

See [api.md](api.md) for endpoints and [security.md](security.md) for the threat
model and known limitations.


## LAN peer sync

`lan/` adds a separate peer path that never exposes the Web UI:

- `discovery.rs` advertises `_enva._tcp.local.` and resolves nearby peers.
- `transport.rs` frames Noise handshakes and encrypted request/response
  payloads; pairing uses `XXpsk3`, sync uses pinned `XX`.
- `service.rs` owns the LAN listener, pairing offers, peer store, vault bytes,
  and portable config apply.
- `config_sync.rs` defines the non-secret portable config subset.
- Web routes under `/api/lan/*` expose status, pairing, vault preview/merge, and
  config preview/apply to the already-authenticated loopback UI.
