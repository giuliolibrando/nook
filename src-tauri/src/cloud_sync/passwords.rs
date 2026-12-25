//! Passwords between computers: an encrypted vault whose entries travel as they are.
//!
//! The vault is the portable encrypted file Nook already has. Every computer keeps a whole copy in
//! its own configuration folder and sends the entries, still encrypted, in its file of the sync
//! folder. All copies have the same header, so an entry of one can be read in all with the one
//! passphrase, and entries are merged one by one without opening them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rustconn_core::config::{AppSettings, ConfigManager, SecretBackendType, SecretSettings};
use rustconn_core::error::SecretError;
use rustconn_core::models::{Connection, ConnectionGroup, Credentials, PasswordSource};
use rustconn_core::secret::{
    ConnectionStore, KeysInUse, SealedStore, VaultKey, assess_passphrase, prepare_portable_store,
    read_sealed_store, resolve_group_kdbx_path_override, resolve_group_secret_backend,
    resolve_kdbx_path_override, resolve_secret_backend, update_sealed_store, verify_sealed_header,
};
use rustconn_core::sync::device_sync::{Entity, Fields, FolderContents, SealedVault, Stamp};
use secrecy::SecretString;
use serde_json::{Value, json};

use super::items::is_machine_vault;
use super::state::State;
use crate::vault::{VaultState, load_config, update_settings, vault_label};

/// The vault with the synchronised passwords on this computer.
pub(super) fn vault_path(cm: &ConfigManager) -> PathBuf {
    cm.config_dir().join("vaults").join("synced-passwords.enc")
}

/// Whether `settings` are those of the synchronised vault.
pub(super) fn is_synced_vault(settings: &SecretSettings, cm: &ConfigManager) -> bool {
    settings.preferred_backend == SecretBackendType::PortableEncryptedFile
        && settings.portable_file_path.as_ref() == Some(&vault_path(cm))
}

fn blobs(entries: &BTreeMap<String, String>) -> Fields {
    entries.iter().map(|(k, v)| (k.clone(), json!(v))).collect()
}

/// Merges the entries of the vault with those of the other computers. Nothing is decrypted.
/// Returns the names of the computers whose entries have another key.
pub(super) fn merge(
    state: &mut State,
    path: &Path,
    contents: &FolderContents,
    clock: Stamp,
) -> Result<Vec<String>, String> {
    let Some(mut vault) = state.vault.clone().filter(|_| state.passwords) else {
        return Ok(Vec::new());
    };
    // A rule that came after the sync was turned on. What is here already stays.
    let vault_kind = SecretBackendType::PortableEncryptedFile;
    if crate::policy::current().check_saving(vault_kind).is_err() {
        return Ok(Vec::new());
    }
    let mut strangers = BTreeSet::new();
    let mut written = None;
    let mut changed_here = false;
    update_sealed_store(path, |current| {
        // A vault that is gone is brought back; its entries were not deleted one by one.
        if let Some(current) = current {
            if current.header != vault.header {
                changed_here = true;
                return None;
            }
            let now = blobs(&current.entries);
            vault
                .entries
                .record_edits(&state.vault_local, &now, &BTreeSet::new(), clock);
        }
        for (_, file) in &contents.files {
            match &file.vault {
                Some(theirs) if theirs.header == vault.header => {
                    vault.entries.merge(&theirs.entries);
                }
                Some(_) if file.device_id != state.device_id => {
                    strangers.insert(file.device_name.clone());
                }
                _ => {}
            }
        }
        let entries: BTreeMap<String, String> = vault
            .entries
            .fields()
            .filter_map(|(name, blob)| Some((name.clone(), blob.as_str()?.to_string())))
            .collect();
        written = Some(blobs(&entries));
        Some(SealedStore {
            header: vault.header.clone(),
            entries,
        })
    })
    .map_err(|e| format!("The synced passwords could not be updated: {e}"))?;
    if changed_here {
        return Err(
            "The passphrase of the synced vault was changed on this computer: turn the sync of passwords off and on again"
                .to_string(),
        );
    }
    if let Some(written) = written {
        state.vault_local = written;
        state.vault = Some(vault);
    }
    Ok(strangers.into_iter().collect())
}

/// A password of the vault used until now, and whose it is.
struct Found<'a> {
    name: &'a str,
    owner: Owner<'a>,
    credentials: Credentials,
}

