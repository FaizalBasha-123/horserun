#!/usr/bin/env bash
#
# bootstrap-host.sh — one-time preparation of a fresh Ubuntu GPU host.
#
# Installs/configures: system deps, Docker + compose, NVIDIA driver + container
# toolkit, Rust toolchain (used by `make svc`), the /opt/horserun data tree, and
# a baseline UFW firewall.
#
# Idempotent. Run as a user with passwordless sudo:
#   sudo bash deployment/aws/bootstrap-host.sh
#
set -euo pipefail

log() { printf '\033[1;34m[bootstrap]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[bootstrap][error]\033[0m %s\n' "$*" >&2; exit 1; }

[ "$(id -u)" -eq 0 ] || die "run me with sudo: sudo bash $0"

UBUNTU_VERSION="$(lsb_release -sr 2>/dev/null || echo unknown)"
log "Ubuntu: $UBUNTU_VERSION"

# ---- 1. System packages -----------------------------------------------------
log "Updating apt and installing system packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y --no-install-recommends \
    ca-certificates curl gnupg lsb-release unzip \
    ufw openssh-server openssl uuid-runtime \
    python3-venv python3-pip python3-dev \
    build-essential protobuf-compiler

# ---- 2. Docker Engine + compose plugin --------------------------------------
if ! command -v docker >/dev/null 2>&1; then
    log "Installing Docker Engine"
    install -m 0755 -d /etc/apt/keyrings
    curl -fsSL https://download.docker.com/linux/ubuntu/gpg \
        | gpg --dearmor -o /etc/apt/keyrings/docker.gpg
    chmod a+r /etc/apt/keyrings/docker.gpg
    echo \
        "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.gpg] \
        https://download.docker.com/linux/ubuntu $(lsb_release -cs) stable" \
        > /etc/apt/sources.list.d/docker.list
    apt-get update -y
    apt-get install -y docker-ce docker-ce-cli containerd.io \
        docker-compose-plugin
    systemctl enable --now docker
else
    log "Docker already installed"
fi

# ---- 3. NVIDIA driver + container toolkit ------------------------------------
log "Probing for NVIDIA hardware"
if lspci 2>/dev/null | grep -qi 'vga.*nvidia\|3d.*nvidia'; then
    log "Installing NVIDIA driver + container toolkit"
    # Driver >= 550 required: cuda-checkpoint fails with "Insufficient driver"
    # below 550, and the 570+ driver integrates with CRIU >= 4.0.
    #
    # Ubuntu 22.04 (jammy) does NOT ship nvidia-driver-570 in its default
    # archive (only up to 535), so we must add the NVIDIA CUDA driver repo,
    # which publishes nvidia-driver-570 + the matching cuda-drivers meta-package
    # for data-center GPUs (L4/A10G etc). The nvidia-container-toolkit repo below
    # only provides the runtime, NOT the driver.
    if ! apt-cache show nvidia-driver-570 >/dev/null 2>&1; then
        log "Adding NVIDIA CUDA driver repo (provides nvidia-driver-570)"
        curl -fsSL https://developer.download.nvidia.com/compute/cuda/repos/ubuntu2204/x86_64/cuda-keyring_1.1-1_all.deb \
            -o /tmp/cuda-keyring.deb
        dpkg -i /tmp/cuda-keyring.deb
        rm -f /tmp/cuda-keyring.deb
        apt-get update -y
    fi
    # Prefer the 570 driver (needed for cuda-checkpoint + CRIU>=4.0). The exact
    # package name can vary by repo; fall back to the CUDA-570 driver meta and
    # then the generic cuda-drivers meta so a 550+ driver still installs.
    if apt-cache show nvidia-driver-570 >/dev/null 2>&1; then
        apt-get install -y --no-install-recommends nvidia-driver-570
    elif apt-cache show cuda-drivers-570 >/dev/null 2>&1; then
        apt-get install -y --no-install-recommends cuda-drivers-570
    else
        apt-get install -y --no-install-recommends cuda-drivers
    fi
    curl -fsSL https://nvidia.github.io/libnvidia-container/gpgkey \
        | gpg --dearmor -o /usr/share/keyrings/nvidia-container-toolkit-keyring.gpg
    curl -s -L https://nvidia.github.io/libnvidia-container/stable/deb/nvidia-container-toolkit.list \
        | sed 's#deb https://#deb [signed-by=/usr/share/keyrings/nvidia-container-toolkit-keyring.gpg] https://#g' \
        > /etc/apt/sources.list.d/nvidia-container-toolkit.list
    apt-get update -y
    apt-get install -y nvidia-container-toolkit
    nvidia-ctk runtime configure --runtime=docker
    systemctl restart docker
    log "NVIDIA driver installed. A REBOOT is required before running deploy.sh"
else
    log "No NVIDIA device detected; skipping GPU driver/toolkit"
fi

# ---- 4. Rust toolchain (needed for `make svc`) --------------------------------
if ! command -v cargo >/dev/null 2>&1; then
    log "Installing Rust toolchain"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
else
    log "Rust already installed"
fi

# ---- 5. /opt/horserun data tree --------------------------------------------------
log "Creating /opt/horserun directory tree"
mkdir -p /opt/horserun/{bin,config,data,cache,snapshot,docker_log,work,run,log,sockets}
chmod -R 0755 /opt/horserun

# ---- 5.1 Dashboard Python venv (for import_default_model.sh) --------------------
# The model importer does `import app` and needs dashboard/requirements.txt. Create
# a venv on the data volume so the operator can import the default model.
if [ -f ./dashboard/requirements.txt ]; then
    log "Creating dashboard Python venv at /opt/horserun/venv"
    python3 -m venv /opt/horserun/venv
    /opt/horserun/venv/bin/pip install --upgrade pip
    /opt/horserun/venv/bin/pip install -r ./dashboard/requirements.txt
else
    log "WARNING: dashboard/requirements.txt not found in cwd; skipping venv creation"
fi

# ---- 6. Baseline UFW firewall --------------------------------------------------
# Only the ports the stack actually needs, plus SSH. DB/etcd stay private.
log "Configuring UFW"
ufw default deny incoming
ufw default allow outgoing
ufw allow 22/tcp comment 'SSH'
ufw allow 4000/tcp comment 'Horserun API gateway'
ufw allow 1250/tcp comment 'Horserun dashboard'
ufw allow 1260/tcp comment 'Keycloak'
# NOTE: 5431/5432/5433 (postgres) and 2379/2380 (etcd) intentionally NOT opened.
ufw --force enable

log "Host bootstrap complete."
if lspci 2>/dev/null | grep -qi 'nvidia'; then
    log ">>> Reboot now, then run: ./deployment/aws/deploy.sh"
else
    log ">>> Next: ./deployment/aws/deploy.sh"
fi
