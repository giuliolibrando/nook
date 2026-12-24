//! Dual-pane SFTP file browser & Web bookmark external launcher.
//!
//! Reuses `rustconn-core` SSH inheritance (keys, ProxyJump/bastions, agent socket)
//! and `VaultState` (`SSH_ASKPASS`) over the system OpenSSH `sftp` client so it
//! works uniformly on macOS, Linux, and Windows without extra native C libraries.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::connection::resolve_proxy_jump_value;
use rustconn_core::connection::ssh_inheritance::{resolve_ssh_agent_socket, resolve_ssh_key_path};
use rustconn_core::models::{Connection, ConnectionGroup, ProtocolConfig};
use rustconn_core::sftp::apply_agent_env_async;
use rustconn_core::ssh_askpass::{self, AskpassSlot};
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use uuid::Uuid;

use crate::vault::VaultState;

/// Single file or directory row rendered in the dual-pane SFTP browser.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct FileEntryDto {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) is_dir: bool,
    pub(crate) is_symlink: bool,
    pub(crate) size: u64,
    pub(crate) modified: String,
    pub(crate) permissions: String,
    pub(crate) owner: String,
    pub(crate) group: String,
}

const MAX_INLINE_EDIT_BYTES: u64 = 2 * 1024 * 1024;

/// Directory listing returned for either the local or remote SFTP pane.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DirListingDto {
    pub(crate) path: String,
    pub(crate) parent: Option<String>,
    pub(crate) entries: Vec<FileEntryDto>,
}

/// RAII guard that removes temporary `SSH_ASKPASS` secret files on drop.
struct SecretFileGuard(Vec<PathBuf>);

impl Drop for SecretFileGuard {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Lists a local directory for the left pane of the SFTP browser.
pub(crate) fn list_local_dir(path: Option<String>) -> Result<DirListingDto, String> {
    let target = match path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()) {
        Some(raw) => expand_tilde_local(&raw),
        None => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
    };

    let canonical = std::fs::canonicalize(&target).unwrap_or(target);
    let read_dir = std::fs::read_dir(&canonical)
        .map_err(|e| format!("Cannot open local directory '{}': {e}", canonical.display()))?;

    let mut entries = Vec::new();
    for entry_res in read_dir {
        let Ok(entry) = entry_res else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let entry_path = entry.path();
        let symlink_meta = std::fs::symlink_metadata(&entry_path).ok();
        let meta = std::fs::metadata(&entry_path).ok();

        let is_symlink = symlink_meta
            .as_ref()
            .is_some_and(|m| m.file_type().is_symlink());
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map_or_else(String::new, format_system_time);
        let permissions = meta
            .as_ref()
            .map_or_else(|| "---------".to_string(), format_local_permissions);

        entries.push(FileEntryDto {
            name,
            path: entry_path.display().to_string(),
            is_dir,
            is_symlink,
            size,
            modified,
            permissions,
            owner: String::new(),
            group: String::new(),
        });
    }

    sort_entries(&mut entries);

    let parent = canonical.parent().map(|p| p.display().to_string());

    Ok(DirListingDto {
        path: canonical.display().to_string(),
        parent,
        entries,
    })
}

/// Creates a local directory.
pub(crate) fn mkdir_local(path: &str) -> Result<(), String> {
    let clean = path.trim();
    if clean.is_empty() {
        return Err("Directory path cannot be empty".to_string());
    }
    std::fs::create_dir_all(expand_tilde_local(clean))
        .map_err(|e| format!("Failed to create directory: {e}"))
}

/// Deletes a local file or directory.
pub(crate) fn delete_local(path: &str) -> Result<(), String> {
    let target = expand_tilde_local(path.trim());
    let meta =
        std::fs::symlink_metadata(&target).map_err(|e| format!("Cannot inspect path: {e}"))?;
    if meta.is_dir() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("Failed to remove directory: {e}"))
    } else {
        std::fs::remove_file(&target).map_err(|e| format!("Failed to remove file: {e}"))
    }
}

