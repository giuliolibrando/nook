//! Writes to the vault on behalf of a connection: save, follow an edit, forget.
//!
//! [`CredentialResolver`] answers "which password does this connection use"; this
//! is the other direction. It exists so that the key a password is written under,
//! the keys it is cleaned from and the key the resolver reads first are decided in
//! one place. Two rules hold throughout:
//!
//! * a password is removed from its old key only by a separate call, after the
//!   copy under the new key was read back;
//! * a key another connection may still read ([`KeysInUse`]) is never removed.

use std::collections::HashSet;
use std::sync::Arc;

use uuid::Uuid;

use super::hierarchy::{KEEPASS_ROOT_GROUP, KeePassHierarchy};
use super::manager::StoreOutcome;
use super::{
    CredentialResolver, KdbxBackend, SecretBackend, SecretManager, select_backend_for_load,
    vault_keys,
};
use crate::config::{SecretBackendType, SecretSettings};
use crate::error::{SecretError, SecretResult};
use crate::models::{Connection, ConnectionGroup, Credentials};

/// One place a password can be stored under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultKey {
    /// The full path of an entry in the KeePass database.
    Kdbx(String),
    /// A key of the [`SecretManager`]'s backends.
    Manager(String),
}

impl VaultKey {
    fn name(&self) -> &str {
        match self {
            Self::Kdbx(name) | Self::Manager(name) => name,
        }
    }
}

/// Every key a set of connections and groups may read its password from.
#[derive(Debug, Default)]
pub struct KeysInUse(HashSet<String>);

impl KeysInUse {
    /// The keys of `groups` and of `connections`, leaving out those in `except`.
    ///
    /// Counts every key format on every backend, whatever the connection's
    /// password source is now: keeping an entry nobody needs is harmless,
    /// removing one somebody needs is not.
    #[must_use]
    pub fn by_others(
        connections: &[Connection],
        groups: &[ConnectionGroup],
        except: &[Uuid],
    ) -> Self {
        let mut keys = HashSet::new();
        for connection in connections.iter().filter(|c| !except.contains(&c.id)) {
            // The keyring list contains the flat backends' keys too.
            let all = vault_keys(connection, groups, SecretBackendType::LibSecret);
            keys.insert(all.primary);
            keys.extend(all.legacy);
            keys.insert(KeePassHierarchy::build_entry_path(connection, groups));
            keys.insert(kdbx_path(&KeePassHierarchy::build_entry_name(
                connection, groups,
            )));
        }
        for group in groups {
            keys.insert(KeePassHierarchy::build_group_entry_path(group, groups));
        }
        Self(keys)
    }

    /// Adds `key`, so that it is not removed either.
    pub fn insert(&mut self, key: &VaultKey) {
        self.0.insert(key.name().to_string());
    }

    fn contains(&self, key: &VaultKey) -> bool {
        self.0.contains(key.name())
    }
}

/// What [`ConnectionStore::copy`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopiedPassword {
    /// No password is stored under the old keys.
    NothingStored,
    /// The new key already held the same password.
    AlreadyThere,
    /// Written under the new key and read back.
    Copied,
}

/// The vault one connection's password is written to.
pub struct ConnectionStore {
    manager: SecretManager,
    /// Set when the password belongs in a `.kdbx` file.
    kdbx: Option<Arc<dyn SecretBackend>>,
    backend: SecretBackendType,
    allow_fallback: bool,
}

impl ConnectionStore {
    /// The store for the effective `settings` of a connection, with `manager`
    /// built from the same settings.
    #[must_use]
    pub fn new(manager: SecretManager, settings: &SecretSettings) -> Self {
        let backend = select_backend_for_load(settings);
        let kdbx = settings
            .kdbx_path
            .as_ref()
            .filter(|_| backend == SecretBackendType::KdbxFile)
            .map(|path| {
                let mut kdbx = KdbxBackend::new(path)
                    .with_read_only(settings.kdbx_read_only)
                    .with_root_search(false);
                if let Some(password) = &settings.kdbx_password {
                    kdbx = kdbx.with_db_password(password.clone());
                }
                if let Some(key_file) = &settings.kdbx_key_file {
                    kdbx = kdbx.with_key_file(key_file);
                }
                if let Some(slot) = &settings.kdbx_yubikey_slot {
                    kdbx = kdbx.with_yubikey_slot(slot);
                }
                Arc::new(kdbx) as Arc<dyn SecretBackend>
            });
        // Only the stores that cannot be locked may hand a write to the local
        // encrypted file. A locked Bitwarden that "saved" there would go on
        // answering with its old password once unlocked.
        let allow_fallback = settings.enable_fallback
            && matches!(
                backend,
                SecretBackendType::LibSecret
                    | SecretBackendType::MacOsKeychain
                    | SecretBackendType::EncryptedFile
            );
        Self {
            manager,
            kdbx,
            backend,
            allow_fallback,
        }
    }

