# Security

## Reporting a vulnerability

Please do not open a public issue. Use **[Report a vulnerability](https://github.com/giuliolibrando/nook/security/advisories/new)**
instead: only the maintainer sees it.

Say which version and system you use, what an attacker needs, and what they gain. Steps or a file that show
the problem help a lot. Leave out real passwords, host names and addresses.

Nook is looked after by one person in their spare time. You can expect an answer within a week, and to be
told when a version with the fix is out. You are named in its notes if you want to be.

A problem in RustConn itself, and not only in Nook, should go to [RustConn](https://github.com/totoshko88/RustConn/security) too.

## Supported versions

Only the [latest release](https://github.com/giuliolibrando/nook/releases/latest) gets fixes.

## Checking a download

Releases from 0.8.0 on come with `SHA256SUMS`, and with an attestation that they were built from this repository:

```bash
gh attestation verify Nook_*_amd64.deb --repo giuliolibrando/nook
```

The packages in the Linux repositories are signed with the key in [`packaging/linux/nook.asc`](packaging/linux/nook.asc).
The macOS and Windows builds are not signed by Apple or Microsoft yet.

## What to know

These are limits of the protocols and programs that Nook uses, not bugs:

- **Sync folder**: whoever can write to it can change what is synced. Nook asks before it accepts new commands,
  another content of a script, or another host for a saved password. Everything but the passwords is readable
  there.
- **SOCKS proxies**: a dynamic forward, and the browser that goes through a server, listen on this computer only
  but ask for no password, as `ssh -D` has none. While they are open, other users of the same computer can use them.
- **Passbolt**: its command-line program takes a password only as an argument, which other programs on this
  computer can read while Nook saves one.
- **VNC, WinRM and Telnet** do not prove which computer answers. On a network you do not trust, forward their
  port with an SSH connection and connect to `127.0.0.1`.