/// Renames a local file or directory.
pub(crate) fn rename_local(old_path: &str, new_path: &str) -> Result<(), String> {
    let from = expand_tilde_local(old_path.trim());
    let to = expand_tilde_local(new_path.trim());
    std::fs::rename(&from, &to).map_err(|e| format!("Failed to rename: {e}"))
}

/// Reads a UTF-8 local text file (up to 2 MiB) for inline View / Edit.
pub(crate) fn read_local_file(path: &str) -> Result<String, String> {
    let target = expand_tilde_local(path.trim());
    let meta = std::fs::metadata(&target).map_err(|e| format!("Cannot inspect file: {e}"))?;
    if meta.is_dir() {
        return Err("Cannot open a directory as text".to_string());
    }
    if meta.len() > MAX_INLINE_EDIT_BYTES {
        return Err(format!(
            "File is too large for inline viewing ({} KB > 2048 KB)",
            meta.len() / 1024
        ));
    }
    let bytes = std::fs::read(&target).map_err(|e| format!("Failed to read file: {e}"))?;
    String::from_utf8(bytes)
        .map_err(|_| "File appears to be binary (not valid UTF-8 text)".to_string())
}

/// Writes UTF-8 text content back to a local file.
pub(crate) fn write_local_file(path: &str, content: &str) -> Result<(), String> {
    let target = expand_tilde_local(path.trim());
    std::fs::write(&target, content.as_bytes()).map_err(|e| format!("Failed to save file: {e}"))
}

/// Opens a local file or folder with the operating system's default application.
pub(crate) fn open_local_path(path: &str) -> Result<(), String> {
    let target = expand_tilde_local(path.trim());
    if !target.exists() {
        return Err(format!("Path does not exist: {}", target.display()));
    }
    open_path_in_os(&target)
}

/// Updates Unix permissions (octal mode, e.g. `644` or `0755`) on a local path.
pub(crate) fn chmod_local(path: &str, mode_octal: &str) -> Result<(), String> {
    let (mode, _norm) = parse_octal_mode(mode_octal)?;
    let target = expand_tilde_local(path.trim());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&target, perms)
            .map_err(|e| format!("Failed to update permissions: {e}"))
    }
    #[cfg(not(unix))]
    {
        let mut perms = std::fs::metadata(&target)
            .map_err(|e| format!("Cannot inspect path: {e}"))?
            .permissions();
        perms.set_readonly((mode & 0o222) == 0);
        std::fs::set_permissions(&target, perms)
            .map_err(|e| format!("Failed to update permissions: {e}"))
    }
}

/// Validates and parses an octal permission mode string (`644`, `0755`, etc.).
pub(crate) fn parse_octal_mode(raw: &str) -> Result<(u32, String), String> {
    let clean = raw.trim();
    if clean.len() < 3 || clean.len() > 4 || !clean.chars().all(|c| ('0'..='7').contains(&c)) {
        return Err(
            "Permissions must be a 3- or 4-digit octal value (e.g. 644 or 0755)".to_string(),
        );
    }
    let val = u32::from_str_radix(clean, 8)
        .map_err(|e| format!("Invalid octal permissions '{clean}': {e}"))?;
    let normalized = if clean.len() == 4 {
        clean.to_string()
    } else {
        format!("0{clean}")
    };
    Ok((val, normalized))
}

fn open_path_in_os(target: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(target).spawn();

    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(target)
        .spawn();

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let status = std::process::Command::new("xdg-open").arg(target).spawn();

    status.map_err(|e| format!("Failed to launch system application: {e}"))?;
    Ok(())
}

/// Lists a remote directory over SFTP for the right pane of the dual-pane browser.
pub(crate) async fn list_remote_dir(
    vault: &VaultState,
    connection_id: &str,
    path: Option<String>,
) -> Result<DirListingDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    list_remote_dir_with_cm(&cm, vault, connection_id, path).await
}