enum Owner<'a> {
    Connection(&'a Connection),
    Group(&'a ConnectionGroup),
}

/// Reads the passwords that the default vault has for the connections and groups.
async fn read_all<'a>(
    store: &ConnectionStore,
    connections: &'a [Connection],
    groups: &'a [ConnectionGroup],
    settings: &SecretSettings,
) -> Result<Vec<Found<'a>>, String> {
    // An id without a profile means the default vault too.
    let is_default = |profile| !settings.has_profile(profile) || profile.is_none();
    let mut found = Vec::new();
    for connection in connections.iter().filter(|c| {
        c.password_source == PasswordSource::Vault
            && !c.is_dynamic
            && is_default(resolve_secret_backend(c, groups))
            && resolve_kdbx_path_override(c, groups).is_none()
    }) {
        for key in store.keys(connection, groups) {
            if let Some(credentials) = read_one(store, &key, &connection.name).await? {
                found.push(Found {
                    name: &connection.name,
                    owner: Owner::Connection(connection),
                    credentials,
                });
                break;
            }
        }
    }
    for group in groups.iter().filter(|g| {
        g.password_source == Some(PasswordSource::Vault)
            && is_default(resolve_group_secret_backend(Some(g.id), groups))
            && resolve_group_kdbx_path_override(Some(g.id), groups).is_none()
    }) {
        let key = VaultKey::Manager(group.id.to_string());
        if let Some(credentials) = read_one(store, &key, &group.name).await? {
            found.push(Found {
                name: &group.name,
                owner: Owner::Group(group),
                credentials,
            });
        }
    }
    Ok(found)
}

async fn read_one(
    store: &ConnectionStore,
    key: &VaultKey,
    name: &str,
) -> Result<Option<Credentials>, String> {
    let read = store.read(key).await;
    read.map(|found| found.filter(|c| c.password.is_some()))
        .map_err(|e| format!("The password of \"{name}\" could not be read: {e}"))
}

/// The header to use: that of the other computers if they sync passwords already.
fn shared_header(state: &State, contents: &FolderContents) -> Option<Value> {
    contents
        .files
        .iter()
        .filter(|(_, file)| file.device_id != state.device_id)
        .find_map(|(_, file)| Some(file.vault.as_ref()?.header.clone()))
        .or_else(|| Some(state.vault.as_ref()?.header.clone()))
}

