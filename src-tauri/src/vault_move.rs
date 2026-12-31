//! Keeps a stored password with its connection through a rename, a move or a delete.
//!
//! A vault entry is named after the connection and, in the keyring and in KeePass, after
//! its groups. Changing one of those without the entry leaves the connection without its
//! password. So the password is copied to its new name first and read back, then the
//! connection is changed, and only then the old entry is removed. If a password cannot be
//! moved, nothing is changed and the error starts with [`BLOCKED`]; the user can then
//! repeat the edit with `force`, which leaves that password where it is and says so.

use std::collections::HashSet;
use std::path::PathBuf;

use rustconn_core::config::{AppSettings, ConfigManager, SecretBackendType, SecretSettings};
use rustconn_core::models::{Connection, ConnectionGroup, ConnectionThemeOverride, PasswordSource};
use rustconn_core::secret::{
    ConnectionStore, CopiedPassword, KeePassHierarchy, KeysInUse, VaultKey,
    resolve_group_kdbx_path_override, resolve_group_secret_backend, resolve_kdbx_path_override,
    resolve_secret_backend,
};
use secrecy::SecretString;
use serde::Serialize;
use uuid::Uuid;

use crate::conn_detail::{
    ConnectionDetailDto, SaveConnectionDetailResult, preview_connection_detail,
    save_connection_copy_with_cm,
};
use crate::folder_source::store_password;
use crate::group_login::GroupLoginDto;
use crate::inventory::{
    InventorySnapshot, check_may_move, delete_connections_with_cm, delete_group_with_cm,
    edit_group, move_connections_with_cm, rename_connection_with_cm, update_group_with_cm,
};
use crate::vault::{VaultState, load_config};

/// Starts the error of an edit the user may repeat with `force`; the frontend looks for it.
pub(crate) const BLOCKED: &str = "vault-move-blocked: ";

/// The result of an edit, with what the user has to know about the passwords.
#[derive(Debug, Serialize)]
pub(crate) struct Edited<T> {
    #[serde(flatten)]
    pub(crate) result: T,
    pub(crate) vault_warning: Option<String>,
}

/// Which vault an entry is in: the profile, and the KeePass file when a connection or a
/// group has its own.
type Location = (Option<Uuid>, Option<PathBuf>);
type OpenedStore = Result<(ConnectionStore, String), String>;

/// A password that is under its old and its new name.
struct Copy {
    store: usize,
    owner: Uuid,
    name: String,
    from: Vec<VaultKey>,
    to: VaultKey,
    /// Whether the new entry was made here, rather than found with the same password.
    created: bool,
}

/// Whether an edit leaves the entries of a vault alone.
type Skip<'a> = &'a (dyn Fn(&SecretSettings) -> bool + Send + Sync);

struct Mover<'a> {
    vault: &'a VaultState,
    settings: &'a AppSettings,
    skip: Skip<'a>,
    stores: Vec<(Location, OpenedStore)>,
    copies: Vec<Copy>,
    /// Passwords that could not be moved.
    blocked: Vec<String>,
    warnings: Vec<String>,
}

