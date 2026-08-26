#!/usr/bin/env bash
#
# ssm-run.sh — run a shell command on the horserun VM via AWS SSM
# (AWS-RunShellScript). No SSH key required; the VM uses its instance profile
# (AmazonSSMManagedInstanceCore). Used by CI to pull builds + deploy.
#
# Usage:
#   INSTANCE_ID=i-xxxx ./deployment/aws/ci/ssm-run.sh 'echo hello'
#
# The command runs as the instance's default user (root for most Ubuntu AMIs
# when using AWS-RunShellScript). Stdout is streamed to the CI log.
set -euo pipefail

log() { printf '\033[1;34m[ssm-run]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[ssm-run][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
INSTANCE_ID="${INSTANCE_ID:-}"
if [ -z "$INSTANCE_ID" ]; then
    TFSTATE="${TFSTATE:-$REPO_ROOT/deployment/aws/terraform/terraform.tfstate}"
    INSTANCE_ID="$(grep -o '"id": "i-[a-f0-9]*"' "$TFSTATE" | head -1 | grep -o 'i-[a-f0-9]*' || true)"
fi
[ -n "$INSTANCE_ID" ] || die "could not determine instance id; set INSTANCE_ID"
[ $# -ge 1 ] || die "usage: ssm-run.sh '<command>'"

CMD="$1"
TIMEOUT_S="${SSM_TIMEOUT_S:-600}"

cmd_id="$(aws ssm send-command \
    --instance-ids "$INSTANCE_ID" \
    --document-name "AWS-RunShellScript" \
    --parameters "commands=[$(python3 -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$CMD")]" \
    --timeout-seconds "$TIMEOUT_S" \
    --query 'Command.CommandId' --output text)"

log "Command sent: $cmd_id"

# Poll for completion and stream output.
for i in $(seq 1 120); do
    sleep 5
    status="$(aws ssm get-command-invocation \
        --command-id "$cmd_id" --instance-id "$INSTANCE_ID" \
        --query 'Status' --output text 2>/dev/null || echo Pending)"

    if [ "$status" = "Success" ]; then
        aws ssm get-command-invocation \
            --command-id "$cmd_id" --instance-id "$INSTANCE_ID" \
            --query 'StandardOutputContent' --output text
        exit 0
    fi
    if [ "$status" = "Failed" ] || [ "$status" = "TimedOut" ] || [ "$status" = "Cancelled" ]; then
        echo "--- stderr ---"
        aws ssm get-command-invocation \
            --command-id "$cmd_id" --instance-id "$INSTANCE_ID" \
            --query 'StandardErrorContent' --output text || true
        die "command $status on the VM"
    fi
    [ "$i" -eq 120 ] && die "timed out waiting for command"
done
