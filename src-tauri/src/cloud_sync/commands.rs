//! The commands of the settings page, and the thread that notices changes.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustconn_core::config::ConfigManager;
use secrecy::SecretString;
use tauri::{AppHandle, Emitter, Manager, State as TauriState};

use super::state::State;
use super::{CloudSync, CloudSyncDto, Deletions, FolderPreviewDto, lock, look, passwords};
use crate::vault::VaultState;

/// Asks the page to sync, which it puts off while a form is open.
const DUE_EVENT: &str = "cloud-sync:due";
/// Tells every window that files of the configuration changed.
const CHANGED_EVENT: &str = "cloud-sync:changed";

/// How often the files are looked at. Polled, since many network and cloud folders do not report
/// changes.
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// The sync folder is looked at every so many times.
const FOLDER_EVERY: u32 = 4;
/// After a failure it is tried again every so many times: once a minute.
const RETRY_EVERY: u32 = 20;
/// The most that quitting waits for the last changes to be written.
const EXIT_TIMEOUT: Duration = Duration::from_secs(3);

/// Changes when one of `paths`, or a file directly in one that is a folder, does.
fn signature(paths: impl IntoIterator<Item = PathBuf>) -> u64 {
    let mut hasher = DefaultHasher::new();
    for path in paths {
        let mut files = vec![path.clone()];
        if let Ok(entries) = std::fs::read_dir(&path) {
            files.extend(entries.flatten().map(|e| e.path()));
            files.sort();
        }
        for file in files {
            let meta = std::fs::metadata(&file).ok().filter(|m| !m.is_dir());
            file.hash(&mut hasher);
            meta.map(|m| (m.len(), m.modified().ok())).hash(&mut hasher);
        }
    }
    hasher.finish()
}

pub(super) fn config_signature(cm: &ConfigManager) -> u64 {
    let names = [
        "connections.toml",
        "groups.toml",
        "snippets.toml",
        "workspaces.json",
        "config.toml",
        "scripts",
    ];
    let files = names.map(|name| cm.config_dir().join(name));
    signature(files.into_iter().chain([passwords::vault_path(cm)]))
}

pub(super) fn folder_signature(folder: &Path) -> u64 {
    signature([folder.to_path_buf()])
}

/// Looks for changes for as long as Nook runs, and asks for a sync when there are some.
pub(crate) fn watch(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut turn = 0_u32;
        let mut folder_seen = 0;
        loop {
            std::thread::sleep(LOOK_EVERY);
            let Ok(cm) = ConfigManager::new() else {
                continue;
            };
            let Some(folder) = State::load_automatic(&cm).map(|s| s.folder) else {
                continue;
            };
            if turn.is_multiple_of(FOLDER_EVERY) {
                folder_seen = folder_signature(&folder);
            }
            turn = turn.wrapping_add(1);
            let now = (config_signature(&cm), folder_seen);
            let seen = *lock(&app.state::<CloudSync>().seen);
            // `seen` may be newer than a folder looked at some turns ago.
            let retry = turn.is_multiple_of(RETRY_EVERY)
                && lock(&app.state::<CloudSync>().report).problem.is_some();
            let news = now.0 != seen.0 || (now.1 != seen.1 && turn % FOLDER_EVERY == 1);
            if retry || news {
                let _ = app.emit_to(crate::tab_windows::MAIN, DUE_EVENT, ());
            }
        }
    });
}

/// Writes what was changed just before Nook quits.
pub(crate) fn finish_on_exit(app: &AppHandle) {
    let Ok(cm) = ConfigManager::new() else {
        return;
    };
    let Some(sync) = app.try_state::<CloudSync>() else {
        return;
    };
    if State::load_automatic(&cm).is_none() || lock(&sync.seen).0 == config_signature(&cm) {
        return;
    }
    let (done, finished) = std::sync::mpsc::channel();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let sync = app.state::<CloudSync>();
        let vault = app.state::<VaultState>();
        let _ = sync.run(&vault, &cm, Deletions::Ask).await;
        let _ = done.send(());
    });
    let _ = finished.recv_timeout(EXIT_TIMEOUT);
}

fn config() -> Result<ConfigManager, String> {
    ConfigManager::new().map_err(|e| format!("Config error: {e}"))
}