    const fn is_keyring(&self) -> bool {
        matches!(
            self.backend,
            SecretBackendType::LibSecret | SecretBackendType::MacOsKeychain
        )
    }

    /// The key a connection's password is saved under, the first one the
    /// resolver tries.
    #[must_use]
    pub fn key(&self, connection: &Connection, groups: &[ConnectionGroup]) -> VaultKey {
        if self.kdbx.is_some() {
            VaultKey::Kdbx(kdbx_path(&KeePassHierarchy::build_entry_name(
                connection, groups,
            )))
        } else if self.is_keyring() {
            VaultKey::Manager(CredentialResolver::generate_keyring_key_with_hierarchy(
                connection, groups,
            ))
        } else {
            VaultKey::Manager(CredentialResolver::generate_lookup_key(connection))
        }
    }

    /// Every key the password may be under, [`Self::key`] first.
    #[must_use]
    pub fn keys(&self, connection: &Connection, groups: &[ConnectionGroup]) -> Vec<VaultKey> {
        let mut keys = vec![self.key(connection, groups)];
        let mut push = |key: VaultKey| {
            if !keys.contains(&key) {
                keys.push(key);
            }
        };
        let legacy_backend = if self.kdbx.is_some() {
            // The entry without the protocol, as older releases wrote it, then
            // the system keyring: Nook up to 0.3.3 saved KeePass passwords there.
            let path = KeePassHierarchy::build_entry_path(connection, groups);
            push(VaultKey::Kdbx(path.clone()));
            push(VaultKey::Manager(path));
            SecretBackendType::LibSecret
        } else {
            self.backend
        };
        let all = vault_keys(connection, groups, legacy_backend);
        push(VaultKey::Manager(all.primary));
        for key in all.legacy {
            push(VaultKey::Manager(key));
        }
        keys
    }

    /// The key of a group's own password when it depends on the group's name:
    /// only KeePass, every other backend uses the group's id.
    #[must_use]
    pub fn group_key(
        &self,
        group: &ConnectionGroup,
        groups: &[ConnectionGroup],
    ) -> Option<VaultKey> {
        self.kdbx.as_ref()?;
        Some(VaultKey::Kdbx(KeePassHierarchy::build_group_entry_path(
            group, groups,
        )))
    }

    /// Saves a connection's password, then removes copies older releases left
    /// under other keys.
    ///
    /// # Errors
    /// The vault's own error when it did not take the password.
    pub async fn save(
        &self,
        connection: &Connection,
        groups: &[ConnectionGroup],
        credentials: &Credentials,
        in_use: &KeysInUse,
    ) -> SecretResult<StoreOutcome> {
        let key = self.key(connection, groups);
        let outcome = self.write(&key, credentials).await?;
        // The other backends are command line tools where every call takes
        // seconds, and there the resolver finds the new password first.
        if self.is_keyring() || self.kdbx.is_some() {
            for old in self.keys(connection, groups) {
                if old != key && !in_use.contains(&old) && matches!(old, VaultKey::Manager(_)) {
                    let _ = self.manager.delete(old.name()).await;
                }
            }
        }
        Ok(outcome)
    }

    /// Where a group's own password is, for every backend.
    fn own_group_key(&self, group: &ConnectionGroup, groups: &[ConnectionGroup]) -> VaultKey {
        self.group_key(group, groups)
            .unwrap_or_else(|| VaultKey::Manager(group.id.to_string()))
    }

    /// Saves the password that the connections of `group` inherit.
    ///
    /// # Errors
    /// The vault's own error when it did not take the password.
    pub async fn save_group(
        &self,
        group: &ConnectionGroup,
        groups: &[ConnectionGroup],
        credentials: &Credentials,
    ) -> SecretResult<StoreOutcome> {
        self.write(&self.own_group_key(group, groups), credentials)
            .await
    }

