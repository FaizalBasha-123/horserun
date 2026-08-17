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
log "Building images"
bash deployment/aws/build_images.sh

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

# ---- 4. Import default model ---------------------------------------------------
log "Importing default model spec"
bash deployment/aws/import_default_model.sh

log "Deploy complete."
