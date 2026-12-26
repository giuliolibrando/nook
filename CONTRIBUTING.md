# Contributing to Nook

Bug reports, ideas, translations and code are welcome. For anything larger than a fix, please open an issue
first, so that no work is lost.

Security problems do not go in an issue: see [SECURITY.md](SECURITY.md).

Everyone who takes part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Setting up

You need **Rust 1.99+** and **Node.js 22+**, and on Linux the
[libraries of Tauri](https://v2.tauri.app/start/prerequisites/#linux).

```bash
npm ci
npm run tauri dev
```

A development build reads the same configuration as the installed Nook. Make a backup first, in
**Settings → Backup & Restore**, or start it with another home folder.

| Folder | What is in it |
| --- | --- |
| `src/` | The interface: Svelte 5 and TypeScript |
| `src-tauri/` | The app: windows, terminals, vaults, sync, import and export |
| `crates/rustconn-core/` | The engine, from [RustConn](https://github.com/totoshko88/RustConn): models, protocols, storage |
| `e2e/` | A test that uses the app as built, through its window |
| `packaging/` | Linux repositories and Group Policy templates |

## Before a pull request

The CI runs these on macOS, Linux and Windows:

```bash
npm test
npm run check
cargo fmt --all -- --check
cargo clippy -p nook-app -p rustconn-core --all-targets -- -D warnings
cargo test -p nook-app -p rustconn-core
```

On Linux you can also use the app itself, with `xvfb` and `webkit2gtk-driver` (`webkitgtk-webdriver` in newer systems) installed:

```bash
npx tauri build --debug --no-bundle
xvfb-run --auto-servernum npm run test:app
```

- **One subject for each pull request**, with a test that fails without the change where that is possible.
- **Texts** are written in English in the sources. Each new one, errors of the backend included, needs its
  translation in every file of `src/locales/`; `npm test` lists what is missing. If you do not speak a language,
  say so in the pull request.
- **A new command** of the backend also goes in `src-tauri/permissions/commands.toml`, or no window can call it.
- **A new field** of a connection that can run something or open this computer belongs in `automatic_commands`
  in `src-tauri/src/cloud_sync/items.rs`: import, restore and sync ask the user about what is listed there.
- **Commit messages** follow [Conventional Commits](https://www.conventionalcommits.org/), such as
  `fix(sftp): keep the names of long files`.
- What users will notice goes in [CHANGELOG.md](CHANGELOG.md), under **Unreleased**.

No real passwords, host names or addresses in code, tests or screenshots: use `example.com` and `192.0.2.1`.

## License

What you contribute is licensed like the rest of Nook, under [GPL-3.0-or-later](LICENSE).
