# Changelog

What users notice in each version. The complete notes are on the [releases page](https://github.com/giuliolibrando/nook/releases).

## [0.12.1](https://github.com/giuliolibrando/nook/releases/tag/v0.12.1) – 2027-01-02

### Changed
- When an RDP or VNC session does not start, Nook says why in plain words, such as a wrong password, a locked account or a password that has expired, and in the language of the interface.
- **Back Up** asks where to save the file, and no longer puts it in Downloads by itself.
- Nook looks for a new version each time it starts, and says so when there is one. This can be turned off under **About & Updates**.
- The Sync and the Backup & Restore pages of the settings are shorter.
- For a client that is missing, the settings show the command that installs it on this system, ready to be copied, or the page to download it from.

### Fixed
- In the list of the vaults in Settings, each column is under its title.
- Importing an SSH config keeps the port forwards and the remote command of each host. Forms that a connection cannot hold are listed in the summary of the import.
- A saved connection used as a jump host keeps its own SSH options and its own proxy command.
- A recent entry whose connection was deleted opens the same computer again, or says that the connection no longer exists, in place of an empty Quick Connect.
- In the file browser, links to folders on the server open as folders.
- AI assistants no longer see port 0 for pods.
- Nook offers to sign in to AWS again also when an `aws login` session can no longer be renewed.
- On macOS, a window whose content ends unexpectedly is loaded again and no longer stays empty. On every system, a window that is still empty after ten seconds is loaded once more.

## [0.12.0](https://github.com/giuliolibrando/nook/releases/tag/v0.12.0) – 2027-01-01

### Added
- A setting, off by default, gives AI assistants access to all connections: they see and open every saved connection that has a terminal, and read every terminal, without sharing them one by one. Nook warns before it is turned on, still asks before anything is typed, and asks before a system in a protected environment is opened. The setting is not synced and does not come with a backup.
- In Settings you choose how environments are shown next to the names: full name, short name, one letter, a colored bar, or not at all. There you also add environments, rename or delete them everywhere at once, and choose their order, color and short name. Connections and groups choose among them, and can add one right there. A new one starts with a color that no other has and gets a short name by itself, and it can be protected from the start.
- A lock next to each environment chooses which ones are protected, until now only Production. There Nook asks before it pastes several lines, runs a script or snippet, or broadcasts what you type, and AI assistants have their limits. One that is protected cannot be deleted, and at least one always is.

### Changed
- In the menu of a tab, **Track Exit Codes** is now **Add Exit Codes to Recordings**, next to the recording itself. **Terminal Theme…** is gone from there, since it changed every terminal: the theme is in Settings, and each connection and group can have its own colors.
- The **Copy** menu of a connection and of a tab is shorter, and shows next to each entry what is copied.
- The release notes in Settings are shown with their titles, lists and links.
- Nook has a brighter icon, which stands out in a dark Dock or taskbar.

### Fixed
- The form of a Kubernetes cluster asks for the host when it is missing, and no longer for a pod.
- Diagnose looks at the server before the vault, so it says within seconds that a server does not answer, and it no longer waits for minutes on a vault that does not answer either.
- An RDP session that fails while its desktop changes size ends and says why, and no longer stays on the old picture.
- An RDP server cannot make Nook use up the memory with an enormous desktop: the limit is 8192x8192.

### Security
- On Linux, the libraries that talk to the desktop and to its keyring have the fixes for RUSTSEC-2026-0751 and RUSTSEC-2026-0752.

## [0.11.0](https://github.com/giuliolibrando/nook/releases/tag/v0.11.0) – 2026-12-31

### Added
- An import can update the connections that are already here: it shows what would change, and logins, passwords and addresses stay as they are.
- A group can have terminal colors, for all the connections in it that have none of their own.
- On a Mac, the disk image shows where to drag Nook.

### Fixed
- The monitoring of a slow server no longer catches up on the missed checks all at once.
- On Windows, a session starts again also when its terminal is full of text, and a shell that ends well is no longer shown as failed.
- An import reads the CSV files of Excel with semicolons or accents, `.tsv` files, exports saved again by an editor on Windows, and a path pasted in quotation marks.
- The colors of a connection reach its open terminal at once, and the bar of an ended session can be read on every background.
- The connections stay in the list when the file of the groups cannot be read.
- Rename, Move and the other small windows put the cursor in the first field.
- On Windows, Ctrl+Shift+C copies from the terminal, and a PowerShell script written in Nook keeps its accents.
- A terminal moved to a new window no longer shows its first line twice.

## [0.10.1](https://github.com/giuliolibrando/nook/releases/tag/v0.10.1) – 2026-12-31

### Added
- On Windows, a WinRM connection with HTTPS can accept a self-signed certificate.
- The arrow keys go from the search field to the servers found, and Enter opens one.
- Ctrl+A, or Cmd+A on a Mac, selects every server of the list.
- The window opens where it was closed, with the same size.
- The search finds servers by several words in any order, also those of their group: `milan web`.
- An address pasted as the host fills in the other fields too: `root@web:2222`, `ssh://root@web`, `ssh -p 2222 root@web`.
- Ctrl+Tab and Ctrl+Shift+Tab go to the next and the previous tab.
- In the SFTP browser the arrow keys move through the files and Enter opens one; an arrow shows how the list is sorted.

### Faster and lighter
- Nook starts faster, above all on Linux, and the program is smaller.
- Lists with thousands of connections open and are searched without a pause, with half the memory.
- Output is shown faster, most of all that of PowerShell on Windows, and Ctrl+C stops a long one at once.
- A folder with thousands of files opens at once in the SFTP browser.
- Deleting, moving or changing many servers together takes a moment, and changes all of them or none.
- A search in the output of a terminal takes half the time.
- Remote desktops are drawn faster, and use next to no processor time while their tab is hidden.
- A server that is turned off is told after the time chosen in the settings, 3 seconds: before, it took 13 with SSH and 30
  with RDP and VNC.

### Fixed
- A remote desktop that sends many pictures no longer fills the memory of the computer.
- After **Reconnect**, a terminal with a lot of output shows its new prompt at once.
- A terminal keeps all the output of a program that prints a lot.
- Emoji take the right space in the terminal, and one typed with a single key arrives whole.
- A session that ends well says so, and is no longer shown as an error.
- When a connection cannot start, Nook tells a closed port from a name that does not exist.
- The monitor of a server never repeats a login that was refused, and says in plain words when it loses the server.
- On Windows, a session counts as connected only once its login is over, and says why when it fails.
- In a VNC session, the characters typed with AltGr, or with Option on a Mac, such as `@` and `[`, arrive as they are.
- On Linux, Shift+Tab arrives in a VNC session.
- On Linux, a malformed D-Bus message from another program can no longer cut Nook off from the desktop or fill its memory.
- On macOS before 13.3 the program opens.
- On Windows, F5 and the other keys of a web browser no longer reload the window, which lost the open tabs.
- On Windows, Alt+F4 closes the window also from a terminal.
- On Windows, what is typed in the fields of Nook is no longer remembered and suggested as in a web browser.
- Files saved by Notepad or PowerShell on Windows can be imported, whichever encoding of Unicode they use.
- On Windows, a **Custom Command** connection runs its command, also with arguments of its own.
- On Windows, the dialogs that ask for a file or a folder belong to the window of Nook, open at once and are sharp on
  every screen.
- On Windows, a window that is taller than the screen no longer goes under the taskbar.
- On Windows, **Clients & Tools** tells how to get a program there, and lists only the ones that Nook can use. Mosh,
  which has no client for Windows, is no longer offered.
- Going from the dark theme back to **Follow System** changes the colours at once.
- With the **Slate Dark** theme the terminal is always dark.
- The button that has the keyboard focus is clearly visible in every theme.
- The path in the SFTP browser can be read in a narrow window too.
- In the SFTP browser `file2` comes before `file10`, and a folder is shown from its first file.
- The tab of an SFTP browser is no longer green when the server cannot be reached.
- Warnings, errors and stars are easier to read in the light and in the slate dark theme.
- A folder that cannot be opened in the SFTP browser no longer hides the one that was shown.
- A folder the server does not let you read is no longer shown as empty in the SFTP browser, nor left out of a download without a word.
- What the server refuses in the SFTP browser is told in plain words, in your language.
- **Track Exit Codes** no longer leaves a long coded line in the terminal.
- The command palette puts the closest names first, finds words in any order, and keeps the chosen row in view; `>` lists
  the commands only.
- Sorted by name, `web2` comes before `web10`.
- On Windows, the SFTP browser no longer lists the folders that Windows hides and nobody may open.
- Notices appear at the right, no longer over the line of the terminal where you type.
- On Windows, Nook opens two seconds sooner when it may share terminals with an AI assistant.
- The window of an AWS, Azure or Google Cloud machine names the field that is still empty as the field itself is called.
- The progress of a transfer counts the files too: with many small ones it no longer says 100% from the start.
- Screen readers announce every dialog and field with its name.
- The window no longer stops while a large local folder is read or deleted in the SFTP browser, or while the log of a
  long session is opened.
- Searches ignore accents: `citta` finds `Città`.
- MobaXterm sessions keep the accents in their names.
- An RDP server that does not answer is reported in the chosen language, with what to check.
- When Mosh or Telnet is missing, Nook gives the command that installs it.
- On Windows, the path of the `known_hosts` file is shown with one kind of separator.

## [0.10.0](https://github.com/giuliolibrando/nook/releases/tag/v0.10.0) – 2026-12-29

### Added
- Packages for Linux on `arm64`: `.deb`, `.rpm` and `.AppImage`.

### Fixed
- On Windows and Linux, the buttons to minimize, maximize and close the window are no longer shown twice.
- On Windows, `ssh`, `kubectl`, `docker` and the other programs that are installed are found.
- On Windows, monitoring, tunnels and jump hosts work with a saved password, and new SSH keys can be made, also with a passphrase.
- On Windows, files can be copied, opened and renamed in the SFTP browser, and new folders created.
- On Windows, the local shell opens PowerShell, and the path of another shell can be set.
- On Windows, copying and pasting keeps accents, emoji and line ends.
- On Windows, **Set Up SSH Key** installs the key on the server without `ssh-copy-id`.
- On Windows, Nook uses the ssh-agent service of the system, and says how to turn it on.
- On Windows, WinRM connections open with PowerShell.
- On Windows, passwords are saved in the encrypted file from the start, and the vaults of other systems are no longer offered.
- On Windows, session logs go to the folder that Nook shows.
- On Windows, Python and PowerShell scripts run in the local shell, and Nook says which ones cannot.
- On Windows, no black windows flash while Nook works in the background, and the title bar follows the theme.
- On Windows, host keys are kept in the right file when the name of the user has a space, and tunnels end with Nook.
- On Windows, a missing Telnet or Mosh client is explained.
- On Linux, copying and pasting text, passwords and screenshots needs no other program.
- On Linux, the dialogs to open and save files are those of the desktop, need no other program, and show first the files that can be imported.
- On Linux, the local shell opens also when the session does not say which one to use.
- On Linux, lists of choices can be read in the dark themes, and the title bar follows the theme.
- On Linux, GNOME Keyring and KDE Wallet are listed among the password managers without `secret-tool`.
- On Linux, `ssh` gets a saved password also where the temporary folders cannot run programs.
- Session logs go to the folder that Nook shows, and the key and the file of the encrypted passwords to a folder of Nook, no longer to those of RustConn. What was there is still found.
- Sharing with AI works when RustConn is open too.
- On a slow computer, the cursor no longer jumps back to the name while you fill in a new connection.
- With two windows that browse through the same server, closing one no longer cuts the other off.

## [0.9.1](https://github.com/giuliolibrando/nook/releases/tag/v0.9.1) – 2026-12-27

### Added
- Agent forwarding, X11 forwarding and compression can be changed for several SSH connections at once.

### Fixed
- Closing an RDP tab that is still connecting ends the attempt at once. Before, it went on in the background and could open the session on the server.
- A device of a private network that you do not let use the login of its folder still asks for its own when it was away from the network and is listed again.

## [0.9.0](https://github.com/giuliolibrando/nook/releases/tag/v0.9.0) – 2026-12-27

### Added
- **Private Network**: a folder with the devices of your Tailscale or NetBird network, and which of them are online. A double click opens a Windows computer with RDP and any other with SSH; the menu of a device chooses another protocol. Nook asks the program on your computer, and needs no token. What you change in a device stays, and one that Tailscale says belongs to somebody else gets the login of the folder only if you choose so in its menu.

### Changed
- A connection that is listed by a Proxmox VE, Docker, Kubernetes, script or private network folder stays in it: moved elsewhere, it came back a second time. Duplicate it to have a copy in another place.

### Fixed
- Favorites and their order in a Proxmox VE, Docker or script folder survive a refresh.

## [0.8.2](https://github.com/giuliolibrando/nook/releases/tag/v0.8.2) – 2026-12-27

### Added
- **Environment** on connections, groups and dynamic folders: Production, Staging, Development or a name of your own. What is in a group has that of the group, and it is shown in the sidebar and in the tab. In production Nook asks before it pastes several lines, runs a script or snippet, or broadcasts what you type.
- An import first shows the connections it found, and which of them are already here: you choose what to bring in.
- **Diagnose** in the menu of a connection, and in a terminal that could not connect: it checks the program, the key, the password, the name, the port, the host key and the login one by one, and says what to do about what is wrong.
- **App Lock**, off until you turn it on in Settings → Secrets & SSH Agent: Nook asks for a password when it starts, after a time without use, and with Lock Now. Sessions keep running behind the lock.

### Changed
- The tools for AI assistants say in full what they do: whether they only read, and whether they reach a server.
- **About** and the README say that Nook is a modified version of RustConn, and whose work it is.

### Fixed
- Several jump hosts written in one line, such as `gateway,inner`, are passed in the order in which they are written.
- IPv6 addresses work behind a jump host, in port forwards, with external RDP, VNC and SPICE programs, and in imported files.
- An Ansible inventory brings along the user, port and key set for a group, not only those of each host.
- Imports from Remmina choose the right way to log in, and those from Ásbrú, SecureCRT and libvirt read quotes, ports and special characters correctly.
- A `ProxyCommand` with an equals sign is read in full from the SSH configuration, and works again after an export.
- The monitor sends a saved password to a server only once when it is refused, so that it does not lock your account.

## [0.8.1](https://github.com/giuliolibrando/nook/releases/tag/v0.8.1) – 2026-12-27

### Added
- **Sync automatically** in the settings of the sync: turned off, Nook syncs only when you press **Sync Now**.
- The menu of a Docker container shows its logs, and starts, stops or restarts it.
- **Container Logs** in the menu of a pod shows the log of a container, also of one that has stopped.

### Changed
- The page of the sync says whether it is on, and what can be chosen, also before a folder is.

### Fixed
- The monitor of a Proxmox VE or Docker container shows what the container uses, not its host. What only the host knows, such as the load, is left out.
- When the monitor cannot start, the bar says why.
- The monitor asks `sudo` only once when it refuses the saved password, so that it does not lock your account.
- The menu of a connection stays inside a small window.

## [0.8.0](https://github.com/giuliolibrando/nook/releases/tag/v0.8.0) – 2026-12-26

### Added
- **Docker** in New Connection lists the containers of a host over SSH, like a Proxmox VE folder, and opens a shell in the one you choose. Those of a Compose project are in a folder of their own.
- Connections through **AWS Session Manager**, **Azure Bastion** and **Google Cloud IAP**, with the command line tool of each. When the sign-in to the cloud has expired, a button does it again.
- The question for the Bitwarden master password can open the sign-in of `bw` in a tab, which also asks for the 2FA code.
- **Connect to All** in the menu of a group opens all its connections, each in its own tab.
- **Open All in Separate Tabs** in the menu of a workspace opens its connections as normal tabs.
- Who asks to watch a shared terminal is shown with the address next to the name.
- When a server refuses a saved password, a new one can be typed in the tab.
- A new SSH connection without a name takes the one of its host.

### Changed
- **Help** opens a menu with the guide, the keyboard shortcuts, what is new and where to report a problem.
- The sharing of a session is the same in the menu of its tab and of its connection, and says when it is with the AI assistant.
- The grey text is easier to read in every theme.
- The arrows, Home and End move in the list of connections; left and right close and open a folder.

### Security
- The password of a Proxmox VE or Docker folder answers only the `sudo` that Nook starts. Refresh the folders made with an earlier version once: until then it is not typed, and Nook says so.
- Importing or syncing a Custom Command asks before it is accepted, like the other commands.
- Sync asks before a Proxmox VE, Docker or Kubernetes folder goes to another server.
- Sync asks before a saved password goes to a host it has not gone to before, also when a new connection would take it from a group, a variable or a connection with the same name, and before a script gets another content, also one that comes back after it was deleted. Files with dates in the future, which would win over every later change, are left out.
- Restoring a backup shows the commands that none of your connections runs yet, and restores nothing until you allow them. So it does with the command of the local terminal, with scripts that are not here, with saved passwords that would go to another server, and with another server of a Bitwarden or Passbolt vault.
- Import, restore and sync show every SSH option of a connection that is not known to be harmless, such as one that leads to another server.
- After you refuse a request of an AI assistant, it cannot ask about the same terminal for 30 seconds, and its other requests about it are refused too. Requests go away when the terminal is no longer shared.
- The request of an AI assistant says that **Allow All** is for every program of your user account.
- When you stop sharing a terminal, nothing that a viewer has sent is typed any more.
- The fields of all cloud providers are checked before their command runs, and SSH options with an odd name are left out.
- Mosh no longer leaves out in silence a jump host that it cannot use: it does not connect.
- On Windows, a task does not run if the value of one of its variables would be taken for a command.
- The windows of Nook can call only the commands they need.
- Releases come with checksums and with a proof of where they were built.

### Fixed
- Duplicate as Range opens the machine of each copy, also for cloud connections.
- Deleting a Docker, Proxmox VE or script folder also removes the connections that it lists.
- Favorites and the order inside these folders stay after a refresh, and their errors are translated.
- On Windows, Nook finds command line tools also when there are programs in the folder of the user.
- Submenus stay inside the window, and menus of groups show the whole path.
- Enter opens the connection selected in the sidebar.
- A saved password that is wrong is sent once instead of three times, and Nook says why a connection could not be opened.
- **Test Connection** says that it tries only the port, not the login, and its result goes away when something changes.
- The shortcuts to edit, rename, move and duplicate a connection act on the one of the session on screen, unless the list has the focus.
- Resetting the preferences asks in a window: a double click no longer does it.
- The list of open tabs stays inside the window.
- The first command after the start of a recording is in its list.
- The terminals of the SSH tools are logged like the others.
- Tab stays inside an open dialog, and Escape asks before it discards changes.
- Long translations are no longer cut.
- An import no longer replaces the saved password of another connection with the same name: the imported one asks for its own.
- A remote desktop in a narrow pane keeps the shape of the pane, without black bars.
- A Proxmox VM keeps its user when it moves between SSH and its serial console.
- A Proxmox folder says when the key of the host has changed, and when its timeout is too short.
- On a Mac in a language other than English, a password that is not in KeePass is no longer taken for a database that cannot be read.

## [0.7.0](https://github.com/giuliolibrando/nook/releases/tag/v0.7.0) – 2026-12-25

- Recording of terminal sessions, with the list of their commands, and export as asciinema, Markdown, JSON Lines or text
- Sharing of a terminal with other people through a link, to watch or, if you allow it, to type
- German, Spanish, French, Russian, Chinese (Simplified) and Japanese
- Files dropped on a terminal or an RDP session
- Repositories for apt, dnf and pacman, and packages for Fedora and Arch
- Group Policy templates for Windows
- Imported files show the commands they bring, and no longer use passwords that are already saved
- The certificate of an RDP server has to be accepted the first time and when it changes

## [0.6.1](https://github.com/giuliolibrando/nook/releases/tag/v0.6.1) – 2026-12-25

- **Fixed**: connections could not be saved after a Kubernetes cluster was created or edited

## [0.6.0](https://github.com/giuliolibrando/nook/releases/tag/v0.6.0) – 2026-12-25

- Sync between computers through a shared folder
- A browser whose pages go through an SSH server
- SPICE, port knocking, Wake-on-LAN and logins of groups
- Export of connections, also for other programs, and new SSH keys
- Tabs in windows of their own

## [0.5.0](https://github.com/giuliolibrando/nook/releases/tag/v0.5.0) – 2026-12-24

- Italian
- Search in the terminal, port forwarding and automatic replies
- Sound and shared folders for RDP
- AI assistants connect to Nook itself, on Windows too

## [0.4.0](https://github.com/giuliolibrando/nook/releases/tag/v0.4.0) – 2026-12-24

- Kubernetes clusters, and wizards for Proxmox VE and dynamic scripts
- Sharing of a whole workspace with an AI assistant
- Safer vaults, backups and host names
- Zero Trust is gone from the interface: Custom Command does the same

## [0.3.3](https://github.com/giuliolibrando/nook/releases/tag/v0.3.3) – 2026-12-24

- SFTP transfers with progress and cancel, and selection of several files
- Status of sessions that says what really happened
- Host keys of jump hosts are checked too

## Earlier versions

See the [releases page](https://github.com/giuliolibrando/nook/releases).
