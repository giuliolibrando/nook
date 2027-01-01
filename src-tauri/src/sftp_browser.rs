//! Dual-pane SFTP file browser & Web bookmark external launcher.
//!
//! Reuses `rustconn-core` SSH inheritance (keys, ProxyJump/bastions, agent socket)
//! and `VaultState` (`SSH_ASKPASS`) over the system OpenSSH `sftp` client so it
//! works uniformly on macOS, Linux, and Windows without extra native C libraries.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone};
use rustconn_core::config::ConfigManager;
use rustconn_core::models::{Connection, ConnectionGroup, ProtocolConfig};
use serde::Serialize;
use uuid::Uuid;

use crate::sftp_session::{SftpSession, private_temp_file};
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
    pub(crate) modified_ts: i64,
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
    /// The server does not tell what is inside, though files may be left there.
    pub(crate) unreadable: bool,
}

/// RAII guard that removes temporary `SSH_ASKPASS` secret files on drop.
pub(crate) struct SecretFileGuard(pub(crate) Vec<PathBuf>);

impl Drop for SecretFileGuard {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Lists a local directory for the left pane of the SFTP browser.
pub(crate) fn list_local_dir(path: Option<String>) -> Result<DirListingDto, String> {
    let target = match path.filter(|p| !p.trim().is_empty()) {
        Some(raw) => expand_tilde_local(&raw),
        None => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
    };

    let canonical = dunce::canonicalize(&target).unwrap_or(target);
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
        #[cfg(windows)]
        if symlink_meta.as_ref().is_some_and(belongs_to_windows) {
            continue;
        }
        let meta = std::fs::metadata(&entry_path).ok();

        let is_symlink = symlink_meta
            .as_ref()
            .is_some_and(|m| m.file_type().is_symlink());
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let size = meta.as_ref().map_or(0, std::fs::Metadata::len);
        let (modified, modified_ts) = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map_or_else(|| (String::new(), 0), format_system_time);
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
            modified_ts,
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
        unreadable: false,
    })
}

/// Whether Windows keeps a file for itself, as File Explorer tells: it is both hidden and of the
/// system. Such are the old names of the folders of a user, which nobody may open.
#[cfg(windows)]
fn belongs_to_windows(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_AND_SYSTEM: u32 = 0x2 | 0x4;
    meta.file_attributes() & HIDDEN_AND_SYSTEM == HIDDEN_AND_SYSTEM
}

/// Creates a local directory.
pub(crate) fn mkdir_local(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("Directory path cannot be empty".to_string());
    }
    std::fs::create_dir_all(expand_tilde_local(path))
        .map_err(|e| format!("Failed to create directory: {e}"))
}

/// Deletes a local file or directory.
pub(crate) fn delete_local(path: &str) -> Result<(), String> {
    let target = expand_tilde_local(path);
    let meta =
        std::fs::symlink_metadata(&target).map_err(|e| format!("Cannot inspect path: {e}"))?;
    if meta.is_dir() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("Failed to remove directory: {e}"))
    } else {
        std::fs::remove_file(&target).map_err(|e| format!("Failed to remove file: {e}"))
    }
}

/// Renames a local file or directory. Returns `false`, having done nothing, when another file has
/// that name and `overwrite` is not set.
pub(crate) fn rename_local(
    old_path: &str,
    new_path: &str,
    overwrite: bool,
) -> Result<bool, String> {
    let from = expand_tilde_local(old_path);
    let to = expand_tilde_local(new_path);
    if let Ok(existing) = std::fs::symlink_metadata(&to)
        && !is_same_entry(&from, &to)
    {
        if existing.is_dir() {
            return Err(format!("\"{}\" is already a folder", to.display()));
        }
        if !overwrite {
            return Ok(false);
        }
    }
    std::fs::rename(&from, &to).map_err(|e| format!("Failed to rename: {e}"))?;
    Ok(true)
}

/// Whether two names lead to the same entry of a folder, as names that differ only in case do on
/// a disk that ignores it.
fn is_same_entry(a: &Path, b: &Path) -> bool {
    let (Some(name_a), Some(name_b)) = (a.file_name(), b.file_name()) else {
        return false;
    };
    if a.parent() != b.parent()
        || name_a.to_string_lossy().to_lowercase() != name_b.to_string_lossy().to_lowercase()
    {
        return false;
    }
    // On a disk that tells them apart, both names are in the folder.
    name_a == name_b
        || a.parent()
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .is_some_and(|mut entries| {
                !entries.any(|entry| entry.is_ok_and(|entry| entry.file_name() == name_b))
            })
}