    /// Removes the password [`Self::save_group`] saved.
    ///
    /// # Errors
    /// The vault's own error when the password is still there.
    pub async fn remove_group(
        &self,
        group: &ConnectionGroup,
        groups: &[ConnectionGroup],
    ) -> SecretResult<()> {
        self.delete(&self.own_group_key(group, groups)).await
    }

    /// Copies the password found under the first of `from` to `to` and reads it
    /// back. The old entry stays; see [`Self::remove`].
    ///
    /// # Errors
    /// When the vault cannot be read or written, or when `to` already holds a
    /// different password. Nothing that existed before was changed.
    pub async fn copy(&self, from: &[VaultKey], to: &VaultKey) -> SecretResult<CopiedPassword> {
        let mut found = None;
        for key in from {
            if let Some(credentials) = self.read(key).await? {
                found = Some(credentials);
                break;
            }
        }
        let Some(credentials) = found else {
            return Ok(CopiedPassword::NothingStored);
        };
        let existing = match self.read(to).await {
            // No keyring on this machine: the password was found in the fallback file,
            // and the copy goes there too.
            Err(_) if self.allow_fallback => None,
            other => other?,
        };
        if let Some(existing) = existing {
            return if existing.expose_password() == credentials.expose_password() {
                Ok(CopiedPassword::AlreadyThere)
            } else {
                Err(SecretError::StoreFailed(
                    "a different password is already stored under the new name".to_string(),
                ))
            };
        }
        self.write(to, &credentials).await?;
        match self.read(to).await {
            Ok(Some(copy)) if copy.expose_password() == credentials.expose_password() => {
                Ok(CopiedPassword::Copied)
            }
            Ok(_) => {
                let _ = self.delete(to).await;
                Err(SecretError::StoreFailed(
                    "the copied password could not be read back".to_string(),
                ))
            }
            Err(e) => {
                let _ = self.delete(to).await;
                Err(e)
            }
        }
    }

    /// Removes the password from every one of `keys` nobody in `in_use` needs.
    /// Returns whether a stored password was kept because it is in use.
    ///
    /// # Errors
    /// The first failure, after trying all keys.
    pub async fn remove(&self, keys: &[VaultKey], in_use: &KeysInUse) -> SecretResult<bool> {
        let mut kept = false;
        let mut failure = None;
        for key in keys {
            if in_use.contains(key) {
                kept = kept || matches!(self.read(key).await, Ok(Some(_)));
            } else if let Err(e) = self.delete(key).await {
                failure.get_or_insert(e);
            }
        }
        // Some backends report success whatever happened, so look once more.
        if failure.is_none()
            && let Some(first) = keys.first().filter(|key| !in_use.contains(key))
            && match self.read(first).await {
                Err(_) if self.allow_fallback => false,
                other => other?.is_some(),
            }
        {
            failure = Some(SecretError::DeleteFailed(
                "the password is still in the vault".to_string(),
            ));
        }
        failure.map_or(Ok(kept), Err)
    }

    /// Gives every connection in `sharers` its own copy of the password under a
    /// key they share, so that the shared one can be removed.
    ///
    /// Only the keyring has such keys (`{name} ({protocol})`, from before the
    /// group was part of the key); elsewhere this does nothing.
    ///
    /// # Errors
    /// When a copy could not be made; the shared entry is still there.
    pub async fn split_shared(
        &self,
        connection: &Connection,
        sharers: &[Connection],
        groups: &[ConnectionGroup],
    ) -> SecretResult<()> {
        if !self.is_keyring() {
            return Ok(());
        }
        let mine = self.keys(connection, groups);
        let sharers = || sharers.iter().filter(|c| c.id != connection.id);
        if sharers().any(|c| self.key(c, groups) == mine[0]) {
            // Same name, same group: there is one password for both.
            return Ok(());
        }
        for sharer in sharers() {
            let own = self.key(sharer, groups);
            let shared: Vec<VaultKey> = self
                .keys(sharer, groups)
                .into_iter()
                .filter(|key| *key != own && mine.contains(key))
                .collect();
            if !shared.is_empty() && self.read(&own).await?.is_none() {
                self.copy(&shared, &own).await?;
            }
        }
        // Every sharer now reads its own key first.
        let still_primary: Vec<VaultKey> = sharers().map(|c| self.key(c, groups)).collect();
        for key in &mine[1..] {
            if !still_primary.contains(key) {
                self.delete(key).await?;
            }
        }
        Ok(())
    }

