<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="Nook Logo">
</p>

<h1 align="center">Nook</h1>

<p align="center">
  <strong>Modern, lightweight cross-platform connection manager for SSH, RDP, VNC, SFTP, Proxmox VE, Kubernetes &amp; more.</strong>
</p>

<p align="center">
  <a href="https://github.com/giuliolibrando/nook/actions/workflows/ci.yml"><img src="https://github.com/giuliolibrando/nook/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/giuliolibrando/nook/releases"><img src="https://img.shields.io/badge/release-v0.1.0-2f6df6" alt="Release v0.1.0"></a>
  <img src="https://img.shields.io/badge/Tauri%202-Svelte%205%20%2B%20Rust-ff5200" alt="Tauri 2 + Svelte 5 + Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="GPL-3.0 License"></a>
</p>

---

**Nook** is a fast, native desktop connection manager built with **Tauri 2**, **Svelte 5**, and **Rust**, powered by the headless [`rustconn-core`](crates/rustconn-core/) engine originally created for **[RustConn](https://github.com/totoshko88/RustConn)** by [Anton Isaiev (`totoshko88`)](https://github.com/totoshko88). Designed with a clean dark workspace inspired by modern code editors, Nook brings your terminals, remote desktops, SFTP file transfers, credential vaults, and dynamic infrastructure (such as Proxmox VE clusters) into one unified, responsive desktop application.

- **Built on [RustConn](https://github.com/totoshko88/RustConn):** Shares the core connection, protocol, vault, import/export, and sync engine of RustConn (`rustconn-core`) with full TOML config compatibility (`connections.toml`, `groups.toml`, `config.toml`), paired with a native Tauri 2 + Svelte 5 desktop UI.
- **Supported platforms:** **macOS** (Apple Silicon & Intel), **Linux** (`x86_64` `.deb` / `.AppImage`), and **Windows** (`x86_64` `.msi` / `.exe` via WebView2 & ConPTY).

<p align="center">
  <img src="assets/screenshots/welcome.jpg" alt="Nook Welcome workspace and connection tree" width="880">
</p>

---

## Screenshots

| SSH Terminal, Activities &amp; Live Host Monitoring | Dynamic Tree, VMs / LXC &amp; Session Sharing |
| :---: | :---: |
| ![SSH Terminal, Activities panel, and live host monitoring](assets/screenshots/terminal-activities.jpg) | ![Proxmox VE dynamic tree and right-click context menu](assets/screenshots/tree-context-menu.jpg) |

| 6-Section Connection Editor &amp; Font Awesome 7 Picker | Unified Settings &amp; Workspace Preferences |
| :---: | :---: |
| ![Connection editor with offline Font Awesome 7 icon picker](assets/screenshots/connection-editor.jpg) | ![Unified Settings view](assets/screenshots/settings.jpg) |

---

## Features

### Supported Protocols

| Protocol | Engine | Highlights |
| :--- | :--- | :--- |
| **SSH** | Native PTY + `xterm.js` | Jump hosts (`-J` / multi-hop chains), `ProxyCommand`, `ControlMaster`, agent forwarding, X11 / Waypipe, MPTCP, startup commands with automatic PTY (`-t`), FIDO2 Security Keys (`sk-ed25519`), `SSH_ASKPASS` injection |
| **SFTP** | Built-in dual-pane browser | Local & remote file listing, recursive upload/download, rename, delete, mkdir, remote file editing, tilde expansion |
| **RDP** | Embedded `IronRDP` canvas | Native canvas rendering, dynamic resize, NLA toggle, certificate verification & change warnings, clipboard sync, `Ctrl+Alt+Del`, View-Only mode |
| **VNC** | Embedded RFB canvas | Native canvas rendering, scale-to-fit, View-Only mode, clipboard sync, keyboard/mouse capture |
| **MOSH** | Native PTY (`mosh`) | Roaming-friendly SSH sessions |
| **SPICE** | External viewer | `remote-viewer` / `virt-viewer` launch integration |
| **Telnet / Serial** | Native PTY | Network gear & serial console access |
| **WinRM** | Native PTY (`evil-winrm`) | Windows PowerShell remote sessions |
| **Kubernetes** | Native PTY (`kubectl exec`) | Interactive pod shells |
| **Zero Trust / Custom** | Native PTY | AWS SSM, GCP IAP, Azure Bastion, Cloudflare, Tailscale, Teleport, Boundary, or any custom CLI command |
| **Web** | Built-in / External browser | Quick access to web consoles, plus **Open Browser via SSH Tunnel** (SOCKS proxy) |

### Workspace & Productivity

- **Titlebar-Integrated Tabs & Split View:** Clean macOS overlay traffic lights, tab pinning, colored tab groups, horizontal & vertical split panes, and full keyboard navigation.
- **Broadcast Input (`BC`):** Toggle broadcast mode per tab to send keystrokes to multiple terminals simultaneously with a high-visibility `BC` tab indicator.
- **Command Palette & Quick Connect:** Instant fuzzy search across connections, snippets, and actions (`Cmd/Ctrl+P`), plus ad-hoc one-shot connections (`Cmd/Ctrl+Shift+Q`).
- **Connection Tree & Custom Icons:** Resizable sidebar, nested folders with drag-and-drop organization, Favorites, Tag chips, live green status dots, distinct icons for nodes / VMs / LXC containers, and a built-in **Font Awesome 7** icon picker (**1,994** Solid & Brand icons + Emojis, bundled 100% offline).
- **Dynamic Folders (Proxmox VE & Scripts):** Automatically discover Proxmox VE cluster nodes, QEMU virtual machines, and LXC containers with one-click refresh and automatic PTY / jump-host routing — or plug in your own discovery script.
- **Live Host Monitoring:** Agentless remote metrics status bar displaying CPU, RAM, Disk, Network RX/TX, Load Average, and system info.
- **Snippets & Scripts:** Organize reusable commands into collapsible folders (with right-click Rename/Delete), run them directly in the active terminal, or copy with one click.
- **Activities Panel:** Collapsible live overview of Active Sessions, Tunnels & Port Forwards, Background Tasks, Recent History, and Alerts & Metrics.

### Security & Credential Vaults

- **Unified Password Source Selector:** Choose per-connection between `Prompt`, **macOS Keychain** / **Linux `libsecret`**, any configured named vault profile, `Inherit (from group)`, or `None (SSH key / agent)` directly in the Connection Editor.
- **Multi-Backend Support:** macOS Keychain, Linux Secret Service (`libsecret`), Bitwarden CLI (multi-profile), KeePassXC (`.kdbx`), 1Password CLI, `pass`, Passbolt CLI, Proton Pass CLI, and Portable Encrypted File.
- **Inline Unlock & Reveal:** Click the eye icon in **Edit Connection** to unlock a locked vault and reveal stored passwords on demand; secrets are held in `secrecy::SecretString` / `zeroize::Zeroizing` memory and never logged.
- **SSH Agent Manager:** Inspect running SSH agent keys, start `ssh-agent`, and add/remove keys from `~/.ssh` directly in **Settings → Secrets & SSH Agent**.
- **6-Section Connection Editor:** Full control over Basic settings, Protocol options, Variables & Custom Properties, Session Logging, Automation (Expect Rules, Auto-Scripts, Macros, Pre/Post-Connect tasks, Output Filters), and Advanced networking (Wake-on-LAN, Port Knocking, Auto-Retry, Highlight Rules, Per-Connection Theme Overrides).

### Import, Backup & Sync

- **Built-in Importers:** Import hosts from SSH Config (`~/.ssh/config`), Ansible Inventory, Remmina, Asbru-CM, Royal TS, MobaXterm, PuTTY, mRemoteNG, `.rdp` files, CSV, and native `.rcn` archives.
- **Cloud Sync & Backup:** Sync connections via any shared folder (iCloud, Syncthing, Nextcloud, Dropbox, Google Drive) and export/restore full ZIP settings backups.

---

## Keyboard Shortcuts

| Action | macOS | Linux / Windows |
| :--- | :--- | :--- |
| Command Palette | `Cmd + P` | `Ctrl + P` |
| New Connection | `Cmd + N` | `Ctrl + N` |
| Quick Connect | `Cmd + Shift + Q` | `Ctrl + Shift + Q` |
| Open Local Shell | `Cmd + Shift + T` | `Ctrl + Shift + T` |
| Filter Connections | `Cmd + F` | `Ctrl + F` |
| Split Right / Down | `Cmd + Shift + S` / `Cmd + Shift + H` | `Ctrl + Shift + S` / `Ctrl + Shift + H` |
| Close Active Tab | `Cmd + W` | `Ctrl + W` |
| Settings | `Cmd + ,` | `Ctrl + ,` |
| Toggle Sidebar | `F9` | `F9` |
| Rename Selected Connection | `F2` | `F2` |

All shortcuts can be customized in **Settings → Shortcuts**.

---

## Installation

Download the latest build for your platform from the [GitHub Releases](https://github.com/giuliolibrando/nook/releases) page:

- **macOS (Apple Silicon):** Download `Nook_0.1.0_aarch64.dmg`, open it, and drag **Nook.app** into `/Applications`.
  > **Note (unsigned development build):** On first launch macOS Gatekeeper may block unsigned apps. Clear the quarantine flag with:
  > ```bash
  > xattr -cr /Applications/Nook.app
  > ```
- **Linux (`x86_64`):** Download either the `.deb` package (`sudo apt install ./Nook_0.1.0_amd64.deb`) or the portable `.AppImage` (`chmod +x Nook_0.1.0_amd64.AppImage && ./Nook_0.1.0_amd64.AppImage`).
- **Windows (`x86_64`):** Download and run either the `.msi` installer (`Nook_0.1.0_x64_en-US.msi`) or the NSIS setup executable (`Nook_0.1.0_x64-setup.exe`). Uses the built-in Windows WebView2 runtime and OpenSSH client.

---

## Building from Source

### Prerequisites

- **Rust** `1.99+` (matching `rust-toolchain.toml`)
- **Node.js** `22+` and `npm`
- **Windows only:** Microsoft C++ Build Tools (MSVC) and WebView2 Runtime (pre-installed on Windows 10/11).
- **Linux only** (Debian/Ubuntu):
  ```bash
  sudo apt-get install -y \
    libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
    librsvg2-dev patchelf pkg-config libssl-dev libdbus-1-dev file
  ```

### Run in Development Mode

```bash
git clone https://github.com/giuliolibrando/nook.git
cd nook
npm ci
npm run tauri dev
```

### Run Tests & Quality Checks

```bash
# Frontend: Vitest unit/component suite + Svelte/TypeScript type check + Vite production build
npm run test
npm run check
npm run build

# Backend: Rust formatting, strict clippy (pedantic + nursery + deny unsafe), and unit/CRUD tests
cargo fmt -p nook-app -- --check
cargo clippy -p nook-app --all-targets -- -D warnings
cargo test -p nook-app
```

### Build Production Bundles

```bash
# macOS (.app + .dmg)
npm run tauri build -- --bundles app,dmg

# Linux (.deb + .AppImage)
npm run tauri build -- --bundles deb,appimage

# Windows (.msi + NSIS .exe)
npm run tauri build -- --bundles msi,nsis
```

Built bundles are written to `target/release/bundle/`.

---

## Architecture

```text
nook/
├── .github/workflows/       # CI (ci.yml) & cross-platform release builds (release.yml)
├── assets/screenshots/      # Repository screenshots
├── crates/rustconn-core/    # Headless connection, protocol, Proxmox, vault & sync engine
├── src/                     # Svelte 5 + TypeScript + Vite + xterm.js + Font Awesome 7 UI
└── src-tauri/               # Tauri 2 Rust backend (PTY, IronRDP/VNC, SFTP, Vault bridge, Ops)
```

---

## Credits & Upstream Attribution

Nook stands on the shoulders of **[RustConn](https://github.com/totoshko88/RustConn)**, created and maintained by **[Anton Isaiev (`totoshko88`)](https://github.com/totoshko88)** and the RustConn contributors.

- The headless engine in [`crates/rustconn-core/`](crates/rustconn-core/) is derived from upstream `rustconn-core` (protocol builders, embedded IronRDP & VNC clients, credential vault backends, importers/exporters, monitoring, automation, and cloud sync), extended with additional local features (such as Proxmox VE discovery, dynamic folders, multi-profile vaults, and session sharing).
- If you are looking for the original GTK4 / libadwaita desktop application and `rustconn-cli`, please visit and support the upstream **[RustConn repository](https://github.com/totoshko88/RustConn)**.

## License

Nook is free software licensed under the **GNU General Public License v3.0 or later (GPL-3.0-or-later)** — see [LICENSE](LICENSE) and [NOTICE](NOTICE) for full copyright and attribution notices.