pub(crate) async fn list_remote_dir_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    path: Option<String>,
) -> Result<DirListingDto, String> {
    let requested = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());

    let (resolved_path, listing_output) = if let Some(dir) = requested {
        let normalized = normalize_posix_path(&dir);
        let batch = format!("cd {}\npwd\nls -la\n", quote_sftp_arg(&normalized));
        let out = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
        let actual = extract_pwd_from_output(&out).unwrap_or(normalized);
        (actual, out)
    } else {
        let initial_remote = connection_initial_remote_path_with_cm(cm, connection_id);
        let batch = initial_remote.as_ref().map_or_else(
            || "pwd\nls -la\n".to_string(),
            |p| format!("cd {}\npwd\nls -la\n", quote_sftp_arg(p)),
        );
        let out = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
        let actual = extract_pwd_from_output(&out).unwrap_or_else(|| "/".to_string());
        (actual, out)
    };

    let mut entries = parse_sftp_ls_output(&listing_output, &resolved_path);
    sort_entries(&mut entries);

    let parent = posix_parent(&resolved_path);

    Ok(DirListingDto {
        path: resolved_path,
        parent,
        entries,
    })
}

/// Uploads a local file or directory to a remote directory via SFTP.
pub(crate) async fn upload_to_remote(
    vault: &VaultState,
    connection_id: &str,
    local_path: &str,
    remote_dir: &str,
    is_dir: bool,
) -> Result<String, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    upload_to_remote_with_cm(&cm, vault, connection_id, local_path, remote_dir, is_dir).await
}

pub(crate) async fn upload_to_remote_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    local_path: &str,
    remote_dir: &str,
    is_dir: bool,
) -> Result<String, String> {
    let local = expand_tilde_local(local_path.trim());
    let file_name = local
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Invalid local file name".to_string())?;

    let dest = join_posix_path(remote_dir, file_name);
    let flag = if is_dir { "-r " } else { "" };
    let batch = format!(
        "put {flag}{} {}\n",
        quote_sftp_arg(&local.display().to_string()),
        quote_sftp_arg(&dest)
    );
    let _ = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
    Ok(dest)
}

/// Downloads a remote file or directory into a local directory via SFTP.
pub(crate) async fn download_from_remote(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
    local_dir: &str,
    is_dir: bool,
) -> Result<String, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    download_from_remote_with_cm(&cm, vault, connection_id, remote_path, local_dir, is_dir).await
}

pub(crate) async fn download_from_remote_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
    local_dir: &str,
    is_dir: bool,
) -> Result<String, String> {
    let clean_remote = normalize_posix_path(remote_path);
    let file_name = clean_remote
        .rsplit('/')
        .find(|s| !s.is_empty())
        .ok_or_else(|| "Invalid remote file path".to_string())?;

    let dest = expand_tilde_local(local_dir.trim()).join(file_name);
    let flag = if is_dir { "-r " } else { "" };
    let batch = format!(
        "get {flag}{} {}\n",
        quote_sftp_arg(&clean_remote),
        quote_sftp_arg(&dest.display().to_string())
    );
    let _ = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
    Ok(dest.display().to_string())
}

/// Creates a directory on the remote host via SFTP.
pub(crate) async fn mkdir_remote(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    mkdir_remote_with_cm(&cm, vault, connection_id, remote_path).await
}

pub(crate) async fn mkdir_remote_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
) -> Result<(), String> {
    let clean = normalize_posix_path(remote_path);
    let batch = format!("mkdir {}\n", quote_sftp_arg(&clean));
    let _ = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
    Ok(())
}

/// Removes a remote file or empty directory via SFTP.
pub(crate) async fn delete_remote(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
    is_dir: bool,
) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    delete_remote_with_cm(&cm, vault, connection_id, remote_path, is_dir).await
}

pub(crate) async fn delete_remote_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
    is_dir: bool,
) -> Result<(), String> {
    let clean = normalize_posix_path(remote_path);
    let verb = if is_dir { "rmdir" } else { "rm" };
    let batch = format!("{verb} {}\n", quote_sftp_arg(&clean));
    let _ = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
    Ok(())
}