    /// Reads exactly `key`. Unlike [`SecretManager::retrieve`] a vault that
    /// cannot answer is an error and not "nothing stored".
    ///
    /// # Errors
    /// When the vault is locked, missing or broken.
    pub async fn read(&self, key: &VaultKey) -> SecretResult<Option<Credentials>> {
        let found = match (key, &self.kdbx) {
            (VaultKey::Kdbx(path), Some(kdbx)) => kdbx.retrieve_entry(path).await?,
            (VaultKey::Kdbx(_), None) => None,
            // Next to a `.kdbx` the keyring holds leftovers at most, and there
            // may be no keyring at all.
            (VaultKey::Manager(name), Some(_)) => {
                self.manager.retrieve_strict(name).await.ok().flatten()
            }
            (VaultKey::Manager(name), None) => self.manager.retrieve_strict(name).await?,
        };
        Ok(found.filter(Credentials::has_password))
    }

    async fn write(&self, key: &VaultKey, credentials: &Credentials) -> SecretResult<StoreOutcome> {
        match (key, &self.kdbx) {
            (VaultKey::Kdbx(path), Some(kdbx)) => {
                kdbx.store(kdbx_name(path), credentials).await?;
                Ok(StoreOutcome::Primary)
            }
            (VaultKey::Manager(name), None)
                if !matches!(
                    self.backend,
                    SecretBackendType::KdbxFile | SecretBackendType::KeePassXc
                ) =>
            {
                self.manager
                    .store_reported(name, credentials, self.allow_fallback)
                    .await
            }
            // KeePass was chosen: never put the password somewhere else.
            _ => Err(SecretError::BackendUnavailable(
                "no KeePass database file is configured".to_string(),
            )),
        }
    }

    async fn delete(&self, key: &VaultKey) -> SecretResult<()> {
        match (key, &self.kdbx) {
            (VaultKey::Kdbx(path), Some(kdbx)) => kdbx.delete(kdbx_name(path)).await,
            (VaultKey::Kdbx(_), None) => Ok(()),
            (VaultKey::Manager(name), Some(_)) => {
                let _ = self.manager.delete(name).await;
                Ok(())
            }
            (VaultKey::Manager(name), None) => self.manager.delete(name).await,
        }
    }
}

fn kdbx_path(entry_name: &str) -> String {
    format!("{KEEPASS_ROOT_GROUP}/{entry_name}")
}

/// The name [`KdbxBackend`] writes and deletes by: it adds the root itself.
fn kdbx_name(path: &str) -> &str {
    path.strip_prefix(KEEPASS_ROOT_GROUP)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path)
}

