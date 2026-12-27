#!/bin/sh
set -eu

# Keep the checkout's port, storage and security settings without baking in
# the build machine's environment, paths or Compose project name.
docker compose -f compose.yaml -f - config --no-interpolate --no-normalize --no-path-resolution <<EOF
services:
  zentrale:
    build: !reset null
    image: ${1:?usage: sh docker/release-compose.sh IMAGE}
EOF