/// Renames a remote file or directory via SFTP.
pub(crate) async fn rename_remote(
    vault: &VaultState,
    connection_id: &str,
    old_path: &str,
    new_path: &str,
) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    rename_remote_with_cm(&cm, vault, connection_id, old_path, new_path).await
}

pub(crate) async fn rename_remote_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    old_path: &str,
    new_path: &str,
) -> Result<(), String> {
    let from = normalize_posix_path(old_path);
    let to = normalize_posix_path(new_path);
    let batch = format!("rename {} {}\n", quote_sftp_arg(&from), quote_sftp_arg(&to));
    let _ = run_sftp_batch_with_cm(cm, vault, connection_id, &batch).await?;
    Ok(())
}

/// Reads a remote UTF-8 text file (up to 2 MiB) via SFTP into memory for inline View / Edit.
pub(crate) async fn read_remote_file(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
) -> Result<String, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let clean = normalize_posix_path(remote_path);
    let tmp_path = std::env::temp_dir().join(format!("nook-sftp-view-{}", Uuid::new_v4()));
    let _guard = SecretFileGuard(vec![tmp_path.clone()]);
    let batch = format!(
        "get {} {}\n",
        quote_sftp_arg(&clean),
        quote_sftp_arg(&tmp_path.display().to_string())
    );
    let _ = run_sftp_batch_with_cm(&cm, vault, connection_id, &batch).await?;
    read_local_file(&tmp_path.display().to_string())
}

/// Writes UTF-8 text content back to a remote file via SFTP.
pub(crate) async fn write_remote_file(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
    content: &str,
) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let clean = normalize_posix_path(remote_path);
    let tmp_path = std::env::temp_dir().join(format!("nook-sftp-edit-{}", Uuid::new_v4()));
    let _guard = SecretFileGuard(vec![tmp_path.clone()]);
    std::fs::write(&tmp_path, content.as_bytes())
        .map_err(|e| format!("Failed to stage edited file: {e}"))?;
    let batch = format!(
        "put {} {}\n",
        quote_sftp_arg(&tmp_path.display().to_string()),
        quote_sftp_arg(&clean)
    );
    let _ = run_sftp_batch_with_cm(&cm, vault, connection_id, &batch).await?;
    Ok(())
}

/// Downloads a remote file to a temporary preview directory and opens it with the OS default app.
pub(crate) async fn open_remote_file(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
) -> Result<String, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let clean = normalize_posix_path(remote_path);
    let file_name = clean
        .rsplit('/')
        .find(|s| !s.is_empty())
        .ok_or_else(|| "Invalid remote file path".to_string())?;
    let preview_dir = std::env::temp_dir().join(format!("nook-sftp-open-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&preview_dir)
        .map_err(|e| format!("Failed to create temp folder: {e}"))?;
    let dest = preview_dir.join(file_name);
    let batch = format!(
        "get {} {}\n",
        quote_sftp_arg(&clean),
        quote_sftp_arg(&dest.display().to_string())
    );
    let _ = run_sftp_batch_with_cm(&cm, vault, connection_id, &batch).await?;
    open_path_in_os(&dest)?;
    Ok(dest.display().to_string())
}

/// Updates POSIX permissions on a remote path via SFTP `chmod`.
pub(crate) async fn chmod_remote(
    vault: &VaultState,
    connection_id: &str,
    remote_path: &str,
    mode_octal: &str,
) -> Result<(), String> {
    let (_val, norm) = parse_octal_mode(mode_octal)?;
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let clean = normalize_posix_path(remote_path);
    let batch = format!("chmod {norm} {}\n", quote_sftp_arg(&clean));
    let _ = run_sftp_batch_with_cm(&cm, vault, connection_id, &batch).await?;
    Ok(())
}

/// Opens an `http://` or `https://` URL in the user's default system browser.
pub(crate) fn open_external_url(raw_url: &str) -> Result<(), String> {
    let url = normalize_web_url(raw_url)?;

    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(&url).spawn();

    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd")
        .args(["/C", "start", "", &url])
        .spawn();

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let status = std::process::Command::new("xdg-open").arg(&url).spawn();

    status.map_err(|e| format!("Failed to open browser: {e}"))?;
    Ok(())
}

/// Validates and normalizes a Web bookmark URL (only `http://` and `https://` are allowed).
pub(crate) fn normalize_web_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty".to_string());
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Ok(trimmed.to_string());
    }
    if trimmed.contains("://") {
        return Err("Only http:// and https:// URLs are supported".to_string());
    }
    Ok(format!("https://{trimmed}"))
}

