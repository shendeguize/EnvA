#!/usr/bin/env bash
# Single-quoted vault values/checks are intentional: they must not expand.
# The `cmd && pass || fail` idiom is also intentional; responses are tiny and
# `pass` never fails, so SC2015/SC2337 do not indicate a real race here.
# shellcheck disable=SC2016,SC2015,SC2337
# End-to-end verification for the Enva CLI and embedded web API.
#
# Usage:
#   scripts/e2e.sh [binary] [port]
#
# Defaults: binary = target/release/enva (fallback target/debug/enva), random
# high port. Requires curl and python3. Creates a throwaway vault/config in a
# temp directory and cleans up on exit.
#
# Optional SSH transport check (exercises the real russh/SFTP path):
#   E2E_SSH_SPEC=user@host:/path/to/vault.json \
#   E2E_SSH_PORT=2222 E2E_SSH_PASSWORD=... scripts/e2e.sh
#
# Exit code is 0 only when every check passes.

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${1:-}"
PORT="${2:-}"

if [[ -z "$BIN" ]]; then
  for candidate in "$ROOT/target/release/enva" "$ROOT/target/debug/enva"; do
    if [[ -x "$candidate" ]]; then
      BIN="$candidate"
      break
    fi
  done
fi
if [[ -z "$BIN" || ! -f "$BIN" ]]; then
  echo "usage: $0 [binary] [port]" >&2
  echo "error: enva binary not found" >&2
  exit 2
fi
if [[ ! -x "$BIN" ]]; then chmod +x "$BIN"; fi
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"

command -v curl >/dev/null || { echo "error: curl is required" >&2; exit 2; }
command -v python3 >/dev/null || { echo "error: python3 is required" >&2; exit 2; }

# Every request is bounded so a stuck server cannot hang the suite.
curl() { command curl --max-time 15 --connect-timeout 3 "$@"; }

if [[ -z "$PORT" ]]; then PORT=$((20000 + (RANDOM % 20000))); fi
if [[ ! "$PORT" =~ ^[0-9]+$ ]] || ((PORT < 1 || PORT > 65535)); then
  echo "error: invalid port: $PORT" >&2
  exit 2
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/enva-e2e.XXXXXX")"
SERVER_PID=""
PASS=0
FAIL=0
FAILED_NAMES=()

