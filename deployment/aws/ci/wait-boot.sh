#!/usr/bin/env bash
#
# wait-boot.sh — wait until the horserun VM has booted far enough for SSM to
# run commands (SSM agent online + docker ready). Runs on the CI runner.
#
# Usage:
#   INSTANCE_ID=i-xxxx ./deployment/aws/ci/wait-boot.sh
set -euo pipefail

log() { printf '\033[1;34m[wait-boot]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[wait-boot][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
INSTANCE_ID="${INSTANCE_ID:-}"
if [ -z "$INSTANCE_ID" ]; then
    TFSTATE="${TFSTATE:-$REPO_ROOT/deployment/aws/terraform/terraform.tfstate}"
    INSTANCE_ID="$(grep -o '"id": "i-[a-f0-9]*"' "$TFSTATE" | head -1 | grep -o 'i-[a-f0-9]*' || true)"
fi
[ -n "$INSTANCE_ID" ] || die "could not determine instance id; set INSTANCE_ID"

log "Waiting for SSM agent online..."
for i in $(seq 1 36); do
    ssm="$(aws ssm describe-instance-information \
        --filters "Name=InstanceIds,Values=$INSTANCE_ID" \
        --query 'InstanceInformationList[0].PingStatus' --output text 2>/dev/null || true)"
    [ "$ssm" = "Online" ] && break
    [ "$i" -eq 36 ] && die "SSM agent never came online"
    sleep 10
done
log "SSM online."

# Use SSM send-command to confirm docker is ready. This uses the instance
# profile (AmazonSSMManagedInstanceCore), no SSH key needed.
check_docker() {
    aws ssm send-command \
        --instance-ids "$INSTANCE_ID" \
        --document-name "AWS-RunShellScript" \
        --parameters 'commands=["command -v docker && docker version --format {{.Server.Version}} || exit 1"]' \
        --query 'Command.CommandId' --output text
}

log "Waiting for docker to be ready on the VM..."
for i in $(seq 1 30); do
    cmd_id="$(check_docker 2>/dev/null || true)"
    if [ -n "$cmd_id" ]; then
        sleep 5
        status="$(aws ssm get-command-invocation \
            --command-id "$cmd_id" --instance-id "$INSTANCE_ID" \
            --query 'Status' --output text 2>/dev/null || true)"
        if [ "$status" = "Success" ]; then
            log "Docker ready on VM."
            exit 0
        fi
        if [ "$status" = "Failed" ]; then
            # docker may still be starting; keep waiting a couple more rounds
            :
        fi
    fi
    [ "$i" -eq 30 ] && die "docker never became ready on the VM"
    sleep 10
done
