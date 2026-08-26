#!/usr/bin/env bash
#
# start-vm.sh — start the (stopped) horserun EC2 instance and wait for it to
# come up far enough to accept SSM commands.
#
# Usage:
#   INSTANCE_ID=i-xxxx ./deployment/aws/ci/start-vm.sh
#   ./deployment/aws/ci/start-vm.sh 2>&1 | tee start.log
#
# Instance id can also be auto-discovered from the terraform state.
set -euo pipefail

log() { printf '\033[1;34m[start-vm]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[start-vm][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"

# Resolve instance id: from env, else from terraform state.
INSTANCE_ID="${INSTANCE_ID:-}"
if [ -z "$INSTANCE_ID" ]; then
    TFSTATE="${TFSTATE:-$REPO_ROOT/deployment/aws/terraform/terraform.tfstate}"
    INSTANCE_ID="$(grep -o '"id": "i-[a-f0-9]*"' "$TFSTATE" | head -1 | grep -o 'i-[a-f0-9]*' || true)"
fi
[ -n "$INSTANCE_ID" ] || die "could not determine instance id; set INSTANCE_ID"

log "Instance: $INSTANCE_ID"

state="$(aws ec2 describe-instances --instance-ids "$INSTANCE_ID" \
    --query 'Reservations[0].Instances[0].State.Name' --output text)"

case "$state" in
    running)
        log "Already running."
        ;;
    stopped|stopping)
        log "Starting instance (was $state)..."
        aws ec2 start-instances --instance-ids "$INSTANCE_ID" >/dev/null
        ;;
    pending)
        log "Already pending; waiting..."
        ;;
    *)
        die "Unexpected instance state: $state"
        ;;
esac

# Wait until EC2 reports the instance as running.
log "Waiting for EC2 state=running..."
for i in $(seq 1 60); do
    st="$(aws ec2 describe-instances --instance-ids "$INSTANCE_ID" \
        --query 'Reservations[0].Instances[0].State.Name' --output text)"
    [ "$st" = "running" ] && break
    [ "$i" -eq 60 ] && die "timed out waiting for instance to run (last state: $st)"
    sleep 5
done
log "EC2 state = running."

# The instance must have the SSM agent registered before send-command works.
# Poll describe-instance-information (name filter by instance id).
log "Waiting for SSM agent registration..."
for i in $(seq 1 36); do
    ssm="$(aws ssm describe-instance-information \
        --filters "Name=InstanceIds,Values=$INSTANCE_ID" \
        --query 'InstanceInformationList[0].PingStatus' --output text 2>/dev/null || true)"
    if [ "$ssm" = "Online" ]; then
        log "SSM agent online."
        exit 0
    fi
    [ "$i" -eq 36 ] && die "timed out waiting for SSM agent (last: ${ssm:-none})"
    sleep 10
done