/// Reads a UTF-8 local text file (up to 2 MiB) for inline View / Edit.
pub(crate) fn read_local_file(path: &str) -> Result<String, String> {
    let target = expand_tilde_local(path);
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
    let target = expand_tilde_local(path);
    std::fs::write(&target, content.as_bytes()).map_err(|e| format!("Failed to save file: {e}"))
}

/// Opens a local file or folder with the operating system's default application.
pub(crate) fn open_local_path(path: &str) -> Result<(), String> {
    let target = expand_tilde_local(path);
    if !target.exists() {
        return Err(format!("Path does not exist: {}", target.display()));
    }
    open_in_os(target.as_os_str())
}

/// Updates Unix permissions (octal mode, e.g. `644` or `0755`) on a local path.
pub(crate) fn chmod_local(path: &str, mode_octal: &str) -> Result<(), String> {
    let (mode, _norm) = parse_octal_mode(mode_octal)?;
    let target = expand_tilde_local(path);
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

/// Opens a file, folder or web address with the application the system has for it.
fn open_in_os(target: &OsStr) -> Result<(), String> {
    #[cfg(windows)]
    {
        shell_execute(target)
    }

    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let mut child = std::process::Command::new(program)
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to launch system application: {e}"))?;
        // Some systems keep it running as long as the application: only its end is waited for.
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}

/// Not through `cmd /C start`, which runs what follows an `&` as a command.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "the system call has no safe wrapper; it only reads the strings, which outlive it"
)]
fn shell_execute(target: &OsStr) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    // The form in which Rust returns resolved paths, which the shell does not take.
    let target = target
        .to_str()
        .and_then(|t| t.strip_prefix(r"\\?\"))
        .filter(|t| !t.starts_with("UNC"))
        .map_or(target, OsStr::new);
    let wide: Vec<u16> = target.encode_wide().chain(std::iter::once(0)).collect();
    let null = std::ptr::null();
    // SAFETY: `wide` ends with a NUL and outlives the call. The other pointers may be null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            null,
            wide.as_ptr(),
            null,
            null,
            SW_SHOWNORMAL,
        )
    };
    // Up to 32 is an error code, not a handle.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(format!(
            "Failed to launch system application (error {})",
            result as usize
        ))
    }
}

