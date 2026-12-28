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

The additions below describe the **local development version after 0.6.0**,
not a release. Device checks used isolated disposable VMs or simulators, not
production hardware; this is not production validation.

- Agent 0.7.0 adds Proxmox Backup Server 3/4 and OpenMediaVault 7/8: APT
  updates only, without release upgrades or automatic restarts. On Debian 13
  with vendor packages, VM tests updated Proxmox Backup Server 4.2.16-2 to
  4.2.16-3 and OMV APT packages while OMV remained 8.9.6-1. Both had empty
  update rescans and clean `dpkg --audit` results.
- Direct connections support manual checks and explicitly confirmed updates for
  OPNsense 26.7.x, Home Assistant OS and TrueNAS CE 25.10.x over HTTPS/WSS,
  OpenWrt 25.12.x over SSH, and experimental Unraid 7 stable, pfSense CE/Plus
  and DSM 7.2+ within 7.x. There are no automated appliance updates.

1. Open **Add system** and select **Linux with agent** as the system type.
   Under **Installation method**, select **Local files** and copy `install.sh`
   and the matching agent into the same directory on the guest. **Download**
   also works if the guest can reach the controller with `curl`.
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

## Direct appliances (development)

In **Add system**, choose **Connect directly · no agent**, select the type and
provide its address and credentials. Use normal TLS certificate verification,
or independently verify and enter a private certificate's SHA-256 fingerprint.
Recheck the device, review the offered version and impact, then explicitly
confirm each supported update within 30 minutes. A restart may be needed;
Kernfyr checks the version after the update. Check recovery and backups before
proceeding.

To change access, open **Access → Change credentials** and enter all credentials
again. Independently verify any certificate fingerprint or SSH host key. The
host stays the same; no job may be running. Unraid GraphQL can switch to SSH
and DSM SNMP to HTTPS for updates, including a port change. Kernfyr checks
the device and its identity before saving. History and backups remain, but any
open update approval expires: check again before installation. An SSH host-key
change on the same device requires separate confirmation after verification.

- **OPNsense 26.7.x:** An API key needs firmware, diagnostics and configuration
  backup access. Regular and vendor-offered major updates require a verified
  configuration backup. The controller retains the last verified backup;
  downloaded XML contains plaintext secrets. In a disposable VM using official
  OPNsense 26.7 nano, XML backup and download and the update to 26.7.11p3,
  including reboot and target-version verification, were confirmed. No other
  firmware or major upgrade was tested.
- **Home Assistant OS:** Use an admin long-lived access token and TLS, via a
  reverse proxy if needed. Supervisor, Core, OS and Apps updates require a
  protected full backup on the device. A manual backup is also available on the
  **Backup** tab. Kernfyr checks folders, Apps and database inclusion in backup
  metadata, keeps no backup copy and uses the password only for the operation.
  After a full backup, Kernfyr checks that previously running Apps have resumed;
  without confirmation, it does not start the update. It checks them again
  after the update. Supervisor and Apps require separate approval for the latest
  available version, which is not pinned; Core and OS use the selected version.
  Keep the password safe and a separate backup copy; no restore has been tested.
  An OS or Core update can interrupt automations. Official HA OS 18.4 in a local
  VM via TLS proxy reported Core 2026.12.3 and Supervisor 2026.12.4. Creating
  a password-protected full backup and checking its metadata from the Kernfyr
  UI succeeded. No real HA update was tested; update flows were simulated.
- **TrueNAS CE 25.10.x:** Use an API key for system information, updates and
  jobs. The configured update profile governs the offer; HA pairs and licensed
  systems are not supported. Back up configuration and data separately. An
  official TrueNAS CE VM updated from 25.10.8 to 25.10.10 using the GENERAL
  profile, with reboot, target version and rescan confirmed.
- **Unraid 7 stable (experimental):** Use SSH as root with a verified host key.
  Unraid checks its license directly with `releases.unraid.net`; Kernfyr does
  not receive it. Confirm separate USB boot stick and data backups before the
  update. Kernfyr verifies the plugin and ZIP with SHA-256, adds checks before
  and after download, and runs the vendor updater without force. This requires
  a compatible WebGUI plugin queue (tested on 7.4.1). Do not run any other
  update until the host has rebooted: direct CLI calls can bypass that queue.
  If blocked, check the license, array, plugins and pending restarts. No agent
  is installed. API v4 with `INFO:READ_ANY` only compares versions.
- **Synology DSM 7.2+ within 7.x (experimental):** Use HTTPS and an account
  permitted to update without interactive sign-in; do not disable 2FA. SNMPv3
  authPriv with SHA and AES remains check-only. Check first, then approve the
  download. After interruption, a NAS-acknowledged download can be resumed
  with a new check. The API cannot guarantee the staged package version: check
  it in DSM, confirm separate data and configuration backups and drive/pool
  health, then separately approve installation with the new plan.
  No force, promotion or unrelated package. A required reboot is checked using
  uptime.
- **OpenWrt 25.12.x:** Use SSH with an unencrypted login key, an independently
  verified Ed25519 host key and installed `owut`. Flash requires explicit
  approval, root and default `owut` settings without UCI overrides. Only newer
  patch releases within the same series are supported, without force. The
  official ASU service at `sysupgrade.openwrt.org` receives the device target
  and package list. Kernfyr checks the device, image, revision and package
  versions and verifies a `sysupgrade -b -` backup including network, Dropbear
  and access keys before flashing. Flashing and reboot interrupt the network:
  keep console access and a separate backup. An isolated official x86/64 ext4
  VM was updated from 25.12.6 to 25.12.7 r33553-be3d18fc70; new boot ID,
  host key, target version, current rescan and verified tar.gz download were
  confirmed.
- **pfSense CE/Plus (experimental):** The narrow regular stable update path
  requires root over SSH and a verified XML configuration backup. Even after
  rechecks it requires separate approval of the latest available version; the
  device reboots. A root check refreshes only package metadata with
  `pkg-static update`, without resetting logs or upgrading packages; without
  root it reads only the installed version. After XML backup, `pfSense-upgrade`
  runs without force but can update pkg and itself before the final plan
  comparison. After reboot, Kernfyr checks the package set and active packet
  filter. A manual XML backup reads `/cf/conf/config.xml` over SSH.

No actual Unraid, pfSense or DSM updates or user hardware were tested. In an
official disposable Unraid 7.4.1 VM without a license, version lookup worked
and OS installation was blocked. A test plugin exercised the native updater,
queue lock and stale-version checks. End-to-end tests used simulated devices.

For SSH use a separately verified Ed25519 host key and an unencrypted OpenSSH
login key; use a restricted account where root is not required. Kernfyr stores
only the last verified router configuration per device, encrypted. Downloads
contain plaintext secrets and must be protected.

The controller encrypts stored credentials with its application key. Back up
`APP_KEY` separately from the database and retain both for recovery. SSH and
SNMP checks require `ssh` and `snmpget` and create temporary credential files
on the controller; the Docker image includes both tools. Protect its temporary
storage and check for leftover files after an abnormal termination.

## Inventory

In **Inventory**, search by package, stack, service or image. Expand `openssl`
to see which systems have it installed. Offline systems show their last
reported inventory. For direct devices, search locally displayed components and
versions, such as `Home Assistant Core`; select a result to open the device.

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
