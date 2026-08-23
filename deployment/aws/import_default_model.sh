#!/usr/bin/env bash
#
# import_default_model.sh — import config/Qwen2.5-Coder-0.5B.json into the
# catalog via the repo's dashboard importer (dashboard/import_model_catalog.py).
#
# The importer imports the dashboard `app` module, so this must run from the
# dashboard directory with the dashboard Python dependencies installed (see
# dashboard/requirements.txt). The catalog is reached through the API gateway
# at $HORSERUN_APIGW_ADDR using $HORSERUN_ADMIN_APIKEY for admin auth.
#
# Usage (from the repo root on the host, after the stack is up):
#   ./deployment/aws/import_default_model.sh
#
set -euo pipefail

log() { printf '\033[1;34m[import]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[import][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$REPO_ROOT"

DEFAULT_SPEC="config/Qwen2.5-Coder-0.5B.json"
SPEC_PATH="${1:-$DEFAULT_SPEC}"

[ -f "$SPEC_PATH" ] || die "model spec not found: $SPEC_PATH"

# Env for the importer to reach the gateway (falls back to same defaults as app.py).
export HORSERUN_APIGW_ADDR="${HORSERUN_APIGW_ADDR:-http://localhost:4000}"
export HORSERUN_ADMIN_APIKEY="${HORSERUN_ADMIN_APIKEY:-}"
# app.py connects to the secret DB for catalog writes. Its built-in default uses
# password 123456, but the secret_db container is initialized with
# $SECRET_DB_PASSWORD (sourced from secrets.env by deploy.sh). Pass the real
# value so the importer authenticates against the running secret_db.
export SECRDB_ADDR="${SECRDB_ADDR:-postgresql://secret:${SECRET_DB_PASSWORD:-123456}@localhost:5431/secretdb}"

log "Using API gateway: ${HORSERUN_APIGW_ADDR}"
log "Importing: ${SPEC_PATH}"

# Prefer the dashboard venv created by bootstrap-host.sh (has requirements.txt).
if [ -x /opt/horserun/venv/bin/python3 ]; then
    PYTHON=/opt/horserun/venv/bin/python3
else
    PYTHON=python3
fi
log "Using Python: ${PYTHON}"

# Run from the dashboard dir so `import app` resolves, with the config path
# resolved back to the repo root.
"$PYTHON" dashboard/import_model_catalog.py \
    --create-only \
    "$REPO_ROOT/$SPEC_PATH"

log "Import complete."