impl std::fmt::Debug for ConnectionStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionStore")
            .field("backend", &self.backend)
            .field("kdbx", &self.kdbx.is_some())
            .field("allow_fallback", &self.allow_fallback)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::models::PasswordSource;

    /// An in-memory keyring that can be locked or refuse writes.
    #[derive(Default)]
    struct Memory {
        entries: Mutex<HashMap<String, Credentials>>,
        locked: AtomicBool,
        read_only: AtomicBool,
    }

    impl Memory {
        fn check(&self) -> SecretResult<()> {
            if self.locked.load(Ordering::SeqCst) {
                return Err(SecretError::BackendUnavailable("locked".to_string()));
            }
            Ok(())
        }

        fn put(&self, key: &str, password: &str) {
            self.entries
                .lock()
                .unwrap()
                .insert(key.to_string(), Credentials::with_password("u", password));
        }

        fn password(&self, key: &str) -> Option<String> {
            let entries = self.entries.lock().unwrap();
            entries
                .get(key)
                .and_then(|c| c.expose_password().map(str::to_string))
        }
    }

    #[async_trait::async_trait]
    impl SecretBackend for Memory {
        async fn store(&self, id: &str, credentials: &Credentials) -> SecretResult<()> {
            self.check()?;
            if self.read_only.load(Ordering::SeqCst) {
                return Err(SecretError::ReadOnly("memory".to_string()));
            }
            self.entries
                .lock()
                .unwrap()
                .insert(id.to_string(), credentials.clone());
            Ok(())
        }
        async fn retrieve(&self, id: &str) -> SecretResult<Option<Credentials>> {
            self.check()?;
            Ok(self.entries.lock().unwrap().get(id).cloned())
        }
        async fn delete(&self, id: &str) -> SecretResult<()> {
            self.check()?;
            self.entries.lock().unwrap().remove(id);
            Ok(())
        }
        async fn is_available(&self) -> bool {
            true
        }
        fn backend_id(&self) -> &'static str {
            "memory"
        }
        fn display_name(&self) -> &'static str {
            "Memory"
        }
    }

    fn keyring() -> (Arc<Memory>, SecretSettings) {
        let settings = SecretSettings {
            preferred_backend: SecretBackendType::LibSecret,
            enable_fallback: false,
            ..SecretSettings::default()
        };
        (Arc::new(Memory::default()), settings)
    }

    fn manager(memory: &Arc<Memory>) -> SecretManager {
        SecretManager::new(vec![Arc::clone(memory) as Arc<dyn SecretBackend>])
    }

    fn store(memory: &Arc<Memory>, settings: &SecretSettings) -> ConnectionStore {
        ConnectionStore::new(manager(memory), settings)
    }

    async fn resolve(
        memory: &Arc<Memory>,
        settings: &SecretSettings,
        connection: &Connection,
        groups: &[ConnectionGroup],
    ) -> Option<String> {
        CredentialResolver::new(Arc::new(manager(memory)), settings.clone())
            .resolve_with_hierarchy(connection, groups)
            .await
            .unwrap()
            .and_then(|c| c.expose_password().map(str::to_string))
    }

    fn ssh(name: &str, group: Option<&ConnectionGroup>) -> Connection {
        let mut c = Connection::new_ssh(name.to_string(), "192.0.2.1".to_string(), 22);
        c.group_id = group.map(|g| g.id);
        c.password_source = PasswordSource::Vault;
        c
    }

    fn password(value: &str) -> Credentials {
        Credentials::with_password("u", value)
    }

    /// Save, connect, change the password: the resolver used to go on answering
    /// with the first one, from the key it had moved it to.
    #[tokio::test]
    async fn a_changed_password_replaces_the_one_already_used() {
        let (memory, settings) = keyring();
        let group = ConnectionGroup::new("Prod".to_string());
        let conn = ssh("web", Some(&group));
        let groups = [group];
        let store = store(&memory, &settings);
        for value in ["first", "second"] {
            store
                .save(&conn, &groups, &password(value), &KeysInUse::default())
                .await
                .unwrap();
            assert_eq!(
                resolve(&memory, &settings, &conn, &groups).await.as_deref(),
                Some(value)
            );
        }
    }

    /// Two connections with the same name and protocol in different groups keep
    /// their own passwords, and one saving does not remove what the other reads.
    #[tokio::test]
    async fn same_named_connections_do_not_take_each_others_password() {
        let (memory, settings) = keyring();
        let (a, b) = (
            ConnectionGroup::new("A".to_string()),
            ConnectionGroup::new("B".to_string()),
        );
        let (in_a, in_b) = (ssh("web", Some(&a)), ssh("web", Some(&b)));
        let groups = [a, b];
        memory.put("web (ssh)", "shared");
        let conns = [in_a.clone(), in_b.clone()];
        assert_eq!(
            resolve(&memory, &settings, &in_a, &groups).await.as_deref(),
            Some("shared")
        );
        assert_eq!(
            resolve(&memory, &settings, &in_b, &groups).await.as_deref(),
            Some("shared"),
            "reading one must not take the entry from the other"
        );

        memory.entries.lock().unwrap().clear();
        memory.put("web (ssh)", "shared");
        let in_use = KeysInUse::by_others(&conns, &groups, &[in_a.id]);
        store(&memory, &settings)
            .save(&in_a, &groups, &password("new"), &in_use)
            .await
            .unwrap();
        assert_eq!(
            resolve(&memory, &settings, &in_a, &groups).await.as_deref(),
            Some("new")
        );
        assert_eq!(
            resolve(&memory, &settings, &in_b, &groups).await.as_deref(),
            Some("shared")
        );
    }

    #[tokio::test]
    async fn copy_then_remove_moves_a_legacy_entry() {
        let (memory, settings) = keyring();
        let store = store(&memory, &settings);
        let before = ssh("old", None);
        let mut after = before.clone();
        after.name = "new".to_string();
        memory.put("old (ssh)", "pw");
        let from = store.keys(&before, &[]);
        let copied = store.copy(&from, &store.key(&after, &[])).await.unwrap();
        assert_eq!(copied, CopiedPassword::Copied);
        assert_eq!(memory.password("old (ssh)").as_deref(), Some("pw"));
        assert!(!store.remove(&from, &KeysInUse::default()).await.unwrap());
        assert_eq!(memory.password("old (ssh)"), None);
        assert_eq!(memory.password("RustConn/new (ssh)").as_deref(), Some("pw"));
    }

    #[tokio::test]
    async fn a_failed_copy_leaves_the_old_entry() {
        let (memory, settings) = keyring();
        let store = store(&memory, &settings);
        let old = VaultKey::Manager("old".to_string());
        let new = VaultKey::Manager("new".to_string());
        memory.put("old", "pw");

        memory.read_only.store(true, Ordering::SeqCst);
        assert!(store.copy(std::slice::from_ref(&old), &new).await.is_err());
        memory.read_only.store(false, Ordering::SeqCst);

        // A locked vault is an error, not "nothing to move".
        memory.locked.store(true, Ordering::SeqCst);
        assert!(store.copy(std::slice::from_ref(&old), &new).await.is_err());
        memory.locked.store(false, Ordering::SeqCst);

        // Somebody else's password under the new name is not overwritten.
        memory.put("new", "other");
        assert!(store.copy(&[old], &new).await.is_err());
        assert_eq!(memory.password("old").as_deref(), Some("pw"));
        assert_eq!(memory.password("new").as_deref(), Some("other"));
    }

    /// Without a system keyring the passwords are in the fallback file, and move there.
    #[tokio::test]
    async fn a_password_in_the_fallback_file_can_be_moved() {
        let (primary, mut settings) = keyring();
        settings.enable_fallback = true;
        primary.locked.store(true, Ordering::SeqCst);
        let fallback = Arc::new(Memory::default());
        fallback.put("old", "pw");
        let manager = SecretManager::new(vec![
            primary as Arc<dyn SecretBackend>,
            Arc::clone(&fallback) as Arc<dyn SecretBackend>,
        ]);
        let store = ConnectionStore::new(manager, &settings);
        let old = [VaultKey::Manager("old".to_string())];
        let new = VaultKey::Manager("new".to_string());
        assert_eq!(
            store.copy(&old, &new).await.unwrap(),
            CopiedPassword::Copied
        );
        store.remove(&old, &KeysInUse::default()).await.unwrap();
        assert_eq!(fallback.password("old"), None);
        assert_eq!(fallback.password("new").as_deref(), Some("pw"));
    }

    /// Clearing one of two same-named connections: the shared entry goes away,
    /// the other connection keeps the password.
    #[tokio::test]
    async fn split_shared_keeps_the_password_of_the_other_connection() {
        let (memory, settings) = keyring();
        let store = store(&memory, &settings);
        let group = ConnectionGroup::new("A".to_string());
        let (cleared, other) = (ssh("web", None), ssh("web", Some(&group)));
        let groups = [group];
        memory.put("web (ssh)", "shared");
        let conns = [cleared.clone(), other.clone()];
        store.split_shared(&cleared, &conns, &groups).await.unwrap();
        assert_eq!(resolve(&memory, &settings, &cleared, &groups).await, None);
        assert_eq!(
            resolve(&memory, &settings, &other, &groups)
                .await
                .as_deref(),
            Some("shared")
        );
    }

    /// With KeePass chosen a save goes to the `.kdbx` or fails; it used to land
    /// in the system keyring.
    #[tokio::test]
    async fn keepass_never_saves_to_the_keyring() {
        let (memory, _) = keyring();
        let missing = std::env::temp_dir().join(format!("nook-{}.kdbx", Uuid::new_v4()));
        for kdbx_path in [Some(missing), None] {
            let settings = SecretSettings {
                preferred_backend: SecretBackendType::KdbxFile,
                kdbx_enabled: true,
                kdbx_path,
                enable_fallback: false,
                ..SecretSettings::default()
            };
            let saved = store(&memory, &settings)
                .save(
                    &ssh("web", None),
                    &[],
                    &password("pw"),
                    &KeysInUse::default(),
                )
                .await;
            assert!(saved.is_err());
            assert!(memory.entries.lock().unwrap().is_empty());
        }
    }
}