fn connection_initial_remote_path_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
) -> Option<String> {
    let target_id = Uuid::parse_str(connection_id).ok()?;
    let connections = cm.load_connections().ok()?;
    let conn = connections.into_iter().find(|c| c.id == target_id)?;
    match conn.protocol_config {
        ProtocolConfig::Ssh(cfg) | ProtocolConfig::Sftp(cfg) => cfg
            .remote_path
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty()),
        _ => None,
    }
}

fn resolve_effective_username(
    connection: &Connection,
    groups: &[ConnectionGroup],
) -> Option<String> {
    if let Some(ref u) = connection.username
        && !u.trim().is_empty()
    {
        return Some(u.clone());
    }
    let mut visited = std::collections::HashSet::new();
    let mut current = connection.group_id;
    while let Some(gid) = current {
        if !visited.insert(gid) {
            return None;
        }
        let group = groups.iter().find(|g| g.id == gid)?;
        if let Some(ref u) = group.username
            && !u.trim().is_empty()
        {
            return Some(u.clone());
        }
        current = group.parent_id;
    }
    None
}

fn apply_sftp_ssh_options(cmd: &mut Command, conn: &Connection) {
    if let ProtocolConfig::Ssh(ref cfg) | ProtocolConfig::Sftp(ref cfg) = conn.protocol_config {
        if cfg.identities_only {
            cmd.arg("-o").arg("IdentitiesOnly=yes");
        }
        if let Some(ref proxy_cmd) = cfg.proxy_command
            && !proxy_cmd.trim().is_empty()
        {
            cmd.arg("-o")
                .arg(format!("ProxyCommand={}", proxy_cmd.trim()));
        }
        for (k, v) in &cfg.custom_options {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                cmd.arg("-o").arg(format!("{key}={val}"));
            }
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "SFTP batch runner configures SSH options, UTF-8 locale, askpass, proxy jump, and I/O"
)]
async fn run_sftp_batch_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    batch: &str,
) -> Result<String, String> {
    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let groups = cm.load_groups().unwrap_or_default();
    let settings = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());

    let conn = connections
        .iter()
        .find(|c| c.id == target_id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?
        .clone();

    let vault_creds = vault
        .resolve_for_connection(&conn, &groups, &settings)
        .await
        .ok()
        .flatten();

    let username = resolve_effective_username(&conn, &groups)
        .or_else(|| vault_creds.as_ref().and_then(|c| c.username.clone()));

    let mut cmd = Command::new("sftp");
    // Ensure a UTF-8 locale even when launched from macOS Finder (which omits LANG/LC_CTYPE),
    // preventing OpenSSH `sftp` from octal-escaping non-ASCII filenames.
    ensure_utf8_locale_async(&mut cmd);
    // Forward per-connection SSH custom options & IdentitiesOnly first (OpenSSH is first-option-wins).
    apply_sftp_ssh_options(&mut cmd, &conn);
    cmd.arg("-o")
        .arg("ConnectTimeout=12")
        .arg("-o")
        .arg("ServerAliveInterval=5")
        .arg("-o")
        .arg("ServerAliveCountMax=2")
        .arg("-o")
        .arg("StrictHostKeyChecking=accept-new");

    let mut cleanup_paths = Vec::new();
    if let Some(password) = vault_creds.and_then(|c| c.password) {
        // OpenSSH `sftp -b -` implicitly enables BatchMode=yes, which disables
        // SSH_ASKPASS. Setting BatchMode=no first (first-wins in OpenSSH) lets
        // SSH_ASKPASS supply the vault password non-interactively.
        cmd.arg("-o").arg("BatchMode=no");
        if let Ok(script) = ssh_askpass::helper_script(AskpassSlot::Target) {
            let (secret_env, paths) = ssh_askpass::child_env(&[], Some((&password, &script)));
            cleanup_paths = paths;
            for entry in secret_env {
                if let Some((k, v)) = entry.split_once('=') {
                    cmd.env(k, v);
                }
            }
        }
    } else {
        cmd.arg("-o").arg("BatchMode=yes");
    }

    let _guard = SecretFileGuard(cleanup_paths);

    if let Some(proxy_jump) =
        resolve_proxy_jump_value(&conn, &connections, &groups, &settings.network)
    {
        cmd.arg("-J").arg(proxy_jump);
    }

    if conn.port != 22 {
        cmd.arg("-P").arg(conn.port.to_string());
    }

    if let Some(key_path) = resolve_ssh_key_path(&conn, &groups) {
        cmd.arg("-i").arg(key_path);
    }

    let agent_socket = resolve_ssh_agent_socket(&conn, &groups);
    apply_agent_env_async(&mut cmd, agent_socket.as_deref());

    let dest = match username {
        Some(ref u) => format!("{u}@{}", conn.host),
        None => conn.host.clone(),
    };
    cmd.arg("-b").arg("-").arg(dest);

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start OpenSSH sftp client: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(batch.as_bytes())
            .await
            .map_err(|e| format!("Failed to write SFTP batch commands: {e}"))?;
        let _ = stdin.shutdown().await;
    }

    let output = child
        .wait_with_output()
        .await
        .map_err(|e| format!("SFTP execution failed: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    if !output.status.success() {
        let msg = stderr
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" — ");
        return Err(if msg.is_empty() {
            format!("SFTP command exited with status {}", output.status)
        } else {
            msg
        });
    }

    Ok(stdout)
}

