//! Keeps the computers of one person alike through a folder that some other program syncs.
//!
//! The merge is `rustconn_core::sync::device_sync`. This module decides what is sent, brings what
//! arrives into the configuration files, and never lets it run a command the user has not seen.

pub(crate) mod commands;
mod items;
pub(crate) use items::{AutomaticCommand, commands_of};
mod password_places;
pub(crate) use password_places::passwords_moved_by;
mod passwords;
mod state;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rustconn_core::config::{AppSettings, ConfigManager, SecretBackendProfile, SecretSettings};
use rustconn_core::models::{Connection, PasswordSource, ProtocolConfig};
use rustconn_core::secret::{resolve_kdbx_path_override, resolve_secret_backend};
use rustconn_core::sync::device_sync::{DeviceFile, FolderContents, Stamp, Unreadable};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config_write::config_write_lock;
use crate::vault::{VaultState, backend_type_to_id, parse_backend_type, update_settings};
use crate::vault_move;
use items::{Applied, Local, Trust, Waiting, is_machine_vault};
use password_places::is_another_server;
use state::{LastChange, State, sync_folder};

/// A cloud program may first have to download the files.
const READ_TIMEOUT: Duration = Duration::from_mins(1);
/// How many archives with the files before a sync are kept.
const BACKUPS: usize = 20;
/// Deleting at least this many items, and more than half of all, needs a confirmation.
const MANY_DELETIONS: usize = 10;

fn clock() -> Stamp {
    chrono::Utc::now().timestamp_micros()
}

/// What the page sees of the last sync, besides what [`State`] keeps.
#[derive(Debug, Clone, Default)]
struct Report {
    last_sync: Option<Stamp>,
    problem: Option<String>,
    notes: Vec<String>,
    waiting: Vec<Waiting>,
    devices: Vec<DeviceDto>,
    vaults: Vec<SharedVault>,
    passwords_shared: bool,
    /// Items missing here that need a confirmation before they are deleted elsewhere.
    deletions: usize,
}

/// The syncs of one running Nook.
#[derive(Default)]
pub(crate) struct CloudSync {
    /// Held for a whole sync: only one runs at a time.
    running: tokio::sync::Mutex<()>,
    report: Mutex<Report>,
    /// How the files looked when the last sync started.
    seen: Mutex<(u64, u64)>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct DeviceDto {
    name: String,
    /// Microseconds since 1970.
    written_at: Stamp,
    this: bool,
}

/// A vault that another computer uses and that syncs by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SharedVault {
    /// `None` for the default vault.
    id: Option<Uuid>,
    name: String,
    backend: String,
    server_url: Option<String>,
    path: Option<String>,
}

/// A vault that connections here refer to and that this computer does not have.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct MissingVaultDto {
    id: String,
    name: String,
    backend_label: String,
    /// Its server or its file, for the user to check.
    place: Option<String>,
    connections: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of the settings page"
)]
pub(crate) struct CloudSyncDto {
    enabled: bool,
    folder: Option<String>,
    device_name: String,
    with_settings: bool,
    trust_commands: bool,
    automatic: bool,
    passwords: bool,
    /// Whether the default vault is one whose passwords Nook can send.
    passwords_available: bool,
    /// Whether another computer sends passwords already, so that its passphrase is needed.
    passwords_shared: bool,
    default_vault: String,
    last_sync: Option<Stamp>,
    last_change: Option<LastChange>,
    problem: Option<String>,
    notes: Vec<String>,
    waiting: Vec<Waiting>,
    devices: Vec<DeviceDto>,
    missing_vaults: Vec<MissingVaultDto>,
    /// SSH keys that connections use and this computer does not have.
    missing_keys: Vec<String>,
    deletions: usize,
}

/// What a folder has before the user joins it.
#[derive(Debug, Serialize)]
pub(crate) struct FolderPreviewDto {
    folder: String,
    devices: Vec<String>,
    connections: usize,
    passwords: bool,
    /// Files that are not downloaded yet, or that this version cannot read.
    unreadable: usize,
}

