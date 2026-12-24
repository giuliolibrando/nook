//! One-time import of a RustConn configuration into Nook's own directory.
//!
//! Everything is copied into a private staging directory first and moved into place only when
//! every file was copied, so a failure never leaves half a configuration behind. The RustConn
//! directory is never changed.

use std::io::Write;
use std::path::{Path, PathBuf};

use rustconn_core::config::ConfigManager;

use crate::vault::default_portable_file_path;

/// Files copied from the RustConn configuration directory. `connections.toml` and `config.toml`
/// are moved into place last: their presence is what marks a directory as configured.
const CONFIG_FILES: &[&str] = &[
    "groups.toml",
    "snippets.toml",
    "clusters.toml",
    "templates.toml",
    "history.toml",
    "profiles.toml",
    "workspace_profiles.toml",
    "secret_backends.toml",
    "trash.toml",
    "tombstones.toml",
    "workspaces.json",
    "custom_themes.json",
    "connection-routes.json",
    "ironrdp_known_hosts",
    "connections.toml",
    "config.toml",
];
const CONFIG_SUBDIRS: &[&str] = &["scripts", "vaults", "bw-profiles", "certs", "bitwarden"];

/// Where RustConn keeps the portable vault unless the settings name another file.
const LEGACY_PORTABLE_STORE: &str = "credentials-portable.enc";

/// Written once an import, or the completion of an older partial one, has succeeded.
const DONE_MARKER: &str = ".rustconn-import-done";

/// Directories of the RustConn installation being imported.
#[derive(Debug, Clone)]
pub(crate) struct LegacyDirs {
    pub(crate) config: PathBuf,
    /// Same as `config` on macOS and Windows, `~/.local/share/rustconn` on Linux.
    pub(crate) data: PathBuf,
}

/// Imports `legacy` into `nook_dir`.
///
/// A directory that is already configured only receives the files it is missing, once: the
/// first versions of the import left out the vault profiles, among others.
pub(crate) fn migrate_legacy_rustconn_config(
    legacy: &LegacyDirs,
    nook_dir: &Path,
) -> Result<(), String> {
    let configured = ["connections.toml", "config.toml"]
        .iter()
        .any(|f| nook_dir.join(f).exists());
    if configured && nook_dir.join(DONE_MARKER).exists() {
        return Ok(());
    }
    let has_legacy = CONFIG_FILES.iter().any(|f| legacy.config.join(f).is_file());
    if !has_legacy {
        return if configured { finish(nook_dir) } else { Ok(()) };
    }

    let parent = nook_dir
        .parent()
        .ok_or_else(|| "The configuration directory has no parent".to_string())?;
    let staging = parent.join(format!(".nook-import-{}", uuid::Uuid::new_v4()));
    let result = stage(legacy, &staging)
        .and_then(|()| {
            if configured && has_inline_profiles(nook_dir) {
                // `config.toml` still lists the profiles; a separate file would replace them.
                remove_if_present(&staging.join("secret_backends.toml"))?;
            }
            create_private_dir(nook_dir)?;
            move_missing(&staging, nook_dir)
        })
        .and_then(|()| finish(nook_dir));
    let _ = std::fs::remove_dir_all(&staging);
    result
}

fn finish(nook_dir: &Path) -> Result<(), String> {
    restrict_permissions(nook_dir)?;
    write_private(&nook_dir.join(DONE_MARKER), b"1\n", false)
}

/// Copies everything worth keeping into `staging`.
fn stage(legacy: &LegacyDirs, staging: &Path) -> Result<(), String> {
    create_private_dir(staging)?;
    for name in CONFIG_FILES {
        let candidates = [legacy.config.join(name), legacy.data.join(name)];
        let Some(src) = candidates.iter().find(|p| p.is_file()) else {
            continue;
        };
        let mut bytes = std::fs::read(src).map_err(|e| describe("read", src, &e))?;
        if src.extension().is_some_and(|ext| ext == "toml")
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            bytes = strip_written_by_header(text).into_bytes();
        }
        write_private(&staging.join(name), &bytes, false)?;
    }
    for name in CONFIG_SUBDIRS {
        let candidates = [legacy.config.join(name), legacy.data.join(name)];
        if let Some(src) = candidates.iter().find(|p| p.is_dir()) {
            copy_dir(src, &staging.join(name))?;
        }
    }
    stage_portable_stores(legacy, staging)
}