/// Checks that a name the server chose can be the name of a local file, and nothing more.
///
/// Elsewhere it could lead out of the folder it is copied to, or name something that is not a
/// file: on Windows, `\` separates folders and `C:`, `a:b` and `NUL` have a meaning of their own.
pub(crate) fn check_local_name(name: &str, windows: bool) -> Result<(), String> {
    let refused = |why: &str| Err(format!("{name:?} cannot be saved on this computer: {why}"));
    if matches!(name, "" | "." | "..") || name.contains(['/', '\0']) {
        return refused("it is not a file name");
    }
    if !windows {
        return Ok(());
    }
    if let Some(c) = name
        .chars()
        .find(|c| c.is_control() || r#"\:*?"<>|"#.contains(*c))
    {
        return refused(&format!("Windows does not allow {c:?} in a name"));
    }
    if name.ends_with(['.', ' ']) {
        return refused("Windows does not allow a dot or a blank at the end of a name");
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_uppercase();
    let is_port = ["COM", "LPT"].iter().any(|port| {
        stem.strip_prefix(port).is_some_and(|n| {
            let mut digits = n.chars();
            matches!(digits.next(), Some('0'..='9' | '¹' | '²' | '³')) && digits.next().is_none()
        })
    });
    if is_port
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
    {
        return refused("Windows reserves this name");
    }
    Ok(())
}

/// Lists a remote directory over SFTP for the right pane of the dual-pane browser.
pub(crate) async fn list_remote_dir(
    session: &SftpSession,
    vault: &VaultState,
    path: Option<String>,
) -> Result<DirListingDto, String> {
    let dir = path
        .filter(|p| !p.trim().is_empty())
        .map(|p| normalize_posix_path(&p))
        .or_else(|| session.initial_path());
    let batch = match &dir {
        Some(dir) => format!("cd {}\npwd\nls -la\n", quote_sftp_arg(dir)?),
        None => "pwd\nls -la\n".to_string(),
    };
    let (output, unread) = session
        .run_listing(vault, &batch)
        .await
        .map_err(|error| folder_error(dir.as_deref(), error))?;
    let resolved_path = extract_pwd_from_output(&output)
        .or(dir)
        .unwrap_or_else(|| "/".to_string());

    let mut entries = parse_sftp_ls_output(&output, &resolved_path);
    sort_entries(&mut entries);

    Ok(DirListingDto {
        parent: posix_parent(&resolved_path),
        path: resolved_path,
        entries,
        unreadable: unread.is_some(),
    })
}

/// The most links of one folder that are looked at: each takes a few questions to the server.
const MAX_LINKS: usize = 200;

/// Which of `links` lead to a folder: those `cd` can enter.
pub(crate) async fn linked_folders(
    session: &SftpSession,
    vault: &VaultState,
    mut links: Vec<String>,
) -> Result<Vec<String>, String> {
    links.truncate(MAX_LINKS);
    let mut batch = String::new();
    for link in &links {
        // From `/` each time, because a `cd` that fails stays where it was.
        let _ = writeln!(batch, "cd /\n-cd {}\npwd", quote_sftp_arg(link)?);
    }
    let (output, _) = session.run_listing(vault, &batch).await?;
    let places: Vec<_> = output
        .lines()
        .filter_map(|line| line.strip_prefix("Remote working directory: "))
        .collect();
    if places.len() != links.len() {
        return Err("The server sent a folder listing that Nook cannot read".to_string());
    }
    Ok(links
        .into_iter()
        .zip(places)
        .filter(|(_, place)| *place != "/")
        .map(|(link, _)| link)
        .collect())
}

/// In plain words why `cd` refused a folder, or the error as it is.
fn folder_error(dir: Option<&str>, error: String) -> String {
    let refused = ["stat remote: ", "Couldn't stat remote file: ", "realpath "]
        .iter()
        .any(|start| error.starts_with(start) || error.contains(&format!(" — {start}")));
    match dir {
        Some(dir) if refused && error.ends_with("No such file or directory") => {
            format!("There is no folder \"{dir}\" on the server")
        }
        Some(dir) if refused && error.ends_with("Permission denied") => {
            format!("The server does not let you read the folder \"{dir}\"")
        }
        _ => error,
    }
}

/// Creates a directory on the remote host via SFTP.
pub(crate) async fn mkdir_remote(
    session: &SftpSession,
    vault: &VaultState,
    remote_path: &str,
) -> Result<(), String> {
    let path = quote_sftp_arg(&normalize_posix_path(remote_path))?;
    session.run_batch(vault, &format!("mkdir {path}\n")).await?;
    Ok(())
}

/// Whether the server itself refused a `rename`, and the connection is not what failed.
pub(crate) fn is_rename_refused(error: &str) -> bool {
    // Before OpenSSH 9: `Couldn't rename file "a" to "b": Failure`.
    error.contains("remote rename \"") || error.contains("Couldn't rename file \"")
}

/// Renames a remote file or directory via SFTP. Returns `false`, having done nothing, when another
/// file has that name and `overwrite` is not set.
pub(crate) async fn rename_remote(
    session: &SftpSession,
    vault: &VaultState,
    old_path: &str,
    new_path: &str,
    overwrite: bool,
) -> Result<bool, String> {
    let new_path = normalize_posix_path(new_path);
    let from = quote_sftp_arg(&normalize_posix_path(old_path))?;
    let to = quote_sftp_arg(&new_path)?;
    // Looked up first, because an OpenSSH server replaces the other file without a word.
    let parent = posix_parent(&new_path).unwrap_or_else(|| "/".to_string());
    let listing = session
        .run_batch(vault, &format!("cd {}\nls -la\n", quote_sftp_arg(&parent)?))
        .await?;
    let existing = parse_sftp_ls_output(&listing, &parent)
        .into_iter()
        .find(|entry| entry.path == new_path);
    if let Some(existing) = &existing {
        if existing.is_dir {
            return Err(format!("\"{new_path}\" is already a folder on the server"));
        }
        if !overwrite {
            return Ok(false);
        }
    }
    let rename = format!("rename {from} {to}\n");
    let mut renamed = session.run_batch(vault, &rename).await;
    if existing.is_some() && renamed.as_ref().is_err_and(|e| is_rename_refused(e)) {
        // Without the OpenSSH extension a server does not rename over an existing file.
        renamed = session
            .run_batch(vault, &format!("rm {to}\n{rename}"))
            .await;
    }
    renamed.map(|_| true)
}

/// Reads a remote UTF-8 text file (up to 2 MiB) via SFTP into memory for inline View / Edit.
pub(crate) async fn read_remote_file(
    session: &SftpSession,
    vault: &VaultState,
    remote_path: &str,
) -> Result<String, String> {
    let clean = normalize_posix_path(remote_path);
    // Created first: `sftp` writes into it and leaves its permissions alone.
    let staged =
        private_temp_file("view", b"").map_err(|e| format!("Failed to create temp file: {e}"))?;
    let tmp_path = &staged.0[0];
    let batch = format!(
        "get {} {}\n",
        quote_sftp_arg(&clean)?,
        quote_sftp_arg(&tmp_path.display().to_string())?
    );
    session.run_batch(vault, &batch).await?;
    read_local_file(&tmp_path.display().to_string())
}

/// Writes UTF-8 text content back to a remote file via SFTP.
pub(crate) async fn write_remote_file(
    session: &SftpSession,
    vault: &VaultState,
    remote_path: &str,
    content: &str,
) -> Result<(), String> {
    let clean = normalize_posix_path(remote_path);
    let staged = private_temp_file("edit", content.as_bytes())
        .map_err(|e| format!("Failed to stage edited file: {e}"))?;
    let tmp_path = &staged.0[0];
    let batch = format!(
        "put {} {}\n",
        quote_sftp_arg(&tmp_path.display().to_string())?,
        quote_sftp_arg(&clean)?
    );
    session.run_batch(vault, &batch).await?;
    Ok(())
}

/// Makes a private temporary folder that is removed when Nook quits.
pub(crate) fn new_preview_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!(
        "nook-sftp-open-{}-{}",
        std::process::id(),
        Uuid::new_v4()
    ));
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only Unix sets a mode"))]
    let mut folder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder
        .create(&dir)
        .map_err(|e| format!("Failed to create temp folder: {e}"))?;
    Ok(dir)
}

