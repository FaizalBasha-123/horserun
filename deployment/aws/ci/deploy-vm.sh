#!/usr/bin/env bash
#
# deploy-vm.sh — pull the ECR images onto the VM, retag them to the
# horserun/* names that docker-compose expects, then run the stack deploy.
#
# Runs the VM-side steps through AWS SSM (ssm-run.sh). The VM uses its
# instance profile for ECR auth — no static AWS keys on the box.
#
# Env (from CI / secrets):
#   INSTANCE_ID, AWS_REGION, AWS_ACCOUNT_ID
#   ECR_PLATFORM/ECR_DASHBOARD/ECR_POSTGRES/ECR_NA  (repo URIs, optional)
#   VM_REPO         (repo checkout path on the VM, default /root/horserun)
#   PLATFORM_VERSION/DB_VERSION/DASHBOARD_VERSION/NA_VERSION
#   SKIP_BUILD      (set to 1 to skip make build inside deploy.sh)
#
# This script does NOT start/stop the VM; that's start-vm.sh / stop-vm.sh.
set -euo pipefail

log() { printf '\033[1;34m[deploy-vm]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[deploy-vm][error]\033[0m %s\n' "$*" >&2; exit 1; }

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"

AWS_REGION="${AWS_REGION:-${AWS_DEFAULT_REGION:?AWS_REGION not set}}"
AWS_ACCOUNT_ID="${AWS_ACCOUNT_ID:?AWS_ACCOUNT_ID not set}"
VM_REPO="${VM_REPO:-/root/horserun}"

PLATFORM_VERSION="${PLATFORM_VERSION:-$(sed -n 's/^PLATFORM_VERSION ?= //p' "$REPO_ROOT/Makefile")}"
DB_VERSION="${DB_VERSION:-$(sed -n 's/^DB_VERSION ?= //p' "$REPO_ROOT/Makefile")}"
DASHBOARD_VERSION="${DASHBOARD_VERSION:-$(sed -n 's/^DASHBOARD_VERSION ?= //p' "$REPO_ROOT/Makefile")}"
NA_VERSION="${NA_VERSION:-$(sed -n 's/^NA_VERSION ?= //p' "$REPO_ROOT/Makefile")}"

REGISTRY="$AWS_ACCOUNT_ID.dkr.ecr.$AWS_REGION.amazonaws.com"
ECR_PLATFORM="${ECR_PLATFORM:-$REGISTRY/horserun_platform}"
ECR_DASHBOARD="${ECR_DASHBOARD:-$REGISTRY/horserun_dashboard}"
ECR_POSTGRES="${ECR_POSTGRES:-$REGISTRY/horserun_postgres}"
ECR_NA="${ECR_NA:-$REGISTRY/horserun_na}"
SYNC_BUCKET="${SYNC_BUCKET:-horserun-ci-sync-$AWS_ACCOUNT_ID}"

run() { "$SCRIPT_DIR/ssm-run.sh" "$1"; }

# The VM-side script does: ECR login -> pull -> retag -> (optional) sync repo
# -> deploy with SKIP_BUILD=1.
VM_SCRIPT=$(cat <<EOF
set -euo pipefail
export AWS_REGION="$AWS_REGION"
export AWS_DEFAULT_REGION="$AWS_REGION"
export PATH="\$PATH:/usr/local/bin:/snap/bin"

echo "=== ECR login (instance profile) ==="
aws ecr get-login-password --region "$AWS_REGION" \
    | docker login --username AWS --password-stdin "$REGISTRY"

echo "=== Pulling images ==="
docker pull "$ECR_PLATFORM:$PLATFORM_VERSION"
docker pull "$ECR_DASHBOARD:$DASHBOARD_VERSION"
docker pull "$ECR_POSTGRES:$DB_VERSION"
docker pull "$ECR_NA:$NA_VERSION"

echo "=== Retagging to compose names ==="
docker tag "$ECR_PLATFORM:$PLATFORM_VERSION"     horserun/horserun_platform:$PLATFORM_VERSION
docker tag "$ECR_DASHBOARD:$DASHBOARD_VERSION"   horserun/horserun_dashboard:$DASHBOARD_VERSION
docker tag "$ECR_POSTGRES:$DB_VERSION"           horserun/horserun_postgres:$DB_VERSION
docker tag "$ECR_NA:$NA_VERSION"                 horserun/horserun_na:$NA_VERSION

echo "=== Syncing repo (download tarball from S3) ==="
SYNC_BUCKET="$SYNC_BUCKET"
aws s3 cp "s3://$SYNC_BUCKET/horserun-repo.tgz" /tmp/horserun-repo.tgz --region "$AWS_REGION" --only-show-errors
mkdir -p "$VM_REPO"
tar -xzf /tmp/horserun-repo.tgz -C "$VM_REPO" --strip-components=1
rm -f /tmp/horserun-repo.tgz
echo "repo synced to $VM_REPO"

echo "=== Deploying (SKIP_BUILD=$SKIP_BUILD) ==="
cd "$VM_REPO"
if [ -f secrets.env ]; then
    set -a; . ./secrets.env; set +a
fi
export SKIP_BUILD="${SKIP_BUILD:-1}"
export PLATFORM_CPUS="\${PLATFORM_CPUS:-2}"
export NA_CPUS="\${NA_CPUS:-2}"
export PROXY_CPUS="\${PROXY_CPUS:-2}"
bash deployment/aws/deploy.sh
echo "=== Deploy complete on VM ==="
EOF
)

log "Running deploy on VM (via SSM)..."
run "$VM_SCRIPT"
log "Deploy finished."