/// What to do when most of the items here have disappeared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Deletions {
    #[default]
    Ask,
    Confirm,
    BringBack,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The result of a sync before anything is written.
struct Plan {
    state: State,
    before: Local,
    applied: Applied,
    deletions: usize,
}

/// Works out what a sync does. `contents` is `None` when the folder cannot be read: then only
/// the time of the edits made here is recorded.
fn plan(
    cm: &ConfigManager,
    contents: Option<&FolderContents>,
    deletions: Deletions,
) -> Result<Option<Plan>, String> {
    let Some(mut state) = State::load(cm)? else {
        return Ok(None);
    };
    let joining = state.is_joining();
    let before = Local::load(cm)?;
    let mut local = before.clone();
    let now = clock();
    state.document.pull_back(now);
    let mut snapshot = items::snapshot(&local, state.with_settings);

    let missing = state.local.keys().filter(|k| !snapshot.contains_key(*k));
    let missing: Vec<String> = missing.cloned().collect();
    let many = missing.len() >= MANY_DELETIONS && missing.len() * 2 > state.local.len();
    if many && deletions == Deletions::Ask {
        let applied = Applied::nothing(local);
        let deletions = missing.len();
        return Ok(Some(Plan {
            state,
            before,
            applied,
            deletions,
        }));
    }
    if many && deletions == Deletions::BringBack {
        state.local.retain(|key, _| !missing.contains(key));
    }
    // Another version may send more fields or fewer; that is not an edit.
    if state.app_version == env!("CARGO_PKG_VERSION") {
        state.document.record_edits(&state.local, &snapshot, now);
    } else {
        let mut comparable = snapshot.clone();
        for (key, entity) in &mut comparable {
            if let Some(old) = state.local.get(key) {
                let new = std::mem::replace(&mut entity.data, old.clone());
                let both = new.into_iter().filter(|(name, _)| old.contains_key(name));
                entity.data.extend(both);
            }
        }
        state.document.record_edits(&state.local, &comparable, now);
        state.app_version = env!("CARGO_PKG_VERSION").to_string();
    }

    let Some(contents) = contents else {
        // Not `record_new` while joining: the others decide what is new.
        if !joining {
            let known = state.local.clone();
            state.document.record_new(&known, &snapshot, false, now);
            state.remember(snapshot);
        }
        let applied = Applied::nothing(local);
        return Ok(Some(Plan {
            state,
            before,
            applied,
            deletions: 0,
        }));
    };
    for (_, file) in &contents.files {
        state.document.merge(&file.document);
    }
    if joining {
        items::adopt_ids(&mut local, &state.document)?;
        snapshot = items::snapshot(&local, state.with_settings);
    }
    let known = state.local.clone();
    state.document.record_new(&known, &snapshot, joining, now);
    if contents.unreadable.is_empty() {
        let others: Vec<_> = contents.files.iter().map(|(_, f)| &f.document).collect();
        state.document.forget_old_deletions(&others, now);
    }

    state
        .places
        .note(&local.connections, &local.groups, &local.settings, false);
    state.scripts.note(&local);
    let trust = Trust {
        all: state.trust_commands,
        approved: &state.approved,
        places: &state.places,
        scripts: &state.scripts,
    };
    let applied = items::apply(&state.document, &local, state.with_settings, &trust);
    state.scripts.note(&applied.local);
    state.remember(items::snapshot(&applied.local, state.with_settings));
    Ok(Some(Plan {
        state,
        before,
        applied,
        deletions: 0,
    }))
}

/// Saves the files as they are before a merge changes them, and returns the archive.
fn back_up(cm: &ConfigManager) -> Result<PathBuf, String> {
    let failed = |e: String| {
        format!("Nothing was synced, because the files could not be backed up first: {e}")
    };
    let dir = cm.config_dir().join("sync-backups");
    std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
    let name = chrono::Local::now().format("before-sync-%Y%m%d-%H%M%S-%3f.zip");
    let path = dir.join(name.to_string());
    cm.backup_to_archive(&path)
        .map_err(|e| failed(e.to_string()))?;
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    old.retain(|p| p.extension().is_some_and(|e| e == "zip"));
    old.sort();
    let surplus = old.len().saturating_sub(BACKUPS);
    for path in &old[..surplus] {
        let _ = std::fs::remove_file(path);
    }
    Ok(path)
}

