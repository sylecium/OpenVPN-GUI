# OpenVPN GUI

[![License: MIT](https://img.shields.io/badge/License-MIT-black.svg)](https://opensource.org/licenses/MIT)
[![Rust](https://img.shields.io/badge/Rust-1.75+-black?logo=rust)](https://www.rust-lang.org/)
[![Node](https://img.shields.io/badge/Node-LTS-black?logo=node.js)](https://nodejs.org/)
[![Tauri](https://img.shields.io/badge/Tauri-2.0-black?logo=tauri)](https://tauri.app/)

OpenVPN GUI is a modern desktop application built with **Tauri 2** (TypeScript frontend, Rust backend). On Linux, it communicates with a separate **`openvpn-gui-daemon`** service over a **Unix socket**. This architecture ensures that the GUI does not require elevated privileges to manage OpenVPN processes.

![OpenVPN GUI Interface](openvpn-gui-v.0.1.3.png)

## Key Features

- **Secure Profile Management**: Import and manage `.ovpn` profiles with custom display names and folder-based grouping, from the GUI or `openvpn-cli`.
- **Advanced Organization**: Support for **drag-and-drop** reordering of profiles and groups.
- **Real-time Monitoring**: Live OpenVPN log streaming with integrated terminal controls and a premium status indicator.
- **Collapsible Workspace**: Foldable logs and history sections to focus on what matters.
- **Traffic Statistics**: Instant bitrate and session-total data (download/upload) captured via `/proc/net/dev` for `tun`/`tap` interfaces.
- **Auto-Update**: Seamlessly stay up to date with built-in version checking and automated installation.
- **Session History**: Persistent event log tracking connection attempts and status changes.
- **Modern UI**: Responsive design with high-contrast **light** and **dark** modes, featuring subtle animations for a premium feel.


## Architecture

The application is split into three main components to ensure privilege separation and security.

```ansi
┌─────────────┐   Tauri IPC    ┌──────────────┐   Unix socket    ┌────────────────────┐
│  Frontend   │ <────────────> │ Tauri Core   │ <──────────────> │ openvpn-gui-daemon │
│   (TS)      │    invoke()    │   (Rust)     │   JSON / Unix    │  (System Service)  │
└─────────────┘                └──────────────┘                  └─────────┬──────────┘
                                                                           │ spawns
                                                                           v
                                                                   ┌──────────────────┐
                                                                   │  openvpn binary  │
                                                                   └──────────────────┘
```

1. **Frontend**: A lightweight TypeScript interface running inside the Tauri WebView.
2. **Tauri Core**: Orchestrates the UI window and acts as a bridge for the Unix socket communication.
3. **System Daemon**: A dedicated Rust service that imports the selected `.ovpn` profile into **NetworkManager** and activates it, so the session shows up as a VPN in the GNOME menu (and in `nmcli`). It requires administrative rights for network configuration. OpenVPN logs are read from the journal (`nm-openvpn`).

## Security Model

The `openvpn-gui-daemon` uses `SO_PEERCRED` to verify the identity of the connecting user. Only the user specified in the configuration (`allowed_uid`) can control the VPN. Home directories stay writable for the daemon because NetworkManager's importer extracts inline certificates next to the profile.

## Prerequisites

- **OpenVPN v2.x** (v3 is not currently supported)
- **NetworkManager** with its OpenVPN plugin (`network-manager-openvpn` on Debian/Ubuntu, `NetworkManager-openvpn` on Fedora)
- **Rust** toolchain (for building from source)
- **Node.js** and **npm** (for frontend development)
- **Systemd**-based Linux distribution

## Installation

The recommended way to install OpenVPN GUI is using the pre-built packages available on the [GitHub Releases](https://github.com/sylecium/OpenVPN-GUI/releases) page.

### 1. Using Pre-built Packages

#### Debian / Ubuntu (`.deb`)
Download the `.deb` package and install it using `apt` (which handles dependencies automatically):
```bash
sudo apt update
sudo apt install ./openvpn-gui_0.1.3_amd64.deb
```

#### Fedora / RHEL / CentOS (`.rpm`)
Download the `.rpm` package and install it using `dnf`:
```bash
sudo dnf install ./openvpn-gui-0.1.3-1.x86_64.rpm
```

> **Note**: The packages automatically handle the installation of the `openvpn-gui-daemon` binary, the systemd service configuration, and the initial setup of the communication socket. On install and upgrade, `allowed_uid` is set from the user who launches the installation (`SUDO_USER`, `PKEXEC_UID`, or the terminal login). When those are missing, the active graphical session is used, so a domain account is not replaced by the first local user in `/etc/passwd`.

### 2. Building from Source (Advanced)

If you prefer to build the application manually, follow these steps:

#### Building the GUI Package
```bash
npm install
npm run build:deb # Produces a .deb package in src-tauri/target/release/bundle/deb
```

#### Installing the Daemon Manually
If you are not using the `.deb` or `.rpm` packages, you must install the backend service manually:
```bash
npm run daemon:install
```

This script will:
- Compile `openvpn-daemon` and `openvpn-cli` in release mode.
- Install the daemon to `/usr/sbin/openvpn-gui-daemon` and the CLI to `/usr/bin/openvpn-cli`.
- Configure `/etc/openvpn-gui/daemon.toml` with your current **UID**.
- Setup and start the **systemd** service.

To check the service status:
```bash
npm run daemon:status
```

## Command line

`openvpn-cli` is installed with the package (`/usr/bin/openvpn-cli`) and by `npm run daemon:install`. It uses the same profile catalog as the GUI (`~/.config/openvpn-gui/recent.json`) and the same daemon socket for the session.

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

To start the application in development mode with hot-reload:

```bash
npm run tauri dev
```

## Release Workflow

This project uses **Conventional Commits** and **GitHub Actions** for automated releases.

To prepare a new release:
1. Run `npm run release -- <patch|minor|major>` to bump versions and create a tag.
2. Run `git push origin main --tags` to trigger the CI.

The GitHub Action will automatically:
- Build the application and the daemon.
- Package the `.deb` and `.rpm` installers.
- Create a **GitHub Release** with auto-generated change logs.

## Troubleshooting

### Socket Access Issues
If the GUI cannot connect to the daemon, verify the permissions of the communication socket:
```bash
ls -la /run/openvpn-gui/
```
The directory should be traversable (`0755`) and the socket writable. Access is enforced by the daemon via **UID verification**.

## License

This project is licensed under the **MIT License**.