/// Tells the windows when files changed, and returns the new status.
fn answer(app: &AppHandle, sync: &CloudSync, cm: &ConfigManager, changed: bool) -> CloudSyncDto {
    if changed {
        let _ = app.emit(CHANGED_EVENT, ());
    }
    sync.status(cm)
}

#[tauri::command]
pub(crate) async fn cloud_sync_status_cmd(
    sync: TauriState<'_, CloudSync>,
) -> Result<CloudSyncDto, String> {
    Ok(sync.status(&config()?))
}

#[tauri::command]
pub(crate) async fn cloud_sync_look_cmd(folder: String) -> Result<FolderPreviewDto, String> {
    tokio::task::spawn_blocking(move || look(&folder))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn cloud_sync_start_cmd(
    app: AppHandle,
    sync: TauriState<'_, CloudSync>,
    vault: TauriState<'_, VaultState>,
    folder: String,
    device_name: String,
    with_settings: bool,
    automatic: bool,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    let started = sync.start(&vault, &cm, &folder, &device_name, with_settings, automatic);
    let changed = Box::pin(started).await?;
    Ok(answer(&app, &sync, &cm, changed))
}

#[tauri::command]
pub(crate) async fn cloud_sync_run_cmd(
    app: AppHandle,
    sync: TauriState<'_, CloudSync>,
    vault: TauriState<'_, VaultState>,
    deletions: Deletions,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    // The status has the error, next to when it last worked.
    let changed = Box::pin(sync.run(&vault, &cm, deletions)).await;
    Ok(answer(&app, &sync, &cm, changed.unwrap_or(false)))
}

#[tauri::command]
pub(crate) async fn cloud_sync_configure_cmd(
    app: AppHandle,
    sync: TauriState<'_, CloudSync>,
    vault: TauriState<'_, VaultState>,
    device_name: String,
    with_settings: bool,
    trust_commands: bool,
    automatic: bool,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    let configured = sync.configure(&cm, &device_name, with_settings, trust_commands, automatic);
    configured.await?;
    if !automatic {
        return Ok(sync.status(&cm));
    }
    let changed = Box::pin(sync.run(&vault, &cm, Deletions::Ask)).await;
    Ok(answer(&app, &sync, &cm, changed.unwrap_or(false)))
}

#[tauri::command]
pub(crate) async fn cloud_sync_stop_cmd(
    sync: TauriState<'_, CloudSync>,
    remove_file: bool,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    sync.stop(&cm, remove_file).await?;
    Ok(sync.status(&cm))
}

#[tauri::command]
pub(crate) async fn cloud_sync_allow_cmd(
    app: AppHandle,
    sync: TauriState<'_, CloudSync>,
    vault: TauriState<'_, VaultState>,
    keys: Vec<String>,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    sync.allow(&cm, &keys).await?;
    let changed = Box::pin(sync.run(&vault, &cm, Deletions::Ask)).await?;
    Ok(answer(&app, &sync, &cm, changed))
}

#[tauri::command]
pub(crate) async fn cloud_sync_add_vault_cmd(
    sync: TauriState<'_, CloudSync>,
    id: String,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    sync.add_vault(&cm, &id)?;
    Ok(sync.status(&cm))
}

/// Returns the names whose password on this computer was left out, with the status.
#[tauri::command]
pub(crate) async fn cloud_sync_passwords_on_cmd(
    app: AppHandle,
    sync: TauriState<'_, CloudSync>,
    vault: TauriState<'_, VaultState>,
    passphrase: SecretString,
    remember: bool,
) -> Result<(Vec<String>, CloudSyncDto), String> {
    let cm = config()?;
    let kept = Box::pin(sync.passwords_on(&vault, &cm, &passphrase, remember)).await?;
    Ok((kept, answer(&app, &sync, &cm, true)))
}

#[tauri::command]
pub(crate) async fn cloud_sync_passwords_off_cmd(
    app: AppHandle,
    sync: TauriState<'_, CloudSync>,
    vault: TauriState<'_, VaultState>,
) -> Result<CloudSyncDto, String> {
    let cm = config()?;
    sync.change(&cm, |state| state.passwords = false).await?;
    let changed = Box::pin(sync.run(&vault, &cm, Deletions::Ask)).await?;
    Ok(answer(&app, &sync, &cm, changed))
}
