# Vault File Format — 2.1

A vault is a single UTF-8 JSON file. It holds metadata plus an alias-keyed
secret pool and named applications that reference secrets by immutable id.
Everything needed to decrypt the file (KDF algorithm, parameters, salt) is
stored inside the file itself.

The format is implemented in `enva-core`:

- Types and canonicalization: `enva_core::vault_format`
  (`VaultFile`, `VaultMeta`, `KdfParams`, `SecretEntry`, `AppEntry`,
  `canonical_data`, `migrate_in_place`).
- Cryptography: `enva_core::vault_crypto` (`derive_key`, `encrypt_value`,
  `decrypt_value`, `compute_hmac`, `verify_hmac`).
- `VaultStore` in `crates/enva/src/vault.rs` owns loading, migration on load,
  atomic saving, and app/secret operations.

## Top-level structure

```json
{
  "_meta": { "...": "..." },
  "secrets": { "<alias>": { "...": "..." } },
  "apps": { "<app-name>": { "...": "..." } }
}
```

| Field | Type | Required | Notes |
|-------|------|----------|-------|
| `_meta` | object | yes | Format version, KDF parameters, salt, HMAC, timestamps, creator |
| `secrets` | object | yes (may be `{}`) | Map keyed by alias |
| `apps` | object | yes (may be `{}`) | Map keyed by application name |

Unknown top-level fields are ignored by the deserializer and are not preserved
on save.

## `_meta`

```json
{
  "format_version": "2.1",
  "kdf": {
    "algorithm": "argon2id",
    "memory_cost": 65536,
    "time_cost": 3,
    "parallelism": 4
  },
  "salt": "base64-encoded 32 bytes",
  "hmac": "base64-encoded HMAC-SHA256 over the canonical input",
  "created_at": "2026-03-27T10:30:00+00:00",
  "updated_at": "2026-03-27T14:15:30+00:00",
  "created_by": "user@hostname"
}
```

| Field | Required | Description |
|-------|----------|-------------|
| `format_version` | yes | `"2.1"` is written; any `2.x` file is accepted and upgraded on load |
| `kdf.algorithm` | yes | Only `"argon2id"` is written; the reader passes the string through |
| `kdf.memory_cost` | yes | Argon2id memory in KiB; loader rejects values `< 8192` |
| `kdf.time_cost` | yes | Argon2id iterations; loader rejects values that Argon2id cannot accept |
| `kdf.parallelism` | yes | Argon2id lanes |
| `salt` | yes | Standard Base64 of exactly 32 random bytes |
| `hmac` | yes | Standard Base64 of the 32-byte HMAC-SHA256 tag; empty/missing is rejected |
| `created_at` | yes | RFC 3339 timestamp, set at creation, never updated |
| `updated_at` | yes | RFC 3339 timestamp, refreshed on every save |
| `created_by` | yes | `USER@hostname` of the writing process |

`created_at`, `updated_at`, `created_by`, and `salt` are **not** part of the
canonical HMAC input (see below). The salt still protects integrity indirectly:
the HMAC key is derived from it.

## `secrets`

```json
{
  "secrets": {
    "prod-db": {
      "id": "sec_4f6f8e9a1c2d3e4f5a6b7c8d9e0f1122",
      "key": "DATABASE_URL",
      "value": "ENC[AES256_GCM,data:...,iv:...,tag:...,type:str]",
      "description": "Production PostgreSQL",
      "tags": ["production", "database"],
      "created_at": "2026-03-27T10:00:00+00:00",
      "updated_at": "2026-03-27T10:00:00+00:00"
    }
  }
}
```

