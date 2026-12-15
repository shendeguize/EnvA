# Enva Documentation

**LOCAL-FIRST SECRET SYSTEM / 本地优先密钥系统**

> Encrypted environment-variable manager with per-app injection. One vault,
> one binary, narrow process boundaries.
>
> 加密环境变量管理器，支持按应用粒度注入；一个密钥库、一个二进制文件、更窄的进程边界。
>
> This index is the entry point for the current product contract: CLI, vault
> format, Web UI, LAN sync, configuration, deployment, performance, and security.

---

## Quick Start / 快速开始

### Install / 安装

```bash
# Linux / macOS
curl -fsSL https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.sh | bash

# Windows (PowerShell)
irm https://raw.githubusercontent.com/shendeguize/EnvA/main/scripts/install.ps1 | iex

# npm (all supported platforms)
npm install -g @shendeguize/enva
```

### Create a vault, add a secret, inject it / 创建 vault、写入密钥、注入

```bash
# 1. Create a vault. The password is prompted twice.
enva vault init --vault ~/.enva/vault.json

# 2. Store a secret. The alias is the stable name; --key is the env var name.
enva vault set db-url -k DATABASE_URL -V "postgres://user:pass@db.example.com:5432/mydb"

# 3. Assign the secret to an app.
enva vault assign db-url --app backend

# 4. Run a command with the injected environment.
enva --cmd "printenv DATABASE_URL" backend
```

`enva --cmd "<command>" <APP>` injects only the secrets assigned to that app
into a child shell; the parent shell and its history never see the values.

`enva --cmd "<command>" <APP>` 只把该应用分配到的密钥注入子进程，父 shell
及其历史记录不会看到明文。

### Start the web UI / 启动 Web 界面

```bash
enva                         # reuse last port or config default, open browser
enva serve --port 3000       # explicit port, open browser
enva serve --no-open         # do not open a browser
```

The web UI binds to `127.0.0.1` by default and is served from the binary; no
separate frontend server is required.

### Web UI and LAN / Web 界面与局域网

The LAN panel is **LAN Devices & Sync**. It supports a device-name field,
mDNS refresh, manual private `host:port` entry, one-time 4-4 pairing codes,
vault preview/merge with an explicit push-back option, and portable config
sync. The advertised name defaults to the hostname and can be changed in the
panel or with:

```bash
enva lan rename "studio-mac"
```

See [lan-sync.md](lan-sync.md) for pairing, password, and recovery details.

---

## Documentation Index / 文档索引

| Document | 内容 | File |
|----------|------|------|
| Architecture | Crate/module layout, session cache, vault and transfer data flows | [architecture.md](architecture.md) |
| Vault format | Format 2.1 schema, ENC encoding, KDF, canonical HMAC, 2.0 → 2.1 migration | [vault-format.md](vault-format.md) |
| CLI | Commands, flags, env bindings, exit codes | [cli.md](cli.md) |
| Web API | HTTP endpoints, Bearer JWT auth, rate limiting, error shape | [api.md](api.md) |
| Configuration | Config layers, supported keys, environment variables | [configuration.md](configuration.md) |
| Deployment | Six release assets, installers, SHA256SUMS, self-update, CI matrix | [deployment.md](deployment.md) |
| LAN sync | mDNS discovery, one-time pairing, encrypted vault and portable config sync | [lan-sync.md](lan-sync.md) |
| Releasing | Tag-driven release runbook, dry run, npm publishing, recovery | [releasing.md](releasing.md) |
| Performance | Benchmark methodology and baseline/final tables | [performance.md](performance.md) |
| Verification | Required gates, CI matrix, and last recorded results | [verification.md](verification.md) |
| Security | Crypto choices, file permissions, web hardening, limitations | [security.md](security.md) |
| Vulnerability reporting | Private advisories, supported versions, disclosure | [SECURITY.md](../SECURITY.md) |
| Agent index | Short machine-readable orientation and links | [agent-index.md](agent-index.md) |

Project-level documents:

- [README.md](../README.md) — product overview and install paths
- [CONTRIBUTING.md](../CONTRIBUTING.md) — development workflow and required checks
- [AGENTS.md](../AGENTS.md) — engineering contract for automated contributors
- [config/enva.example.yaml](../config/enva.example.yaml) — global config example
- [config/enva.project.example.yaml](../config/enva.project.example.yaml) — project config example
- [site/index.html](../site/index.html) — GitHub Pages landing page
- [site/demo.html](../site/demo.html) — interactive static demo (simulation only)

---

## Key Concepts / 核心概念

### Alias

The human-readable, unique name of a secret inside the vault
(`^[a-z0-9][a-z0-9_-]{0,62}$`, e.g. `prod-db`). Commands address secrets by
alias. Every secret and app also has an immutable generated id (`sec_…`,
`app_…`); app bindings and overrides are stored by id so renaming an alias does
not break references.

### Key

The environment-variable name injected at runtime (`[A-Za-z_][A-Za-z0-9_]*`,
e.g. `DATABASE_URL`). Different aliases may share the same key.

### App

A named profile that references a set of secrets. Assignments are ordered, so
later entries in the same app win when two bindings resolve to the same
environment-variable name. An app may also define an `app_path` used by
`enva <APP> [ARGS...]`.

### Override

A per-app mapping from secret to a different environment-variable name. The
secret itself is unchanged; only the injected name differs.

### Vault

A single encrypted JSON file with format version `2.1`: `_meta`, `secrets`, and
`apps`. Values are AES-256-GCM ciphertext inside `ENC[…]` strings; the file-wide
HMAC-SHA256 tag is stored in `_meta.hmac`. See [vault-format.md](vault-format.md).

---

## License

MIT
