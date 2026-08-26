#!/usr/bin/env bash
#
# deploy.sh — end-to-end bring-up on a target host.
#
#   1. Sources secrets.env (if present) so overrides reach `make run`.
#   2. Builds the docker images (build_images.sh).
#   3. Brings up the stack (`make run`).
#   4. Waits for the API gateway healthcheck on :4000.
#   5. Imports the default model spec (import_default_model.sh).
#
# Usage (from the repo root on the host):
#   ./deployment/aws/deploy.sh
#
set -euo pipefail

log() { printf '\033[1;34m[deploy]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[deploy][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

HEALTH_URL="${HORSERUN_APIGW_ADDR:-http://localhost:4000}"
HEALTH_TIMEOUT_S="${HEALTH_TIMEOUT_S:-180}"

# ---- 0. Load secrets ---------------------------------------------------------
if [ -f secrets.env ]; then
    log "Sourcing secrets.env"
    set -a; # shellcheck disable=SC1091
    . ./secrets.env
    set +a
else
    log "No secrets.env found — using built-in defaults (dev/trusted-network only)"
fi

# ---- 1. Build images ----------------------------------------------------------
if [ "${SKIP_BUILD:-0}" = "1" ]; then
    log "SKIP_BUILD=1 — skipping local image build (images pulled/retagged by CI)"
else
    log "Building images"
    bash deployment/aws/build_images.sh
fi

# ---- 2. Bring up the stack ----------------------------------------------------
log "Bringing up the stack (make run)"
make run

# ---- 3. Healthcheck ------------------------------------------------------------
log "Waiting for API gateway at ${HEALTH_URL} (timeout ${HEALTH_TIMEOUT_S}s)"
elapsed=0
until curl -fsS "$HEALTH_URL" >/dev/null 2>&1; do
    if [ "$elapsed" -ge "$HEALTH_TIMEOUT_S" ]; then
        die "API gateway did not become healthy in ${HEALTH_TIMEOUT_S}s"
    fi
    sleep 5
    elapsed=$((elapsed + 5))
done
log "API gateway is healthy."

# ---- 3.5 Keycloak: allow login redirects to this host's IP -------------------
# The dashboard redirects the browser back to `http://<host>:1250` after Keycloak
# login, so `infer_client.redirectUris` must include the host the operator reaches
# the dashboard at. The realm file ships static origins; here we add the VM's
# detected public + private IPs so login works regardless of the launch-time IP.
log "Adding this host's IP to Keycloak infer_client redirects"
KC_BASE="http://localhost:1260/authn"
KC_REALM="horserun"
PUB_IP=""
PRIV_IP=""
# AWS instance metadata (IMDSv1); ignore failures -> just use private IP.
PUB_IP="$(curl -fsS --connect-timeout 2 http://169.254.169.254/latest/meta-data/public-ipv4 2>/dev/null || true)"
PRIV_IP="$(hostname -I 2>/dev/null | awk '{print $1}')"
HOSTS=""
for ip in "$PUB_IP" "$PRIV_IP" "localhost" "127.0.0.1"; do
    [ -n "$ip" ] || continue
    case "$HOSTS" in
        *"$ip"*) ;;
        *) HOSTS="${HOSTS:+$HOSTS }$ip" ;;
    esac
done
if [ -z "$HOSTS" ]; then
    log "WARNING: could not determine any host IP; skipping keycloak redirect update (login redirect may fail)"
else
    KC_ADMIN="${KEYCLOAK_ADMIN_PASSWORD:-admin}"
    # shellcheck disable=SC2016
    TOKEN="$(curl -fsS -X POST "$KC_BASE/realms/master/protocol/openid-connect/token" \
        -d "grant_type=password" -d "client_id=admin-cli" \
        -d "username=admin" -d "password=$KC_ADMIN" \
        | python3 -c 'import sys,json;print(json.load(sys.stdin).get("access_token",""))' 2>/dev/null || true)"
    if [ -n "$TOKEN" ]; then
        CID="$(curl -fsS -H "Authorization: Bearer $TOKEN" \
            "$KC_BASE/admin/realms/$KC_REALM/clients?clientId=infer_client" \
            | python3 -c 'import sys,json;d=json.load(sys.stdin);print(d[0]["id"] if d else "")' 2>/dev/null || true)"
        if [ -n "$CID" ]; then
            python3 - "$CID" "$HOSTS" "$TOKEN" "$KC_BASE" "$KC_REALM" <<'PY'
import json, subprocess, sys
cid, hosts = sys.argv[1], sys.argv[2].split()
token, base, realm = sys.argv[3], sys.argv[4], sys.argv[5]
client = json.loads(subprocess.check_output([
    "curl","-fsS","-H",f"Authorization: Bearer {token}",
    f"{base}/admin/realms/{realm}/clients/{cid}"]))
ports = ["1250", "4000"]
for h in hosts:
    for p in ports:
        u = f"http://{h}:{p}"
        if u + "/*" not in client.setdefault("redirectUris", []):
            client["redirectUris"].append(u + "/*")
        if u not in client.setdefault("webOrigins", []):
            client["webOrigins"].append(u)
subprocess.run(["curl","-fsS","-X","PUT","-H",f"Authorization: Bearer {token}",
    "-H","Content-Type: application/json",
    "-d",json.dumps(client),f"{base}/admin/realms/{realm}/clients/{cid}"], check=True)
print("updated redirectUris:", client["redirectUris"])
PY
        else
            log "WARNING: infer_client not found in realm; keycloak redirect update skipped"
        fi
    else
        log "WARNING: could not get keycloak admin token; login redirect may fail for non-localhost access"
    fi
fi

# ---- 4. Import default model ---------------------------------------------------
log "Importing default model spec"
bash deployment/aws/import_default_model.sh

log "Deploy complete."
