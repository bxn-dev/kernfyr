<p align="center">
  <img src="public/kernfyr.svg" alt="Kernfyr" width="80">
</p>
<h1 align="center">Kernfyr</h1>
<p align="center">
  <a href="https://github.com/bxn-dev/kernfyr/actions/workflows/ci.yml"><img src="https://github.com/bxn-dev/kernfyr/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI and release"></a>
</p>

Kernfyr is a self-hosted Rust controller for APT and Docker Compose across
Linux VMs, LXC containers and hosts. Find where a package or image is installed,
update individual packages or services, and test updates on one system before
rolling them out to a group.

[Quick start](#quick-start) · [Connect a system](#connect-a-system) ·
[Inventory](#inventory) · [Docker](#docker) · [Jobs](#jobs) ·
[Backups](#state-and-backups) · [Development](#development)

![Systems overview with four demo systems and an APT update in progress on Atlas](docs/images/fleet.png)

The interface is in German; screenshots show demo data.

## Quick start

On a Linux host (amd64 or arm64) with Git, Docker Engine, BuildKit and the
Compose plugin, run:

```sh
git clone https://github.com/bxn-dev/kernfyr.git
cd kernfyr
docker compose up -d --build
```

Open [http://127.0.0.1:8080](http://127.0.0.1:8080) on the Docker host. For a
remote host, keep this tunnel open on your workstation and use the same URL:

```sh
ssh -N -L 127.0.0.1:8080:127.0.0.1:8080 USER@DOCKER-HOST
```

> [!WARNING]
> The first visitor can set the administrator password. Create it before
> allowing anyone else access. Compose binds to localhost and serves HTTP by
> default; for other access, use a trusted network and a secured HTTPS reverse
> proxy.

Set `APP_URL` to the reachable controller URL and use `UPDATER_BIND` and
`UPDATER_PORT` to change the Compose host bind address and port.

If build DNS fails on the Linux bridge network, a trusted local build can use
the host network instead:

```sh
UPDATER_BUILD_NETWORK=host docker compose up -d --build
```

<details>
<summary>Install from a GitHub Release when available</summary>

Download `compose.yaml` and `SHA256SUMS` from a
[release](https://github.com/bxn-dev/kernfyr/releases) into the same directory:

```sh
sha256sum -c SHA256SUMS && docker compose up -d
```

The image is pinned by digest. A private GHCR image requires package read
access and prior `docker login ghcr.io`; see
[registry authentication](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry#authenticating-to-the-container-registry).

</details>

### Connect a system

1. Select **System hinzufügen** and choose how to transfer the agent over a
   trusted connection:
   - **Lokale Dateien** (localhost or SSH tunnel): copy `install.sh` and the
     matching agent to one directory on the guest. Use `dpkg --print-architecture`
     on the guest to identify the right file.
   - **Per Download**: the guest needs `curl` and must be able to reach the
     controller at the URL shown in the command. On the guest, `127.0.0.1`
     points to the guest itself.
2. Follow the generated instructions to verify the installer and run it
   **as root on the guest**. The agent runs as root and can change the host.
3. Allow TCP port 9443 on the guest **only from the controller**. Select
   **Weiter**, enter the guest address and verify the printed agent fingerprint
   through a trusted channel. Enter the fingerprint and select **Verbinden**.

Controller and agent pin each other's identities for their WSS connection.
The installer pins the controller; enrollment pins the agent.

### Supported guests

- **Systems:** Debian 12/13, Ubuntu 22.04/24.04/26.04/26.10, Proxmox VE 8/9
  and Raspberry Pi OS 12/13.
- **Agents:** Both controller images include amd64, arm64 and armhf binaries.
  Guests need systemd and `libssl.so.3`.
- **For Compose stacks:** Install Docker Engine and the Compose plugin on the guest.
  The controller does not need access to the guest's Docker socket.

APT sources must use the installed release's fixed codename; Proxmox and
Raspberry Pi OS also require their respective vendor archive. Floating suites
and sources for other releases block APT operations.

## Maintain your fleet

Under **Systeme**, select a host to inspect its packages, Docker stacks,
systemd services and agent. Follow current work and review **Verlauf** for
previous operations. Kernfyr shows when a reboot is required, but does not
reboot systems or perform release upgrades.

<details>
<summary>Mobile systems view</summary>

<img src="docs/images/mobile.png" width="320" alt="Mobile systems view showing services on Fjord">

</details>

### Inventory

Under **Inventar**, search APT packages, Compose stacks, services and images,
or filter by system. For example, search for `openssl` and expand the package
to see where it is installed; stack entries link to their details. Inventory
shows the last reported data, including for offline systems. It does not scan
or change systems.

![Inventory with the OpenSSL package expanded across four systems on the left and Docker stacks on the right](docs/images/inventory.png)

### Docker

The **Docker** canvas connects hosts to their Compose stacks. Automatic updates
require running services, matching local Compose files and images that can be
pulled anonymously. Builds and digest pins are not supported. Floating tags
such as `latest` can cross major versions.

<details>
<summary>Docker canvas: Nextcloud update on Atlas</summary>

![Docker canvas showing a running Nextcloud update on Atlas](docs/images/docker.png)

</details>

### Jobs

Under **Jobs**, choose APT packages and Docker services separately. Run jobs
manually, daily or weekly. The **Alle** group includes future systems too.

For a custom group, select **Erst auf einem erreichbaren System testen**.
Kernfyr runs the job on the first reachable, eligible system (**Vorabtest**).
The other systems proceed only if that test succeeds.

<details>
<summary>Jobs: pilot test and OpenSSL check</summary>

![Jobs showing an expanded successful pilot test on Atlas and a manual OpenSSL check on Fjord in the Testsysteme group](docs/images/jobs.png)

</details>

To check for OpenSSL updates without installing anything:

1. Under **Jobs**, choose **Gruppe erstellen**, name it **Testsysteme** and
   add a test system. Select **Speichern**.
2. Choose **Job erstellen**, name it **OpenSSL prüfen**, select **Testsysteme**
   and **Nur prüfen**.
3. Under **APT-Pakete**, choose **Nur Auswahl** and select `libssl3` and
   `openssl` if installed. Set **Docker** to **Nicht einbeziehen** and
   execution to **Manuell**.
4. Select **Speichern**, then **Starten** and inspect the result.

> [!WARNING]
> APT updates can interrupt services, change dependencies or remove packages.
> Review the scope and global **Einstellungen** before updating. By default,
> required removals for full Proxmox and Raspberry Pi OS updates, `autoremove`
> and `autoclean` are enabled. Cleanup runs system-wide after an APT update,
> even for a package selection and even if the update fails. Keep backups and
> test on a non-critical system first; there is no automatic rollback.

## State and backups

The Compose `storage` volume at `/app/storage` holds the SQLite database,
application key and controller identity. Stop the controller before making a
filesystem-level backup, then back up the entire volume together in a secure
location. Losing the identity affects agent pairings. When updating, retain
the existing Compose project name and `storage` volume; do not start a separate
installation by mistake.

## CI

[CI](https://github.com/bxn-dev/kernfyr/actions/workflows/ci.yml) runs on pull requests, pushes to `main` and
stable `vMAJOR.MINOR.PATCH` tags. It runs ShellCheck, Rust formatting, Clippy,
tests, frontend checks and native `linux/amd64` and `linux/arm64` image smoke
tests covering all three guest binaries. A new tag matching the workspace
version publishes both tested variants as `ghcr.io/bxn-dev/kernfyr:vX.Y.Z`
and creates a GitHub Release with `compose.yaml` and `SHA256SUMS`. There is
no floating `latest` tag.

## Development

The controller uses Laravel for Rust with Inertia and React, without PHP.
The agents are standalone Rust programs. For local setup, use Rust 1.99 or
later, a current Node.js 24 release and the `laravel` CLI. See the
[development commands](AGENTS.md#commands) to start the app without Docker.

Run the checks from the repository root:

```sh
cargo test --workspace
npm ci
npm run types:check
npm run check
npm run build
```
