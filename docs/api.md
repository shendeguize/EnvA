# Web API

The embedded web server exposes a JSON API under `/api` and serves the bundled
single-file UI for every other path. Start it with `enva` or
`enva serve [--host H] [--port N]`.

- Base URL: `http://127.0.0.1:8080/api`
- Default bind: `127.0.0.1:8080` (loopback only)
- Request bodies: JSON (`Content-Type: application/json`) unless noted
- Responses: JSON unless noted; export/import endpoints return text bodies
- Errors: always `{"error": "<message>"}` with a meaningful HTTP status
- CORS: only `http://localhost*` and `http://127.0.0.1*` origins are allowed
- No telemetry or outbound calls except explicit `enva update`/update-check
  requests to GitHub Releases

## Authentication

`POST /api/auth/login` is the only way to obtain a session token:

```bash
curl -s -X POST http://127.0.0.1:8080/api/auth/login \
  -H 'Content-Type: application/json' \
  -d '{"password":"<vault-password>"}'
# {"token":"<jwt>","expires_in":1800,"vault_path":"/home/me/.enva/vault.json"}
```

```bash
curl -s http://127.0.0.1:8080/api/secrets \
  -H "Authorization: Bearer <jwt>"
```

Properties:

- JWT (HS256) signed with a random 32-byte secret generated per server process.
  Restarting the server invalidates all tokens.
- `exp` equals `web.session_timeout` (default 1800 seconds) and is reported as
  `expires_in`.
- The token is bound to the vault path. Changing the vault path through
  `PUT /api/session/settings` clears the session; the next request returns `401`
  and requires a new login.
- One session per server process. The successful login loads and verifies the
  vault once; authenticated requests reuse the cached store instead of running
  Argon2id again. The cache is reloaded automatically if the vault file's
  modification time/size changes on disk.
- Public routes (no token): `POST /api/auth/login`, `POST /api/vault/init`,
  `GET /api/version`, `POST /api/paths/resolve`, `GET /api/session/settings`.
  Every other endpoint requires `Authorization: Bearer <token>`.
- Login rate limit: 5 failures per client address per 300 seconds → `403` with
  `{"error":"Rate limited. Try again in 300s."}`. The client address is the TCP
  peer address; forwarding headers are not trusted.

Missing/invalid token: `401 {"error":"Missing or invalid Authorization header"}`
or the JWT error. Wrong password: `401 {"error":"Invalid password"}`.

## Endpoints

| Method | Path | Auth | Purpose |
|--------|------|------|---------|
| POST | `/api/auth/login` | no | Exchange vault password for a JWT |
| POST | `/api/auth/logout` | yes | Clear the in-memory session |
| GET | `/api/version` | no | Server binary version (`{"version":"v1.4.5"}`) |
| GET | `/api/update/check` | yes | Compare current version with the latest release |
| POST | `/api/update/apply` | yes | Download, verify, and replace the binary |
| POST | `/api/paths/resolve` | no | Resolve `~`/relative vault or app path |
| GET | `/api/session/settings` | no | Current `vault_path`, `relogin_required` |
| PUT | `/api/session/settings` | yes | Change vault path (returns `relogin_required`) |
| POST | `/api/vault/init` | no | Create a new vault |
| GET | `/api/secrets` | yes | List secrets (`?app=<name>` filter) |
| GET | `/api/secrets/export` | yes | Export full scope as text (`?app=`, `?format=`) |
| POST | `/api/secrets/export` | yes | Export selected secrets/app scope as text |
| POST | `/api/secrets/import` | yes | Import `.env`/JSON/bundle via multipart |
| GET | `/api/secrets/{alias}` | yes | Secret metadata (`?reveal=true` adds the value) |
| PUT | `/api/secrets/{alias}` | yes | Create or replace a secret |
| PATCH | `/api/secrets/{alias}` | yes | Edit fields / rename alias |
| DELETE | `/api/secrets/{alias}` | yes | Delete secret and its app bindings |
| GET | `/api/apps` | yes | List apps |
| POST | `/api/apps` | yes | Create an app |
| PUT | `/api/apps/{app}` | yes | Rename/update an app |
| DELETE | `/api/apps/{app}` | yes | Delete an app |
| GET | `/api/apps/{app}/secrets` | yes | Ordered bindings (`alias`, `key`, `injected_as`) |
| PUT | `/api/apps/{app}/secrets` | yes | Assign secrets (`secrets`, `overrides`) |
| PUT | `/api/apps/{app}/secrets/order` | yes | Reorder bindings (`secrets`) |
| DELETE | `/api/apps/{app}/secrets/{alias}` | yes | Unassign one secret |
| GET | `/api/ssh/hosts` | yes | Merged `~/.ssh/config` + managed hosts |
| POST | `/api/ssh/hosts` | yes | Add a web-managed host |
| PUT | `/api/ssh/hosts/{alias}` | yes | Update a web-managed host |
| DELETE | `/api/ssh/hosts/{alias}` | yes | Delete a web-managed host |
| POST | `/api/ssh/refresh` | yes | Re-read `~/.ssh/config` |
| POST | `/api/ssh/remote-preview` | yes | Fetch remote vault metadata (values only with `reveal`) |
| POST | `/api/ssh/selective-deploy` | yes | Upload selected secrets/apps to a host |
| POST | `/api/ssh/selective-sync` | yes | Pull selected secrets/apps from a host |
| POST | `/api/ssh/sync-preview` | yes | Diff local vs remote vault (no values) |
| POST | `/api/ssh/sync-merge` | yes | Apply merge resolutions to the local vault |
| POST | `/api/ssh/deploy` | yes | Upload the whole vault (`--overwrite` semantics) |
| POST | `/api/ssh/sync-from` | yes | Download the whole vault (replace local) |

