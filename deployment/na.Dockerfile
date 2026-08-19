# syntax=docker/dockerfile:1

# NodeAgent / IxProxy image (horserun/horserun_na).
#
# Runs the nodeagent binary (Docker control plane + TSOT data plane + CNI + GPU
# checkpoint) and the IxProxy data plane, sharing a single image per
# docker-compose.yml (RUN_SERVICE selects the mode).
#
# Base matches one.Dockerfile so the CUDA/driver ABI is compatible across the
# platform (the nodeagent creates and snapshots GPU workloads).

FROM nvidia/cuda:12.5.1-cudnn-devel-ubuntu20.04

WORKDIR /

ENV DEBIAN_FRONTEND=noninteractive
ENV TZ=Etc/UTC

# Runtime libraries required by the checkpoint/dump path (matches one.Dockerfile
# 7-12) plus tools used at runtime.
RUN apt-get -y update && apt-get -y install \
    libnuma-dev \
    fuse3 \
    libkeyutils-dev \
    libaio-dev \
    libssl-dev \
    criu \
    iproute2 \
    iptables \
    xz-utils \
    && rm -rf /var/lib/apt/lists/*

# Docker (DinD): the nodeagent creates/stops function containers through the
# local dockerd it drives via /var/run/docker.sock (see compose dind mount).
RUN apt-get update && apt-get install -y \
    apt-transport-https ca-certificates curl gnupg lsb-release \
    && curl -fsSL https://download.docker.com/linux/ubuntu/gpg | apt-key add - \
    && add-apt-repository "deb [arch=amd64] https://download.docker.com/linux/ubuntu focal stable" \
    && apt-get update && apt-get install -y docker-ce docker-ce-cli containerd.io \
    && rm -rf /var/lib/apt/lists/*

# ---------------------------------------------------------------------------
# cuda-checkpoint (NVIDIA GPU checkpoint tool)
# ---------------------------------------------------------------------------
# NOTE: This must be downloaded from a PINNED NVIDIA/cuda-checkpoint GitHub
# release with an architecture-specific binary under bin/. The exact tag/URL is
# intentionally NOT hardcoded here because it must be verified against a real
# release during the first image build (guessing the URL/tag would break the
# build). Uncomment and fill in the real URL once verified:
#   ARG CUDA_CHECKPOINT_URL=https://github.com/NVIDIA/cuda-checkpoint/releases/download/<TAG>/<ARCH>/bin/cuda-checkpoint
#   RUN curl -fsSL "${CUDA_CHECKPOINT_URL}" -o /usr/local/bin/cuda-checkpoint \
#       && chmod +x /usr/local/bin/cuda-checkpoint
# ---------------------------------------------------------------------------

# Copy the compiled nodeagent binary and the pod_shim binary (pod_shim is also
# baked separately into function base images, but is included here too).
COPY nodeagent /usr/local/bin/nodeagent
COPY pod_shim /usr/local/bin/pod_shim
RUN chmod +x /usr/local/bin/nodeagent /usr/local/bin/pod_shim

# The nodeagent reads config from /opt/horserun/config/node.json (mounted).
ENTRYPOINT ["/usr/local/bin/nodeagent"]
