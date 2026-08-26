#!/usr/bin/env bash
#
# sync-repo.sh — package the repo (excluding target/ and .git) and upload it to
# the CI sync S3 bucket, so the VM can download and extract it. Runs on the
# GitHub Actions runner.
#
# Usage:
#   ./deployment/aws/ci/sync-repo.sh
#
# Env: AWS_REGION (or AWS_DEFAULT_REGION), AWS_ACCOUNT_ID,
#      SYNC_BUCKET (optional, defaults to horserun-ci-sync-<account>)
set -euo pipefail

log() { printf '\033[1;34m[ci-sync]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[ci-sync][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
cd "$REPO_ROOT"

AWS_REGION="${AWS_REGION:-${AWS_DEFAULT_REGION:?AWS_REGION not set}}"
AWS_ACCOUNT_ID="${AWS_ACCOUNT_ID:?AWS_ACCOUNT_ID not set}"
SYNC_BUCKET="${SYNC_BUCKET:-horserun-ci-sync-$AWS_ACCOUNT_ID}"

TARBALL="$(mktemp /tmp/horserun-repo-XXXXXX.tgz)"

# Exclude target/ (huge build artifacts), .git, and any local secrets.
log "Creating repo tarball (excluding target/, .git, secrets.env, .env)..."
tar -czf "$TARBALL" \
    --exclude='./target' \
    --exclude='./.git' \
    --exclude='./secrets.env' \
    --exclude='./.env' \
    --exclude='./.terraform' \
    . 2>/dev/null

log "Uploading to s3://$SYNC_BUCKET/horserun-repo.tgz"
aws s3 cp "$TARBALL" "s3://$SYNC_BUCKET/horserun-repo.tgz" --region "$AWS_REGION" --only-show-errors

rm -f "$TARBALL"
log "Repo sync upload complete."
