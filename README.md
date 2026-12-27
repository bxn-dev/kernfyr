<p align="center">
  <img src="public/kernfyr.svg" alt="Kernfyr" width="120">
</p>

# Kernfyr

Kernfyr is a self-hosted Rust controller for maintaining APT packages and
Docker Compose stacks across Linux VMs, LXC containers and hosts. Choose
individual packages or services, follow jobs live, and test group updates on a
pilot system first. Kernfyr does not reboot systems or perform release upgrades.

The interface is in German. Screenshots show demo data.

[Quick start](#quick-start) · [Supported guests](#supported-guests) ·
[Fleet and jobs](#maintain-your-fleet) · [Backups](#state-and-backups) ·
[CI](#ci) · [Development](#development)

![Systems view with four demo hosts and available APT updates for Atlas](docs/images/fleet.png)

## Quick start

The controller runs on Linux amd64 or arm64. Install Docker Engine and the
Compose plugin, then choose one of the following options.

### From a checkout

Run this from the repository root with BuildKit enabled:

```sh
docker compose up -d --build
```

### From a GitHub Release

When a release is available, download its `compose.yaml` and `SHA256SUMS`
into the same directory and run:

```sh
sha256sum -c SHA256SUMS && docker compose up -d
```

The release Compose file pins the controller image by digest. A private GHCR
image requires package read access and prior `docker login ghcr.io`; see
[GitHub's registry authentication guide](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry#authenticating-to-the-container-registry).

### Open the interface

Open [http://127.0.0.1:8080](http://127.0.0.1:8080) on the Docker host. For a
remote host, keep this tunnel open on your workstation and use the same URL:

```sh
ssh -N -L 127.0.0.1:8080:127.0.0.1:8080 USER@DOCKER-HOST
```

Create the administrator password before allowing anyone else access:
the first visitor can set it.
Compose binds to localhost by default and serves HTTP. For other access, use a
trusted network and a secured HTTPS reverse proxy.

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
3. Allow TCP port 9443 from the controller to the guest only. Enter the guest
   address and the printed agent fingerprint in the next step. Verify the
   fingerprint through a trusted channel.

Controller and agent pin each other's identities for their WSS connection.
The installer pins the controller; enrollment pins the agent.

### Supported guests

- **Systems:** Debian 12/13, Ubuntu 22.04/24.04/26.04/26.10, Proxmox VE 8/9
  and Raspberry Pi OS 12/13.
- **Agents:** Both controller images include amd64, arm64 and armhf binaries.
  Guests need systemd and `libssl.so.3`.
- **Docker:** Install Docker Engine and the Compose plugin on the guest.
  The controller does not need access to the guest's Docker socket.

APT sources must use the installed release's fixed codename; Proxmox and
Raspberry Pi OS also require their respective vendor archive. Floating suites
and sources for other releases block APT operations. Kernfyr shows when a
reboot is required.

## Maintain your fleet

Inspect hosts and updates under **Systeme**. The **Docker** canvas connects
hosts to their Compose stacks:

![Docker canvas showing four demo hosts and their Compose stacks](docs/images/docker.png)

Automatic Compose updates require running services, matching local Compose
files and images that can be pulled anonymously. Builds and digest pins are
not supported. Floating tags such as `latest` can cross major versions.

Under **Inventar** (`/inventar`), search installed APT packages and Compose
stacks across systems. For example, search for `openssl` and expand it to see
where it is installed. The inventory shows the last reported data, including
for offline systems. It does not scan or change systems.

Under **Jobs**, choose APT packages and Docker services separately, run jobs
manually, daily or weekly, and follow their results. A **Vorabtest** requires
a custom group: the first reachable, eligible system runs the job, and the
others proceed only after it succeeds. **Alle** includes future systems too.

![Jobs view with demo groups, scheduled checks and a pilot update](docs/images/jobs.png)

For a cautious first job, use **Gruppe erstellen** for one test system. Choose
**Job erstellen**, name it **OpenSSL prüfen**, and select that group and
**Nur prüfen**. Under **APT-Pakete**, choose **Nur Auswahl** and the installed
`openssl` package; set **Docker** to **Nicht einbeziehen**. Choose **Manuell**,
save, then select **Starten** and inspect the result.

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

[CI](.github/workflows/ci.yml) runs on pull requests, pushes to `main` and
stable `vMAJOR.MINOR.PATCH` tags. It runs ShellCheck, Rust formatting, Clippy,
tests, frontend checks and native `linux/amd64` and `linux/arm64` image smoke
tests covering all three guest binaries. A new tag matching the workspace
version publishes both tested variants as `ghcr.io/<owner>/<repo>:vX.Y.Z`
and creates a GitHub Release with `compose.yaml` and `SHA256SUMS`. There is
no floating `latest` tag.

## Development

The controller uses Laravel for Rust with Inertia and React, without PHP;
the agents are standalone Rust programs. For local setup and conventions,
see [AGENTS.md](AGENTS.md).
Useful checks from the checkout:

```sh
cargo test --workspace
npm ci
npm run types:check
npm run check
npm run build
```
