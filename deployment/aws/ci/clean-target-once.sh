#!/usr/bin/env bash
#
# clean-target-once.sh — one-time wipe of stale Rust build artifacts + old
# image build contexts on the VM. Per the decision "clean only once, not every
# run", this is an explicit/manual step (or a guarded CI flag), NOT part of the
# normal deploy path.
#
# Removes on the VM:
#   - /root/<repo>/target            (cargo build output: target/, *.d files)
#   - any old target/ dirs under the repo checkout
#   - docker build contexts under target/
#
# It does NOT touch /opt/horserun (the EBS data volume with models/config) and
# does NOT remove the local docker images that are still needed.
#
# Usage:
#   INSTANCE_ID=i-xxxx ./deployment/aws/ci/clean-target-once.sh
set -euo pipefail

log() { printf '\033[1;34m[clean-target]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[clean-target][error]\033[0m %s\n' "$*" >&2; exit 1; }

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# The repo checkout path on the VM (default /root/horserun).
VM_REPO="${VM_REPO:-/root/horserun}"

log "Cleaning stale build artifacts on VM under $VM_REPO/target ..."
"$SCRIPT_DIR/ssm-run.sh" "rm -rf $VM_REPO/target && echo cleaned target dir"

log "Clean complete. (EBS data volume /opt/horserun untouched.)"
