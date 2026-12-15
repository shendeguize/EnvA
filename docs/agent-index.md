# Enva — Agent Index

Short machine-readable orientation. The linked documents are authoritative.

## Identity

- Binary: `enva`; crates: `enva-core` (crypto + vault format) and `enva` (CLI/web).
- Vault: encrypted JSON, format `2.1`; AES-256-GCM values, HMAC-SHA256 file tag.
- Web UI: embedded Axum server, loopback by default, no telemetry.
- Releases: six native assets (`enva-{linux,macos,windows}-{x86_64,aarch64}[.exe]`)
  plus `SHA256SUMS`; npm packages under `@shendeguize`.

## Commands

```text
enva [APP] [ARGS...]                 launch an app with injected env
enva --cmd "<command>" APP           inject env and run a shell command
enva serve [--host H] [-p N] [--lan] start the web UI (optional LAN listener)
enva vault init|set|edit|get|list [--json]|delete
enva vault assign|unassign|export|import   (export -o FILE writes plaintext)
enva vault deploy|sync-from|self-test
enva update [--version TAG] [--force] [--check] [--json]
enva doctor [--json] [--strict]      vault/config/web diagnostics
enva completions <shell>             bash/zsh/fish/powershell/elvish
enva lan status|discover|peers|pair|accept|unpair|sync
```

Full command syntax, global flags, and exit codes: [cli.md](cli.md).

## Web API

Base URL `/api`; Bearer JWT except public login/version/init/session-settings
endpoints. Endpoint list and payloads: [api.md](api.md).

## Contracts

- Vault schema and canonical HMAC: [vault-format.md](vault-format.md)
- Configuration keys: [configuration.md](configuration.md)
- Install/update/assets: [deployment.md](deployment.md)
- Release process: [releasing.md](releasing.md)
- LAN discovery/pairing/sync: [lan-sync.md](lan-sync.md)
- Security model: [security.md](security.md); reporting: [SECURITY.md](../SECURITY.md)
- Gates and CI: [verification.md](verification.md)