impl Mover<'_> {
    /// Opens each vault once, however many entries of it move.
    async fn open(&mut self, location: Location) -> usize {
        if let Some(index) = self.stores.iter().position(|(l, _)| *l == location) {
            return index;
        }
        let (profile, kdbx) = location.clone();
        let store = self.vault.open_store(profile, kdbx, self.settings).await;
        self.stores.push((location, store));
        self.stores.len() - 1
    }

    /// Moves one password if its key changes. `keys` returns the keys before the edit and
    /// the one after it, for a store.
    async fn copy(
        &mut self,
        owner: Uuid,
        name: &str,
        before: Location,
        after: Location,
        keys: impl Fn(&ConnectionStore) -> Option<(Vec<VaultKey>, VaultKey)>,
    ) {
        let old = self
            .vault
            .effective_for(before.0, before.1.clone(), self.settings);
        if (self.skip)(&old) {
            return;
        }
        let new = self.vault.effective_for(after.0, after.1, self.settings);
        // The keys depend on the kind of vault only, so an edit that does not change them
        // needs no unlocked one.
        let Some((from, to)) = keys(&self.vault.unopened_store(&old)) else {
            return;
        };
        let changes_vault = !same_vault(&old, &new);
        if !changes_vault && from.first() == Some(&to) {
            return;
        }
        let index = self.open(before).await;
        let (store, label) = match &self.stores[index].1 {
            Ok((store, label)) => (store, label),
            Err(e) if changes_vault => {
                self.warnings.push(format!(
                    "\"{name}\" now uses another vault. If a password was stored for it, it \
                     stays in the old one. ({e})"
                ));
                return;
            }
            Err(e) => {
                self.blocked.push(format!("\"{name}\": {e}"));
                return;
            }
        };
        if changes_vault {
            for key in &from {
                if !matches!(store.read(key).await, Ok(None)) {
                    self.warnings.push(format!(
                        "\"{name}\" now uses another vault. Its password stays in {label}; \
                         save it again for this connection."
                    ));
                    return;
                }
            }
            return;
        }
        match store.copy(&from, &to).await {
            Ok(CopiedPassword::NothingStored) => {}
            Ok(copied) => self.copies.push(Copy {
                store: index,
                owner,
                name: name.to_string(),
                from,
                to,
                created: copied == CopiedPassword::Copied,
            }),
            Err(e) => self.blocked.push(format!("\"{name}\" in {label}: {e}")),
        }
    }

    /// Removes the new entries again when the edit did not happen.
    async fn roll_back(&self) {
        for copy in self.copies.iter().filter(|c| c.created) {
            if let Ok((store, _)) = &self.stores[copy.store].1
                && let Err(err) = store
                    .remove(std::slice::from_ref(&copy.to), &KeysInUse::default())
                    .await
            {
                tracing::warn!(%err, "Could not remove a copied vault entry again");
            }
        }
    }

    /// Removes the old entries after the edit was saved as `connections` and `groups`.
    async fn finish(&mut self, connections: &[Connection], groups: &[ConnectionGroup]) {
        let mut moved = Vec::new();
        let mut new_keys = Vec::new();
        for copy in &self.copies {
            let Ok((store, _)) = &self.stores[copy.store].1 else {
                continue;
            };
            let key = connections
                .iter()
                .find(|c| c.id == copy.owner)
                .map(|c| store.key(c, groups))
                .or_else(|| {
                    let group = groups.iter().find(|g| g.id == copy.owner)?;
                    store.group_key(group, groups)
                });
            // Otherwise it was edited again meanwhile: leave both entries.
            if key.as_ref() == Some(&copy.to) {
                moved.push(copy.owner);
                new_keys.push(&copy.to);
            }
        }
        let mut in_use = KeysInUse::by_others(connections, groups, &moved);
        for key in new_keys {
            in_use.insert(key);
        }
        for copy in self.copies.iter().filter(|c| moved.contains(&c.owner)) {
            if let Ok((store, label)) = &self.stores[copy.store].1
                && let Err(e) = store.remove(&copy.from, &in_use).await
            {
                self.warnings.push(format!(
                    "The password of \"{}\" was moved, but a copy is still in {label} under \
                     the old name: {e}",
                    copy.name
                ));
            }
        }
    }
}

/// Whether two settings lead to the same entries, though perhaps by different profiles.
fn same_vault(a: &SecretSettings, b: &SecretSettings) -> bool {
    use SecretBackendType as B;
    match (a.preferred_backend, b.preferred_backend) {
        (B::KdbxFile | B::KeePassXc, B::KdbxFile | B::KeePassXc) => a.kdbx_path == b.kdbx_path,
        (B::LibSecret | B::MacOsKeychain, B::LibSecret | B::MacOsKeychain)
        | (B::EncryptedFile, B::EncryptedFile)
        | (B::ProtonPass, B::ProtonPass) => true,
        (B::Bitwarden, B::Bitwarden) => a.bitwarden_data_dir == b.bitwarden_data_dir,
        (B::Pass, B::Pass) => a.pass_store_dir == b.pass_store_dir,
        (B::PortableEncryptedFile, B::PortableEncryptedFile) => {
            a.portable_file_path == b.portable_file_path
        }
        (B::OnePassword, B::OnePassword) | (B::Passbolt, B::Passbolt) => {
            a.keyring_scope == b.keyring_scope
        }
        _ => false,
    }
}

/// How many connections a message names.
const MOST_NAMES: usize = 5;

const fn is_vault(source: &PasswordSource) -> bool {
    matches!(source, PasswordSource::Vault)
}