cleanup() {
  if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

pass() { PASS=$((PASS + 1)); printf '  ok   %s\n' "$1"; }
fail() { FAIL=$((FAIL + 1)); FAILED_NAMES+=("$1"); printf '  FAIL %s\n' "$1"; }
check() { # name, condition
  if eval "$2"; then pass "$1"; else fail "$1"; fi
}
eq() { # name, expected, actual
  if [[ "$2" == "$3" ]]; then pass "$1"; else fail "$1 (expected '$2', got '$3')"; fi
}
contains() { # name, haystack, needle
  if [[ "$2" == *"$3"* ]]; then pass "$1"; else fail "$1 (missing '$3')"; fi
}

CFG="$TMP/config.yaml"
cat >"$CFG" <<'YAML'
defaults:
  kdf:
    memory_cost: 8192
    time_cost: 1
    parallelism: 1
YAML
PW="e2e-password-123"
VP="$TMP/e2e.vault.json"
VP2="$TMP/e2e-second.vault.json"
BASE="http://127.0.0.1:$PORT"

enva() { "$BIN" --config "$CFG" "$@"; }
enva_pw() { printf '%s\n' "$PW" | "$BIN" --config "$CFG" --password-stdin "$@"; }

echo "==> CLI"
contains "version" "$("$BIN" --version)" "enva"
contains "help" "$("$BIN" --help 2>&1)" "vault"
enva_pw vault init --vault "$VP" >/dev/null
check "vault init" '[[ -f "$VP" ]]'
enva_pw --vault "$VP" vault set db-url -k DB_URL -V "postgres://user:pass@db:5432/app" -d "primary db" -t "db,prod" >/dev/null
enva_pw --vault "$VP" vault set greeting -k GREETING -V "你好，世界 🔑" >/dev/null
enva_pw --vault "$VP" vault set db-host -k DB_HOST -V "localhost" >/dev/null
enva_pw --vault "$VP" vault set chain -k CHAIN -V 'postgres://${DB_HOST}:5432/db' >/dev/null
enva_pw --vault "$VP" vault set escaped -k ESCAPED -V 'cost is \$5' >/dev/null
eq "vault get unicode" "你好，世界 🔑" "$(enva_pw --vault "$VP" vault get greeting)"
contains "vault list" "$(enva_pw --vault "$VP" vault list)" "db-url"
enva_pw --vault "$VP" vault edit db-url --value "postgres://new:5432/app" >/dev/null
eq "vault edit value" "postgres://new:5432/app" "$(enva_pw --vault "$VP" vault get db-url)"
enva_pw --vault "$VP" vault assign db-host --app demo >/dev/null
enva_pw --vault "$VP" vault assign greeting --app demo >/dev/null
enva_pw --vault "$VP" vault assign chain --app demo >/dev/null
enva_pw --vault "$VP" vault assign escaped --app demo >/dev/null
enva_pw --vault "$VP" vault assign db-url --app demo --as DATABASE_URL >/dev/null
ENV_OUT="$(enva_pw --vault "$VP" vault export --app demo --format env)"
contains "export env override" "$ENV_OUT" "export DATABASE_URL=postgres://new:5432/app"
contains "export interpolation" "$ENV_OUT" "export CHAIN=postgres://localhost:5432/db"
contains "export escaped dollar" "$ENV_OUT" 'export ESCAPED=cost is $5'
enva_pw --vault "$VP" vault export --app demo --format env --output "$TMP/export-file.env" >/dev/null 2>&1
check "export output file" 'grep -q "export DATABASE_URL=postgres://new:5432/app" "$TMP/export-file.env"'
JSON_OUT="$(enva_pw --vault "$VP" vault export --app demo --format json)"
echo "$JSON_OUT" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["DATABASE_URL"].startswith("postgres://")' && pass "export json" || fail "export json"
enva_pw --vault "$VP" vault export --format enva-json >"$TMP/bundle.json"
enva_pw vault init --vault "$VP2" >/dev/null
enva_pw --vault "$VP2" vault import --from "$TMP/bundle.json" >/dev/null
check "bundle import secret" 'enva_pw --vault "$VP2" vault get greeting >/dev/null'
enva_pw --vault "$VP" vault export --app demo --format yaml >"$TMP/bundle.yaml"
enva_pw --vault "$VP2" vault import --from "$TMP/bundle.yaml" --format yaml >/dev/null
check "yaml import" 'enva_pw --vault "$VP2" vault get db-host >/dev/null'
printf 'IMPORTED_ONE=one\nIMPORTED_TWO="two words"\n' >"$TMP/import.env"
enva_pw --vault "$VP" vault import --from "$TMP/import.env" --app imported >/dev/null
contains "import env app" "$(enva_pw --vault "$VP" vault list --app imported)" "imported-one"
enva_pw --vault "$VP" vault unassign db-url --app demo >/dev/null
check "unassign" '! enva_pw --vault "$VP" vault export --app demo --format env | grep -q DATABASE_URL'
enva_pw --vault "$VP" vault delete greeting --yes >/dev/null
check "delete" '! enva_pw --vault "$VP" vault get greeting >/dev/null 2>&1'
eq "self-test" "All checks passed." "$("$BIN" vault self-test 2>/dev/null | tail -1)"
contains "update help" "$("$BIN" update --help 2>&1)" "--force"
contains "dry run redacted" "$(enva_pw --vault "$VP" demo 2>&1)" "<redacted>"
eq "cmd injection" "localhost" "$(enva_pw --vault "$VP" --cmd 'printenv DB_HOST' demo)"
set +e
printf 'wrong-password\n' | "$BIN" --config "$CFG" --password-stdin --vault "$VP" vault list >/dev/null 2>&1
eq "wrong password exit 2" "2" "$?"
"$BIN" --config "$CFG" --password-stdin --vault "$VP" vault get missing-alias >/dev/null 2>&1 <<<"$PW"
eq "missing alias exit 3" "3" "$?"
set -e
check "config KDF applied" 'python3 -c "import json;d=json.load(open(\"$VP\"));assert d[\"_meta\"][\"kdf\"][\"memory_cost\"]==8192"'

echo "==> Web API"
"$BIN" --config "$CFG" serve --host 127.0.0.1 --port "$PORT" --no-open --vault "$VP" >"$TMP/serve.log" 2>&1 &
SERVER_PID=$!
STATUS=""
for _ in $(seq 1 80); do
  if ! kill -0 "$SERVER_PID" 2>/dev/null; then break; fi
  STATUS="$(curl -s -o /dev/null -w '%{http_code}' "$BASE/" 2>/dev/null || true)"
  [[ "$STATUS" == "200" ]] && break
  sleep 0.25
done
if [[ "$STATUS" != "200" ]]; then
  echo "error: web server did not become ready" >&2
  sed 's/^/  /' "$TMP/serve.log" >&2 || true
  exit 1
fi
pass "web index 200"
curl -fsS "$BASE/api/version" | grep -q '"version"' && pass "version endpoint" || fail "version endpoint"
contains "export download control" "$(curl -fsS "$BASE/")" "exportDownloadBtn"
curl -fsS "$BASE/icon.svg" -o /dev/null && pass "icon asset" || fail "icon asset"
CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST -H 'content-type: application/json' --data '{"password":"wrong"}' "$BASE/api/auth/login")"
eq "login wrong password 401" "401" "$CODE"
LOGIN="$(curl -fsS -X POST -H 'content-type: application/json' --data "{\"password\":\"$PW\"}" "$BASE/api/auth/login")"
TOKEN="$(printf '%s' "$LOGIN" | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')"
EXPIRES="$(printf '%s' "$LOGIN" | python3 -c 'import json,sys; print(json.load(sys.stdin)["expires_in"])')"
: "$EXPIRES"
check "login token + expiry" '[[ -n "$TOKEN" && "$EXPIRES" -gt 0 ]]'
AUTH="Authorization: Bearer $TOKEN"
curl -fsS -H "$AUTH" "$BASE/api/secrets" | grep -q 'db-url' && pass "list secrets" || fail "list secrets"
CODE="$(curl -s -o /dev/null -w '%{http_code}' -X PUT -H "$AUTH" -H 'content-type: application/json' --data '{"key":"WEB_KEY","value":"web-value","description":"from e2e","tags":["web"]}' "$BASE/api/secrets/web-secret")"
eq "create secret 201" "201" "$CODE"
curl -fsS -H "$AUTH" "$BASE/api/secrets/web-secret?reveal=true" | grep -q 'web-value' && pass "reveal secret" || fail "reveal secret"
curl -fsS -X PATCH -H "$AUTH" -H 'content-type: application/json' --data '{"description":"updated"}' "$BASE/api/secrets/web-secret" | grep -q '"updated_fields"' && pass "patch secret" || fail "patch secret"
EXPORT_ALL="$(curl -fsS -X POST -H "$AUTH" -H 'content-type: application/json' --data '{"scope":"all","format":"env"}' "$BASE/api/secrets/export")"
contains "export endpoint" "$EXPORT_ALL" "WEB_KEY=web-value"
EXPORT_SEL="$(curl -fsS -X POST -H "$AUTH" -H 'content-type: application/json' --data '{"scope":"all","aliases":["web-secret"],"format":"env"}' "$BASE/api/secrets/export")"
eq "export selection" "WEB_KEY=web-value" "$EXPORT_SEL"
printf 'MULTI_ONE=1\nMULTI_TWO=2\n' >"$TMP/multi.env"
curl -fsS -X POST -H "$AUTH" -F "file=@$TMP/multi.env" -F "app=webapp" "$BASE/api/secrets/import" | grep -q '"imported"' && pass "multipart import" || fail "multipart import"
curl -fsS -H "$AUTH" "$BASE/api/secrets?app=webapp" | grep -q 'multi-one' && pass "imported binding" || fail "imported binding"
CODE="$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "$AUTH" -H 'content-type: application/json' --data '{"name":"e2e-app","description":"web app"}' "$BASE/api/apps")"
eq "create app 201" "201" "$CODE"
curl -fsS -X PUT -H "$AUTH" -H 'content-type: application/json' --data '{"secrets":["web-secret"],"overrides":{"web-secret":"OVERRIDDEN_KEY"}}' "$BASE/api/apps/e2e-app/secrets" | grep -q '"updated"' && pass "assign app secrets" || fail "assign app secrets"
curl -fsS -H "$AUTH" "$BASE/api/apps/e2e-app/secrets" | grep -q 'OVERRIDDEN_KEY' && pass "binding override" || fail "binding override"
curl -fsS -X PUT -H "$AUTH" -H 'content-type: application/json' --data '{"secrets":["web-secret"]}' "$BASE/api/apps/e2e-app/secrets/order" | grep -q 'reordered' && pass "reorder bindings" || fail "reorder bindings"
curl -fsS -X DELETE -H "$AUTH" "$BASE/api/apps/e2e-app/secrets/web-secret" | grep -q 'unassigned' && pass "unassign binding" || fail "unassign binding"
SETTINGS="$(curl -fsS -X PUT -H "$AUTH" -H 'content-type: application/json' --data "{\"vault_path\":\"$VP2\"}" "$BASE/api/session/settings")"
printf '%s' "$SETTINGS" | grep -q '"relogin_required":true' && pass "vault path relogin" || fail "vault path relogin"
CODE="$(curl -s -o /dev/null -w '%{http_code}' -H "$AUTH" "$BASE/api/secrets")"
eq "old token rejected 401" "401" "$CODE"
curl -fsS -H "$AUTH" -X POST "$BASE/api/auth/logout" >/dev/null 2>&1 || true
# Re-login on the original vault and exercise logout + concurrent writes.
curl -fsS -X PUT -H 'content-type: application/json' --data "{\"vault_path\":\"$VP\"}" -H "$AUTH" "$BASE/api/session/settings" >/dev/null 2>&1 || true
TOKEN="$(curl -fsS -X POST -H 'content-type: application/json' --data "{\"password\":\"$PW\",\"vault_path\":\"$VP\"}" "$BASE/api/auth/login" | python3 -c 'import json,sys; print(json.load(sys.stdin)["token"])')"
AUTH="Authorization: Bearer $TOKEN"
WRITE_PIDS=()
for i in $(seq 1 8); do
  curl -fsS -X PUT -H "$AUTH" -H 'content-type: application/json' --data "{\"key\":\"CONCURRENT_$i\",\"value\":\"v$i\"}" "$BASE/api/secrets/concurrent-$i" >/dev/null &
  WRITE_PIDS+=($!)
