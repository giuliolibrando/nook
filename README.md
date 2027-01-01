<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="Nook Logo">
</p>

<h1 align="center">Nook</h1>

<p align="center">
  <strong>Cross-platform connection manager for SSH, SFTP, RDP, VNC, SPICE, Mosh, Telnet, Serial, WinRM, Kubernetes, Docker, Proxmox VE and cloud machines — with terminals you can share with an AI assistant.</strong>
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
  <img src="assets/screenshots/welcome.webp" alt="Nook welcome page" width="880">
</p>

## What it does

### Connections

- **Protocols:** SSH, SFTP, Mosh, RDP, VNC, SPICE, Telnet, Serial (macOS and Linux), WinRM, web pages, and any command-line tool as a Custom Command.
- **Kubernetes:** browse the namespaces and pods of a cluster through `kubectl`, on this computer or on an SSH server, and open a shell or the logs of the container you choose.
- **Proxmox VE:** list the VMs and containers of a server over SSH, with a wizard that tests the connection before saving it. Variables, logging, automation and the like are set once and hold for all of them.
- **Docker:** list the containers of a host over SSH, open a shell in the one you choose, read its logs, start, stop or restart it.
- **Tailscale and NetBird:** a folder with the devices of your private network, which of them are online, and SSH or RDP with a double click. No token is needed.
- **Cloud machines:** AWS Session Manager, Azure Bastion and Google Cloud IAP, through `aws`, `az` and `gcloud`, which you install yourself.
- **Dynamic scripts:** fill a folder with the hosts that your own script prints as JSON.
- **SSH logins:** keys, agent or password, chains of jump hosts, and host key checks on every hop.
- **New SSH keys:** create a key, with a passphrase if you want, in **Settings → Secrets & SSH Agent**.
- **Group logins:** give a group a username, password, key and jump host, and its connections use them.
- **Port forwarding:** local, remote and SOCKS forwards, saved with the connection.
- **Browse through a server (on macOS it needs version 14 or later):** a browser window whose pages go through an SSH server, for sites that only the server can reach, including the ones on its own `localhost`.
- **RDP:** the sound of the remote computer, folders of yours as drives in the session, picture quality, one-way clipboard, and the admin session. Drop files on the session and paste them on the remote computer, or save here the ones you copy there.
- **SPICE:** the desktop of a virtual machine, with TLS, a proxy, a shared folder and USB devices. It opens in `remote-viewer`, from the virt-viewer package, which you install yourself.
- **Port knocking:** for a server that opens its SSH port only after a sequence of TCP or UDP knocks.
- **Environments:** mark connections and groups as Production, Staging, Development or a name of your own, shown in the sidebar and in the tab. In those you protect, Production to begin with, Nook asks before it pastes several lines, runs a script or broadcasts what you type.
- **App Lock:** if you want, ask for a password when Nook starts and after a time without use, while the sessions keep running.
- **Diagnosis:** when a connection does not work, check what it needs one step at a time, from the name of the server to the login, with advice on what is wrong.
- **Wake-on-LAN:** turn on the computer of a connection from its menu.
- **Several at once:** select connections with `Cmd/Ctrl` or `Shift` to open, move, edit or delete them together.
- **Import:** SSH config, Ansible, PuTTY, MobaXterm, mRemoteNG, Remmina, Royal TS, Remote Desktop Manager, SecureCRT, Asbru-CM, libvirt, `.rdp`, `.vv`, CSV and RustConn `.rcn` files. Nook shows what it found, and you choose what to bring in.
- **Export:** all connections, a group or a selection, to an `.rcn` file that can carry the passwords, encrypted with a passphrase, or for OpenSSH, Ansible, Remmina, MobaXterm, Royal TS, SecureCRT, Asbru-CM, `.rdp` and CSV.

### Sessions

- **Workspaces:** open several sessions together in a saved layout, with split panes and input broadcast to all of them. The connections of a workspace or of a group can also be opened all at once, each in its own tab.
- **SFTP browser:** two panes, multi-select, transfers with progress and a Cancel button, and uploads of what you drop from the Finder or another file manager. Files dropped on an SSH terminal go to the folder the shell is in.
- **Separate windows:** move a tab to a window of its own and back; a terminal stays connected.
- **Monitoring:** CPU, memory, load and network of the host under its terminal, and a mark on background tabs with new output.
- **Search:** find text in the output of a terminal (`Ctrl+Shift+F`).
- **Automatic replies:** answer the prompts of a terminal, such as the password for `sudo`.
- **Snippets and scripts:** reusable commands with variables, and an optional confirmation before they run.
- **Recording:** record a terminal from its tab menu, or every session of a connection. Nook lists the commands with their output, time and folder, and in bash and zsh also their exit code. Save the whole session as `.cast` for asciinema, or its commands as Markdown, JSON Lines or plain text. What you type without seeing it, such as a password, is not recorded.
- **Share with a person:** give a link to a terminal, and others watch it live in their browser. Nobody sees anything until you let them in. You choose who may also type, and can take that back or remove them at any time. The connection is encrypted unless you turn that off.
- **Screenshots:** save a picture of a terminal from its right-click menu, with a preview to copy or delete it if you turn that on in Settings.
- **Logs:** keep a text log of the sessions of a connection.
- **Languages:** English, Chinese (Simplified), French, German, Italian, Japanese, Russian and Spanish, following the system or chosen in **Settings → General & Appearance**.
- **Keyboard:** a command palette (`Cmd/Ctrl+P`) and shortcuts you can change.