/// Puts a copy of the portable vault where Nook looks for it when the settings name no file.
fn stage_portable_stores(legacy: &LegacyDirs, staging: &Path) -> Result<(), String> {
    let store = legacy.data.join(LEGACY_PORTABLE_STORE);
    if !store.is_file() {
        return Ok(());
    }
    // A damaged settings file is imported as it is and reported by the app itself.
    let secrets = ConfigManager::with_config_dir(staging.to_path_buf())
        .load_settings()
        .map(|s| s.secrets)
        .unwrap_or_default();
    let mut targets = Vec::new();
    if secrets.portable_file_path.is_none() {
        targets.push(default_portable_file_path(staging, None));
    }
    for profile in &secrets.backend_profiles {
        if profile.settings.preferred_backend
            == rustconn_core::config::SecretBackendType::PortableEncryptedFile
            && profile.settings.portable_file_path.is_none()
        {
            targets.push(default_portable_file_path(staging, Some(profile.id)));
        }
    }
    let bytes = std::fs::read(&store).map_err(|e| describe("read", &store, &e))?;
    for target in targets {
        if let Some(dir) = target.parent() {
            create_private_dir(dir)?;
        }
        write_private(&target, &bytes, false)?;
    }
    Ok(())
}

fn has_inline_profiles(nook_dir: &Path) -> bool {
    !nook_dir.join("secret_backends.toml").exists()
        && ConfigManager::with_config_dir(nook_dir.to_path_buf())
            .load_settings()
            .is_ok_and(|s| !s.secrets.backend_profiles.is_empty())
}

/// Drops the version marker, which would make RustConn's higher version number look newer.
fn strip_written_by_header(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    for line in content.lines() {
        if line.trim_start().starts_with("written_by") && line.contains('=') {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    create_private_dir(dst)?;
    for entry in std::fs::read_dir(src).map_err(|e| describe("read", src, &e))? {
        let entry = entry.map_err(|e| describe("read", src, &e))?;
        let kind = entry
            .file_type()
            .map_err(|e| describe("read", &entry.path(), &e))?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if kind.is_dir() {
            copy_dir(&path, &target)?;
        } else if path.is_file() {
            let bytes = std::fs::read(&path).map_err(|e| describe("read", &path, &e))?;
            write_private(&target, &bytes, is_executable(&path))?;
        }
    }
    Ok(())
}

/// Moves what `dst` does not have yet out of `src`, never replacing an existing file.
fn move_missing(src: &Path, dst: &Path) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(src)
        .and_then(|dir| dir.map(|e| e.map(|e| e.path())).collect())
        .map_err(|e| describe("read", src, &e))?;
    entries.sort_by_key(|path| {
        CONFIG_FILES
            .iter()
            .position(|name| path.file_name().is_some_and(|n| n == *name))
    });
    for path in entries {
        let Some(name) = path.file_name() else {
            continue;
        };
        let target = dst.join(name);
        if !target.exists() {
            std::fs::rename(&path, &target).map_err(|e| describe("write", &target, &e))?;
        } else if path.is_dir() && target.is_dir() {
            move_missing(&path, &target)?;
        }
    }
    Ok(())
}

fn remove_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(describe("remove", path, &e)),
        _ => Ok(()),
    }
}

fn create_private_dir(dir: &Path) -> Result<(), String> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(|e| describe("create", dir, &e))
}

fn write_private(path: &Path, bytes: &[u8], executable: bool) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(if executable { 0o700 } else { 0o600 });
    }
    #[cfg(not(unix))]
    let _ = executable;
    options
        .open(path)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .map_err(|e| describe("write", path, &e))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o100 != 0)
}

#[cfg(not(unix))]
const fn is_executable(_path: &Path) -> bool {
    false
}

