#!/usr/bin/env bash
set -euo pipefail

arch=${1:?usage: bash docker/smoke.sh ARCH}
work=$(mktemp -d)
compose() {
    docker compose -p "kernfyr-smoke-$$" -f "$work/compose.yaml" "$@"
}
cleanup() {
    if [ "$?" -ne 0 ]; then
        compose logs --no-color || true
    fi
    compose down --volumes
    rm -rf "$work"
}

export UPDATER_BIND=127.0.0.1 UPDATER_PORT=0
sh docker/release-compose.sh "localhost/kernfyr:$arch" > "$work/compose.yaml"
trap cleanup EXIT
compose up --no-build --pull never --wait --wait-timeout 90
url="http://$(compose port zentrale 8000)"
curl -fsS "$url/api/session" | jq -e '.setup == true and .authenticated == false'
curl -fsS "$url/anmelden" -o "$work/login.html"
asset=$(grep -oE '/build/assets/app-[A-Za-z0-9_-]+\.js' "$work/login.html" | sort -u)
curl -fsS "$url$asset" -o /dev/null

# The installer pins a different binary for each guest architecture.
curl -fsS "$url/download/install.sh" -o "$work/install.sh"
sh -n "$work/install.sh"
for guest in amd64 arm64 armhf; do
    binary="$work/updater-agent-$guest"
    curl -fsS "$url/download/updater-agent-$guest" -o "$binary"
    hash=$(sha256sum "$binary")
    grep -Fq "$guest) digest=${hash%% *} ;;" "$work/install.sh"
    case "$guest" in
        amd64) machine='Advanced Micro Devices X86-64' ;;
        arm64) machine=AArch64 ;;
        armhf) machine=ARM ;;
    esac
    LC_ALL=C readelf -h "$binary" | grep -Eq "Machine: +$machine$"
done
curl -fsS "$url/download/updater-agent" | cmp - "$work/updater-agent-$arch"
compose exec -T zentrale ./dist/updater-agent platform
compose exec -T zentrale ./dist/updater-agent version > "$work/agent-version"
compose exec -T zentrale cat dist/agent-version | cmp - "$work/agent-version"