All mutating handlers serialize through one write lock; the store is saved
atomically with the same `0600`/ACL protection as the CLI.

## Endpoint details

### Session

`POST /api/auth/login`

```json
{ "password": "…", "vault_path": "optional override path" }
```

Returns `{"token": "...", "expires_in": 1800, "vault_path": "..."}`. An empty
password is `400`; a wrong password is `401` and counts toward the rate limit.

`PUT /api/session/settings` body `{"vault_path": "…"}` returns
`{"vault_path":"…","relogin_required":true|false}`. When the path changes the
session is cleared, so the caller must log in again.

`POST /api/vault/init` body `{"password":"…","vault_path":"optional"}` creates a
vault (password ≥ 8 characters, file must not exist) and returns
`{"status":"created","vault_path":"…"}`; it also clears any active session.

### Secrets

- `GET /api/secrets[?app=<name>]` → array of
  `{id, alias, key, description, tags, apps, updated_at, value_masked}`.
- `GET /api/secrets/{alias}[?reveal=true]` → metadata; with `reveal=true` the
  plaintext `value` is included.
- `PUT /api/secrets/{alias}` body `{key, value, description?, tags?}`. `201` when
  created, `200` when replaced.
- `PATCH /api/secrets/{alias}` body with any of
  `{alias?, key?, value?, description?, tags?}`. Renaming the alias keeps the
  secret id and app bindings. At least one field is required (`400` otherwise).
  Responses include `alias`, `previous_alias`, `updated_fields`, `updated_at`.
- `DELETE /api/secrets/{alias}` → `{"deleted":true,"removed_from_apps":[...]}`.

### Export

`GET /api/secrets/export?app=<name>&format=<env|json|enva-json|yaml>` keeps the
original full-scope behavior (default `env`; app optional).

`POST /api/secrets/export` exports a selection without the browser ever building
a bundle:

```json
{
  "scope": "all",
  "aliases": ["prod-db", "jwt-secret"],
  "format": "env"
}
```

- `scope`: the literal string `"all"` or an existing app name.
- `aliases`: optional; omit to export every secret in scope.
- `format`: `env`, `json`, `enva-json`, or `yaml`.

The response is the raw export text, not a JSON wrapper:

| Format | Content-Type |
|--------|--------------|
| `env` | `text/plain; charset=utf-8` |
| `json`, `enva-json` | `application/json; charset=utf-8` |
| `yaml` | `application/yaml; charset=utf-8` |

For an app scope, `env` lines use the app's `overrides`/injected name; bundles
contain only the selected secrets and only bindings that reference them. An
unknown scope app or alias is `404`; an invalid format is `400`.

### Import

`POST /api/secrets/import` is `multipart/form-data` with fields:

- `file` (required): `.env`, flat JSON, or `enva-bundle` JSON/YAML.
- `format` (optional): `env|json|enva-json|yaml`; inferred from the filename
  when omitted.
- `app` (optional): assign flat imports to this app. Bundle imports carry their
  own bindings and reject `app`.

Returns the import summary (`format`, `imported_secrets`, `imported_apps`,
`assigned_bindings`).

### Apps

- `GET /api/apps` → `{"apps":[{id,name,description,app_path,key_count}]}`.
- `POST /api/apps` body `{name, description?, app_path?}` → `201`; duplicate
  name is `409`; `app_path` is resolved (`~` supported).
- `PUT /api/apps/{app}` body `{name?, description?, app_path?}`; renaming keeps
  ids and bindings.
- `DELETE /api/apps/{app}` removes the app, not its secrets.
- `GET /api/apps/{app}/secrets` → ordered `{id, alias, key, injected_as}` list.
- `PUT /api/apps/{app}/secrets` body `{secrets:[alias], overrides:{alias:ENV}}`;
  creates the app if it does not exist, then assigns in list order.