/// Takes group and other access away from the directory and everything in it.
#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::symlink_metadata(path).map_err(|e| describe("read", path, &e))?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    let mode = meta.permissions().mode() & 0o777;
    if mode & 0o077 != 0 {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o700))
            .map_err(|e| describe("restrict", path, &e))?;
    }
    if meta.is_dir() {
        for entry in std::fs::read_dir(path).map_err(|e| describe("read", path, &e))? {
            let entry = entry.map_err(|e| describe("read", path, &e))?;
            restrict_permissions(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "same signature as the Unix version"
)]
const fn restrict_permissions(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn describe(action: &str, path: &Path, err: &std::io::Error) -> String {
    format!("could not {action} {}: {err}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustconn_core::config::{AppSettings, SecretBackendProfile, SecretBackendType};

    struct Fixture {
        base: PathBuf,
        legacy: LegacyDirs,
        nook: PathBuf,
        profile: uuid::Uuid,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// A RustConn installation with every kind of file, laid out as on Linux.
    fn full_installation() -> Fixture {
        let base = std::env::temp_dir().join(format!("nook-migrate-{}", uuid::Uuid::new_v4()));
        let legacy = LegacyDirs {
            config: base.join("config/rustconn"),
            data: base.join("data/rustconn"),
        };
        std::fs::create_dir_all(&legacy.config).expect("config dir");
        std::fs::create_dir_all(&legacy.data).expect("data dir");

        let mut settings = AppSettings::default();
        let profile = SecretBackendProfile::new(
            "Team".to_string(),
            SecretBackendType::PortableEncryptedFile,
            &legacy.config,
        );
        let id = profile.id;
        settings.secrets.backend_profiles.push(profile);
        ConfigManager::with_config_dir(legacy.config.clone())
            .save_settings(&settings)
            .expect("save settings");

        for name in CONFIG_FILES {
            let path = legacy.config.join(name);
            if !path.exists() && *name != "connection-routes.json" {
                std::fs::write(&path, "written_by = \"0.28.5\"\n").expect("write file");
            }
        }
        std::fs::write(legacy.data.join("connection-routes.json"), "{}").expect("routes");
        std::fs::write(legacy.data.join(LEGACY_PORTABLE_STORE), "vault").expect("vault");
        for file in ["scripts/demo.sh", "certs/ca.pem", "bitwarden/x/data.json"] {
            let path = legacy.config.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("subdir");
            std::fs::write(&path, "content").expect("write subfile");
        }
        std::fs::write(legacy.config.join("config.toml.bak"), "stale").expect("bak");
        Fixture {
            nook: base.join("config/nook"),
            base,
            legacy,
            profile: id,
        }
    }

    #[cfg(unix)]
    fn assert_private(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode & 0o077, 0, "{} is {mode:o}", path.display());
        if path.is_dir() {
            for entry in std::fs::read_dir(path).expect("dir") {
                assert_private(&entry.expect("entry").path());
            }
        }
    }

    fn assert_complete(fx: &Fixture) {
        for name in CONFIG_FILES {
            let text = std::fs::read_to_string(fx.nook.join(name)).expect(name);
            if Path::new(name).extension().is_some_and(|ext| ext == "toml") {
                assert!(!text.contains("written_by"), "{name} kept the marker");
            }
        }
        for file in [
            "scripts/demo.sh",
            "certs/ca.pem",
            "bitwarden/x/data.json",
            "portable-vault.enc",
        ] {
            assert!(fx.nook.join(file).is_file(), "missing {file}");
        }
        assert!(default_portable_file_path(&fx.nook, Some(fx.profile)).is_file());
        assert!(!fx.nook.join("config.toml.bak").exists());
        let settings = ConfigManager::with_config_dir(fx.nook.clone())
            .load_settings()
            .expect("settings load");
        assert_eq!(settings.secrets.backend_profiles[0].name, "Team");
        #[cfg(unix)]
        assert_private(&fx.nook);
        let leftovers = std::fs::read_dir(fx.nook.parent().expect("parent"))
            .expect("parent dir")
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".nook-import"));
        assert!(!leftovers, "staging directory left behind");
    }

    #[test]
    fn imports_every_file_with_private_permissions_and_only_once() {
        let fx = full_installation();
        migrate_legacy_rustconn_config(&fx.legacy, &fx.nook).expect("migrate");
        assert_complete(&fx);

        std::fs::write(fx.nook.join("connections.toml"), "# edited\n").expect("edit");
        std::fs::remove_file(fx.nook.join("trash.toml")).expect("remove");
        migrate_legacy_rustconn_config(&fx.legacy, &fx.nook).expect("second run");
        let edited = std::fs::read_to_string(fx.nook.join("connections.toml")).expect("read");
        assert_eq!(edited, "# edited\n");
        assert!(!fx.nook.join("trash.toml").exists(), "ran twice");
    }

    #[test]
    fn completes_an_older_partial_import_without_replacing_anything() {
        let fx = full_installation();
        std::fs::create_dir_all(&fx.nook).expect("nook dir");
        std::fs::write(fx.nook.join("connections.toml"), "# mine\n").expect("connections");
        std::fs::write(fx.nook.join("config.toml"), "").expect("config");

        migrate_legacy_rustconn_config(&fx.legacy, &fx.nook).expect("complete");
        assert_complete(&fx);
        let kept = std::fs::read_to_string(fx.nook.join("connections.toml")).expect("read");
        assert_eq!(kept, "# mine\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_copy_is_reported_leaves_nothing_behind_and_is_retried() {
        use std::os::unix::fs::PermissionsExt;
        let fx = full_installation();
        let blocked = fx.legacy.config.join("trash.toml");
        let set_mode = |mode| {
            std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(mode))
                .expect("chmod");
        };
        set_mode(0o000);
        let err = migrate_legacy_rustconn_config(&fx.legacy, &fx.nook).expect_err("must fail");
        assert!(err.contains("trash.toml"), "{err}");
        assert!(!fx.nook.exists());

        set_mode(0o600);
        migrate_legacy_rustconn_config(&fx.legacy, &fx.nook).expect("retry");
        assert_complete(&fx);
    }
}
