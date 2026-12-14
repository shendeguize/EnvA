# Security policy

Enva stores secrets locally and treats the vault file, the local session, and
the loopback Web UI as its main trust boundaries. The full threat model and
cryptographic design live in [docs/security.md](docs/security.md).

## Reporting a vulnerability

Please report suspected vulnerabilities privately through GitHub Security
Advisories:

<https://github.com/shendeguize/EnvA/security/advisories/new>

A machine-readable contact is published at
<https://shendeguize.github.io/EnvA/.well-known/security.txt>.

Do not open a public issue, pull request, or discussion for a vulnerability.
Include the affected version, a minimal reproduction, and the impact you
observed. Do not include real vault passwords, vault files, or secret values in
the report; use synthetic data.

## Supported versions

Security fixes target the latest published release. Older releases may not
receive backports; upgrade to the newest GitHub Release or npm package before
reporting an issue.

## Scope

In scope: cryptography and vault-format handling, authentication/session
handling, the loopback Web UI and API, LAN discovery/sync boundaries, release
asset verification, and installer/update paths.

Out of scope: vulnerabilities in a deliberately exposed reverse proxy or
network outside Enva's control, and reports that require a already-compromised
local account with access to the running process, vault password, or unlocked
session.

## Disclosure

Reports are handled on a best-effort basis. Please allow time for a fix and a
release before public disclosure, and coordinate the disclosure through the
advisory thread.