/// Plans again and writes the result to the configuration. The user may have saved something
/// while passwords were moved, so nothing of an earlier plan is used.
fn commit(
    cm: &ConfigManager,
    contents: Option<&FolderContents>,
    deletions: Deletions,
    notes: &mut Vec<String>,
) -> Result<Option<Plan>, String> {
    let _lock = config_write_lock();
    let Some(mut done) = plan(cm, contents, deletions)? else {
        return Ok(None);
    };
    if done.deletions > 0 {
        return Ok(Some(done));
    }
    if !done.applied.changes.is_empty() {
        let backup = back_up(cm)?;
        done.state.last_change = Some(LastChange {
            at: clock(),
            changes: done.applied.changes.clone(),
            backup: backup.display().to_string(),
        });
    }
    done.applied.local.save(cm, &done.before)?;
    done.state.save(cm)?;
    if let Some(contents) = contents {
        let path = passwords::vault_path(cm);
        match passwords::merge(&mut done.state, &path, contents, clock()) {
            Ok(strangers) => notes.extend(strangers.iter().map(|name| {
                format!(
                    "The passwords of {name} have another key. On that computer, turn the sync of passwords off and on again with the passphrase used here"
                )
            })),
            Err(e) => notes.push(e),
        }
    }
    Ok(Some(done))
}

/// The vaults of this computer that others can use too.
fn shared_vaults(settings: &AppSettings) -> Vec<SharedVault> {
    let secrets = &settings.secrets;
    let profiles = secrets
        .backend_profiles
        .iter()
        .map(|p| (Some(p.id), p.name.as_str(), &p.settings));
    std::iter::once((None, "", secrets))
        .chain(profiles)
        .filter(|(_, _, s)| !is_machine_vault(s.preferred_backend))
        .map(|(id, name, s)| SharedVault {
            id,
            name: name.to_string(),
            backend: backend_type_to_id(s.preferred_backend).to_string(),
            server_url: s.bitwarden_server_url.clone(),
            path: s.kdbx_path.as_ref().or(s.pass_store_dir.as_ref()).map(|p| {
                let path = p.to_string_lossy().into_owned();
                items::shorten_home(&path).unwrap_or(path)
            }),
        })
        .collect()
}

