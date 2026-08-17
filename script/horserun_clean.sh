#!/bin/bash

PARENT_DIR="/opt/horserun/sandbox/"
HORSERUN_BIN="/opt/horserun/bin/horserun"

# pkill -9 horserun

for SUBDIR in "$PARENT_DIR"/*; do
  if [ -d "$SUBDIR" ]; then
    SUBFOLDER_NAME=$(basename "$SUBDIR")
    echo "Running horserun on: $SUBFOLDER_NAME"
    "$HORSERUN_BIN" \
      --root "/var/run/docker/runtime-runc/moby" \
      --log-format json \
      --systemd-cgroup delete "$SUBFOLDER_NAME"
    
  fi
done