fn expand_tilde_local(raw: &str) -> PathBuf {
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(raw));
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn normalize_posix_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_string();
    }
    let no_trail = trimmed.trim_end_matches('/');
    if no_trail.is_empty() {
        "/".to_string()
    } else {
        no_trail.to_string()
    }
}

fn join_posix_path(dir: &str, name: &str) -> String {
    let clean_dir = normalize_posix_path(dir);
    if clean_dir == "/" {
        format!("/{name}")
    } else {
        format!("{clean_dir}/{name}")
    }
}

fn posix_parent(path: &str) -> Option<String> {
    let clean = normalize_posix_path(path);
    if clean == "/" {
        return None;
    }
    match clean.rfind('/') {
        Some(0) | None => Some("/".to_string()),
        Some(idx) => Some(clean[..idx].to_string()),
    }
}

/// Quotes a path argument for OpenSSH `sftp` batch commands.
pub(crate) fn quote_sftp_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for ch in arg.chars() {
        if matches!(ch, '"' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

fn extract_pwd_from_output(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Remote working directory:") {
            let dir = rest.trim();
            if !dir.is_empty() {
                return Some(normalize_posix_path(dir));
            }
        }
    }
    None
}

pub(crate) fn parse_sftp_ls_output(output: &str, base_dir: &str) -> Vec<FileEntryDto> {
    let mut entries = Vec::new();
    for line in output.lines() {
        if let Some(entry) = parse_sftp_ls_line(line, base_dir) {
            entries.push(entry);
        }
    }
    entries
}

