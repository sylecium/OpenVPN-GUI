# OpenVPN GUI

[![License: MIT](https://img.shields.io/badge/License-MIT-black.svg)](https://opensource.org/licenses/MIT)
[![Rust](https://img.shields.io/badge/Rust-stable-black?logo=rust)](https://www.rust-lang.org/)
[![Freya](https://img.shields.io/badge/Freya-0.6-black)](https://freyaui.dev/)
[![Changelog](https://img.shields.io/badge/Changelog-Keep%20a%20Changelog-black)](CHANGELOG.md)

OpenVPN GUI is a native Linux desktop application written in **Rust** with [Freya](https://freyaui.dev/). It talks to a separate **`openvpn-gui-daemon`** service over a **Unix socket**, so the interface needs no elevated privileges to manage VPN sessions.

![OpenVPN GUI interface](openvpn-gui.png)

## Key Features

- **Profile management**: import `.ovpn` profiles (button or drag and drop), rename them and group them in folders, from the GUI or `openvpn-cli`.
- **Ordering**: drag and drop to reorder profiles and move them between folders.
- **Monitoring**: live OpenVPN logs, connection status and session history.
- **Traffic statistics**: bitrate and session totals read from `/proc/net/dev` for `tun`/`tap` interfaces.
- **Auto-update**: signed `.deb` and `.rpm` updates from GitHub Releases.
- **Light and dark themes**, in English and French.

> Screen reader support is limited: text fields do not expose their content or caret position.

## Architecture

The application is split into three main components to ensure privilege separation and security.

```text
┌──────────────────┐   Unix socket (JSON)   ┌────────────────────┐
│    openvpn-gui   │ <────────────────────> │ openvpn-gui-daemon │
│   openvpn-cli    │                        │  (system service)  │
└──────────────────┘                        └─────────┬──────────┘
                                                      │ nmcli
                                                      v
                                            ┌────────────────────┐
                                            │   NetworkManager   │
                                            └────────────────────┘
```

1. **Interface** (`ui-freya/`): the desktop application.
2. **CLI** (`src-tauri/crates/openvpn-cli`): the same actions from a terminal.
3. **System daemon** (`src-tauri/crates/openvpn-daemon`): imports the selected `.ovpn` profile into **NetworkManager** and activates it, so the session shows up as a VPN in the GNOME menu (and in `nmcli`). OpenVPN logs are read from the journal (`nm-openvpn`).

The shared protocol and profile catalog live in `src-tauri/crates/openvpn-ipc`.

## Security Model

The `openvpn-gui-daemon` uses `SO_PEERCRED` to verify the identity of the connecting user. Only the user specified in the configuration (`allowed_uid`) can control the VPN. Home directories stay writable for the daemon because NetworkManager's importer extracts inline certificates next to the profile.

## Requirements

- A **systemd**-based Linux distribution with **glibc 2.39** or later (Ubuntu 24.04, Debian 13 or equivalent)
- **OpenVPN 2.x** (3 is not supported)
- **NetworkManager** with its OpenVPN plugin (`network-manager-openvpn` on Debian/Ubuntu, `NetworkManager-openvpn` on Fedora)

## Installation

The recommended way to install OpenVPN GUI is using the pre-built packages available on the [GitHub Releases](https://github.com/sylecium/OpenVPN-GUI/releases) page.

### 1. Using Pre-built Packages

#### Debian / Ubuntu (`.deb`)
Download the `.deb` package and install it using `apt` (which handles dependencies automatically):
```bash
sudo apt update
sudo apt install ./openvpn-gui_*_amd64.deb
```

#### Fedora / RHEL / CentOS (`.rpm`)
Download the `.rpm` package and install it using `dnf`:
```bash
sudo dnf install ./openvpn-gui-*.x86_64.rpm
```

> **Note**: The packages automatically handle the installation of the `openvpn-gui-daemon` binary, the systemd service configuration, and the initial setup of the communication socket. On install and upgrade, `allowed_uid` is set from the user who launches the installation (`SUDO_USER`, `PKEXEC_UID`, or the terminal login). When those are missing, the active graphical session is used, so a domain account is not replaced by the first local user in `/etc/passwd`.

### 2. Building from Source (Advanced)

If you prefer to build the application manually, follow these steps:

Building needs a stable Rust toolchain and, on Debian/Ubuntu:

```bash
sudo apt install libfontconfig1-dev libfreetype-dev libegl-dev libgl-dev libgles-dev libwayland-dev libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1
```

#### Building the packages
```bash
cargo install cargo-generate-rpm --version 0.21.1 --locked
bash packaging/build-freya.sh # .deb and .rpm in ui-freya/target/packages/
```

The packages require the glibc of the machine that built them, or later.

#### Installing the Daemon Manually
If you are not using the `.deb` or `.rpm` packages, you must install the backend service manually:
```bash
bash packaging/install-daemon.sh
```

This script will:
- Compile `openvpn-daemon` and `openvpn-cli` in release mode.
- Install the daemon to `/usr/sbin/openvpn-gui-daemon` and the CLI to `/usr/bin/openvpn-cli`.
- Configure `/etc/openvpn-gui/daemon.toml` with your current **UID**.
- Setup and start the **systemd** service.

To check the service status:
```bash
sudo systemctl status openvpn-gui-daemon.service
```

## Command line

`openvpn-cli` is installed with the package (`/usr/bin/openvpn-cli`) and by `packaging/install-daemon.sh`. It uses the same profile catalog as the GUI (`~/.config/openvpn-gui/recent.json`) and the same daemon socket for the session.

```bash
openvpn-cli list
openvpn-cli add /path/to/profile.ovpn /path/to/other.ovpn
openvpn-cli import-gate pool/project/wz-01 my-gate
openvpn-cli label work --name "Office" --group "Work"
openvpn-cli connect work
openvpn-cli status
openvpn-cli disconnect
openvpn-cli remove work
```

`import-gate <workzone> <gate>` downloads the profile of a LADE VPN gate with the `lade` CLI (from the `PATH` or `/etc/lade/lade`), stores it under `~/.config/openvpn-gui/gates/` and groups it by workzone. Run it again to refresh the profile.

`rename <id> <new-path>` renames or moves the `.ovpn` file and updates the catalog. An `<id>` is a catalog path, a display name, or a file name. `connect` on another profile disconnects the current session first.

## Development

```bash
cargo run --manifest-path ui-freya/Cargo.toml
cargo test --manifest-path ui-freya/Cargo.toml
```

A debug build honours `OPENVPN_GUI_SOCKET`, to run the interface against a test daemon. `npm install` sets up the commit message hooks.

The previous Tauri interface (`src/`, `src-tauri/src/`) is kept until the native one is validated. It is no longer shipped.

## Release Workflow

The project follows [Conventional Commits](https://www.conventionalcommits.org/), [Semantic Versioning](https://semver.org/) and [Keep a Changelog](https://keepachangelog.com/).

1. Describe the changes under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md).
2. Run `npm run release -- <patch|minor|major>`: it bumps the versions, dates the changelog section, commits and tags.
3. Run `git push origin main --tags`.
4. GitHub Actions builds, signs and uploads the packages to a **draft** release whose notes are that changelog section. It fails if the section is missing.
5. Check the draft and publish it: installed applications are then offered the update.

## Troubleshooting

### Socket Access Issues
If the GUI cannot connect to the daemon, verify the permissions of the communication socket:
```bash
ls -la /run/openvpn-gui/
```
The directory should be traversable (`0755`) and the socket writable. Access is enforced by the daemon via **UID verification**.

## License

This project is licensed under the **MIT License**.