/// Runs `apply`, which saves an edit, and moves the passwords it affects. `preview` makes
/// the same change to the names and groups in memory, to know the new keys beforehand.
pub(crate) async fn edit<T>(
    vault: &VaultState,
    cm: &ConfigManager,
    force: bool,
    preview: impl FnOnce(&mut [Connection], &mut Vec<ConnectionGroup>) -> Result<(), String>,
    apply: impl FnOnce() -> Result<T, String>,
) -> Result<Edited<T>, String> {
    edit_after(
        vault,
        cm,
        force,
        &|_| false,
        preview,
        async { Ok(()) },
        apply,
    )
    .await
}

/// Runs `apply`, which saves names and groups that another computer changed, and moves the
/// passwords of this one to the new names. `skip` says which vaults the other computer has
/// already taken care of.
pub(crate) async fn follow<T>(
    vault: &VaultState,
    cm: &ConfigManager,
    skip: Skip<'_>,
    connections: Vec<Connection>,
    groups: Vec<ConnectionGroup>,
    apply: impl FnOnce() -> Result<T, String>,
) -> Result<Edited<T>, String> {
    let preview = |now: &mut [Connection], now_groups: &mut Vec<ConnectionGroup>| {
        for old in now {
            if let Some(new) = connections.iter().find(|c| c.id == old.id) {
                old.clone_from(new);
            }
        }
        // Those that are gone still name the connections that go with them.
        now_groups.retain(|old| groups.iter().all(|new| new.id != old.id));
        now_groups.extend(groups);
        Ok(())
    };
    edit_after(vault, cm, true, skip, preview, async { Ok(()) }, apply).await
}

/// The same, with something to do once the passwords are copied. If `first` fails, nothing changes.
async fn edit_after<T>(
    vault: &VaultState,
    cm: &ConfigManager,
    force: bool,
    skip: Skip<'_>,
    preview: impl FnOnce(&mut [Connection], &mut Vec<ConnectionGroup>) -> Result<(), String>,
    first: impl Future<Output = Result<(), String>>,
    apply: impl FnOnce() -> Result<T, String>,
) -> Result<Edited<T>, String> {
    let (connections, groups, settings) = load_config(cm)?;
    let (mut new_connections, mut new_groups) = (connections.clone(), groups.clone());
    preview(&mut new_connections, &mut new_groups)?;

    let mut mover = Mover {
        vault,
        settings: &settings,
        skip,
        stores: Vec::new(),
        copies: Vec::new(),
        blocked: Vec::new(),
        warnings: Vec::new(),
    };
    for (old, new) in connections.iter().zip(&new_connections) {
        let before = (
            resolve_secret_backend(old, &groups),
            resolve_kdbx_path_override(old, &groups),
        );
        let after = (
            resolve_secret_backend(new, &new_groups),
            resolve_kdbx_path_override(new, &new_groups),
        );
        // The KeePass name has every part any vault uses.
        let renamed = KeePassHierarchy::build_entry_name(old, &groups)
            != KeePassHierarchy::build_entry_name(new, &new_groups);
        if (is_vault(&old.password_source) || is_vault(&new.password_source))
            && (renamed || before != after)
        {
            mover
                .copy(old.id, &old.name, before, after, |store| {
                    Some((store.keys(old, &groups), store.key(new, &new_groups)))
                })
                .await;
        }
    }
    for old in &groups {
        let Some(new) = new_groups.iter().find(|g| g.id == old.id) else {
            continue;
        };
        if !old.password_source.as_ref().is_some_and(is_vault) {
            continue;
        }
        let location = |groups: &[ConnectionGroup]| {
            (
                resolve_group_secret_backend(Some(old.id), groups),
                resolve_group_kdbx_path_override(Some(old.id), groups),
            )
        };
        mover
            .copy(
                old.id,
                &old.name,
                location(&groups),
                location(&new_groups),
                |store| {
                    Some((
                        vec![store.group_key(old, &groups)?],
                        store.group_key(new, &new_groups)?,
                    ))
                },
            )
            .await;
    }

    if !force && !mover.blocked.is_empty() {
        mover.roll_back().await;
        return Err(format!("{BLOCKED}{}", mover.blocked.join("\n")));
    }
    let result = match first.await.and_then(|()| apply()) {
        Ok(result) => result,
        Err(e) => {
            mover.roll_back().await;
            return Err(e);
        }
    };
    if !mover.copies.is_empty() {
        match load_config(cm) {
            Ok((connections, groups, _)) => mover.finish(&connections, &groups).await,
            Err(e) => mover.warnings.push(format!(
                "The old vault entries were kept, because the saved connections could not be \
                 read: {e}"
            )),
        }
    }
    let mut warnings: Vec<String> = mover
        .blocked
        .iter()
        .map(|reason| format!("Password not moved, it stays under the old name. {reason}"))
        .collect();
    warnings.append(&mut mover.warnings);
    Ok(Edited {
        result,
        vault_warning: (!warnings.is_empty()).then(|| warnings.join("\n")),
    })
}

