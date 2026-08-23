#!/usr/bin/env bash
#
# install_local_stack.sh — install Docker + NVIDIA driver + NVIDIA container toolkit
# for the horserun 4-step local deploy on Ubuntu 26.04 (RTX 3050 Mobile).
#
# You will be prompted for your sudo password at each sudo invocation.
# After this completes: REBOOT, then run 02-verify.sh (or ask opencode to verify).
#
set -euo pipefail

log() { printf '\033[1;34m[install]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[install][error]\033[0m %s\n' "$*" >&2; exit 1; }

command -v sudo >/dev/null || die "sudo not found"

# ---------------------------------------------------------------- docker.io
log "Installing Docker Engine (docker.io) + compose plugin"
sudo apt-get update
sudo apt-get install -y docker.io docker-compose-v2

# ---------------------------------------------------------- NVIDIA driver
log "Installing NVIDIA driver (nvidia-driver-580) + kernel headers"
sudo apt-get install -y linux-headers-$(uname -r)
sudo apt-get install -y nvidia-driver-580

# -------------------------------------------------- NVIDIA container toolkit
log "Installing NVIDIA container toolkit (nvidia-container-toolkit)"
curl -fsSL https://nvidia.github.io/libnvidia-container/gpgkey \
    | sudo gpg --dearmor -o /usr/share/keyrings/nvidia-container-toolkit-keyring.gpg
curl -s -L https://nvidia.github.io/libnvidia-container/stable/deb/nvidia-container-toolkit.list \
    | sed 's#deb https://#deb [signed-by=/usr/share/keyrings/nvidia-container-toolkit-keyring.gpg] https://#g' \
    | sudo tee /etc/apt/sources.list.d/nvidia-container-toolkit.list >/dev/null
sudo apt-get update
sudo apt-get install -y nvidia-container-toolkit

# ------------------------------------------------- configure docker runtime
log "Configuring Docker nvidia runtime"
sudo nvidia-ctk runtime configure --runtime=docker
sudo systemctl restart docker

# ------------------------------------------------------- add user to docker
log "Adding user to docker group (so sudo isn't needed for docker)"
sudo usermod -aG docker "$USER"

log "INSTALL COMPLETE."
log ">>> Next: reboot the machine (sudo reboot), then verify the GPU in Docker."
