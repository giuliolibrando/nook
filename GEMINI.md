# Nook — Project Context & Agent Instructions

## What Nook Is
**Nook** is a standalone cross-platform (macOS, Linux, Windows) desktop connection manager built with **Tauri 2 + Svelte 5 + TypeScript + Vite** (`src/`, `src-tauri/`), powered by the headless `rustconn-core` engine (`crates/rustconn-core/`).

- **Language with user:** Italian (code, commits, UI strings in English unless asked otherwise).
- **Visual design:** VS Code / Zed dark theme (dark neutral greys `#111113`–`#161619`, blue primary accent `#2f6df6`, orange Nook logo `#ff5200`, titlebar-integrated tabs with macOS overlay traffic lights, left vertical activity rail, resizable connection tree with green live status dots, offline Font Awesome 7 icon picker).

## Git & Release Rules
- **Repository:** `https://github.com/giuliolibrando/nook.git`
- **Default branch:** `main`
- **Releases:** Semantic tags `v0.1.0`, `v0.2.0`, … trigger `.github/workflows/release.yml` to build macOS (`.dmg`) and Linux (`.deb`, `.AppImage`) bundles and publish GitHub Releases.
- **Commit / PR hygiene:**
  - Never add AI/Claude/Generated-with/Co-Authored-By footers to commits or PRs.
  - Never mention employer/work Vaultwarden account, org, or server names in commits, PRs, or docs.
  - Note: "Nook" is an existing trademark (Barnes & Noble); the repo stays private until the user decides on a public name.

## Local Toolchain & Verification
Rust, Node, `npm`, and `gh` are installed via Homebrew in `/opt/homebrew/bin`. Non-login shells may not include `/opt/homebrew/bin` in `PATH` — prefix commands with `PATH="/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"` when needed.

Before committing:
1. Frontend check (must be **0 errors, 0 warnings**):
   ```bash
   npm run test
   npm run check
   npm run build
   ```
2. Rust check (strict workspace `pedantic` + `nursery` + `unsafe_code = "deny"` lints; must be **0 warnings**):
   ```bash
   cargo fmt -p nook-app -- --check
   cargo clippy -p nook-app --all-targets -- -D warnings
   cargo test -p nook-app
   cargo test -p rustconn-core
   ```
3. Run the live desktop app:
   ```bash
   npm run tauri dev
   ```
   (If port `1420` is already in use from a previous session, check with `lsof -i :1420` before starting a second instance.)

## Svelte 5 Conventions (Strict — 0 Warnings)
- Use runes (`$state`, `$derived`, `$effect`, `$props`).
- Use `class={["base", cond && "active"]}` array syntax (never deprecated `class:foo={cond}` directives).
- Avoid `{@const ...}` inside template blocks (deprecated warning in runes mode).

## Rust Backend Conventions (`src-tauri`)
- Inherits `[lints] workspace = true` (`unsafe_code = "deny"`, `unwrap_used = "warn"`, `unreachable_pub = "warn"`, `clippy::pedantic`, `clippy::nursery`).
- Use `pub(crate)` for items in private modules (`inventory.rs`, `pty.rs`, `extras.rs`, etc.).
- Every `#[allow]` / `#[expect]` must carry `reason = "..."`.
- Secrets must always use `secrecy::SecretString` / `zeroize::Zeroizing` and never be logged.
- Keep all PTY, config, and protocol code cross-platform.
