#!/usr/bin/env bash
set -euo pipefail

images=${1:?expected a directory with the two tested image archives}
tag=$GITHUB_REF_NAME
image="ghcr.io/${GITHUB_REPOSITORY,,}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# A rerun must not replace the image behind an existing release.
gh api --paginate "repos/$GITHUB_REPOSITORY/releases" --jq '.[].tag_name' > "$work/releases"
if grep -Fxq "$tag" "$work/releases"; then
    echo "Release or draft $tag already exists. Refusing to replace its image." >&2
    echo "If a failed run left an incomplete draft, verify it, discard only that draft and rerun the failed job. Keep the tag." >&2
    exit 1
fi

# Check both archives before writing anything to the registry.
archives=()
for arch in amd64 arm64; do
    archive="docker-archive:$images/$arch.tar"
    if ! skopeo inspect --config "$archive" | jq -e --arg arch "$arch" --arg sha "$GITHUB_SHA" '
        .os == "linux" and .architecture == $arch and .config.Labels["org.opencontainers.image.revision"] == $sha
    ' > /dev/null; then
        echo "Expected a tested linux/$arch image for $GITHUB_SHA in $arch.tar." >&2
        exit 1
    fi
    archives+=("$archive")
done
podman manifest create localhost/kernfyr:release "${archives[@]}"
bash .github/check-tag.sh
podman login --authfile "$work/auth.json" --username "$GITHUB_ACTOR" --password-stdin ghcr.io <<< "$GH_TOKEN"
podman manifest push --authfile "$work/auth.json" --all --digestfile "$work/digest" \
    localhost/kernfyr:release "docker://$image:$tag"

# Verify the registry's version tag before pinning the index, not a single platform.
digest=$(cat "$work/digest")
skopeo inspect --authfile "$work/auth.json" --raw "docker://$image:$tag" > "$work/index.json"
echo "${digest#sha256:}  $work/index.json" | sha256sum -c -
jq -e '[.manifests[].platform | .os + "/" + .architecture] | sort == ["linux/amd64", "linux/arm64"]' "$work/index.json"
sh docker/release-compose.sh "$image@$digest" > "$work/compose.yaml"
docker compose -f "$work/compose.yaml" config -q
(cd "$work" && sha256sum compose.yaml > SHA256SUMS)

bash .github/check-tag.sh
gh release create "$tag" --repo "$GITHUB_REPOSITORY" --verify-tag --title "Kernfyr $tag" \
    --generate-notes --notes "Linux amd64 and arm64

**System support**

- Agent 0.7.0 adds APT updates for Proxmox Backup Server 3/4 and OpenMediaVault 7/8.
- [Connect appliances directly](https://github.com/$GITHUB_REPOSITORY/blob/$tag/README.md#direct-appliances) without an agent: OPNsense, Home Assistant OS, TrueNAS CE and OpenWrt. Updates require manual approval.
- **Experimental:** Unraid 7, pfSense CE/Plus and Synology DSM 7.2+ within 7.x. Updates on these systems and Home Assistant OS were simulated, not tested on live devices.

**Upgrading**

Stop the controller and back up the storage volume. In your existing Compose project, set the controller image to \`$image@$digest\` and run \`docker compose up -d\`. Keep the same volume. The database migrates on startup.

For agents older than 0.6.0, [run the installer once](https://github.com/$GITHUB_REPOSITORY/blob/$tag/README.md#update-an-agent). Keep \`/var/lib/updater-agent\` to stay paired.

For agents on 0.6.0 or later, select a system and open **Agent** to approve the signed update. If the new agent cannot start or reconnect within 90 seconds, the previous version resumes.

**New installation**

Download \`compose.yaml\` and \`SHA256SUMS\` into an empty directory, then run:

    sha256sum -c SHA256SUMS && docker compose up -d

Open http://127.0.0.1:8080 and set the admin password.

To pull the image separately:

    docker pull $image:$tag

The Compose file pins \`$image@$digest\`." \
    "$work/compose.yaml" "$work/SHA256SUMS"
