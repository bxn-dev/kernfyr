#!/bin/sh
# Run as root on the APT system, not on the controller.
set -eu
PATH=/usr/sbin:/usr/bin:/sbin:/bin
export PATH

die() {
    printf '%s\n' "$*" >&2
    exit 1
}

source=
from=
central=
digest=
listen=
while [ "$#" -gt 0 ]; do
    [ "$#" -ge 2 ] || die "Wert für $1 fehlt."
    case "$1" in
        --from) from=$2 ;;
        --source) source=$2 ;;
        --central) central=$2 ;;
        --sha256) digest=$2 ;;
        --listen) listen=$2 ;;
        *) die "Unbekannte Option: $1" ;;
    esac
    shift 2
done

[ "$(id -u)" -eq 0 ] || die "Als root ausführen."
[ -d /run/systemd/system ] || die "Der Gast benötigt systemd."
if [ -n "$from" ]; then
    [ -z "$source$digest" ] || die "--from nicht mit --source oder --sha256 kombinieren."
    # Use the userspace ABI: a 32-bit Pi OS may boot a 64-bit kernel.
    arch=$(dpkg --print-architecture) || die "Die Installation benötigt dpkg."
    case "$arch" in
        amd64) digest=@sha256-amd64@ ;;
        arm64) digest=@sha256-arm64@ ;;
        armhf) digest=@sha256-armhf@ ;;
        *) die "Nicht unterstützte Architektur: $arch. Verfügbar: amd64, arm64, armhf." ;;
    esac
    source=${from%/}/updater-agent-$arch
fi
for hash in "$central" "$digest"; do
    [ "${#hash}" -eq 64 ] && printf '%s' "$hash" | grep -Eq '^[0-9a-f]{64}$' ||
        die "Installationsskript und Befehl aus der Zentrale übernehmen."
done
[ -n "$source" ] || die "Mit --from das Verzeichnis oder die Downloadadresse angeben."

bin=/usr/local/sbin/updater-agent
unit=/etc/systemd/system/updater-agent.service
state=/var/lib/updater-agent
mkdir -p /usr/local/sbin
tmp=$(mktemp -d /usr/local/sbin/.updater.XXXXXXXX)
trap 'rm -rf "$tmp"' EXIT

case "$source" in
    http://*|https://*)
        command -v curl >/dev/null || die "Für den Download curl installieren oder eine lokale Datei verwenden."
        curl --fail --silent --show-error --max-time 180 --output "$tmp/agent" "$source"
        ;;
    *)
        [ -f "$source" ] || die "Datei nicht gefunden: $source"
        cp -- "$source" "$tmp/agent"
        ;;
esac
printf '%s  %s\n' "$digest" "$tmp/agent" | sha256sum --check --status ||
    die "Prüfsumme falsch. Nichts installiert. Datei und Befehl erneut aus der Zentrale laden."
chmod 755 "$tmp/agent"
platform=$("$tmp/agent" platform) ||
    die "Systemprüfung fehlgeschlagen. Prüfe Distribution, CPU-Architektur und libssl.so.3. Fehlt die Bibliothek unter Ubuntu 26.10: apt-get install libssl3t64"

install -d -m 0700 -o root -g root "$state"
if [ -f "$unit" ] && ! grep -Fq " $central" "$unit"; then
    die "Andere Zentrale hinterlegt. Bestehende Kopplung zuerst lokal prüfen: $unit"
fi
if [ -z "$listen" ]; then
    if [ -f "$unit" ]; then
        listen=$(awk '$1 == "ExecStart=/usr/local/sbin/updater-agent" && $2 == "serve" {print $3}' "$unit")
        [ -n "$listen" ] || die "Bestehende Adresse nicht erkannt. Mit --listen IP:PORT angeben."
    else
        listen=0.0.0.0:9443
    fi
fi
fingerprint=$("$tmp/agent" identity) ||
    die "Startprüfung fehlgeschlagen. Prüfe CPU-Architektur, libssl.so.3 und die Identitätsdatei."
running=false
if systemctl is-active --quiet updater-agent.service; then
    systemctl stop updater-agent.service
    running=true
fi
if ! "$tmp/agent" check "$listen"; then
    if "$running"; then systemctl start updater-agent.service; fi
    die "Ungültige Adresse oder Port belegt: $listen. Mit --listen IP:PORT eine freie Adresse wählen."
fi
cat > "$tmp/unit" <<EOF
[Unit]
Description=Kernfyr Agent
Wants=network-online.target
After=network-online.target

[Service]
Type=notify
ExecStart=$bin serve $listen $central
Restart=always
RestartSec=5s
# A trial must reconnect before it can replace the installed agent.
TimeoutStartSec=90s
TimeoutStartFailureMode=kill
# Only the main process receives SIGTERM. Let APT and dpkg finish first.
KillMode=mixed
TimeoutStopSec=infinity

[Install]
WantedBy=multi-user.target
EOF

mv -f "$tmp/agent" "$bin"
install -m 0644 "$tmp/unit" "$unit"
systemctl daemon-reload
systemctl enable --now updater-agent.service
printf '\nSystem: %s\nAgent: %s\nFingerprint (SHA-256): %s\n' "$platform" "$listen" "$fingerprint"
printf 'Port nur für die Zentrale öffnen. In der Zentrale Adresse, Port und Fingerabdruck eintragen.\n'