fn parse_id(raw: Option<&str>) -> Option<Uuid> {
    raw.and_then(|raw| Uuid::parse_str(raw.trim()).ok())
}

// The previews below skip input the edit itself will refuse with a proper message.

pub(crate) async fn rename_connection(
    vault: &VaultState,
    cm: &ConfigManager,
    connection_id: &str,
    new_name: &str,
    force: bool,
) -> Result<Edited<InventorySnapshot>, String> {
    let id = parse_id(Some(connection_id));
    edit(
        vault,
        cm,
        force,
        |connections, _| {
            if let Some(c) = connections.iter_mut().find(|c| Some(c.id) == id)
                && !new_name.trim().is_empty()
            {
                c.name = new_name.trim().to_string();
            }
            Ok(())
        },
        || rename_connection_with_cm(cm, connection_id, new_name),
    )
    .await
}

pub(crate) async fn move_connections(
    vault: &VaultState,
    cm: &ConfigManager,
    connection_ids: &[String],
    target_group_id: Option<String>,
    before_connection_id: Option<String>,
    force: bool,
) -> Result<Edited<InventorySnapshot>, String> {
    let ids = parse_ids(connection_ids);
    let group = parse_id(target_group_id.as_deref());
    edit(
        vault,
        cm,
        force,
        |connections, _| {
            for c in connections.iter_mut().filter(|c| ids.contains(&c.id)) {
                check_may_move(c, group)?;
                c.group_id = group;
            }
            Ok(())
        },
        || move_connections_with_cm(cm, connection_ids, target_group_id, before_connection_id),
    )
    .await
}

fn parse_ids(ids: &[String]) -> HashSet<Uuid> {
    ids.iter().filter_map(|id| parse_id(Some(id))).collect()
}

/// The editable fields of a group, without its login.
#[derive(Clone, serde::Deserialize)]
pub(crate) struct GroupEdit {
    pub(crate) name: String,
    pub(crate) parent_id: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) icon: Option<String>,
    #[serde(default)]
    pub(crate) environment: Option<String>,
    /// The terminal colors of what is in it.
    #[serde(default)]
    pub(crate) theme: Option<ConnectionThemeOverride>,
}

pub(crate) async fn update_group(
    vault: &VaultState,
    cm: &ConfigManager,
    group_id: &str,
    input: GroupEdit,
    login: &GroupLoginDto,
    password: Option<SecretString>,
    force: bool,
) -> Result<Edited<InventorySnapshot>, String> {
    // The password goes under the new name, after the old one was copied there.
    let changed = input.clone();
    let save_password = async {
        if password.is_none() {
            return Ok(());
        }
        let (_, mut groups, settings) = load_config(cm)?;
        let group = edit_group(&mut groups, group_id, changed, Some(login))?.clone();
        Box::pin(store_password(vault, &group, &groups, &settings, password))
            .await
            .map_err(|e| format!("The password could not be saved: {e}"))
    };
    let id = parse_id(Some(group_id));
    let name = input.name.trim().to_string();
    let parent = parse_id(input.parent_id.as_deref());
    // On Linux it is too large for the stack.
    Box::pin(edit_after(
        vault,
        cm,
        force,
        &|_| false,
        |_, groups| {
            if let Some(g) = groups.iter_mut().find(|g| Some(g.id) == id)
                && !name.is_empty()
                && parent != id
            {
                g.name = name;
                g.parent_id = parent;
            }
            Ok(())
        },
        save_password,
        || update_group_with_cm(cm, group_id, input, Some(login)),
    ))
    .await
}

