#!/usr/bin/env bash
#
# stop-vm.sh — stop the horserun EC2 instance (EBS disk persists; NOT
# terminated). This stops the hourly GPU charge.
#
# Usage:
#   INSTANCE_ID=i-xxxx ./deployment/aws/ci/stop-vm.sh
set -euo pipefail

log() { printf '\033[1;34m[stop-vm]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[stop-vm][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
INSTANCE_ID="${INSTANCE_ID:-}"
if [ -z "$INSTANCE_ID" ]; then
    TFSTATE="${TFSTATE:-$REPO_ROOT/deployment/aws/terraform/terraform.tfstate}"
    INSTANCE_ID="$(grep -o '"id": "i-[a-f0-9]*"' "$TFSTATE" | head -1 | grep -o 'i-[a-f0-9]*' || true)"
fi
[ -n "$INSTANCE_ID" ] || die "could not determine instance id; set INSTANCE_ID"

state="$(aws ec2 describe-instances --instance-ids "$INSTANCE_ID" \
    --query 'Reservations[0].Instances[0].State.Name' --output text)"

case "$state" in
    stopped)
        log "Already stopped."
        exit 0
        ;;
    stopping)
        log "Already stopping."
        exit 0
        ;;
esac

log "Stopping instance $INSTANCE_ID (was $state)..."
aws ec2 stop-instances --instance-ids "$INSTANCE_ID" >/dev/null

log "Waiting for EC2 state=stopped..."
for i in $(seq 1 60); do
    st="$(aws ec2 describe-instances --instance-ids "$INSTANCE_ID" \
        --query 'Reservations[0].Instances[0].State.Name' --output text)"
    [ "$st" = "stopped" ] && { log "Stopped."; exit 0; }
    [ "$i" -eq 60 ] && die "timed out waiting for stop (last state: $st)"
    sleep 10
done