/// Refuses a file that the system would run instead of showing it.
fn refuse_program(name: &str) -> Result<(), String> {
    const PROGRAMS: &[&str] = if cfg!(windows) {
        &[
            "appinstaller",
            "application",
            "appx",
            "bat",
            "chm",
            "cmd",
            "com",
            "cpl",
            "exe",
            "hta",
            "img",
            "iso",
            "jar",
            "js",
            "jse",
            "library-ms",
            "lnk",
            "msc",
            "msi",
            "msix",
            "msp",
            "one",
            "pif",
            "ps1",
            "reg",
            "scf",
            "scr",
            "search-ms",
            "settingcontent-ms",
            "url",
            "vhd",
            "vhdx",
            "vb",
            "vbe",
            "vbs",
            "wsf",
            "wsh",
            "xll",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "app",
            "command",
            "dmg",
            "fileloc",
            "inetloc",
            "jar",
            "mobileconfig",
            "mpkg",
            "pkg",
            "scpt",
            "terminal",
            "tool",
            "webloc",
            "workflow",
        ]
    } else {
        &["appimage", "deb", "desktop", "jar", "rpm", "run"]
    };
    // Windows leaves out dots and spaces at the end.
    let name = name.trim_end_matches(['.', ' ']);
    let is_program = name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| PROGRAMS.iter().any(|p| p.eq_ignore_ascii_case(ext)));
    if is_program {
        return Err(format!(
            "\"{name}\" can run commands on this computer, so it is not opened from here. Download it if you trust it"
        ));
    }
    Ok(())
}

/// Tells the system that a file comes from elsewhere, and makes sure that it is not a program.
fn mark_as_downloaded(path: &std::path::Path) -> Result<(), String> {
    #[cfg(unix)]
    let failed = |e: String| format!("The file was not opened: {e}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| failed(e.to_string()))?;
    }
    #[cfg(target_os = "macos")]
    {
        let now = chrono::Utc::now().timestamp();
        let mark = format!("0081;{now:x};Nook;{}", Uuid::new_v4());
        let done = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", &mark])
            .arg(path)
            .output()
            .map_err(|e| failed(e.to_string()))?;
        if !done.status.success() {
            return Err(failed(
                String::from_utf8_lossy(&done.stderr).trim().to_string(),
            ));
        }
    }
    #[cfg(windows)]
    {
        let mut zone = path.as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        // A disk that is not NTFS, as one in memory, has no place for the mark.
        if let Err(err) = std::fs::write(zone, "[ZoneTransfer]\r\nZoneId=3\r\n") {
            tracing::warn!(%err, "The file is not marked as downloaded");
        }
    }
    Ok(())
}