/// Parses a single `ls -la` output line from OpenSSH `sftp`.
fn parse_sftp_ls_line(line: &str, base_dir: &str) -> Option<FileEntryDto> {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("sftp>")
        || trimmed.starts_with("Remote working directory:")
        || trimmed.starts_with("total ")
    {
        return None;
    }

    let first = trimmed.chars().next()?;
    if !matches!(first, '-' | 'd' | 'l' | 'c' | 'b' | 'p' | 's') {
        return None;
    }

    // Standard POSIX `ls -l` has 8 whitespace-delimited columns before the filename:
    // perms links owner group size month day time_or_year name...
    let mut parts = Vec::with_capacity(9);
    let mut rest = trimmed;
    for _ in 0..8 {
        let idx = rest.find(char::is_whitespace)?;
        parts.push(&rest[..idx]);
        rest = rest[idx..].trim_start();
    }
    if rest.is_empty() {
        return None;
    }

    let perms = parts[0];
    let owner = parts[2];
    let group = parts[3];
    let size = parts[4].parse::<u64>().unwrap_or(0);
    let day = if parts[6].len() == 1 {
        format!("0{}", parts[6])
    } else {
        parts[6].to_string()
    };
    let modified = format!("{} {day}, {}", parts[5], parts[7]);

    let is_symlink = first == 'l';
    let is_dir = first == 'd';

    let raw_name = if is_symlink {
        rest.split(" -> ").next().unwrap_or(rest).trim()
    } else {
        rest.trim()
    };

    if raw_name.is_empty() || raw_name == "." || raw_name == ".." {
        return None;
    }

    let decoded_name = unescape_sftp_octal(raw_name);
    let full_path = join_posix_path(base_dir, &decoded_name);

    Some(FileEntryDto {
        name: decoded_name,
        path: full_path,
        is_dir,
        is_symlink,
        size,
        modified,
        permissions: perms.to_string(),
        owner: owner.to_string(),
        group: group.to_string(),
    })
}

/// Ensures the spawned `sftp` child has a UTF-8 `LANG`/`LC_CTYPE` so OpenSSH does not
/// octal-escape accented or emoji filenames when Nook is launched from a GUI session.
fn ensure_utf8_locale_async(cmd: &mut Command) {
    let has_utf8 = |key: &str| {
        std::env::var(key).is_ok_and(|v| {
            let up = v.to_ascii_uppercase();
            up.contains("UTF-8") || up.contains("UTF8")
        })
    };
    if !has_utf8("LC_ALL") && !has_utf8("LC_CTYPE") {
        #[cfg(target_os = "macos")]
        {
            cmd.env("LC_CTYPE", "UTF-8");
            if !has_utf8("LANG") {
                cmd.env("LANG", "en_US.UTF-8");
            }
        }
        #[cfg(target_os = "linux")]
        {
            cmd.env("LC_CTYPE", "C.UTF-8");
            if !has_utf8("LANG") {
                cmd.env("LANG", "C.UTF-8");
            }
        }
    }
}

