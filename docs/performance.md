# Performance

This page records how Enva is measured and the baseline/final numbers from the
refactor benchmark run. All values below are recorded measurements, not
estimates or projections.

## What changed and why it should matter

Two structural changes drive performance:

1. **Web requests no longer derive the vault key.** Before the session cache,
   every authenticated request re-ran Argon2id against the vault password
   (memory-hard by design, hundreds of milliseconds at the default
   64 MiB / t=3 / p=4 parameters) and re-read the vault file. After the change,
   one login performs the derivation and loads the store; subsequent requests
   reuse the cached store. Request latency is therefore expected to drop from
   KDF-dominated to JSON/handler-dominated, and login latency should stay
   roughly unchanged. The cache reloads on file mtime/size changes, so external
   edits add one reload to the next request.
2. **In-memory indexing replaced repeated scans.** `VaultStore` now builds an
   id → alias index once per load/save and uses it for `list`, app-binding
   lookup, and ordered app secret resolution. Listing a vault with `S` secrets
   and `A` apps previously scanned all secrets per app (O(S×A)); resolving
   `R` app references previously scanned the secret map per reference
   (O(R×S)). Both are now hash lookups after one index build (O(S) build +
   O(A+R) lookups). The same change removes repeated alias↔id conversion during
   export/merge.

Correctness constraints are unchanged: AES-256-GCM per value, Argon2id KDF on
load (CLI) or login (web), HMAC-SHA256 over the canonical input on save/load.

## Methodology

### Vault and crypto microbenchmarks (criterion)

```bash
cargo bench --workspace                 # enva-core crypto_bench + enva vault_bench
cargo bench -p enva-core --bench crypto_bench
cargo bench -p enva --bench vault_bench
```

`crates/enva-core/benches/crypto_bench.rs` covers:

- Argon2id key derivation at the default parameters (64 MiB, t=3, p=4) and at
  reduced test parameters, so KDF cost can be compared independently of vault
  size.
- AES-256-GCM value encryption/decryption (random nonce per operation).
- HMAC-SHA256 compute and constant-time verify over fixed-size inputs.

`crates/enva/benches/vault_bench.rs` covers store-level operations built around
a 1,000-secret / 100-app dataset (with smaller fixtures where noted):

- vault load with fast test KDF and with the default KDF (JSON parse + key
  derivation + HMAC verification),
- `list` (all secrets and filtered by app),
- `get_app_secret_bindings` (indexed id -> alias resolution),
- `list_all_metadata` (100-app binding snapshot),
- `clone_selected` (selected-scope export subset),
- `export_bytes` (`migrate_in_place` + canonical HMAC + JSON serialization),
- `merge_from` for a 50 + 50 secret merge.

The repo also keeps `scripts/bench-http.sh` for request-latency evidence (below).

Report criterion's median estimate; keep the same machine, toolchain
(`rust-toolchain.toml`), and `--release` profile for baseline and final runs.
Record `rustc -vV` and CPU model alongside results.

### Web request latency

Use the checked-in probe to get comparable request-path numbers:

```bash
cargo build --release
scripts/bench-http.sh                 # target/release/enva, random high port
scripts/bench-http.sh <binary> <port> # explicit binary/port
ENVA_BENCH_REQUESTS=100 scripts/bench-http.sh
```

`scripts/bench-http.sh` creates a throwaway vault in a temp directory with a
small dataset, runs `enva serve` bound to loopback, logs in once through
`POST /api/auth/login` to get a Bearer token, then issues N sequential
`GET /api/secrets` requests (default N=30) and reports p50/p95/mean in
milliseconds plus a machine-readable `p50_ms=… p95_ms=… mean_ms=…` line. It
needs `curl` and `python3`; the temp vault and server are cleaned up on exit.

For the broader request mix, extend the same pattern manually against the same
server/session and record p50/p95 for each scenario:

- `GET /api/secrets`
- `GET /api/secrets/{alias}` (metadata only) and `?reveal=true`
- `POST /api/secrets/export` with `{"scope":"all","format":"env"}`
- `POST /api/secrets/export` with a 10-alias selection
- `POST /api/auth/login` (KDF cost; report separately, outside the request path)

Warm up before measuring, keep the server bound to loopback, and discard the
first request after login if it triggers a cache reload. The intent is to
compare the pre-refactor per-request path (KDF + load on every request) with the
cached-session path, not to measure network throughput.

### Reporting rules