/// Writes the file of this computer if it says something new, and removes the copies that the
/// cloud program made of it.
fn publish(
    cm: &ConfigManager,
    state: &mut State,
    contents: &FolderContents,
    vaults: &[SharedVault],
) -> Result<(), String> {
    let own_path = state.folder.join(DeviceFile::file_name(state.device_id));
    let mut file = DeviceFile::new(state.device_id, state.device_name.clone(), clock());
    file.document = state.document.clone();
    file.vault = state.vault.clone().filter(|_| state.passwords);
    file.vaults = vaults
        .iter()
        .filter_map(|v| serde_json::to_value(v).ok())
        .collect();
    let own = contents.files.iter().find(|(path, _)| *path == own_path);
    if own.is_none_or(|(_, there)| !there.same_content(&file)) {
        // Remembered first, so that the file is recognised even if Nook is stopped in between.
        state.revisions = std::iter::once(file.revision)
            .chain(own.map(|(_, there)| there.revision))
            .collect();
        state.save(cm)?;
        file.write(&state.folder)
            .map_err(|e| format!("The sync folder cannot be written: {e}"))?;
    }
    for (path, copy) in &contents.files {
        if copy.device_id == state.device_id && *path != own_path {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

/// Reads the folder; the error is for the user.
async fn read_folder(state: &State) -> Result<FolderContents, String> {
    let folder = state.folder.clone();
    let shown = folder.display().to_string();
    let read = tokio::task::spawn_blocking(move || FolderContents::read(&folder, clock()));
    let contents = tokio::time::timeout(READ_TIMEOUT, read)
        .await
        .map_err(|_| format!("The sync folder {shown} does not answer"))?
        .map_err(|e| e.to_string())?
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!(
                "The sync folder {shown} is not there. Check that its drive or cloud program is connected"
            ),
            _ => format!("The sync folder {shown} cannot be read: {e}"),
        })?;
    if contents.files.is_empty() && contents.unreadable.is_empty() && !state.revisions.is_empty() {
        // Such as the empty directory under a drive that is not mounted.
        return Err(format!(
            "The sync folder {shown} no longer has the files of Nook. If you removed them on purpose, turn the sync off and on again"
        ));
    }
    Ok(contents)
}

/// What the user should know about files that were left out.
fn notes_on(contents: &FolderContents) -> Vec<String> {
    let count =
        |of: fn(&Unreadable) -> bool| contents.unreadable.iter().filter(|(_, r)| of(r)).count();
    let mut notes = Vec::new();
    if count(|r| *r == Unreadable::Newer) > 0 {
        notes.push(
            "Another computer has a newer Nook, whose data this one cannot read: update Nook here"
                .to_string(),
        );
    }
    if count(|r| *r == Unreadable::Incomplete) > 0 {
        notes.push("The data of another computer has not arrived completely yet".to_string());
    }
    if count(|r| *r == Unreadable::Ahead) > 0 {
        notes.push(
            "The data of another computer is dated in the future and was left out: check the date and time of your computers"
                .to_string(),
        );
    }
    for (name, reason) in &contents.unreadable {
        if let Unreadable::Io(e) = reason {
            notes.push(format!("{name} in the sync folder could not be read: {e}"));
        }
    }
    notes
}

impl CloudSync {
    /// Syncs once. Returns whether the configuration of this computer changed.
    pub(crate) async fn run(
        &self,
        vault: &VaultState,
        cm: &ConfigManager,
        deletions: Deletions,
    ) -> Result<bool, String> {
        let _running = self.running.lock().await;
        // On Linux it is too large for the stack.
        Box::pin(self.run_locked(vault, cm, deletions)).await
    }

    async fn run_locked(
        &self,
        vault: &VaultState,
        cm: &ConfigManager,
        deletions: Deletions,
    ) -> Result<bool, String> {
        let result = self.try_run(vault, cm, deletions).await;
        if let Err(e) = &result {
            lock(&self.report).problem = Some(e.clone());
        }
        result
    }

    async fn try_run(
        &self,
        vault: &VaultState,
        cm: &ConfigManager,
        deletions: Deletions,
    ) -> Result<bool, String> {
        let Some(mut state) = State::load(cm)? else {
            *lock(&self.report) = Report::default();
            return Ok(false);
        };
        *lock(&self.seen) = (
            commands::config_signature(cm),
            commands::folder_signature(&state.folder),
        );
        let read = read_folder(&state).await;
        let (contents, problem) = match read {
            Ok(contents) => (Some(contents), None),
            Err(e) => (None, Some(e)),
        };
        if state.is_joining() {
            // With a part of the data, items that are there already would be added twice.
            if let Some(e) = problem {
                return Err(e);
            }
            if let Some(note) = contents
                .as_ref()
                .and_then(|c| notes_on(c).into_iter().next())
            {
                return Err(format!("The sync was not turned on. {note}"));
            }
        }
        if let Some(contents) = &contents {
            let own = state.folder.join(DeviceFile::file_name(state.device_id));
            let foreign = contents.files.iter().any(|(path, file)| {
                *path == own
                    && !state.revisions.is_empty()
                    && !state.revisions.contains(&file.revision)
            });
            if foreign {
                // The configuration was copied from another computer, or the file was put back
                // to an older version: from here on it is the file of somebody else.
                state.device_id = Uuid::new_v4();
                state.save(cm)?;
            }
        }

        let mut notes = contents.as_ref().map(notes_on).unwrap_or_default();
        let contents = contents.as_ref();
        let Some(mut first) = plan(cm, contents, deletions)? else {
            return Ok(false);
        };
        if note_found_passwords(vault, cm, &first).await? {
            let Some(again) = plan(cm, contents, deletions)? else {
                return Ok(false);
            };
            first = again;
        }
        let done = if passwords_follow(&first) {
            let skip = |settings: &SecretSettings| {
                !is_machine_vault(settings.preferred_backend)
                    || (first.state.passwords && passwords::is_synced_vault(settings, cm))
            };
            let Applied { local, .. } = &first.applied;
            let edited = Box::pin(vault_move::follow(
                vault,
                cm,
                &skip,
                local.connections.clone(),
                local.groups.clone(),
                || commit(cm, contents, deletions, &mut notes),
            ))
            .await?;
            notes.extend(edited.vault_warning);
            edited.result
        } else {
            commit(cm, contents, deletions, &mut notes)?
        };
        let Some(mut done) = done else {
            return Ok(false);
        };
        let changed = !done.applied.changes.is_empty();
        let settings = &done.applied.local.settings;
        if let Some(contents) = contents.filter(|_| done.deletions == 0) {
            let vaults = shared_vaults(settings);
            publish(cm, &mut done.state, contents, &vaults)?;
        }
        done.state.save(cm)?;
        if !done.applied.refused.is_empty() {
            notes.push(format!(
                "This version of Nook cannot use some items that arrived: {}",
                done.applied.refused.join(", ")
            ));
        }
        if done.state.passwords {
            notes.extend(passwords::problem(settings, cm));
        }
        self.finish(&done, contents, problem, notes);
        Ok(changed)
    }

    fn finish(
        &self,
        done: &Plan,
        contents: Option<&FolderContents>,
        problem: Option<String>,
        notes: Vec<String>,
    ) {
        let mut report = lock(&self.report);
        report.problem = problem;
        report.deletions = done.deletions;
        report.notes = notes;
        let Some(contents) = contents else {
            return;
        };
        if done.deletions == 0 {
            report.last_sync = Some(clock());
        }
        report.waiting.clone_from(&done.applied.waiting);
        let others = contents
            .files
            .iter()
            .filter(|(_, file)| file.device_id != done.state.device_id);
        report.passwords_shared = others.clone().any(|(_, file)| file.vault.is_some());
        let mut devices: BTreeMap<Uuid, DeviceDto> = BTreeMap::new();
        let mut vaults: Vec<SharedVault> = Vec::new();
        for (_, file) in others {
            let device = devices.entry(file.device_id).or_insert_with(|| DeviceDto {
                name: file.device_name.clone(),
                written_at: 0,
                this: false,
            });
            device.written_at = device.written_at.max(file.written_at);
            for value in &file.vaults {
                let Ok(vault) = serde_json::from_value::<SharedVault>(value.clone()) else {
                    continue;
                };
                let own = done.applied.local.settings.secrets.preferred_backend;
                if vault.id.is_none() && is_machine_vault(own) {
                    report.notes.push(format!(
                        "{} keeps its passwords in {}. To use them here, choose that vault under Secrets & SSH Agent",
                        file.device_name,
                        parse_backend_type(&vault.backend).display_name()
                    ));
                }
                if !vaults.contains(&vault) {
                    vaults.push(vault);
                }
            }
        }
        report.vaults = vaults;
        report.devices = std::iter::once(DeviceDto {
            name: done.state.device_name.clone(),
            written_at: clock(),
            this: true,
        })
        .chain(devices.into_values())
        .collect();
    }

    /// Starts to sync with the folder the user chose.
    pub(crate) async fn start(
        &self,
        vault: &VaultState,
        cm: &ConfigManager,
        chosen: &str,
        device_name: &str,
        with_settings: bool,
        automatic: bool,
    ) -> Result<bool, String> {
        let _running = self.running.lock().await;
        if State::load(cm).is_ok_and(|state| state.is_some()) {
            return Err("The sync is on already".to_string());
        }
        // What `look` proposed may not be there yet, but the folder around it is.
        let folder = sync_folder(&crate::expand_home(chosen.trim()));
        if !folder.is_dir() {
            let around = folder.parent().unwrap_or(&folder);
            existing_folder(&around.to_string_lossy())?;
        }
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("The sync folder cannot be written: {e}"))?;
        let name = Some(device_name.trim()).filter(|n| !n.is_empty());
        let name = name.map_or_else(default_device_name, ToString::to_string);
        State::new(folder, name, with_settings, automatic).save(cm)?;
        *lock(&self.report) = Report::default();
        let result = Box::pin(self.run_locked(vault, cm, Deletions::Ask)).await;
        if result.is_err() {
            // Nothing half set up: the user sees the error and tries again.
            let _ = std::fs::remove_file(State::path(cm));
        }
        result
    }

    /// Stops the sync on this computer, and removes its file from the folder if asked to.
    pub(crate) async fn stop(&self, cm: &ConfigManager, remove_file: bool) -> Result<(), String> {
        let _running = self.running.lock().await;
        if let Ok(Some(state)) = State::load(cm)
            && remove_file
        {
            let file = state.folder.join(DeviceFile::file_name(state.device_id));
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("The file of this computer was not removed: {e}"));
                }
                _ => {}
            }
        }
        std::fs::remove_file(State::path(cm))
            .map_err(|e| format!("The sync could not be turned off: {e}"))?;
        *lock(&self.report) = Report::default();
        Ok(())
    }

    /// Changes the state while no sync runs.
    async fn change(
        &self,
        cm: &ConfigManager,
        change: impl FnOnce(&mut State),
    ) -> Result<(), String> {
        let _running = self.running.lock().await;
        let mut state = State::load(cm)?.ok_or("The sync is off")?;
        change(&mut state);
        state.save(cm)
    }

    pub(crate) async fn configure(
        &self,
        cm: &ConfigManager,
        device_name: &str,
        with_settings: bool,
        trust_commands: bool,
        automatic: bool,
    ) -> Result<(), String> {
        self.change(cm, |state| {
            if !device_name.trim().is_empty() {
                state.device_name = device_name.trim().to_string();
            }
            if with_settings != state.with_settings {
                // Turned on again, the preferences of the others win; turned off, the ones here
                // are not deleted elsewhere.
                state.local.retain(|key, _| !items::is_settings(key));
                state.with_settings = with_settings;
            }
            state.trust_commands = trust_commands;
            state.automatic = automatic;
        })
        .await
    }

    /// Allows the commands of the waiting items in `keys`, exactly as the user saw them.
    pub(crate) async fn allow(&self, cm: &ConfigManager, keys: &[String]) -> Result<(), String> {
        let waiting = lock(&self.report).waiting.clone();
        self.change(cm, |state| {
            for item in waiting.into_iter().filter(|w| keys.contains(&w.key)) {
                state.approved.insert(item.key, item.commands);
            }
        })
        .await
    }

    /// Starts to sync passwords. Returns the names whose password here was not used, because
    /// another computer has a different one.
    pub(crate) async fn passwords_on(
        &self,
        vault: &VaultState,
        cm: &ConfigManager,
        passphrase: &SecretString,
        remember: bool,
    ) -> Result<Vec<String>, String> {
        let _running = self.running.lock().await;
        // What the others have must be here first.
        Box::pin(self.run_locked(vault, cm, Deletions::Ask)).await?;
        let problem = lock(&self.report).problem.clone();
        if let Some(problem) = problem {
            return Err(problem);
        }
        let mut state = State::load(cm)?.ok_or("The sync is off")?;
        let contents = read_folder(&state).await?;
        if !contents.unreadable.is_empty() {
            return Err(
                "The data of another computer has not arrived completely yet: try again later"
                    .to_string(),
            );
        }
        let turn_on = passwords::turn_on(vault, cm, &mut state, &contents, passphrase, remember);
        let kept = Box::pin(turn_on).await?;
        Box::pin(self.run_locked(vault, cm, Deletions::Ask)).await?;
        Ok(kept)
    }

    /// Adds the vault `id` of another computer to this one, locked and without any secret.
    pub(crate) fn add_vault(&self, cm: &ConfigManager, id: &str) -> Result<(), String> {
        let id = Uuid::parse_str(id).map_err(|e| format!("Invalid profile ID: {e}"))?;
        let shared = lock(&self.report)
            .vaults
            .iter()
            .find(|v| v.id == Some(id))
            .cloned()
            .ok_or_else(|| format!("Backend profile not found: {id}"))?;
        let backend = parse_backend_type(&shared.backend);
        update_settings(cm, |settings| {
            let profiles = &mut settings.secrets.backend_profiles;
            if profiles.iter().any(|p| p.id == id) {
                return Ok(());
            }
            let mut profile = SecretBackendProfile::new(shared.name, backend, cm.config_dir());
            profile.id = id;
            profile.settings.bitwarden_data_dir =
                Some(SecretBackendProfile::data_dir(cm.config_dir(), id));
            profile.settings.keyring_scope = Some(id.to_string());
            profile.settings.bitwarden_server_url = shared.server_url;
            let path = shared.path.map(PathBuf::from);
            if matches!(backend_type_to_id(backend), "kdbx_file" | "keepassxc") {
                profile.settings.kdbx_enabled = true;
                profile.settings.kdbx_path = path;
            } else {
                profile.settings.pass_store_dir = path;
            }
            profiles.push(profile);
            Ok(())
        })
    }

    pub(crate) fn status(&self, cm: &ConfigManager) -> CloudSyncDto {
        let settings = cm.load_settings().unwrap_or_default();
        let report = lock(&self.report).clone();
        let mut dto = CloudSyncDto {
            device_name: default_device_name(),
            default_vault: crate::vault::vault_label(&settings, &settings.secrets, None),
            passwords_available: is_machine_vault(settings.secrets.preferred_backend),
            ..CloudSyncDto::default()
        };
        let state = match State::load(cm) {
            Ok(Some(state)) => state,
            Ok(None) => return dto,
            Err(e) => {
                dto.enabled = true;
                dto.problem = Some(e);
                return dto;
            }
        };
        dto.enabled = true;
        dto.folder = Some(state.folder.display().to_string());
        dto.device_name = state.device_name;
        dto.with_settings = state.with_settings;
        dto.trust_commands = state.trust_commands;
        dto.automatic = state.automatic;
        dto.passwords = state.passwords;
        dto.passwords_shared = report.passwords_shared;
        dto.last_sync = report.last_sync;
        dto.last_change = state.last_change;
        dto.problem = report.problem;
        dto.notes = report.notes;
        dto.waiting = report.waiting;
        dto.devices = report.devices;
        dto.deletions = report.deletions;
        dto.missing_vaults = missing_vaults(cm, &settings, &report.vaults);
        dto.missing_keys = missing_keys(cm);
        dto
    }
}

