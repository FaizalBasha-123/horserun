# syntax=docker/dockerfile:1

# NodeAgent / IxProxy image (horserun/horserun_na).
#
# Runs the nodeagent binary (Docker control plane + TSOT data plane + CNI + GPU
# checkpoint) and the IxProxy data plane, sharing a single image per
# docker-compose.yml (RUN_SERVICE selects the mode).
#
# Base matches one.Dockerfile so the CUDA/driver ABI is compatible across the
# platform (the nodeagent creates and snapshots GPU workloads).

# ---------------------------------------------------------------------------
# Builder stage (option C — in-image build)
# ---------------------------------------------------------------------------
# Builds nodeagent + pod_shim INSIDE a focal (glibc 2.31) container so the
# produced binaries ABI-match the runtime base. This removes the host-glibc
# coupling entirely (a 22.04 host otherwise produces binaries referencing
# GLIBC_2.34+ that crash inside the 20.04 container).
FROM nvidia/cuda:12.5.1-cudnn-devel-ubuntu20.04 AS builder
WORKDIR /build
ENV DEBIAN_FRONTEND=noninteractive
ENV TZ=Etc/UTC
RUN apt-get update && apt-get install -y \
    curl \
    build-essential \
    pkg-config \
    libssl-dev \
    protobuf-compiler \
    python3 python3-dev python3-venv \
    && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --default-toolchain stable \
    && rm -rf /var/lib/apt/lists/* /root/.cargo/registry /root/.cargo/git
ENV PATH="/root/.cargo/bin:${PATH}"
# Stage the whole source tree (root workspace + nodeagent crate + pod_shim
# standalone crate) so the build resolves the relative-path deps horserunlib
# and ixshare and builds inside this image.
COPY . .
# `-p nodeagent --bin nodeagent` (not `--bin nodeagent` alone): the workspace
# root also declares the `qservice` package with `ixctl`/`svc` bins, so a bare
# `cargo build --bin nodeagent` from the root resolves against the wrong default
# package and fails with "no bin target named `nodeagent` in default-run
# packages". Selecting the member package explicitly builds the nodeagent bin.
RUN cargo +stable build --release -p nodeagent --bin nodeagent
RUN cargo +stable build --release --manifest-path nodeagent/dataplane/pod_shim/Cargo.toml

# ---------------------------------------------------------------------------
# Runtime stage
# ---------------------------------------------------------------------------
FROM nvidia/cuda:12.5.1-cudnn-devel-ubuntu20.04

WORKDIR /

ENV DEBIAN_FRONTEND=noninteractive
ENV TZ=Etc/UTC

# Runtime libraries required by the checkpoint/dump path (matches one.Dockerfile
# 7-12) plus tools used at runtime. `criu` here is NOT installed from apt: apt
# focal ships criu 3.14, which is too old for the 570+ driver integration (which
# requires CRIU >= 4.0). criu is built from source in the stage below.
RUN apt-get -y update && apt-get -y install \
    libnuma-dev \
    fuse3 \
    libkeyutils-dev \
    libaio-dev \
    libssl-dev \
    iproute2 \
    iptables \
    xz-utils \
    && rm -rf /var/lib/apt/lists/*

# ---------------------------------------------------------------------------
# criu from source (B3): Ubuntu focal apt criu is 3.14; the 570+ NVIDIA driver
# integrates with CRIU >= 4.0. Build criu 4.x from source (CPU-only).
# ---------------------------------------------------------------------------
RUN apt-get update && apt-get install -y \
    git \
    make \
    gcc \
    libprotobuf-dev \
    libprotobuf-c-dev \
    protobuf-c-compiler \
    protobuf-compiler \
    python3-minimal \
    libnl-3-dev \
    libnet-dev \
    libcap-dev \
    pkg-config \
    libbsd-dev \
    libnftables-dev \
    libnftnl-dev \
    && git clone --depth 1 --branch v4.0 https://github.com/checkpoint-restore/criu.git /tmp/criu \
    && make -C /tmp/criu -j"$(nproc)" \
    # Use `install-criu` (not `install`): `make install` runs install-man which
    # requires asciidoc/xmlto (not installed), so it fails with
    # "/bin/sh: asciidoc: not found". `install-criu` installs just the criu
    # binary + libraries, which is all the nodeagent needs.
    && make -C /tmp/criu install-criu \
    && rm -rf /tmp/criu \
    && rm -rf /var/lib/apt/lists/*

# Docker (DinD): the nodeagent creates/stops function containers through the
# local dockerd it drives via /var/run/docker.sock (see compose dind mount).
RUN apt-get update && apt-get install -y \
    apt-transport-https ca-certificates curl gnupg lsb-release software-properties-common \
    && curl -fsSL https://download.docker.com/linux/ubuntu/gpg | apt-key add - \
    && add-apt-repository "deb [arch=amd64] https://download.docker.com/linux/ubuntu focal stable" \
    && apt-get update && apt-get install -y docker-ce docker-ce-cli containerd.io \
    && rm -rf /var/lib/apt/lists/*

# ---------------------------------------------------------------------------
# cuda-checkpoint (NVIDIA GPU checkpoint tool) — B2
# ---------------------------------------------------------------------------
# NVIDIA/cuda-checkpoint publishes NO version tags or releases (verified: the
# GitHub releases and tags endpoints are both empty), so the only honest,
# reproducible pin is by SHA256 of the downloaded binary. Verified 2026-08-22:
#   URL    https://raw.githubusercontent.com/NVIDIA/cuda-checkpoint/main/bin/x86_64_Linux/cuda-checkpoint
#   SHA256 707fa7f54136824d6c1d6dd724b9b1717610f831033c00d06da474de363a06db
#   Driver-tied version: the binary requires libcuda.so.1 at runtime and reports
#   its version via --help on a host with the NVIDIA driver installed (record the
#   reported version on the deployment host and update this comment).
RUN curl -fsSL \
        https://raw.githubusercontent.com/NVIDIA/cuda-checkpoint/main/bin/x86_64_Linux/cuda-checkpoint \
        -o /tmp/cuda-checkpoint \
    && echo "707fa7f54136824d6c1d6dd724b9b1717610f831033c00d06da474de363a06db  /tmp/cuda-checkpoint" | sha256sum -c - \
    && install -m 0755 /tmp/cuda-checkpoint /usr/local/bin/cuda-checkpoint \
    && rm -f /tmp/cuda-checkpoint

# Copy the compiled nodeagent binary and the pod_shim binary (built in the
# `builder` stage above; pod_shim is also baked separately into function base
# images, but is included here too).
COPY --from=builder /build/target/release/nodeagent /usr/local/bin/nodeagent
COPY --from=builder /build/nodeagent/dataplane/pod_shim/target/release/pod_shim /usr/local/bin/pod_shim
RUN chmod +x /usr/local/bin/nodeagent /usr/local/bin/pod_shim

# DinD entrypoint: starts dockerd inside the container (data on the bind-mounted
# /var/lib/docker), waits for /var/run/docker.sock, then execs nodeagent. The
# nodeagent connects to /var/run/docker.sock (bollard default) to create/stops
# function pods, so dockerd must be up before nodeagent starts.
COPY na-entrypoint.sh /usr/local/bin/na-entrypoint.sh
RUN chmod +x /usr/local/bin/na-entrypoint.sh

# The nodeagent reads config from /opt/horserun/config/node.json (mounted).
ENTRYPOINT ["/usr/local/bin/na-entrypoint.sh"]
