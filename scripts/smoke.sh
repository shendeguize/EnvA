#!/usr/bin/env bash
# Product smoke test for a built Enva binary on POSIX hosts (Linux/macOS).
#
# Usage:
#   scripts/smoke.sh <path-to-enva-binary>
#
# Exercises the shipped binary surfaces only: version, vault self-test, a
# throwaway vault (init/set/get/assign/export) in a temp directory, and the
# embedded web UI answering HTTP 200 when curl is available. The vault lives in
# a temporary directory and is removed on exit; no user vault is touched.

set -euo pipefail

binary="${1:-}"
if [[ -z "$binary" ]]; then
  echo "usage: $0 <path-to-enva-binary>" >&2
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

tmp="$(mktemp -d "${TMPDIR:-/tmp}/enva-smoke.XXXXXX")"
server_pid=""
cleanup() {
  if [[ -n "$server_pid" ]] && kill -0 "$server_pid" 2>/dev/null; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT INT TERM

export ENVA_PASSWORD="enva-smoke-password"
vault="$tmp/smoke.vault.json"

echo "==> enva --version"
"$binary" --version

echo "==> enva completions bash"
"$binary" completions bash > /dev/null

echo "==> enva vault self-test"
"$binary" vault self-test

echo "==> vault init / set / get"
"$binary" vault init --vault "$vault"
"$binary" vault set smoke-alias -k SMOKE_KEY -V smoke-value --vault "$vault"
value="$("$binary" vault get smoke-alias --vault "$vault")"
case "$value" in
  *smoke-value*) ;;
  *)
    echo "error: vault get did not return the stored value: $value" >&2
    exit 1
    ;;
esac

echo "==> enva vault list --json"
list_json="$("$binary" vault list --json --vault "$vault")"
case "$list_json" in
  *'"alias": "smoke-alias"'*) ;;
  *)
    echo "error: vault list --json did not contain smoke-alias" >&2
    exit 1
    ;;
esac
case "$list_json" in
  *smoke-value*)
    echo "error: vault list --json leaked the secret value" >&2
    exit 1
    ;;
esac

echo "==> enva doctor --json"
doctor_json="$("$binary" doctor --json --vault "$vault")"
case "$doctor_json" in
  *'"vault_exists": true'*) ;;
  *)
    echo "error: doctor did not report the smoke vault as existing" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"web"'*) ;;
  *)
    echo "error: doctor JSON did not include web settings" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"vault_format": "2.1"'*) ;;
  *)
    echo "error: doctor JSON did not report vault format 2.1" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"vault_parseable": true'*) ;;
  *)
    echo "error: doctor JSON did not report a parseable vault" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"config_files":'*'"config_files_valid":'*) ;;
  *)
    echo "error: doctor JSON did not report effective config files" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"vault_readable": true'*'"vault_writable": true'*) ;;
  *)
    echo "error: doctor JSON did not report a readable/writable vault" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"vault_mode_secure": true'*) ;;
  *)
    echo "error: doctor JSON did not report an owner-only vault mode" >&2
    exit 1
    ;;
esac
case "$doctor_json" in
  *'"vault_size_bytes":'*) ;;
  *)
    echo "error: doctor JSON did not report vault size" >&2
    exit 1
    ;;
esac

echo "==> enva doctor --strict (missing vault)"
if "$binary" doctor --strict --json --vault "$tmp/missing-vault.json" >/dev/null 2>&1; then
  echo "error: doctor --strict succeeded for a missing vault" >&2
  exit 1
fi

echo "==> enva doctor --strict"
"$binary" doctor --strict --vault "$vault" > /dev/null

echo "==> vault assign"
"$binary" vault assign smoke-alias --app smoke-app --vault "$vault"

echo "==> vault export"
exported="$("$binary" vault export --vault "$vault" --format env)"
case "$exported" in
  *SMOKE_KEY*) ;;
  *)
    echo "error: vault export did not contain SMOKE_KEY" >&2
    exit 1
    ;;
esac

if command -v curl >/dev/null 2>&1; then
  port=$((20000 + (RANDOM % 20000)))
  echo "==> enva serve (port $port)"
  "$binary" serve --host 127.0.0.1 --port "$port" --no-open --vault "$vault" \
    >"$tmp/serve.log" 2>&1 &
  server_pid=$!

  status=""
  for _ in $(seq 1 40); do
    if ! kill -0 "$server_pid" 2>/dev/null; then
      break
    fi
    status="$(curl -fsS -o /dev/null -w '%{http_code}' \
      "http://127.0.0.1:$port/" 2>/dev/null || true)"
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

  headers="$(curl -fsSI "http://127.0.0.1:$port/")"
  case "$headers" in
    *[Oo]rigin-[Aa]gent-[Cc]luster:*'?1'*) ;;
    *)
      echo "error: Origin-Agent-Cluster header missing" >&2
      exit 1
      ;;
  esac
  case "$headers" in
    *[Xx]-[Pp]ermitted-[Cc]ross-[Dd]omain-[Pp]olicies:*none*) ;;
    *)
      echo "error: X-Permitted-Cross-Domain-Policies header missing" >&2
      exit 1
      ;;
  esac

  doctor_config="$tmp/doctor.yaml"
  printf 'web:\n  host: "127.0.0.1"\n  port: %s\n' "$port" > "$doctor_config"
  doctor_live="$("$binary" doctor --json --vault "$vault" --config "$doctor_config")"
  case "$doctor_live" in
    *'"reachable": true'*) ;;
    *)
      echo "error: doctor did not report the running server as reachable" >&2
      exit 1
      ;;
  esac

  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
  server_pid=""
  echo "web UI responded HTTP 200 with security headers"
else
  echo "curl not found; skipping web serve check"
fi

echo "Enva smoke test passed"