/// Notes the passwords in the vault of connections that are set to have none and are about to lead
/// elsewhere: Nook would find them all the same. Returns whether there are any.
async fn note_found_passwords(
    vault: &VaultState,
    cm: &ConfigManager,
    plan: &Plan,
) -> Result<bool, String> {
    let before = &plan.before;
    if !before.settings.secrets.enable_fallback || plan.state.trust_commands {
        return Ok(false);
    }
    let after = &plan.applied.local.connections;
    let leads_elsewhere = |old: &Connection| {
        let new = after.iter().find(|new| new.id == old.id);
        new.is_some_and(|new| is_another_server(old, new))
    };
    let mut found = Vec::new();
    for connection in before.connections.iter().filter(|c| {
        c.password_source == PasswordSource::None
            && !c.is_dynamic
            && !plan.state.places.has(c)
            && leads_elsewhere(c)
    }) {
        // One that cannot be looked for now may be found later.
        if may_have_password(vault, before, connection).await {
            found.push(connection);
        }
    }
    if found.is_empty() {
        return Ok(false);
    }
    let Some(mut state) = State::load(cm)? else {
        return Ok(false);
    };
    for connection in found {
        state.places.add_found(connection);
    }
    state.save(cm)?;
    Ok(true)
}

/// Whether the vault of `connection` has a password for it, or cannot tell.
async fn may_have_password(vault: &VaultState, local: &Local, connection: &Connection) -> bool {
    let groups = &local.groups;
    let opened = vault.open_store(
        resolve_secret_backend(connection, groups),
        resolve_kdbx_path_override(connection, groups),
        &local.settings,
    );
    let Ok((store, _)) = opened.await else {
        return true;
    };
    for key in store.keys(connection, groups) {
        match store.read(&key).await {
            Ok(None) => {}
            Ok(Some(found)) if found.password.is_none() => {}
            Ok(Some(_)) | Err(_) => return true,
        }
    }
    false
}