- `PUT /api/apps/{app}/secrets/order` body `{secrets:[alias,...]}` reorders the
  existing bindings.
- `DELETE /api/apps/{app}/secrets/{alias}` unassigns without deleting.

### SSH

Host objects: `{alias, hostname, user, port, identity_file, auth_source,
source, editable}` where `source` is `ssh_config` or `web` and only web-managed
hosts are editable. `POST /api/ssh/hosts` body
`{alias, hostname, user, port?, identity_file?}`; `PUT`/`DELETE` address a
managed host by alias.

Remote actions use `host_alias` + `remote_path`:

- `remote-preview`: `{host_alias, remote_path, remote_password, reveal?}` —
  returns secret/app/binding metadata from the remote vault; values only when
  `reveal` is true. `remote_password` is the **remote vault's** password and is
  required even when `reveal` is false, because the HMAC is verified before any
  metadata is returned; it is also used as the SSH password when the managed
  host has no `identity_file` (key/agent auth takes precedence otherwise). A
  wrong remote vault password returns `401`.
- `sync-preview`: `{host_alias, remote_path, overwrite?}` — returns the
  `VaultDiff` (`secrets`, `apps`, `has_conflicts`); no secret values.
- `sync-merge`: `{host_alias, remote_path, resolutions:[…]}` where each
  resolution is:

  ```json
  { "choice": "KeepLocal", "target": { "kind": "secret", "name": "prod-db" } }
  ```

  `choice` is exactly `KeepLocal`, `KeepRemote`, or `KeepBoth`; `target.kind` is
  `secret` or `app`; `target.name` is an alias or app name. Only `Modified`
  entries need a resolution; non-conflicting changes merge automatically.
  Response: `{"merged":true,"host_alias":"…"}`.
- `selective-deploy` / `selective-sync`:
  `{host_alias, remote_path, selected_secrets:[alias], selected_apps:[name],
  include_bindings:bool}`; empty selection is `400`.
- `deploy` / `sync-from`: `{host_alias, remote_path, overwrite:bool}` copies the
  whole vault; remote errors map to `400`/`404`/`409`/`422`/`502` as appropriate.

SSH errors use the same `{"error":"…"}` shape (`502` for SSH transport errors,
`409` when the remote/local vault already exists and overwrite is false).

### Update

- `GET /api/update/check` → `{current_version, target_version, release_url,
  asset_name, needs_update}` for the current platform.
- `POST /api/update/apply` body `{version?, force?}` → `{updated_version,
  restart_required, message}`. The downloaded asset is size-checked and, when
  the release provides a `sha256:` digest, digest-checked before replacing the
  binary. Supported platforms: Linux x86_64/aarch64, macOS x86_64/aarch64,
  Windows x86_64/aarch64; an unknown platform returns `422`.

### LAN peers

All LAN routes require a normal Web session. The peer socket itself is a
separate Noise-authenticated TCP listener and is not this HTTP API.

| Method | Route | Body / purpose |
|---|---|---|
| GET | `/api/lan/status` | Listener/discovery status |
| GET | `/api/lan/peers` | `{status, paired, nearby}` |
| POST | `/api/lan/pair/start` | Show a two-minute `XXXX-XXXX` pairing code |
| PUT | `/api/lan/device` | Rename the advertised device |
| POST | `/api/lan/discovery/refresh` | Rebuild the mDNS browser and advertisement |
| POST | `/api/lan/pair/accept` | `{peer_id, code}` |
| POST | `/api/lan/sync/preview` | `{peer_id}` vault diff (no values) |
| POST | `/api/lan/sync/apply` | `{peer_id, resolutions, overwrite, push}` |
| POST | `/api/lan/config/preview` | `{peer_id}` portable config diff |
| POST | `/api/lan/config/apply` | `{peer_id, apply, push}` |
| DELETE | `/api/lan/peers/{peer_id}` | Remove a paired peer |

### Miscellaneous

- `GET /api/version` → `{"version":"v<CARGO_PKG_VERSION>"}`.
- `POST /api/paths/resolve` body `{"kind":"vault"|"app","path":"…"}` →
  `{"resolved_path":"…"}`; other kinds are `400`.
- Static UI: every non-`/api` path serves the embedded single-file app.

## Example: export a subset

```bash
TOKEN="$(curl -s -X POST http://127.0.0.1:8080/api/auth/login \
  -H 'Content-Type: application/json' -d '{"password":"'"$VAULT_PW"'"}' \
  | sed -n 's/.*"token":"\([^"]*\)".*/\1/p')"

curl -s -X POST http://127.0.0.1:8080/api/secrets/export \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d '{"scope":"backend","aliases":["prod-db"],"format":"env"}'
```