- Median (criterion) and p50/p95 (latency loop) are the headline numbers.
- Always include the parameters that affect the result: vault size, KDF
  parameters, request count/concurrency, and machine/toolchain.
- Do not mix release-profile and debug-profile measurements.
- Keep raw criterion output and the latency log as artifacts (the weekly
  Benchmarks workflow archives criterion output).

## Baseline vs final

Measured on 2026-12-10 on the same machine and toolchain:

- CPU: Apple M5, macOS 27.2.1, arm64
- `rustc 1.98.0 (88d9e12ae 2026-08-18)` (pinned by `rust-toolchain.toml`)
- Baseline: commit `733f27e`, release profile `opt-level = "s"`, `lto = true`
- Final: this refactor, release profile `opt-level = 3`, `lto = "fat"`

The release-profile change is part of the shipped optimization, so crypto and
request comparisons include it. Baseline/final binaries were built from a clean
worktree with `cargo build --release -p enva`; request benchmarks used
`scripts/bench-http.sh` (30 sequential requests) and the request-mix probe
described above (20 sequential requests, 12-secret vault).

### Crypto primitives

Criterion medians. Baseline/final both ran with `--sample-size 20`.

| Benchmark | Parameters | Baseline | Final | Change |
|-----------|------------|----------|-------|--------|
| Argon2id derive | 1 MiB, t=1, p=1 | 702.36 µs | 256.24 µs | -63.5% |
| AES-256-GCM encrypt | 32-byte value | 951.65 ns | 328.85 ns | -65.4% |
| AES-256-GCM decrypt | 32-byte value | 454.43 ns | 291.29 ns | -35.9% |
| HMAC-SHA256 compute | fixed ~60-byte input | 142.54 ns | 93.55 ns | -34.4% |
| HMAC-SHA256 verify | same ~60-byte input | 141.86 ns | 83.04 ns | -41.5% |
| Salt generation | 32 random bytes | 41.50 ns | 23.61 ns | -43.1% |

The HKDF-based `SecretsCrypto` engine from the old `enva-core` was unused by the
product and has been removed, so its benchmarks no longer exist.

### Vault operations

The previous tree had no store-level benchmarks; these are final-build medians
for the 1,000-secret / 100-app fixture in `crates/enva/benches/vault_bench.rs`
(fast test KDF unless noted; medians vary by roughly ±10% between runs on the
same machine). They are the numbers future changes should be compared against.

| Benchmark | Dataset | Final |
|-----------|---------|-------|
| `vault_load_fast_kdf` | 1,000 secrets / 100 apps | 3.79 ms |
| `vault_load_default_kdf` | 1,000 secrets / 100 apps | 59.30 ms |
| `vault_list_all_1000` | 1,000 secrets | 0.74 ms |
| `vault_list_app_1000` | one app filter | 0.55 ms |
| `vault_get_app_secret_bindings_1000` | 1,000 bindings | 0.32 ms |
| `vault_list_all_metadata_100_apps` | 100 apps | 1.03 ms |
| `vault_clone_selected_small` | small selection | 0.18 ms |
| `vault_export_bytes_1000` | 1,000 secrets | 1.38 ms |
| `vault_merge_small_50_plus_50` | 50 + 50 secrets | 2.22 ms |

The indexing work is visible at the store level: the first refactored build
still rebuilt the id→alias index per app in `list_all_metadata` and spent
18.55 ms on the 100-app fixture; building the index and app-usage map once per
call brought that to ~1.1–1.3 ms. `list`/binding lookups no longer scale with
vault size × app count.

### CI benchmark evidence (not a baseline)

A manually dispatched `Benchmarks` workflow ran on GitHub Actions on
2026-12-15 (run `49470719806`, rustc 1.98.0, `x86_64-unknown-linux-gnu`). These
numbers are for regression monitoring on that runner only and are not directly
comparable to the Apple M5 baseline above.

| Benchmark | CI median |
|-----------|-----------|
| `vault_load_fast_kdf` | 3.76 ms |
| `vault_list_all_1000` | 0.94 ms |
| `vault_list_app_1000` | 0.62 ms |
| `vault_get_app_secret_bindings_1000` | 0.31 ms |
| `vault_list_all_metadata_100_apps` | 1.48 ms |
| `vault_export_bytes_1000` | 1.48 ms |
| `vault_merge_small_50_plus_50` | 2.23 ms |
| `hmac_sha256_compute` | 204 ns |
| `vault_decrypt_value` | 312 ns |
| `vault_gen_salt` | 15 ns |

