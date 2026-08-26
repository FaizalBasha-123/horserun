#!/usr/bin/env bash
#
# build-push-images.sh — build the four horserun images + the ctl binary in
# CI and push the images to ECR. Runs on a GitHub Actions ubuntu runner.
#
# Preconditions (set by the workflow):
#   AWS_ACCOUNT_ID, AWS_REGION, AWS_DEFAULT_REGION
#   ECR_PLATFORM / ECR_DASHBOARD / ECR_POSTGRES / ECR_NA  (repo URIs, optional;
#     defaults are derived from account+region if not set)
#
# Produces:
#   - ECR-pushed images: <acct>.dkr.ecr.<region>.amazonaws.com/horserun_{platform,dashboard,postgres,na}:<ver>
#   - artifact: target/release/ctl  (uploaded separately)
set -euo pipefail

log() { printf '\033[1;34m[ci-build]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[ci-build][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$REPO_ROOT"

command -v docker >/dev/null || die "docker required"
command -v make >/dev/null || die "make required"

AWS_ACCOUNT_ID="${AWS_ACCOUNT_ID:?AWS_ACCOUNT_ID not set}"
AWS_REGION="${AWS_REGION:-${AWS_DEFAULT_REGION:?AWS_REGION or AWS_DEFAULT_REGION not set}}"

# Read versions from the Makefile so they always match.
PLATFORM_VERSION="$(sed -n 's/^PLATFORM_VERSION ?= //p' Makefile)"
DB_VERSION="$(sed -n 's/^DB_VERSION ?= //p' Makefile)"
DASHBOARD_VERSION="$(sed -n 's/^DASHBOARD_VERSION ?= //p' Makefile)"
NA_VERSION="$(sed -n 's/^NA_VERSION ?= //p' Makefile)"

REGISTRY="$AWS_ACCOUNT_ID.dkr.ecr.$AWS_REGION.amazonaws.com"
ECR_PLATFORM="${ECR_PLATFORM:-$REGISTRY/horserun_platform}"
ECR_DASHBOARD="${ECR_DASHBOARD:-$REGISTRY/horserun_dashboard}"
ECR_POSTGRES="${ECR_POSTGRES:-$REGISTRY/horserun_postgres}"
ECR_NA="${ECR_NA:-$REGISTRY/horserun_na}"

# Authenticate docker to ECR.
log "ECR login for $REGISTRY"
aws ecr get-login-password --region "$AWS_REGION" \
    | docker login --username AWS --password-stdin "$REGISTRY" >/dev/null

# ---- Build local images using the existing Makefile targets ----
log "Building images (make svcdeploy/dash/db/nadeploy)..."
make svcdeploy
make dash
make db
make nadeploy

# ---- Build the ctl binary (for the artifact channel + host bin) ----
log "Building ctl binary..."
make ctl

# ---- Tag + push to ECR ----
push() {
    local local_tag="$1" ecr_uri="$2" name="$3"
    log "Pushing $name: $local_tag -> $ecr_uri:$PLATFORM_VERSION"
    docker tag "$local_tag" "$ecr_uri:$PLATFORM_VERSION"
    docker push "$ecr_uri:$PLATFORM_VERSION"
}

push "horserun/horserun_platform:$PLATFORM_VERSION" "$ECR_PLATFORM"   "platform"
push "horserun/horserun_dashboard:$DASHBOARD_VERSION" "$ECR_DASHBOARD" "dashboard"
push "horserun/horserun_postgres:$DB_VERSION"         "$ECR_POSTGRES"  "postgres"
push "horserun/horserun_na:$NA_VERSION"               "$ECR_NA"        "na"

log "Image push complete."
log "ctl binary at: $REPO_ROOT/target/release/ctl"
