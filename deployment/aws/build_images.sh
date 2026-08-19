#!/usr/bin/env bash
#
# build_images.sh — build the Horserun docker images required by docker-compose.
#
# Wraps the repo Makefile targets that produce the images referenced in
# docker-compose.yml:
#   make svcdeploy  -> horserun/horserun_platform:<PLATFORM_VERSION>
#   make dash       -> horserun/horserun_dashboard:<DASHBOARD_VERSION>
#   make db         -> horserun/horserun_postgres:<DB_VERSION>
#   make nadeploy   -> horserun/horserun_na:<NA_VERSION>
#
# set -euo pipefail

log() { printf '\033[1;34m[build]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[build][error]\033[0m %s\n' "$*" >&2; exit 1; }

command -v make >/dev/null 2>&1 || die "make is required"
command -v docker >/dev/null 2>&1 || die "docker is required"

# Make targets invoke cargo/docker; build as the invoking user.
log "Building horserun_platform (svcdeploy)"
make svcdeploy

log "Building horserun_dashboard (dash)"
make dash

log "Building horserun_postgres (db)"
make db

log "Building horserun_na (nadeploy)"
make nadeploy

log "Build complete."