### Security

- **Vaults:** macOS Keychain, Linux Secret Service, KeePass (`.kdbx`) and KeePassXC, Bitwarden, 1Password, `pass`, Passbolt, Proton Pass, or an encrypted file.
- **Backup:** save the configuration to an archive, which is checked before it is restored.
- **Sync between computers:** keep connections, folders, snippets, scripts, workspaces, and preferences the same through a folder you share already (iCloud Drive, Dropbox, Nextcloud, Syncthing, a network drive). By itself, or only when you ask. No account and no server. Passwords only if you choose to, encrypted with a passphrase.
- **Group Policy:** on Windows, an administrator can decide what users may share, where passwords are saved, which sessions are logged, and more. See [Group Policy for Nook](packaging/windows/policies/README.md).

### Share with AI

Share a terminal, or all the terminals of a workspace, with an AI assistant over the Model Context Protocol (MCP):

- Nothing is shared until you choose it, as **read-only** or **read and write**.
- Nook asks before an assistant types into a terminal: allow once, allow all, or deny.
- One switch in **Settings → General & Appearance** turns the whole feature off, and another one turns off sharing with people.

The assistant connects through Nook itself, started as `nook mcp`: there is nothing else to install. **Settings → General & Appearance → Sharing** shows the exact command for Claude Code, and the configuration for other assistants. It works on macOS, Linux and Windows.

## Documentation

The [wiki](https://github.com/giuliolibrando/nook/wiki) explains each part of Nook, from the first connection to sync and sharing.

## Screenshots

| Workspace | Workspace Editor |
| :---: | :---: |
| ![Workspace](assets/screenshots/workspace-split.webp) | ![Workspace Editor](assets/screenshots/workspace-editor.webp) |

| SFTP | RDP |
| :---: | :---: |
| ![SFTP](assets/screenshots/sftp.webp) | ![RDP](assets/screenshots/rdp.webp) |

| Share with AI | New Connection |
| :---: | :---: |
| ![Share with AI](assets/screenshots/share-with-ai.webp) | ![New Connection](assets/screenshots/new-connection.webp) |

| Snippets & Scripts | Activities |
| :---: | :---: |
| ![Snippets & Scripts](assets/screenshots/snippets-scripts.webp) | ![Activities](assets/screenshots/activities.webp) |

| Settings |
| :---: |
| ![Settings](assets/screenshots/settings.webp) |

## Installation

Download the latest build from [GitHub Releases](https://github.com/giuliolibrando/nook/releases):

- **macOS (Apple Silicon):** Open the `.dmg` and drag Nook to `/Applications`.  
  *(Not signed by Apple: if Gatekeeper blocks it, run `xattr -dr com.apple.quarantine /Applications/Nook.app`.)*
- **Linux (`x86_64`):**
  - Debian and Ubuntu: `sudo apt install ./Nook_*_amd64.deb`
  - Fedora: `sudo dnf install ./Nook-*.x86_64.rpm`
  - Arch: `sudo pacman -U ./nook-*-x86_64.pkg.tar.zst`
  - Any other: run the `.AppImage`.
  - On the display of another computer: `ssh -C -X host nook`. Nook then draws in a lighter way by itself, and `-C` makes it faster on a slow network.
  - If the window stays empty or flickers, as with some NVIDIA cards and virtual machines, start it with `WEBKIT_DISABLE_DMABUF_RENDERER=1 nook`.
- **Linux (`arm64`):** The `.deb`, `.rpm` and `.AppImage` with `arm64` or `aarch64` in the name. They do not add the repository.
- **Windows (`x86_64`):** Run the `.msi` installer or `.exe` setup. The templates for Group Policy are in `Nook_policies.zip`.

### Updates on Linux

The `.deb` and the `.rpm` add the repository of Nook to the system, so new versions arrive with `sudo apt upgrade` or `sudo dnf upgrade`. [Keep it out](packaging/linux/README.md#packages-that-add-the-repository) if you prefer.

On Arch, or to install Nook without downloading a package first, [add the repository by hand](packaging/linux/README.md#adding-a-repository-by-hand).

## Development

Requires **Rust** `1.99+` and **Node.js** `22+`.

```bash
git clone https://github.com/giuliolibrando/nook.git
cd nook
npm ci
npm run tauri dev
```

For production builds: `npm run tauri build` (bundles are written to `target/release/bundle/`).

### Translations

The interface is written in English in the sources, and `src/locales/<language>.json` holds its translations. To add a language, copy `it.json`, name it after the language (`pl.json`), and translate the values: Nook finds the file by itself. `npm test` lists the texts that are missing or no longer used.

### Contributing

[CONTRIBUTING.md](CONTRIBUTING.md) says how to propose a change, [CHANGELOG.md](CHANGELOG.md) what is new, and [SECURITY.md](SECURITY.md) how to report a vulnerability in private.

## Credits & License

Nook is a fork of **[RustConn](https://github.com/totoshko88/RustConn)**, © 2024-2026 [Anton Isaiev](https://github.com/totoshko88), Ukraine, modified by Giulio Librando: the [`rustconn-core`](crates/rustconn-core/) engine comes from there, the interface is new. It is a separate project, and its problems are to be reported here.

Licensed under **GPL-3.0-or-later** — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