/// Whether the plan renames or moves something whose password is stored by name.
fn passwords_follow(plan: &Plan) -> bool {
    let place = |local: &Local| -> BTreeMap<Uuid, (String, Option<Uuid>, String)> {
        let connections = local
            .connections
            .iter()
            .map(|c| (c.id, (c.name.clone(), c.group_id, c.protocol.to_string())));
        let groups = local
            .groups
            .iter()
            .map(|g| (g.id, (g.name.clone(), g.parent_id, String::new())));
        connections.chain(groups).collect()
    };
    let (before, after) = (place(&plan.before), place(&plan.applied.local));
    before
        .iter()
        .any(|(id, old)| after.get(id).is_some_and(|new| new != old))
}

fn missing_vaults(
    cm: &ConfigManager,
    settings: &AppSettings,
    shared: &[SharedVault],
) -> Vec<MissingVaultDto> {
    let connections = cm.load_connections().unwrap_or_default();
    let groups = cm.load_groups().unwrap_or_default();
    let used: Vec<Uuid> = connections
        .iter()
        .filter_map(|c| c.secret_backend)
        .chain(groups.iter().filter_map(|g| g.secret_backend))
        .collect();
    shared
        .iter()
        .filter_map(|vault| {
            let id = vault
                .id
                .filter(|id| !settings.secrets.has_profile(Some(*id)))?;
            let connections = used.iter().filter(|used| **used == id).count();
            (connections > 0).then(|| MissingVaultDto {
                id: id.to_string(),
                name: vault.name.clone(),
                backend_label: parse_backend_type(&vault.backend)
                    .display_name()
                    .to_string(),
                place: vault.server_url.clone().or_else(|| vault.path.clone()),
                connections,
            })
        })
        .collect()
}

