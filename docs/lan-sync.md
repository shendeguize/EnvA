# LAN discovery and peer sync

Enva can discover other Enva instances on the same local network, pair with
them once, and sync an encrypted vault or portable configuration. LAN sync is
**off by default**; the normal Web UI remains bound to loopback.

## Enable

Set the LAN block in `~/.enva/config.yaml`:

```yaml
lan:
  enabled: true
  device_name: "macbook"
  port: 9018
  discovery: true
```

Then start the Web UI:

```bash
enva serve --port 9019
# or run --lan for one run without editing config
enva serve --port 9019 --lan
```

The LAN listener is separate from the Web UI port. It binds `0.0.0.0:lan.port`
and accepts only private/link-local peers. mDNS advertises only the device
name, protocol version, port, and public-key fingerprint.

The advertised name defaults to the computer hostname. Change it in the Web
UI's LAN panel or with `enva lan rename <name>`; the name is persisted and
re-advertised immediately. Use **Refresh** to rebuild mDNS discovery, or
**Add Address** to add a private `host:port` manually when multicast is blocked.

## Pair

On device A:

```bash
enva lan pair
# Pairing code: <one-time code>
```

On device B:

```bash
enva lan discover
enva lan accept <A-id-or-host:port> --code <code>
```

Both devices store each other's static public key in `~/.enva/peers.json`.
Subsequent connections reject a changed peer key; unpair and pair again if a
device identity is intentionally reset. Codes are eight characters in a `XXXX-XXXX` layout (Crockford Base32,
about 40 bits), single-use, valid for two minutes, and rate-limited by client
address. This deliberately favors typing/copying convenience; the short life,
one-time use, and pinned keys limit the attack window.

## Sync vault

The Web UI requires a preview before applying a vault merge. **Merge Remote**
keeps the peer's conflicting values, **Merge Local** keeps this device's values,
and **Push merged vault back to this peer** updates the other device in the same
operation. Without that checkbox the merge is local-only. Both vaults must use
the same vault password.

Both devices must use the same vault password for a vault diff:

```bash
# Preview only (default)
enva lan sync <peer-id> --scope vault

# Merge remote into local, then push the merged encrypted vault back
enva lan sync <peer-id> --scope vault --merge --prefer-remote --push

# Replace local with remote
enva lan sync <peer-id> --scope vault --overwrite
```

Vault bytes stay encrypted on the wire; only the local password decrypts them
for diff/merge. Secret values are never printed by the diff. The remote write
uses an atomic temp-file replace and checks the expected SHA-256 captured at
preview time, so a concurrent remote change is rejected instead of overwritten.

## Sync config

```bash
# Preview changes
enva lan sync <peer-id> --scope config

# Apply the remote portable config locally (backup is written first)
enva lan sync <peer-id> --scope config --apply

# Push local portable config to the peer
enva lan sync <peer-id> --scope config --push
```

Only portable keys are exchanged: `defaults.kdf`, `logging.level`, and
`apps.<name>.{description,app_path,override_system}`. `vault_path`, `web.*`,
`lan.*`, project `.enva.yaml`, passwords, and identity keys stay local. Applying
config rewrites the global config in normalized YAML and backs up the previous
file as `config.yaml.bak.<unix-time>`; comments are not preserved.

## Web UI

The **LAN** button in the toolbar lists paired and nearby devices, starts a
pairing code (`XXXX-XXXX`), accepts a code, previews/merges vault changes, and previews/applies
or pushes portable config. The UI still talks only to the loopback Web server;
the peer protocol runs on the separate LAN port.

## Troubleshooting

- **No nearby devices**: allow multicast (mDNS/Bonjour) in the firewall, ensure
  both devices are on the same VLAN, or use `enva lan accept host:port --code`.
- **Port already in use**: change `lan.port` on one device.
- **Peer identity changed**: run `enva lan unpair <peer-id>` and pair again.
- **Vault password mismatch**: vault sync requires the same password on both
  devices; config sync does not.
- **Pairing expired**: codes last two minutes; run `enva lan pair` again.

## Threat model

LAN sync assumes a trusted local network but still authenticates peers:
pairing proves possession of the one-time code, the Noise handshake
authenticates both static keys, and subsequent connections pin the paired key.
It does not protect against a compromised paired device or a malicious user who
already has the pairing code and physical access. Do not port-forward the LAN
port to the internet.