done
for pid in "${WRITE_PIDS[@]}"; do wait "$pid"; done
COUNT="$(curl -fsS -H "$AUTH" "$BASE/api/secrets" | python3 -c 'import json,sys; print(len([s for s in json.load(sys.stdin) if s["alias"].startswith("concurrent-")]))')"
eq "concurrent writes" "8" "$COUNT"
check "vault valid after concurrency" 'enva_pw --vault "$VP" vault list >/dev/null'
curl -fsS -X POST -H "$AUTH" "$BASE/api/auth/logout" >/dev/null
CODE="$(curl -s -o /dev/null -w '%{http_code}' -H "$AUTH" "$BASE/api/secrets")"
eq "logout invalidates session 401" "401" "$CODE"
ORIGIN_HEADER="$(curl -s -D - -o /dev/null -H 'Origin: http://localhost:1234' "$BASE/api/version" | tr -d '\r' | grep -i '^access-control-allow-origin' || true)"
EVIAL_HEADER="$(curl -s -D - -o /dev/null -H 'Origin: http://localhost.attacker.example' "$BASE/api/version" | tr -d '\r' | grep -i '^access-control-allow-origin' || true)"
: "$ORIGIN_HEADER" "$EVIAL_HEADER"
check "cors allows localhost" '[[ -n "$ORIGIN_HEADER" ]]'
check "cors rejects lookalike host" '[[ -z "$EVIAL_HEADER" ]]'
kill -TERM "$SERVER_PID" 2>/dev/null || true
for _ in $(seq 1 40); do kill -0 "$SERVER_PID" 2>/dev/null || break; sleep 0.1; done
if kill -0 "$SERVER_PID" 2>/dev/null; then fail "graceful shutdown"; kill -9 "$SERVER_PID" 2>/dev/null || true; else pass "graceful shutdown"; fi
SERVER_PID=""