/// Downloads a remote file to a temporary preview directory and opens it with the OS default app.
pub(crate) async fn open_remote_file(
    session: &SftpSession,
    vault: &VaultState,
    remote_path: &str,
) -> Result<String, String> {
    let clean = normalize_posix_path(remote_path);
    let file_name = clean
        .rsplit('/')
        .find(|s| !s.is_empty())
        .ok_or_else(|| "Invalid remote file path".to_string())?;
    check_local_name(file_name, cfg!(windows))?;
    refuse_program(file_name)?;
    let preview_dir = new_preview_dir()?;
    let dest = preview_dir.join(file_name);
    // `sftp` on Windows does not write every name as it is, so it gets a plain one.
    let part = preview_dir.join("nook-download");
    let batch = format!(
        "get {} {}\n",
        quote_sftp_arg(&clean)?,
        quote_sftp_arg(&part.display().to_string())?
    );
    session.run_batch(vault, &batch).await?;
    std::fs::rename(&part, &dest).map_err(|e| format!("The file was not downloaded: {e}"))?;
    mark_as_downloaded(&dest)?;
    open_in_os(dest.as_os_str())?;
    Ok(dest.display().to_string())
}

/// Updates POSIX permissions on a remote path via SFTP `chmod`.
pub(crate) async fn chmod_remote(
    session: &SftpSession,
    vault: &VaultState,
    remote_path: &str,
    mode_octal: &str,
) -> Result<(), String> {
    let (_val, norm) = parse_octal_mode(mode_octal)?;
    let clean = normalize_posix_path(remote_path);
    let batch = format!("chmod {norm} {}\n", quote_sftp_arg(&clean)?);
    session.run_batch(vault, &batch).await?;
    Ok(())
}

/// Removes temporary SFTP preview directories created by this Nook process.
pub(crate) fn cleanup_sftp_preview_dirs() {
    let prefix = format!("nook-sftp-open-{}-", std::process::id());
    cleanup_sftp_preview_dirs_in(&std::env::temp_dir(), &prefix);
}