The raw criterion output and environment file are retained as the workflow
artifact for 14 days.


### Web request latency

Sequential loopback requests through `enva serve`, using the default KDF vault
created by the probe. Baseline `/api/secrets` re-ran Argon2id and re-read the
vault per request; final reuses the login session cache.

| Scenario | Baseline p50 / p95 | Final p50 / p95 | Change (p50) |
|----------|--------------------|-----------------|--------------|
| `GET /api/secrets` (30 req) | 78.92 / 81.69 ms | 0.22–0.29 / 0.29–0.36 ms | -99.6–99.7% (~270–359x) |
| `GET /api/secrets/{alias}?reveal=true` (20 req) | 78.99 / 83.99 ms | 0.26 / 0.30 ms | -99.7% |
| `POST /api/secrets/export` scope=all env (20 req) | endpoint absent (404, not comparable) | 0.27 / 0.30 ms | n/a |
| `POST /api/secrets/export` 5-alias selection (20 req) | endpoint absent (404, not comparable) | 0.27 / 0.30 ms | n/a |
| `POST /api/auth/login` (10 req, KDF cost) | 79.09 / 79.33 ms | 60.86 / 61.40 ms | -23.1% |

The login row is the expected cost of one Argon2id derivation at the default
64 MiB / t=3 / p=4 parameters (plus HMAC verification, JSON file read, and HTTP
overhead); it is not removed by the cache. The request rows are the cost after
login and no longer include a KDF. The baseline export endpoint did not exist,
so its 404 latency is not a meaningful comparison; the final rows document the
new single-request export path that replaced the per-secret `?reveal=true` loop.

### Binary size

| Build | Stripped release binary |
|-------|-------------------------|
| Baseline (`opt-level = "s"`) | 8,861,216 bytes |
| Final (`opt-level = 3`) | 7,209,840 bytes |
| v2.1 optimization pass | 6,414,976 bytes |

The binary is ~28% smaller than the baseline because the unused HKDF engine,
`jsonwebtoken`/RSA/ECDSA stack, `chrono`, and the libssh2/OpenSSL SSH backend
were removed. The v2.1 pass removed the tracing `env-filter` machinery,
`secrecy`, and `mime_guess`, replaced `reqwest` with the smaller blocking
`ureq` client for self-update, and dropped unused SSH compression support.

### v2.1 optimization pass

Measured on the same host. Startup is dominated by process startup and stayed
within run-to-run noise (~2.2–2.5 ms), so it is not claimed as a speedup.

| Metric | Before | After | Change |
|--------|--------|-------|--------|
| Stripped binary | 7,226,368 bytes | 6,414,976 bytes | -11.2% |
| Peak RSS (`--version`) | 2.80 MiB | 2.70 MiB | -3.6% |
| `vault_list_all_metadata_100_apps` | 1.13 ms | 1.03 ms | -9% |
| HTTP `GET /api/secrets` p50 | 0.25–0.29 ms | 0.22 ms | ~15% |

The metadata improvement comes from borrowing secret ids/aliases in the
reference index and pre-sizing the binding vector instead of cloning every
identifier on each metadata snapshot.

Vault load/export/merge benchmarks remain within their normal ±10%
run-to-run range.

The v2.1.3 pass removed unused axum default features, `tower-http`'s `fs`
feature, the `rust-embed` axum responder feature, and tracing-subscriber's
log-bridge/default features; the stripped binary dropped a further 198,928
bytes (-3.1%) with no logging behavior change.

v2.2.0 adds mDNS discovery (`mdns-sd`) and the Noise protocol (`snow`) for LAN
peer sync. The stripped binary grows from 6,199,536 to 7,143,472 bytes
(+943,936 bytes, +15.2%); the feature is default-off at runtime. Two isolated
local instances were paired through the LAN listener, a vault was synced and
pushed back, and portable config was pulled; the Web UI LAN panel was exercised
in a browser at the same time.

### Reproduction notes

- Run criterion from a quiet machine; `cargo bench` output is archived by the
  weekly Benchmarks workflow.
- Keep the vault dataset and KDF parameters identical when comparing store
  operations.
- For request latency, use loopback, one session, sequential requests, and the
  same request count. Do not compare a 404 path against a real endpoint.
- Baseline numbers can be reproduced with
  `git worktree add /tmp/enva-baseline 733f27e` and the same benchmark scripts.
