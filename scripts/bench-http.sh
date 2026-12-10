#!/usr/bin/env bash
# Measure Enva web API latency for performance evidence.
#
# Usage:
#   scripts/bench-http.sh [binary] [port]
#
# Defaults: binary = target/release/enva (falls back to target/debug/enva),
# port = a random high port. Creates a throwaway vault in a temp directory,
# sets a few secrets, starts `enva serve`, logs in through /api/auth/login, then
# issues N=30 sequential GET /api/secrets requests with a Bearer token.
#
# Prints p50/p95/mean in milliseconds plus a machine-readable marker line:
#   p50_ms=... p95_ms=... mean_ms=...
#
# Requires curl and python3. The temp vault and server are removed on exit.

set -euo pipefail

REQUESTS="${ENVA_BENCH_REQUESTS:-30}"
PASSWORD="enva-bench-password"
binary="${1:-}"
port="${2:-}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ -z "$binary" ]]; then
  for candidate in "$root/target/release/enva" "$root/target/debug/enva"; do
    if [[ -x "$candidate" ]]; then
      binary="$candidate"
      break
    fi
  done
fi

if [[ -z "$binary" ]]; then
  echo "usage: $0 [binary] [port]" >&2
  echo "error: no binary given and no built enva binary found under target/." >&2
  exit 2
fi
if [[ ! -f "$binary" ]]; then
  echo "error: binary not found: $binary" >&2
  exit 1
fi
if [[ ! -x "$binary" ]]; then
  chmod +x "$binary"
fi
binary="$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")"

if ! command -v curl >/dev/null 2>&1; then
  echo "error: curl is required for the HTTP benchmark" >&2
  exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
  echo "error: python3 is required for the latency statistics" >&2
  exit 1
fi

if [[ -z "$port" ]]; then
  port=$((20000 + (RANDOM % 20000)))
fi
if [[ ! "$port" =~ ^[0-9]+$ ]] || ((port < 1 || port > 65535)); then
  echo "error: invalid port: $port" >&2
  exit 2
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/enva-bench.XXXXXX")"
server_pid=""
cleanup() {
  if [[ -n "$server_pid" ]] && kill -0 "$server_pid" 2>/dev/null; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT INT TERM

vault="$tmp/bench.vault.json"
base_url="http://127.0.0.1:$port"

echo "==> creating temp vault"
printf '%s\n' "$PASSWORD" \
  | "$binary" vault init --vault "$vault" --password-stdin
for index in 1 2 3 4 5; do
  printf '%s\n' "$PASSWORD" \
    | "$binary" vault set "bench-secret-$index" \
        -k "BENCH_KEY_$index" -V "bench-value-$index" \
        --vault "$vault" --password-stdin
done

echo "==> starting enva serve on port $port"
"$binary" serve --host 127.0.0.1 --port "$port" --no-open --vault "$vault" \
  >"$tmp/serve.log" 2>&1 &
server_pid=$!

status=""
for _ in $(seq 1 60); do
  if ! kill -0 "$server_pid" 2>/dev/null; then
    break
  fi
  status="$(curl -fsS -o /dev/null -w '%{http_code}' "$base_url/" 2>/dev/null || true)"
  if [[ "$status" == "200" ]]; then
    break
  fi
  sleep 0.25
done
if [[ "$status" != "200" ]]; then
  echo "error: web UI did not answer HTTP 200 (last status: ${status:-none})" >&2
  sed 's/^/  /' "$tmp/serve.log" >&2 || true
  exit 1
fi

echo "==> logging in via /api/auth/login"
printf '{"password":"%s"}' "$PASSWORD" >"$tmp/login.json"
login_response="$(curl -fsS -X POST \
  -H 'content-type: application/json' \
  --data @"$tmp/login.json" \
  "$base_url/api/auth/login")"
token="$(printf '%s' "$login_response" \
  | python3 -c 'import json, sys; print(json.load(sys.stdin)["token"])')"
if [[ -z "$token" ]]; then
  echo "error: login response did not contain a token" >&2
  exit 1
fi

echo "==> warming up"
curl -fsS -o /dev/null -H "Authorization: Bearer $token" "$base_url/api/secrets"

echo "==> measuring $REQUESTS sequential GET /api/secrets"
timings="$tmp/timings.txt"
: >"$timings"
for _ in $(seq 1 "$REQUESTS"); do
  curl -fsS -o /dev/null -w '%{time_total}\n' \
    -H "Authorization: Bearer $token" \
    "$base_url/api/secrets" >>"$timings"
done

python3 - "$timings" "$REQUESTS" <<'PY'
import math
import pathlib
import sys

timings_path = pathlib.Path(sys.argv[1])
expected = int(sys.argv[2])
raw = [line.strip() for line in timings_path.read_text().splitlines() if line.strip()]
if len(raw) != expected:
    raise SystemExit(f"expected {expected} samples, got {len(raw)}")
milliseconds = sorted(float(value) * 1000.0 for value in raw)

def percentile(samples, fraction):
    if not samples:
        return 0.0
    position = (len(samples) - 1) * fraction
    lower = math.floor(position)
    upper = math.ceil(position)
    if lower == upper:
        return samples[lower]
    return samples[lower] * (upper - position) + samples[upper] * (position - lower)

p50 = percentile(milliseconds, 0.50)
p95 = percentile(milliseconds, 0.95)
mean = sum(milliseconds) / len(milliseconds)

print(f"requests={len(milliseconds)} (sequential GET /api/secrets)")
print(f"p50  = {p50:.2f} ms")
print(f"p95  = {p95:.2f} ms")
print(f"mean = {mean:.2f} ms")
print(f"p50_ms={p50:.3f} p95_ms={p95:.3f} mean_ms={mean:.3f}")
PY