echo "==> SSH transport"
if [[ -n "${E2E_SSH_SPEC:-}" ]]; then
  SSH_PORT="${E2E_SSH_PORT:-22}"
  REMOTE_SPEC="$E2E_SSH_SPEC"
  SSH_ARGS=(--ssh-port "$SSH_PORT")
  if [[ -n "${E2E_SSH_PASSWORD:-}" ]]; then SSH_ARGS+=(--ssh-password "$E2E_SSH_PASSWORD"); fi
  if [[ -n "${E2E_SSH_KEY:-}" ]]; then SSH_ARGS+=(--ssh-key "$E2E_SSH_KEY"); fi
  if enva_pw --vault "$VP" vault deploy --to "$REMOTE_SPEC" --overwrite "${SSH_ARGS[@]}" >/dev/null 2>"$TMP/ssh-deploy.log"; then
    pass "ssh deploy"
  else
    fail "ssh deploy"; sed 's/^/    /' "$TMP/ssh-deploy.log" >&2
  fi
  SYNC_VP="$TMP/ssh-sync.vault.json"
  if enva_pw --vault "$SYNC_VP" vault sync-from --from "$REMOTE_SPEC" "${SSH_ARGS[@]}" >/dev/null 2>"$TMP/ssh-sync.log"; then
    pass "ssh sync-from"
    eq "ssh synced value" "localhost" "$(enva_pw --vault "$SYNC_VP" vault get db-host)"
  else
    fail "ssh sync-from"; sed 's/^/    /' "$TMP/ssh-sync.log" >&2
  fi
else
  echo "  skip SSH transport (set E2E_SSH_SPEC/E2E_SSH_PORT and password or key to enable)"
fi

echo
echo "E2E result: passed=$PASS failed=$FAIL"
if ((FAIL > 0)); then
  printf 'Failed checks:\n'
  printf '  - %s\n' "${FAILED_NAMES[@]}"
  exit 1
fi
echo "All E2E checks passed."