| Field | Required | Description |
|-------|----------|-------------|
| `id` | yes in 2.1 | `sec_` + 32 lowercase hex chars, generated once, immutable |
| `key` | yes | Environment-variable name used at injection time; may repeat across aliases |
| `value` | yes | `ENC[…]` ciphertext (see [ENC encoding](#enc-encoding)) |
| `description` | no | Free-form text, defaults to `""` |
| `tags` | no | String array, defaults to `[]` |
| `created_at` | yes | RFC 3339 timestamp, preserved on edits |
| `updated_at` | yes | RFC 3339 timestamp, refreshed on edits |

Alias rules: `^[a-z0-9][a-z0-9_-]{0,62}$` (1–63 chars, lowercase letters,
digits, `_`, `-`; must start with a letter or digit).

Key rules: `[A-Za-z_][A-Za-z0-9_]*`, up to 256 characters. Case is preserved;
uppercase is the convention.

## `apps`

```json
{
  "apps": {
    "backend": {
      "id": "app_9a8b7c6d5e4f3021122334455667788",
      "description": "Backend API",
      "app_path": "./bin/backend",
      "secrets": ["sec_4f6f8e9a...", "sec_0123..."],
      "overrides": {
        "sec_4f6f8e9a...": "BACKEND_DATABASE_URL"
      }
    }
  }
}
```

| Field | Required | Description |
|-------|----------|-------------|
| `id` | yes in 2.1 | `app_` + 32 lowercase hex chars, generated once, immutable |
| `description` | no | Free-form text, defaults to `""` |
| `app_path` | no | Executable launched by `enva <APP> [ARGS...]`; `~` and relative paths are resolved |
| `secrets` | yes (may be `[]`) | Ordered list of secret references. 2.1 writes immutable ids |
| `overrides` | no | Map `secret-reference -> environment-variable name`; keys are ids in 2.1 |

App name rules: `^[a-z][a-z0-9_-]{0,63}$` (must start with a lowercase letter).
Secrets and apps are sorted by alias/name when serialized (`BTreeMap`), so
file output is deterministic apart from timestamps, HMAC, and generated ids.

References are accepted as either the immutable id or the alias when reading;
new lookups always resolve both forms. Injection resolves, per binding, in list
order: `overrides[ref]` if present, otherwise `secret.key`. If two bindings end
up with the same environment-variable name, the later one wins. `$NAME` and
`${NAME}` sequences in earlier values are interpolated from previously resolved
values (and from the parent environment), with `\$` escaping a literal dollar
sign.

## ENC encoding

```text
ENC[AES256_GCM,data:<base64 ciphertext>,iv:<base64 nonce>,tag:<base64 tag>,type:str]
```

- `data`: ciphertext without the tag, standard Base64 (RFC 4648 alphabet, `=`
  padding).
- `iv`: exactly 12 random bytes, standard Base64. A fresh random nonce is used
  for every encryption; nonce reuse is forbidden.
- `tag`: 16-byte AES-GCM authentication tag, standard Base64.
- `type`: the writer always emits `str`. The reader ignores unknown trailing
  fields but requires `data`, `iv`, and `tag`; it decrypts to a UTF-8 string.
- AAD: `secrets:<alias>` (UTF-8). Because the alias is authenticated, a
  ciphertext moved to a different alias fails to decrypt.
- Missing/malformed fields, a non-12-byte IV, bad Base64, or failed GCM
  authentication are errors; the value is never treated as plaintext.

## Key derivation

```text
password (UTF-8 bytes)
  └─ Argon2id(password, salt = _meta.salt, m = memory_cost, t = time_cost, p = parallelism,
              output = 64 bytes, version 0x13)
       ├─ bytes [0:32]  → AES-256-GCM encryption key
       └─ bytes [32:64] → HMAC-SHA256 key
```

Key separation means the encryption key alone cannot forge the file HMAC and the
HMAC key alone cannot decrypt values. Defaults for a new vault: `m=65536`
(64 MiB), `t=3`, `p=4`; the loader enforces `m >= 8192`.

## Canonical HMAC input

The file-wide integrity tag is HMAC-SHA256 over a canonical, order-independent
byte string. `canonical_data(&VaultFile)` produces a list of
`key=value` lines, sorts them lexicographically, and joins them with a single
`\n` (no trailing newline):

```text
_meta:format_version=2.1
_meta:kdf.algorithm=argon2id
_meta:kdf.memory_cost=65536
_meta:kdf.time_cost=3
_meta:kdf.parallelism=4
secrets:<alias>:id=<id>                 # only when id is non-empty
secrets:<alias>:key=<key>
secrets:<alias>:value=<ENC[...]>
secrets:<alias>:description=<text>
secrets:<alias>:tags=<sorted tags joined by ",">
apps:<name>:id=<id>                     # only when id is non-empty
apps:<name>:secrets=<sorted refs joined by ",">
apps:<name>:description=<text>
apps:<name>:app_path=<path>
apps:<name>:overrides=<k=v pairs sorted by key, joined by ",">
```

Rules that implementations must preserve:

- Lines are sorted bytewise and joined with `\n`.
- Tags are sorted individually before joining; app `secrets` refs are sorted;
  override entries are sorted by key.
- `_meta.hmac`, `_meta.created_at`, `_meta.updated_at`, `_meta.created_by`, and
  `_meta.salt` are **not** in the canonical input.
- The resulting bytes are MACed with the derived HMAC key; the tag is stored as
  standard Base64 in `_meta.hmac` and compared in constant time on load.
- Empty optional fields still produce a line (`description=`, `tags=`,
  `overrides=`), so absent-vs-empty differences are integrity-relevant.

### Known-answer tests

Frozen vectors pin the format so a dependency upgrade cannot silently orphan
existing vaults:

- `crates/enva-core/tests/vault_format_kat.rs`
  - `canonical_hmac_input_matches_frozen_known_answer` — exact canonical bytes
    for a fixed 2-secret/1-app fixture built in code (no external fixture file).
  - `hmac_sha256_matches_frozen_known_answer` — the HMAC-SHA256 tag over those
    bytes.
- `crates/enva-core/tests/crypto_known_answers.rs`
  - `argon2id_derivation_is_stable`, `vault_value_from_previous_release_decrypts`,
    `vault_value_still_rejects_a_mismatched_alias`, `hmac_sha256_is_stable`,
    `hmac_sha256_rejects_tampered_input`.
- `crates/enva-core/src/vault_crypto.rs` in-module tests include
  `aes_gcm_known_answer_decrypts` (decryption of a fixed ciphertext, since
  encryption uses random nonces).

Run them with `cargo test -p enva-core --test vault_format_kat --test crypto_known_answers`.

## Version evolution and 2.0 → 2.1 migration

- `format_version` is `major.minor`. Readers accept `2.x`; a non-`2.x` version is
  rejected as unsupported.
- 2.0 vaults remain readable. On load, `migrate_in_place`:
  1. assigns a generated `sec_…` id to every secret that lacks one (and rejects
     duplicate ids);
  2. assigns a generated `app_…` id to every app that lacks one (and rejects
     duplicate ids);
  3. rewrites each app's `secrets` entries from alias to secret id, leaving
     already-id references untouched and dropping duplicates while preserving
     order;
  4. rewrites `overrides` keys from alias to id, rejecting two aliases that map
     the same id to conflicting variable names;
  5. stamps `_meta.format_version = "2.1"`.
- Migration happens in memory on load and is persisted by the next save; there is
  no separate migration command. Values are not re-encrypted.
- Alias renames keep ids stable, so app bindings and overrides survive renames.
  Load fails on duplicate or unknown unresolvable references only when the
  affected operation requires them.

## Security notes

- HMAC verification happens before any decryption. A wrong password and a
  tampered file are indistinguishable externally ("authentication failed").
- The vault file should be mode `0600` on Unix; web saves write atomically with
  the same restriction (Windows uses ACLs via the state backend).
- Plaintext exists in process memory while the CLI runs or while the web server
  holds a session; see [security.md](security.md).