/// Decodes OpenSSH `vis`-style `\NNN` 3-digit octal byte escapes (e.g. `\303\250` → `è`)
/// back into UTF-8 filenames while preserving literal backslashes that are not octal escapes.
pub(crate) fn unescape_sftp_octal(input: &str) -> String {
    if !input.contains('\\') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && matches!(bytes[i + 1], b'0'..=b'3')
            && matches!(bytes[i + 2], b'0'..=b'7')
            && matches!(bytes[i + 3], b'0'..=b'7')
        {
            let val =
                ((bytes[i + 1] - b'0') << 6) | ((bytes[i + 2] - b'0') << 3) | (bytes[i + 3] - b'0');
            out.push(val);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn sort_entries(entries: &mut [FileEntryDto]) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

fn format_system_time(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map_or_else(String::new, |dt| dt.format("%b %d, %H:%M").to_string())
}

#[cfg(unix)]
fn format_local_permissions(meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode();
    let kind = if meta.is_dir() { 'd' } else { '-' };
    let bits = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    let mut out = String::with_capacity(10);
    out.push(kind);
    for (mask, ch) in bits {
        out.push(if mode & mask != 0 { ch } else { '-' });
    }
    out
}

#[cfg(not(unix))]
fn format_local_permissions(meta: &std::fs::Metadata) -> String {
    if meta.is_dir() {
        "drwxr-xr-x".to_string()
    } else if meta.permissions().readonly() {
        "-r--r--r--".to_string()
    } else {
        "-rw-r--r--".to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn parse_sftp_ls_handles_dirs_files_symlinks_and_spaces() {
        let sample = "\
sftp> ls -la
drwxr-xr-x    4 root     root         4096 Dec 20 17:00 .
drwxr-xr-x   20 root     root         4096 Dec 19 10:00 ..
drwxr-x---    2 root     root         4096 Dec 20 15:30 backups
-rw-r--r--    1 root     root       123456 Jan  5  2025 my archive 01.tar.gz
lrwxrwxrwx    1 root     root           11 Dec 20 12:00 current -> /srv/v2
";
        let entries = parse_sftp_ls_output(sample, "/srv");
        assert_eq!(entries.len(), 3);

        assert_eq!(entries[0].name, "backups");
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].path, "/srv/backups");

        assert_eq!(entries[1].name, "my archive 01.tar.gz");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size, 123_456);
        assert_eq!(entries[1].path, "/srv/my archive 01.tar.gz");

        assert_eq!(entries[2].name, "current");
        assert!(entries[2].is_symlink);
        assert_eq!(entries[2].path, "/srv/current");
    }

    #[test]
    fn quote_sftp_arg_escapes_quotes_and_backslashes() {
        assert_eq!(quote_sftp_arg("/tmp/a b"), "\"/tmp/a b\"");
        assert_eq!(quote_sftp_arg("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(
            quote_sftp_arg("/tmp/con spazi è 'apici' \"virgolette\" 🚀.txt"),
            "\"/tmp/con spazi è 'apici' \\\"virgolette\\\" 🚀.txt\""
        );
    }

    #[test]
    fn parse_sftp_ls_decodes_octal_utf8_and_preserves_unicode_filenames() {
        let output = "\
-rw-r--r-- 1 ops ops 42 Dec 24 01:00 con spazi \\303\\250.txt\n\
-rw-r--r-- 1 ops ops 10 Dec 24 01:00 rocket \\360\\237\\232\\200.txt\n\
-rw-r--r-- 1 ops ops 15 Dec 24 01:00 già utf8 'apici' \"q\" 🚀.txt\n";
        let entries = parse_sftp_ls_output(output, "/home/ops");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "con spazi è.txt");
        assert_eq!(entries[0].path, "/home/ops/con spazi è.txt");
        assert_eq!(entries[1].name, "rocket 🚀.txt");
        assert_eq!(entries[2].name, "già utf8 'apici' \"q\" 🚀.txt");
    }

    #[test]
    fn normalize_web_url_validates_scheme() {
        assert_eq!(
            normalize_web_url("proxmox.local:8006").expect("ok"),
            "https://proxmox.local:8006"
        );
        assert_eq!(
            normalize_web_url("http://127.0.0.1:8080").expect("ok"),
            "http://127.0.0.1:8080"
        );
        assert!(normalize_web_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn list_local_dir_reads_temp_dir() {
        let tmp = std::env::temp_dir();
        let listing = list_local_dir(Some(tmp.display().to_string())).expect("list temp");
        assert!(!listing.path.is_empty());
        assert!(Path::new(&listing.path).exists());
    }

    #[test]
    fn parse_octal_mode_validates_modes() {
        assert_eq!(parse_octal_mode("644").expect("ok"), (0o644, "0644".into()));
        assert_eq!(
            parse_octal_mode("0755").expect("ok"),
            (0o755, "0755".into())
        );
        assert!(parse_octal_mode("888").is_err());
        assert!(parse_octal_mode("64").is_err());
        assert!(parse_octal_mode("77777").is_err());
    }
}