/// The key files that connections and folders name and that are not on this computer.
fn missing_keys(cm: &ConfigManager) -> Vec<String> {
    let connections = cm.load_connections().unwrap_or_default();
    let groups = cm.load_groups().unwrap_or_default();
    let of_connections = connections.iter().filter_map(|c| match &c.protocol_config {
        ProtocolConfig::Ssh(ssh) | ProtocolConfig::Sftp(ssh) => ssh.key_path.as_ref(),
        _ => None,
    });
    let of_groups = groups.iter().filter_map(|g| g.ssh_key_path.as_ref());
    let paths: BTreeSet<String> = of_connections
        .chain(of_groups)
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.trim().is_empty() && !crate::expand_home(p).exists())
        .map(|p| items::shorten_home(&p).unwrap_or(p))
        .collect();
    paths.into_iter().collect()
}

fn default_device_name() -> String {
    rustconn_core::sync::SyncSettings::default().device_name
}

fn existing_folder(chosen: &str) -> Result<PathBuf, String> {
    let chosen = crate::expand_home(chosen.trim());
    if chosen.is_dir() {
        Ok(chosen)
    } else {
        Err(format!("Folder not found: {}", chosen.display()))
    }
}

/// Looks into a folder without changing anything.
fn look(chosen: &str) -> Result<FolderPreviewDto, String> {
    let folder = sync_folder(&existing_folder(chosen)?);
    let contents = FolderContents::read(&folder, clock()).unwrap_or_default();
    let mut connections = HashSet::new();
    let mut devices = BTreeSet::new();
    for (_, file) in &contents.files {
        devices.insert(file.device_name.clone());
        let keys = file.document.entities.keys();
        connections.extend(keys.filter(|k| k.starts_with("connection/")));
    }
    Ok(FolderPreviewDto {
        folder: folder.display().to_string(),
        devices: devices.into_iter().collect(),
        connections: connections.len(),
        passwords: contents.files.iter().any(|(_, f)| f.vault.is_some()),
        unreadable: contents.unreadable.len(),
    })
}

#[cfg(test)]
mod cloud_sync_tests;
