#!/bin/bash
# na-entrypoint.sh — nodeagent container entrypoint.
#
# The nodeagent creates/stops function containers through a local Docker daemon
# (Docker-in-Docker): DockerRuntime connects to /var/run/docker.sock
# (bollard connect_with_unix_defaults). The na image installs docker-ce but the
# runtime image does NOT run dockerd on its own. Because the compose service is
# privileged and mounts /opt/horserun/dind:/var/lib/docker, we start dockerd here
# first (data on the bind-mounted dind dir), wait for the socket, then exec the
# nodeagent binary.
set -e

# The IxProxy data plane runs within NodeAgent mode (see nodeagent/src/main.rs),
# so the IxProxy container does not need its own Docker daemon. Only NodeAgent
# (and NodeAgentAll) modes start dockerd here. This also avoids a dockerd lock
# conflict when two containers share one /var/lib/docker bind mount.
if [ "${RUN_SERVICE:-}" = "IxProxy" ]; then
  echo "na-entrypoint: IxProxy mode, skipping dockerd startup"
  exec /usr/local/bin/nodeagent "$@"
fi

# Start dockerd in the background, logging to the host-mounted log dir.
dockerd > /opt/horserun/log/dockerd.log 2>&1 &

# Wait until the Docker daemon socket is ready.
for i in $(seq 1 60); do
  if docker info >/dev/null 2>&1; then
    echo "na-entrypoint: Docker daemon is ready"
    break
  fi
  echo "na-entrypoint: waiting for Docker daemon..."
  sleep 1
done

# Run the nodeagent binary (RUN_SERVICE selects NodeAgent / IxProxy / NodeAgentAll).
exec /usr/local/bin/nodeagent "$@"
