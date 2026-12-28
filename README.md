<p align="center">
  <img src="public/kernfyr.svg" alt="Kernfyr" width="80">
</p>
<h1 align="center">Kernfyr</h1>
<p align="center">
  <a href="https://github.com/bxn-dev/kernfyr/actions/workflows/ci.yml"><img src="https://github.com/bxn-dev/kernfyr/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
</p>

Kernfyr is a self-hosted web interface for updating systems.

![APT update running on Atlas](docs/images/fleet.png)

<details>
<summary>Mobile view</summary>

<img src="docs/images/mobile.png" width="320" alt="Services on Fjord">
</details>

## Quick start

On a Linux host (amd64 or arm64) with Docker Compose, save
[compose.yaml](https://github.com/bxn-dev/kernfyr/releases/latest/download/compose.yaml)
in an empty directory and run:

```sh
docker compose up -d
```

The first person to open [http://127.0.0.1:8080](http://127.0.0.1:8080) sets
the admin password.

For your own Compose file, use the `ghcr.io/bxn-dev/kernfyr` image tag from
the [release notes](https://github.com/bxn-dev/kernfyr/releases/latest).
Use `127.0.0.1:8080:8000` for the port mapping and mount a volume at `/app/storage`.

The interface defaults to English. Run `LANG=de docker compose up -d` to
start in German. **Settings → Language** overrides the default in this browser.

For a remote Docker host, forward the port over SSH first:

```sh
ssh -N -L 127.0.0.1:8080:127.0.0.1:8080 USER@DOCKER-HOST
```

<details>
<summary>Build from source</summary>

```sh
git clone https://github.com/bxn-dev/kernfyr.git
cd kernfyr
docker compose up -d --build
```

</details>

## Connect a system

Supported targets and updates:

- **Systems:** Debian 12/13, Ubuntu 22.04/24.04/26.04/26.10, Proxmox VE 8/9
  and Raspberry Pi OS 12/13 on hosts, VMs or LXC containers.
- **Agent architectures:** amd64, arm64 and armhf; systemd and `libssl.so.3`
  are required.
- **Updates:** APT packages and Docker Compose services.

A Rust agent runs as root on each managed system. APT sources must use the
installed release's codename. Proxmox VE and Raspberry Pi OS also require
their vendor repositories.

1. Open **Add system** → **Local files**. Copy `install.sh` and the agent
   matching the guest's architecture into the same directory on the guest.
   **Download** also works if the guest can reach the controller with `curl`.
2. Run the command shown in Kernfyr as root on the guest. It verifies the
   installer and starts the agent.
3. Allow only the controller to reach TCP port 9443 on the guest. Select
   **Next**, enter the guest address and the fingerprint printed by the
   installer, then select **Connect**.

## Update an agent

Each controller release includes the agent, which has its own version.
Select a system, open **Agent** and confirm the update. The paired controller
signs the binary. If the new agent fails to start or reconnect within 90
seconds, the previous version resumes.

For agents older than 0.6.0, repeat steps 1 and 2 above once. Keep
`/var/lib/updater-agent` to stay paired.

## Inventory

In **Inventory**, search by package, stack, service or image. Expand `openssl`
to see which systems have it installed. Offline systems show their last
reported inventory.

![OpenSSL inventory and Docker stacks](docs/images/inventory.png)

## Docker

Select a host in **Docker** and click **Check Docker** to find its Compose
stacks and check for new images. Automatic updates require running services,
matching Compose files on the host and images that Docker can pull without
signing in.

<details>
<summary>Nextcloud update on Atlas</summary>

![Nextcloud update on Atlas](docs/images/docker.png)
</details>

## Jobs

Jobs check or update APT packages and Compose services on demand, daily or
weekly. To check for OpenSSL updates without installing them, select
**APT packages** → **Selected only**, choose `openssl` and set **Action** to
**Check only**.

For a custom group, **Test on one online system first** runs the job on one
system. The others follow only if it succeeds.

By default, `autoremove` and `autoclean` run system-wide after an APT update,
even if it targets one package or fails.

<details>
<summary>OpenSSL check on Fjord</summary>

![Pilot test on Atlas and OpenSSL check on Fjord](docs/images/jobs.png)
</details>

## Backups

Stop the controller and back up the entire `storage` volume. It contains the
SQLite database, application key and controller identity.

---

[Local development](AGENTS.md#commands)
