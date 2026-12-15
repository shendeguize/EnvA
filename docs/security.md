# Security

Enva is a local-first tool: the vault is a local file, the web UI binds to
loopback, and there is no telemetry or background network traffic. The threat
model is an attacker with the vault file, a local attacker with access to the
user's session, or a remote attacker if the web UI is deliberately exposed.

For vulnerability reporting and supported-version policy, see
[SECURITY.md](../SECURITY.md).

## Cryptography

| Layer | Algorithm | Details |
|-------|-----------|---------|
| Key derivation | Argon2id (RFC 9106) | 32-byte salt, 64-byte output split into a 32-byte encryption key and a 32-byte HMAC key; default 64 MiB, t=3, p=4; loader enforces `memory_cost >= 8192` |
| Value encryption | AES-256-GCM | 12-byte random nonce per encryption, 16-byte tag, AAD = `secrets:<alias>`; standard Base64 inside `ENC[…]` |
| File integrity | HMAC-SHA256 | Over a canonical, sorted `\n`-joined `key=value` list covering format version, KDF parameters, secret ids/keys/values/descriptions/sorted tags, and app ids/refs/descriptions/app paths/overrides |
| Comparison | Constant time | HMAC verification uses the MAC verifier (`verify_slice`), not string equality |
| Key material | Zeroizing buffers | Derived keys are held in `zeroize::Zeroizing` and dropped with the store/session |

Why this composition:

- Per-value GCM tags authenticate each secret against its alias, so ciphertexts
  cannot be swapped between aliases.
- The file-wide HMAC authenticates the *combination* of records: adding,
  deleting, or reordering bindings, changing KDF parameters, or editing
  non-encrypted metadata is detected before decryption.
- A wrong password and a tampered file both fail HMAC verification and produce
  the same external error ("HMAC verification failed"), so the message does not
  reveal which one happened.