fn cleanup_sftp_preview_dirs_in(dir: &std::path::Path, prefix: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(prefix) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Removes the preview directories of Nook processes that ended without cleaning up.
pub(crate) fn sweep_dead_sftp_previews() {
    sweep_dead_sftp_previews_in(
        &std::env::temp_dir(),
        rustconn_core::stale_secrets::process_exists,
    );
}

fn sweep_dead_sftp_previews_in(dir: &std::path::Path, alive: impl Fn(u32) -> bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let owner = name
            .to_str()
            .and_then(|n| n.strip_prefix("nook-sftp-open-"))
            .and_then(|rest| rest.split_once('-'))
            .and_then(|(pid, _)| pid.parse::<u32>().ok());
        if owner.is_some_and(|pid| !alive(pid)) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Opens an `http://` or `https://` URL in the user's default system browser.
pub(crate) fn open_external_url(raw_url: &str) -> Result<(), String> {
    let url = normalize_web_url(raw_url)?;

    open_in_os(OsStr::new(&url))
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

pub(crate) fn connection_initial_remote_path_with_cm(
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

pub(crate) fn resolve_effective_username(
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

pub(crate) fn expand_tilde_local(raw: &str) -> PathBuf {
    // Without the `\\?\` of Windows, which neither `sftp` nor a name with `/` works with.
    dunce::simplified(&rustconn_core::home_path::expand_tilde(raw)).to_path_buf()
}

/// Removes slashes at the end. Blanks stay: they are part of the name.
pub(crate) fn normalize_posix_path(raw: &str) -> String {
    let no_trail = raw.trim_end_matches('/');
    if no_trail.is_empty() {
        "/".to_string()
    } else {
        no_trail.to_string()
    }
}

pub(crate) fn join_posix_path(dir: &str, name: &str) -> String {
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
///
/// A control character cannot be quoted: a line break would end the command, and the rest of the
/// name would run as the next one (`!` runs a local shell).
pub(crate) fn quote_sftp_arg(arg: &str) -> Result<String, String> {
    if arg.chars().any(char::is_control) {
        return Err(format!(
            "{arg:?} has a control character in its name, which SFTP commands do not support"
        ));
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    for ch in arg.chars() {
        if matches!(ch, '"' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    Ok(out)
}

fn extract_pwd_from_output(output: &str) -> Option<String> {
    for line in output.lines() {
        if let Some(dir) = line.strip_prefix("Remote working directory: ")
            && !dir.is_empty()
        {
            return Some(normalize_posix_path(dir));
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
    if line.starts_with("sftp>") {
        return None;
    }
    let first = line.chars().next()?;
    if !matches!(first, '-' | 'd' | 'l' | 'c' | 'b' | 'p' | 's') {
        return None;
    }

    // Standard POSIX `ls -l` has 8 whitespace-delimited columns before the filename:
    // perms links owner group size month day time_or_year name...
    let mut parts = Vec::with_capacity(9);
    let mut rest = line;
    for _ in 0..8 {
        rest = rest.trim_start();
        let idx = rest.find(char::is_whitespace)?;
        parts.push(&rest[..idx]);
        rest = &rest[idx..];
    }
    // One blank ends the last column. Any other belongs to the name.
    let rest = rest.strip_prefix(char::is_whitespace)?;
    if rest.is_empty() {
        return None;
    }

    let perms = parts[0];
    let owner = parts[2];
    let group = parts[3];
    let size = parts[4].parse::<u64>().unwrap_or(0);
    let (modified, modified_ts) = parse_ls_timestamp(parts[5], parts[6], parts[7]);

    let is_symlink = first == 'l';
    let is_dir = first == 'd';

    let raw_name = if is_symlink {
        rest.split(" -> ").next().unwrap_or(rest)
    } else {
        rest
    };

    let decoded_name = unescape_sftp_octal(raw_name);
    // A name with a slash is not a name: it would lead out of the folder it is copied to.
    if matches!(decoded_name.as_str(), "" | "." | "..") || decoded_name.contains('/') {
        return None;
    }
    let full_path = join_posix_path(base_dir, &decoded_name);

    Some(FileEntryDto {
        name: decoded_name,
        path: full_path,
        is_dir,
        is_symlink,
        size,
        modified,
        modified_ts,
        permissions: perms.to_string(),
        owner: owner.to_string(),
        group: group.to_string(),
    })
}

/// Decodes OpenSSH `vis`-style `\NNN` 3-digit octal byte escapes (e.g. `\303\250` → `è`)
/// back into UTF-8 filenames while preserving literal backslashes that are not octal escapes.
/// Only bytes above ASCII are decoded: `\012` stays as it is, not a line break.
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
            && matches!(bytes[i + 1], b'2'..=b'3')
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

fn parse_month_abbr(raw: &str) -> Option<u32> {
    match raw.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_ls_timestamp(month_str: &str, day_str: &str, time_or_year: &str) -> (String, i64) {
    let fallback = || {
        let day = if day_str.len() == 1 {
            format!("0{day_str}")
        } else {
            day_str.to_string()
        };
        (format!("{month_str} {day}, {time_or_year}"), 0)
    };
    let (Some(month), Ok(day)) = (parse_month_abbr(month_str), day_str.parse::<u32>()) else {
        return fallback();
    };
    let now = Local::now();
    if let Some((hh, mm)) = time_or_year.split_once(':') {
        let (Ok(hour), Ok(min)) = (hh.parse::<u32>(), mm.parse::<u32>()) else {
            return fallback();
        };
        let mut year = now.year();
        if month > now.month() + 1 {
            year -= 1;
        }
        let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
            return fallback();
        };
        let Some(ndt) = date.and_hms_opt(hour, min, 0) else {
            return fallback();
        };
        let ts = Local
            .from_local_datetime(&ndt)
            .earliest()
            .map_or(0, |dt| dt.timestamp());
        return (ndt.format("%Y-%m-%d %H:%M").to_string(), ts);
    }
    if let Ok(year) = time_or_year.parse::<i32>()
        && let Some(date) = NaiveDate::from_ymd_opt(year, month, day)
        && let Some(ndt) = date.and_hms_opt(0, 0, 0)
    {
        let ts = Local
            .from_local_datetime(&ndt)
            .earliest()
            .map_or(0, |dt| dt.timestamp());
        return (date.format("%Y-%m-%d").to_string(), ts);
    }
    fallback()
}

fn format_system_time(time: SystemTime) -> (String, i64) {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    DateTime::from_timestamp(secs, 0).map_or_else(
        || (String::new(), 0),
        |utc| {
            let local = utc.with_timezone(&Local);
            (local.format("%Y-%m-%d %H:%M").to_string(), secs)
        },
    )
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
    use super::*;

    #[cfg(windows)]
    #[test]
    fn the_files_that_windows_keeps_for_itself_are_not_listed() {
        let dir = std::env::temp_dir().join(format!("nook-sftp-hidden-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create");
        for name in ["mine", "hidden", "system"] {
            std::fs::write(dir.join(name), "").expect("write");
        }
        for (name, flags) in [("hidden", &["+h"][..]), ("system", &["+h", "+s"])] {
            let done = std::process::Command::new("attrib")
                .args(flags)
                .arg(dir.join(name))
                .status();
            assert!(done.expect("attrib").success());
        }
        let listed = list_local_dir(Some(dir.display().to_string())).expect("listing");
        let names: Vec<_> = listed.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["hidden", "mine"]);
        std::fs::remove_dir_all(&dir).expect("clean");
    }

    #[test]
    fn a_folder_that_cannot_be_opened_is_told_in_plain_words() {
        let told = |error: &str| folder_error(Some("/srv/x"), error.to_string());
        assert_eq!(
            told("stat remote: No such file or directory"),
            "There is no folder \"/srv/x\" on the server"
        );
        assert_eq!(
            told("Welcome — Couldn't stat remote file: Permission denied"),
            "The server does not let you read the folder \"/srv/x\""
        );
        let other = "Identity file /k not accessible: No such file or directory";
        assert_eq!(told(other), other);
    }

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
    fn blanks_around_a_listed_name_belong_to_it() {
        let output = "\
-rw-r--r-- 1 ops ops 1 Dec 24 01:00  lead\n\
-rw-r--r-- 1 ops ops 1 Jan  5  2025 trail \r\n\
lrwxrwxrwx 1 ops ops 1 Dec 24 01:00 link  -> x\n";
        let entries = parse_sftp_ls_output(output, "/srv/dir ");
        let paths: Vec<_> = entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(
            paths,
            ["/srv/dir / lead", "/srv/dir /trail ", "/srv/dir /link "]
        );
        assert_eq!(
            extract_pwd_from_output("Remote working directory: /srv/dir \n").as_deref(),
            Some("/srv/dir ")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_local_name_that_ends_with_a_blank_is_not_its_neighbour() {
        let dir = std::env::temp_dir().join(format!("nook-sftp-blank-{}", Uuid::new_v4()));
        for name in ["docs", "docs "] {
            std::fs::create_dir_all(dir.join(name)).expect("create");
            std::fs::write(dir.join(name).join("file"), name).expect("write");
        }
        let blank = dir.join("docs ").display().to_string();
        assert_eq!(
            read_local_file(&format!("{blank}/file")).expect("read"),
            "docs "
        );
        let listing = list_local_dir(Some(blank.clone())).expect("list");
        assert!(listing.path.ends_with("/docs "));
        delete_local(&blank).expect("delete");
        assert!(dir.join("docs").exists() && !dir.join("docs ").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quote_sftp_arg_escapes_quotes_and_backslashes() {
        assert_eq!(quote_sftp_arg("/tmp/a b").expect("ok"), "\"/tmp/a b\"");
        assert_eq!(quote_sftp_arg("a\"b\\c").expect("ok"), "\"a\\\"b\\\\c\"");
        assert_eq!(
            quote_sftp_arg("/tmp/con spazi è 'apici' \"virgolette\" 🚀.txt").expect("ok"),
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
    fn a_file_name_cannot_add_a_command_to_a_batch() {
        assert!(quote_sftp_arg("/srv/a\n!touch pwned").is_err());
        assert!(quote_sftp_arg("/srv/a\r").is_err());
        // The name as `sftp` prints it when it holds a backslash and digits.
        let line = "-rw-r--r-- 1 ops ops 1 Dec 24 01:00 a\\012!touch pwned";
        let entries = parse_sftp_ls_output(line, "/srv");
        assert_eq!(entries[0].name, "a\\012!touch pwned");
    }

    #[test]
    fn a_listed_name_cannot_lead_out_of_its_folder() {
        let line = "-rw-r--r-- 1 ops ops 1 Dec 24 01:00 ../../.profile";
        assert!(parse_sftp_ls_output(line, "/srv").is_empty());
    }

    #[test]
    fn a_name_from_the_server_cannot_leave_the_folder_or_name_a_device() {
        for name in ["", ".", "..", "../x", "/etc", "a\0"] {
            for windows in [false, true] {
                assert!(check_local_name(name, windows).is_err(), "{name:?}");
            }
        }
        for name in [
            r"..\..\evil.bat",
            r"C:\evil.bat",
            "C:evil.bat",
            "file:stream",
            "a\"b",
            "a\nb",
            ".. ",
            "trail ",
            "trail.",
            "nul",
            "NUL.txt",
            "con .log",
            "Com1",
            "lpt9.x",
        ] {
            assert!(check_local_name(name, true).is_err(), "{name:?}");
            assert!(check_local_name(name, false).is_ok(), "{name:?}");
        }
        for name in [
            "a&calc.txt",
            ".env",
            "com10",
            "console",
            " lead",
            "50% è 🚀",
        ] {
            assert!(check_local_name(name, true).is_ok(), "{name:?}");
        }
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
    fn a_local_rename_replaces_a_file_only_when_told() {
        let dir = std::env::temp_dir().join(format!("nook-sftp-rename-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("folder")).expect("create");
        let path = |name: &str| dir.join(name).display().to_string();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).expect("read");
        std::fs::write(dir.join("a"), "a").expect("write");
        std::fs::write(dir.join("b"), "b").expect("write");

        assert_eq!(rename_local(&path("a"), &path("b"), false), Ok(false));
        assert_eq!((read("a"), read("b")), ("a".to_string(), "b".to_string()));
        assert!(rename_local(&path("a"), &path("folder"), true).is_err());
        assert_eq!(rename_local(&path("a"), &path("b"), true), Ok(true));
        assert_eq!(read("b"), "a");

        // Only the case changes, which is not a conflict on any disk.
        for (from, to) in [("b", "B"), ("folder", "Folder")] {
            assert_eq!(rename_local(&path(from), &path(to), false), Ok(true));
        }
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .expect("list")
            .map(|e| e.expect("entry").file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["B", "Folder"]);
        let _ = std::fs::remove_dir_all(&dir);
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

    #[test]
    fn parse_ls_timestamp_includes_year_and_orders_chronologically() {
        let (m_old, ts_old) = parse_ls_timestamp("Jan", "5", "2023");
        let (m_mid, ts_mid) = parse_ls_timestamp("Dec", "20", "2024");
        assert_eq!(m_old, "2023-01-05");
        assert_eq!(m_mid, "2024-12-20");
        assert!(ts_old > 0 && ts_mid > ts_old);

        let (m_recent, ts_recent) = parse_ls_timestamp("Mar", "14", "09:30");
        assert!(m_recent.ends_with("-03-14 09:30"));
        assert!(ts_recent > 0);
    }

    #[test]
    fn cleanup_sftp_preview_dirs_removes_only_matching_prefix() {
        let base = std::env::temp_dir().join(format!("nook-sftp-clean-{}", Uuid::new_v4()));
        let own = base.join("nook-sftp-open-99999-abc");
        let other = base.join("nook-sftp-open-11111-def");
        std::fs::create_dir_all(&own).expect("create own");
        std::fs::create_dir_all(&other).expect("create other");
        std::fs::write(own.join("file.txt"), b"x").expect("write");

        cleanup_sftp_preview_dirs_in(&base, "nook-sftp-open-99999-");
        assert!(!own.exists());
        assert!(other.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn previews_of_a_process_that_was_killed_go_at_the_next_start() {
        let base = std::env::temp_dir().join(format!("nook-sftp-sweep-{}", Uuid::new_v4()));
        let make = |name: &str| {
            let path = base.join(name);
            std::fs::create_dir_all(&path).expect("create");
            path
        };
        let dead = make("nook-sftp-open-11111-abc");
        let alive = make("nook-sftp-open-22222-def");
        let unknown = make("nook-sftp-open-notes");
        std::fs::write(dead.join("file.txt"), b"x").expect("write");

        sweep_dead_sftp_previews_in(&base, |pid| pid == 22222);
        assert!(!dead.exists());
        assert!(alive.exists());
        assert!(unknown.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_remote_file_is_opened_but_never_run() {
        let program = if cfg!(windows) {
            "Invoice.EXE"
        } else if cfg!(target_os = "macos") {
            "Invoice.Command"
        } else {
            "Invoice.Desktop"
        };
        assert!(super::refuse_program(program).is_err());
        assert!(super::refuse_program(&format!("{program}. ")).is_err());
        for shown in ["notes.txt", "report.pdf", "Makefile", "command"] {
            assert!(super::refuse_program(shown).is_ok(), "{shown}");
        }

        let file = std::env::temp_dir().join(format!("nook-mark-{}", Uuid::new_v4()));
        std::fs::write(&file, "text").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("mode");
        }
        super::mark_as_downloaded(&file).expect("mark");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).expect("file").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        #[cfg(target_os = "macos")]
        {
            let mut xattr = std::process::Command::new("/usr/bin/xattr");
            let marks = xattr.arg(&file).output().expect("xattr").stdout;
            assert!(String::from_utf8_lossy(&marks).contains("com.apple.quarantine"));
        }
        std::fs::remove_file(&file).expect("remove");
    }
}