pub(crate) async fn delete_group(
    vault: &VaultState,
    cm: &ConfigManager,
    group_id: &str,
    force: bool,
) -> Result<Edited<InventorySnapshot>, String> {
    let id = parse_id(Some(group_id));
    let (_, groups, settings) = load_config(cm)?;
    let mut edited = edit(
        vault,
        cm,
        force,
        |connections, groups| {
            let Some(index) = groups.iter().position(|g| Some(g.id) == id) else {
                return Ok(());
            };
            let parent = groups.remove(index).parent_id;
            for g in groups.iter_mut().filter(|g| g.parent_id == id) {
                g.parent_id = parent;
            }
            for c in connections.iter_mut().filter(|c| c.group_id == id) {
                c.group_id = parent;
            }
            Ok(())
        },
        || delete_group_with_cm(cm, group_id),
    )
    .await?;
    if let Some(group) = groups.iter().find(|g| Some(g.id) == id)
        && let Some(warning) =
            crate::folder_source::forget_password(vault, group, &groups, &settings).await
    {
        let old = edited.vault_warning.into_iter();
        edited.vault_warning = Some(old.chain([warning]).collect::<Vec<_>>().join("\n"));
    }
    Ok(edited)
}

pub(crate) async fn save_connection_detail(
    vault: &VaultState,
    cm: &ConfigManager,
    input: ConnectionDetailDto,
    copy_of: Option<&str>,
    force: bool,
) -> Result<Edited<SaveConnectionDetailResult>, String> {
    let id = parse_id(input.id.as_deref());
    if id.is_none() {
        // A new connection has no password yet.
        return Ok(Edited {
            result: save_connection_copy_with_cm(cm, input, copy_of)?,
            vault_warning: None,
        });
    }
    let preview = input.clone();
    // On Linux it is too large for the stack.
    Box::pin(edit(
        vault,
        cm,
        force,
        |connections, _| {
            connections
                .iter_mut()
                .find(|c| Some(c.id) == id)
                .map_or(Ok(()), |c| preview_connection_detail(cm, c, &preview))
        },
        || save_connection_copy_with_cm(cm, input, None),
    ))
    .await
}

/// Deletes connections, then their passwords unless another connection uses the entry.
///
/// In this order because a connection that is gone with its password left behind is
/// something to report, while a connection that stays without its password is a loss.
pub(crate) async fn delete_connections(
    vault: &VaultState,
    cm: &ConfigManager,
    connection_ids: &[String],
) -> Result<Edited<InventorySnapshot>, String> {
    let before = load_config(cm);
    let result = delete_connections_with_cm(cm, connection_ids)?;
    let vault_warning = match before {
        Ok((connections, groups, settings)) => {
            let ids = parse_ids(connection_ids);
            let gone: Vec<&Connection> = connections
                .iter()
                .filter(|c| ids.contains(&c.id) && is_vault(&c.password_source))
                .collect();
            forget_passwords(vault, &gone, &ids, &connections, &groups, &settings).await
        }
        Err(e) => Some(format!("A stored password was not removed: {e}")),
    };
    Ok(Edited {
        result,
        vault_warning,
    })
}

/// Removes the passwords of `gone`; returns the ones that stay in their vault, and why.
async fn forget_passwords(
    vault: &VaultState,
    gone: &[&Connection],
    ids: &HashSet<Uuid>,
    connections: &[Connection],
    groups: &[ConnectionGroup],
    settings: &AppSettings,
) -> Option<String> {
    if gone.is_empty() {
        return None;
    }
    let ids: Vec<Uuid> = ids.iter().copied().collect();
    let in_use = KeysInUse::by_others(connections, groups, &ids);
    let mut kept: Vec<&str> = Vec::new();
    let mut reason = None;
    for connection in gone {
        if let Err(e) = forget_password(vault, connection, &in_use, groups, settings).await {
            kept.push(&connection.name);
            reason.get_or_insert(e);
        }
    }
    if kept.len() > MOST_NAMES {
        kept.truncate(MOST_NAMES);
        kept.push("…");
    }
    let names = kept.join("\", \"");
    reason.map(|e| format!("The password of \"{names}\" was not removed from the vault: {e}"))
}

async fn forget_password(
    vault: &VaultState,
    connection: &Connection,
    in_use: &KeysInUse,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
) -> Result<(), String> {
    let (store, label) = vault
        .open_store(
            resolve_secret_backend(connection, groups),
            resolve_kdbx_path_override(connection, groups),
            settings,
        )
        .await?;
    store
        .remove(&store.keys(connection, groups), in_use)
        .await
        .map(|_| ())
        .map_err(|e| format!("{label}: {e}"))
}