- The canonical input deliberately excludes `_meta.hmac`, `salt`, `created_at`,
  `updated_at`, and `created_by`; those fields are metadata, and timestamps can
  be refreshed without re-MACing secrets. Complete coverage rules are in
  [vault-format.md](vault-format.md#canonical-hmac-input).

Known-answer tests freeze the primitives and the canonical bytes (see
[vault-format.md](vault-format.md#known-answer-tests)), so a dependency upgrade
that would change decryption or HMAC input fails CI instead of silently
producing unreadable vaults.

## At-rest protection

- **File permissions**: saved vaults use mode `0600` on Unix (owner read/write
  only). On Windows the file inherits the ACL of its containing directory; the
  default location (`%USERPROFILE%\.enva\vault.json`) is under the user
  profile. Treat a vault copied to a shared/network location as readable by
  whoever can read that location.
- **Atomic writes**: saves write a temporary file in the same directory, flush
  it, set permissions, and atomically persist it over the old file, then sync to
  disk. A crash cannot leave a half-written vault.
- **No plaintext on disk**: only `ENC[…]` ciphertext is stored. Export commands
  print plaintext to stdout by design (redirect carefully), and `vault import`
  reads plaintext files that the user supplies.
- **Backups**: a copied vault file remains encrypted and requires the password;
  losing the password means the vault cannot be recovered.

## Web hardening

| Control | Behavior |
|---------|----------|
| Bind address | `127.0.0.1:8080` by default. `--host 0.0.0.0` exposes the UI to the network; do that only behind a trusted network/reverse proxy |
| CORS | Only `http://localhost*` and `http://127.0.0.1*` origins are accepted |
| Authentication | HS256 JWT signed with a random 32-byte secret generated at process start; tokens die on restart and are bound to the vault path; expiry equals `web.session_timeout` (default 30 minutes) |
| Login rate limit | 5 failed attempts per client address per 300 seconds, then `403`; keyed on the TCP peer address (forwarding headers are not trusted) |
| Session storage | The password and decrypted store live in memory for the session only; logout or a vault-path change clears them |
| Client session cleanup | Logout/401 closes overlays, clears secrets, app metadata, export/LAN previews, batch/import state and rendered DOM; in-flight responses are discarded by a session epoch guard |
| Error responses | Uniform `{"error":"…"}`; no stack traces or secret values |
| Static UI | Served from the embedded asset bundle; no external CDN or frontend build server |
| Response headers | `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store`, a same-origin Content-Security-Policy, a Permissions-Policy disabling camera/microphone/geolocation/payment/USB, same-origin COOP/CORP, `Origin-Agent-Cluster: ?1`, and `X-Permitted-Cross-Domain-Policies: none` |

Remote SSH operations (`vault deploy`, `vault sync-from`, web SSH panel) use the
pure-Rust `russh` client with a private key, the SSH agent, or a password
supplied for that request. Server keys are checked against
`~/.ssh/known_hosts`: a changed key aborts the connection, while a host missing
from the file is accepted with a warning and recorded (trust on first use) so
first-time deploys do not fail and later connections are verified. Credentials
are not written to disk by Enva.

## Operational guidance

- Pass the password through `--password-stdin` or the interactive prompt for
  scripts. `-P/--password` and `ENVA_PASSWORD` are visible in process listings
  and shell history.
- Use `enva --cmd "<command>" <APP>` (child-process injection) rather than
  exporting secrets into a long-lived interactive shell.
- Keep the vault path outside repositories (the default `~/.enva/vault.json` is
  already ignored by the project's `.gitignore` patterns for `*.vault.json`).
- Treat exported bundles (`enva-json`/`yaml`) and `vault export` output as
  plaintext secrets; store them accordingly.
- Verify downloads with the published `SHA256SUMS` (the installers do this) and
  prefer npm or the official installers over copying binaries from elsewhere.
- `enva update` verifies the downloaded size and, when GitHub provides a
  `sha256:` digest, the digest before replacing the binary.

## Known limitations

These are deliberate boundaries, not bugs:

1. **Plaintext lives in memory while the process runs.** The CLI holds decrypted
   values briefly while launching a child. The web server holds the derived keys
   and the password for the life of a session so authenticated requests do not
   re-run Argon2id. Memory locking (`mlock`) is not used, so a swapped-out page
   or full memory dump can expose plaintext to a sufficiently privileged local
   attacker. Stop the server when it is not needed.
2. **The HMAC covers content, not freshness.** `created_at`, `updated_at`,
   `created_by`, and the salt are excluded from the canonical input. An attacker
   who can rewrite the file cannot forge content without the HMAC key, but can
   adjust those metadata fields (for example to revert a timestamp) as long as
   the MACed content is unchanged. Use file-system controls/backups if
   auditable freshness matters.
3. **Reload is mtime/size based.** The web session cache checks the vault file's
   modification time and length to detect external edits. A replacement that
   preserves both (for example restoring a backup with a stale timestamp and the
   same size) may not be noticed until the next login. Avoid editing the vault
   file while the server is running; the CLI and web UI both save atomically.
4. **Single vault and single user per server process.** The web server keeps one
   session at a time. There is no multi-user RBAC, no audit log, and no
   per-request access control: anyone who can read the JWT can act as the
   session until it expires or the server restarts.
5. **Exposing the web UI changes the threat model.** On loopback, other local
   users generally cannot connect. Binding to a public interface puts a
   password-authenticated UI on the network; use a firewall, reverse proxy with
   TLS and additional auth, and a non-default port if that is required.
6. **Recovery is password-only.** There is no recovery key, escrow, or remote
   password reset. Losing the password loses the vault.
7. **Third-party trust.** Release binaries, npm packages, and the GitHub API are
   external dependencies of the delivery path; supply-chain compromises are
   mitigated by checksum verification, digest verification in `enva update`, and
   CI dependency policy (`cargo deny`), not eliminated.


## LAN discovery and peer sync

LAN sync is off by default (`lan.enabled: false`) and uses a separate TCP
listener; it does not expose the loopback Web UI or its JWT API. Discovery is
optional mDNS (`_enva._tcp.local.`) and advertises only device name, protocol
version, port, and a public-key fingerprint.

Pairing uses an eight-character `XXXX-XXXX` code (Crockford Base32, about
40 bits), single-use and valid for two minutes, rate-limited by client address.
The shortened code is a deliberate usability tradeoff; pairing is local, the
window is short, and both static keys are pinned after success. The code is a Noise PSK for `Noise_XXpsk3`, after which both
static X25519 keys are pinned in `~/.enva/peers.json` (mode `0600`). Later syncs
use Noise `XX` and reject a changed peer key. The LAN listener accepts only
private/link-local source addresses and caps encrypted frames at 64 MiB.

Vault sync transfers only the already-encrypted vault file; the local password
decrypts it in memory for diff/merge. Secret values are not included in preview
responses. Config sync exchanges only portable, non-secret keys and writes a
timestamped `config.yaml.bak.*` before applying. Do not port-forward the LAN
port to the internet; a paired device is trusted to read and update the vault.