/// Starts to sync passwords: opens or creates the vault with `passphrase`, copies into it the
/// passwords of the vault used until now, and makes it the default one. The originals stay.
///
/// Returns the names whose password was already there, different from the one here.
pub(super) async fn turn_on(
    vault: &VaultState,
    cm: &ConfigManager,
    state: &mut State,
    contents: &FolderContents,
    passphrase: &SecretString,
    remember: bool,
) -> Result<Vec<String>, String> {
    let policy = crate::policy::current();
    policy.check_saving(SecretBackendType::PortableEncryptedFile)?;
    let (connections, groups, settings) = load_config(cm)?;
    let old_backend = settings.secrets.preferred_backend;
    if !is_machine_vault(old_backend) {
        return Err(format!(
            "Your passwords are in {}, which has its own way to reach other computers",
            vault_label(&settings, &settings.secrets, None)
        ));
    }
    let path = vault_path(cm);
    let header = shared_header(state, contents);
    if header.is_none() && assess_passphrase(expose(passphrase)).deserves_a_warning() {
        return Err(
            "This passphrase is too easy to guess: anyone who gets the folder can try as many as they like. Use a longer one"
                .to_string(),
        );
    }
    let (secret, checked) = (passphrase.clone(), header.clone());
    tokio::task::spawn_blocking(move || {
        checked.map_or(Ok(()), |header| verify_sealed_header(header, &secret))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| match e {
        SecretError::IncorrectPassphrase => {
            "Wrong passphrase: use the one chosen on the first computer".to_string()
        }
        e => format!("The synced passwords could not be opened: {e}"),
    })?;

    // Everything is read before anything changes.
    let existing = read_sealed_store(&path).map_err(|e| e.to_string())?;
    let same_vault = is_synced_vault(&settings.secrets, cm)
        && existing.as_ref().map(|s| &s.header) == header.as_ref();
    let found = if same_vault {
        Vec::new()
    } else {
        let (store, _) = vault.open_store(None, None, &settings).await?;
        read_all(&store, &connections, &groups, &settings.secrets).await?
    };

    if !same_vault {
        if existing.is_some() {
            // Its passwords, if it was in use, were just read.
            let aside = path.with_extension(format!("{}.old", super::clock()));
            std::fs::rename(&path, aside)
                .map_err(|e| format!("The synced passwords could not be updated: {e}"))?;
        }
        let (secret, target) = (passphrase.clone(), path.clone());
        let made = tokio::task::spawn_blocking(move || {
            if let Some(header) = header {
                let empty = SealedStore {
                    header,
                    entries: BTreeMap::new(),
                };
                return update_sealed_store(&target, |_| Some(empty));
            }
            std::fs::create_dir_all(target.parent().unwrap_or(&target))
                .map_err(|e| SecretError::StoreFailed(e.to_string()))?;
            prepare_portable_store(&target, &secret).map(|_| ())
        })
        .await
        .map_err(|e| e.to_string())?;
        made.map_err(|e| format!("The synced passwords could not be updated: {e}"))?;
        let made = read_sealed_store(&path).map_err(|e| e.to_string())?;
        state.vault = made.map(|made| SealedVault {
            header: made.header,
            entries: Entity::default(),
        });
        state.vault_local = Fields::new();
    }
    state.passwords = true;
    merge(state, &path, contents, super::clock())?;

    let mut new_settings = settings.clone();
    new_settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
    new_settings.secrets.portable_file_path = Some(path.clone());
    new_settings.secrets.portable_save_to_keyring = false;
    vault.set_unlocked(
        SecretBackendType::PortableEncryptedFile,
        None,
        passphrase.clone(),
    );
    let (store, _) = vault.open_store_to_save(None, None, &new_settings).await?;
    let kept = copy_all(&store, found, &connections, &groups).await?;

    update_settings(cm, |settings| {
        settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
        settings.secrets.portable_file_path = Some(path.clone());
        settings.secrets.portable_save_to_keyring = false;
        Ok(())
    })?;
    if remember {
        let backend = SecretBackendType::PortableEncryptedFile;
        VaultState::remember_unlock_secret(cm, None, backend, passphrase).await?;
    }
    state.save(cm)?;
    Ok(kept)
}

fn expose(secret: &SecretString) -> &str {
    use secrecy::ExposeSecret;
    secret.expose_secret()
}

/// Writes `found` into the synchronised vault, except where it has a password already.
async fn copy_all(
    store: &ConnectionStore,
    found: Vec<Found<'_>>,
    connections: &[Connection],
    groups: &[ConnectionGroup],
) -> Result<Vec<String>, String> {
    let key_of = |owner: &Owner| match owner {
        Owner::Connection(connection) => store.key(connection, groups),
        Owner::Group(group) => VaultKey::Manager(group.id.to_string()),
    };
    // This vault finds a password by the name of the connection alone.
    for (i, one) in found.iter().enumerate() {
        let same_name = |other: &&Found| key_of(&other.owner) == key_of(&one.owner);
        if let Some(other) = found[..i].iter().find(same_name)
            && other.credentials.expose_password() != one.credentials.expose_password()
        {
            return Err(format!(
                "Two connections are named \"{}\" and have different passwords. The synced vault tells them apart by name: rename one first",
                one.name
            ));
        }
    }
    let mut kept = Vec::new();
    for one in &found {
        let failed = |e| format!("The password of \"{}\" could not be copied: {e}", one.name);
        let there = store.read(&key_of(&one.owner)).await.map_err(failed)?;
        if let Some(there) = there {
            if there.expose_password() != one.credentials.expose_password() {
                kept.push(one.name.to_string());
            }
            continue;
        }
        match one.owner {
            Owner::Connection(connection) => {
                let in_use = KeysInUse::by_others(connections, groups, &[connection.id]);
                store
                    .save(connection, groups, &one.credentials, &in_use)
                    .await
                    .map(|_| ())
            }
            Owner::Group(group) => store
                .save_group(group, groups, &one.credentials)
                .await
                .map(|_| ()),
        }
        .map_err(failed)?;
    }
    Ok(kept)
}

/// Why passwords saved now would not reach the other computers.
pub(super) fn problem(settings: &AppSettings, cm: &ConfigManager) -> Option<String> {
    (!is_synced_vault(&settings.secrets, cm)).then(|| {
        format!(
            "New passwords are saved in {}, which is not the synced vault: choose the Portable encrypted file as the default vault, or turn the sync of passwords off",
            vault_label(settings, &settings.secrets, None)
        )
    })
}
