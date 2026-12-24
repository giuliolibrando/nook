<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="Nook Logo">
</p>

<h1 align="center">Nook</h1>

<p align="center">
  <strong>Cross-platform connection manager for SSH, RDP, VNC, SPICE, MOSH, Telnet, Serial, Kubernetes, Proxmox VE, and Zero Trust — with built-in MCP support for AI agents.</strong>
</p>

<p align="center">
  <a href="https://github.com/giuliolibrando/nook/actions/workflows/ci.yml"><img src="https://github.com/giuliolibrando/nook/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/giuliolibrando/nook/releases"><img src="https://img.shields.io/github/v/release/giuliolibrando/nook?include_prereleases&label=release&color=2f6df6" alt="Release"></a>
  <img src="https://img.shields.io/badge/Tauri%202-Svelte%205%20%2B%20Rust-ff5200" alt="Tauri 2 + Svelte 5 + Rust">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-blue" alt="GPL-3.0 License"></a>
</p>

---

**Nook** is a desktop connection manager built with **Tauri 2**, **Svelte 5**, and **Rust**. It runs on the [`rustconn-core`](crates/rustconn-core/) engine from [RustConn](https://github.com/totoshko88/RustConn) (full TOML config compatibility) and adds a unified UI for macOS, Linux, and Windows.

<p align="center">
  <img src="assets/screenshots/welcome.jpg" alt="Nook workspace" width="880">
</p>

## What it does

- **Protocols:** SSH, SFTP (dual-pane), RDP, VNC, MOSH, SPICE, Telnet/Serial, WinRM, Kubernetes, and custom/zero-trust CLI sessions.
- **MCP Server for AI Agents:** Expose your connections and sessions to AI agents via the Model Context Protocol (MCP) so they can query infrastructure and run tasks through Nook.
- **Dynamic Infrastructure:** Auto-discover Proxmox VE nodes, VMs, and LXC containers (or use custom discovery scripts).
- **Kubernetes Clusters:** Browse namespaces and pods through `kubectl` on this computer or on an SSH server, and open a shell in the container you choose.
- **Unified Workspace:** Tabs, split panes, broadcast input, snippets, command palette (`Cmd/Ctrl+P`), and live host monitoring.
- **Vaults & Sync:** macOS Keychain, Linux `libsecret`, KeePassXC, Bitwarden, 1Password, `pass`, Passbolt, Proton Pass, and folder-based cloud sync.
- **Import / Backup:** Import from SSH Config (`~/.ssh/config`), Ansible Inventory, Remmina, Asbru-CM, Royal TS, MobaXterm, PuTTY, mRemoteNG, `.rdp` files, CSV, and native `.rcn` archives.

## Screenshots

| Terminal & Monitoring | Dynamic Tree |
| :---: | :---: |
| ![Terminal](assets/screenshots/terminal-activities.jpg) | ![Tree](assets/screenshots/tree-context-menu.jpg) |

| Connection Editor | Settings |
| :---: | :---: |
| ![Editor](assets/screenshots/connection-editor.jpg) | ![Settings](assets/screenshots/settings.jpg) |

| Snippets & Scripts |
| :---: |
| ![Snippets & Scripts](assets/screenshots/snippets-scripts.jpeg) |

## Installation

Download the latest build from [GitHub Releases](https://github.com/giuliolibrando/nook/releases):

- **macOS (Apple Silicon):** Open `Nook_0.1.01_aarch64.dmg` and drag Nook to `/Applications`.  
  *(Unsigned build: if Gatekeeper blocks it, run `xattr -cr /Applications/Nook.app`.)*
- **Linux (`x86_64`):** Install `.deb` (`sudo apt install ./Nook_0.1.01_amd64.deb`) or run the `.AppImage`.
- **Windows (`x86_64`):** Run the `.msi` installer or `.exe` setup.

## Development

Requires **Rust** `1.99+` and **Node.js** `22+`.

```bash
git clone [https://github.com/giuliolibrando/nook.git](https://github.com/giuliolibrando/nook.git)
cd nook
npm ci
npm run tauri dev
```

For production builds: `npm run tauri build` (bundles are written to `target/release/bundle/`).

## Credits & License

Built on [`rustconn-core`](crates/rustconn-core/) from **[RustConn](https://github.com/totoshko88/RustConn)** by [Anton Isaiev (`totoshko88`)](https://github.com/totoshko88).

Licensed under **GPL-3.0-or-later** — see [LICENSE](LICENSE) and [NOTICE](NOTICE).