//! Stored passwords through edits, locks and failures, on temporary folders and a stand-in
//! for the system keyring.

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use rustconn_core::config::{
    AppSettings, ConfigManager, SecretBackendProfile, SecretBackendType, SecretSettings,
};
use rustconn_core::error::{SecretError, SecretResult};
use rustconn_core::models::{Connection, ConnectionGroup, Credentials, PasswordSource};
use rustconn_core::secret::SecretBackend;
#[cfg(unix)]
use secrecy::ExposeSecret;
use secrecy::SecretString;
use uuid::Uuid;

use crate::conn_detail::get_connection_detail_with_cm;
use crate::vault::VaultState;
use crate::vault_move::{
    BLOCKED, GroupEdit, delete_connections, delete_group, move_connections, rename_connection,
    save_connection_detail, update_group,
};
use crate::vault_remember;

type Reply<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A keyring in memory. It can refuse writes, or have the user add a connection to `edits`
/// during one.
#[derive(Default)]
pub(crate) struct TestKeyring {
    entries: Mutex<HashMap<String, Credentials>>,
    fails: bool,
    edits: Option<ConfigManager>,
}

// Written out because `async_trait` is not a dependency of this crate.
impl SecretBackend for TestKeyring {
    fn store<'a, 'b, 'c, 'f>(
        &'a self,
        key: &'b str,
        credentials: &'c Credentials,
    ) -> Reply<'f, SecretResult<()>>
    where
        'a: 'f,
        'b: 'f,
        'c: 'f,
    {
        Box::pin(async move {
            if self.fails {
                return Err(SecretError::StoreFailed("refused".to_string()));
            }
            if let Some(cm) = &self.edits {
                let mut connections = cm.load_connections().expect("connections");
                connections.push(ssh("added meanwhile", None));
                cm.save_connections(&connections).expect("save");
            }
            let mut entries = self.entries.lock().expect("entries");
            entries.insert(key.to_string(), credentials.clone());
            drop(entries);
            Ok(())
        })
    }

    fn retrieve<'a, 'b, 'f>(&'a self, key: &'b str) -> Reply<'f, SecretResult<Option<Credentials>>>
    where
        'a: 'f,
        'b: 'f,
    {
        Box::pin(async move { Ok(self.entries.lock().expect("entries").get(key).cloned()) })
    }

    fn delete<'a, 'b, 'f>(&'a self, key: &'b str) -> Reply<'f, SecretResult<()>>
    where
        'a: 'f,
        'b: 'f,
    {
        Box::pin(async move {
            self.entries.lock().expect("entries").remove(key);
            Ok(())
        })
    }

    fn is_available<'a, 'f>(&'a self) -> Reply<'f, bool>
    where
        'a: 'f,
    {
        Box::pin(async { true })
    }

    fn backend_id(&self) -> &'static str {
        "test"
    }

    fn display_name(&self) -> &'static str {
        "Test keyring"
    }
}

struct Fixture {
    dir: PathBuf,
    cm: ConfigManager,
    vault: VaultState,
    keyring: Arc<TestKeyring>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    fn new(secrets: SecretSettings, conns: &[Connection], groups: &[ConnectionGroup]) -> Self {
        let dir = std::env::temp_dir().join(format!("nook-vault-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let cm = ConfigManager::with_config_dir(dir.clone());
        let settings = AppSettings {
            secrets,
            ..AppSettings::default()
        };
        cm.save_settings(&settings).expect("settings");
        cm.save_connections(conns).expect("connections");
        cm.save_groups(groups).expect("groups");
        let keyring = Arc::new(TestKeyring::default());
        let vault = VaultState::with_test_keyring(Arc::clone(&keyring) as Arc<dyn SecretBackend>);
        Self {
            dir,
            cm,
            vault,
            keyring,
        }
    }

    fn keyring(conns: &[Connection], groups: &[ConnectionGroup]) -> Self {
        let secrets = SecretSettings {
            preferred_backend: SecretBackendType::LibSecret,
            ..SecretSettings::default()
        };
        Self::new(secrets, conns, groups)
    }

    /// A portable vault, which can be locked. Its file is in the fixture's folder.
    async fn portable(conns: &[Connection]) -> Self {
        let f = Self::new(SecretSettings::default(), conns, &[]);
        let mut settings = f.cm.load_settings().expect("settings");
        settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
        settings.secrets.portable_file_path = Some(f.dir.join("portable.enc"));
        settings.secrets.keyring_scope = Some(Uuid::new_v4().to_string());
        f.cm.save_settings(&settings).expect("settings");
        f.unlock(false).await;
        f
    }

    async fn unlock(&self, remember: bool) {
        self.vault
            .unlock_backend_with_cm(
                &self.cm,
                "portable_encrypted_file",
                SecretString::from("passphrase"),
                remember,
            )
            .await
            .expect("unlock");
    }

    async fn lock(&self) {
        self.vault
            .lock_backend_with_cm(&self.cm, "portable_encrypted_file")
            .await;
    }

    /// Changes the remembered passphrase behind the app's back, where this platform keeps it.
    async fn replace_remembered(&self, passphrase: Option<&str>) {
        let mut settings = self.cm.load_settings().expect("settings");
        let secret = passphrase.map(SecretString::from);
        if cfg!(unix) {
            let backend = SecretBackendType::PortableEncryptedFile;
            let scope = settings.secrets.keyring_scope.as_deref();
            match &secret {
                Some(secret) => vault_remember::save(backend, scope, secret).await,
                None => vault_remember::forget(backend, scope).await,
            }
            .expect("keyring");
        } else {
            settings.secrets.portable_passphrase_encrypted = None;
            settings.secrets.portable_passphrase = secret;
            if passphrase.is_some() {
                assert!(settings.secrets.encrypt_portable_passphrase());
            }
            self.cm.save_settings(&settings).expect("settings");
        }
    }

    async fn store(&self, conn: &Connection, password: &str) -> Result<String, String> {
        self.vault
            .store_for_connection_with_cm(
                &self.cm,
                &conn.id.to_string(),
                None,
                SecretString::from(password),
                None,
            )
            .await
    }

    /// The password the connection gets when it connects now.
    async fn password(&self, conn: &Connection) -> Option<String> {
        let connections = self.cm.load_connections().expect("connections");
        let groups = self.cm.load_groups().expect("groups");
        let settings = self.cm.load_settings().expect("settings");
        let saved = connections
            .iter()
            .find(|c| c.id == conn.id)
            .expect("connection");
        self.vault
            .resolve_for_connection(saved, &groups, &settings)
            .await
            .expect("resolve")
            .and_then(|c| c.expose_password().map(str::to_string))
    }

    async fn entry(&self, key: &str) -> bool {
        self.keyring.retrieve(key).await.expect("read").is_some()
    }

    fn names(&self) -> Vec<String> {
        let connections = self.cm.load_connections().expect("connections");
        connections.into_iter().map(|c| c.name).collect()
    }

    async fn needs_unlock(&self, conn: &Connection) -> bool {
        self.vault
            .check_connection_secret_with_cm(&self.cm, &conn.id.to_string())
            .await
            .expect("check")
            .needs_unlock
    }
}

fn ssh(name: &str, group: Option<&ConnectionGroup>) -> Connection {
    let mut c = Connection::new_ssh(name.to_string(), "192.0.2.1".to_string(), 22);
    c.group_id = group.map(|g| g.id);
    c.password_source = PasswordSource::Vault;
    c
}

#[tokio::test]
async fn a_changed_password_is_the_one_used() {
    let group = ConnectionGroup::new("Prod".to_string());
    let conn = ssh("web", Some(&group));
    let f = Fixture::keyring(std::slice::from_ref(&conn), &[group]);
    for value in ["first", "second"] {
        f.store(&conn, value).await.expect("store");
        assert_eq!(f.password(&conn).await.as_deref(), Some(value));
    }
}

/// Every edit that renames the entry of a connection: the password stays with it and no
/// copy is left behind.
#[tokio::test]
#[cfg_attr(windows, ignore = "Windows has no such keyring")]
async fn the_password_follows_renames_and_moves() {
    let prod = ConnectionGroup::new("Prod".to_string());
    let mut inner = ConnectionGroup::new("Inner".to_string());
    inner.parent_id = Some(prod.id);
    let conn = ssh("web", Some(&inner));
    let f = Fixture::keyring(std::slice::from_ref(&conn), &[prod.clone(), inner.clone()]);
    let id = conn.id.to_string();
    f.store(&conn, "pw").await.expect("store");
    let mut old_key = "RustConn/Prod/Inner/web (ssh)";
    assert!(f.entry(old_key).await);

    for step in 0..5 {
        let (warning, new_key) = match step {
            0 => (
                rename_connection(&f.vault, &f.cm, &id, " db ", false)
                    .await
                    .expect("rename")
                    .vault_warning,
                "RustConn/Prod/Inner/db (ssh)",
            ),
            1 => {
                let no_login = crate::group_login::GroupLoginDto::default();
                let input = GroupEdit {
                    environment: None,
                    theme: None,
                    name: "Live".to_string(),
                    parent_id: None,
                    description: None,
                    icon: None,
                };
                (
                    update_group(
                        &f.vault,
                        &f.cm,
                        &prod.id.to_string(),
                        input,
                        &no_login,
                        None,
                        false,
                    )
                    .await
                    .expect("rename group")
                    .vault_warning,
                    "RustConn/Live/Inner/db (ssh)",
                )
            }
            2 => (
                delete_group(&f.vault, &f.cm, &inner.id.to_string(), false)
                    .await
                    .expect("delete group")
                    .vault_warning,
                "RustConn/Live/db (ssh)",
            ),
            3 => (
                move_connections(
                    &f.vault,
                    &f.cm,
                    std::slice::from_ref(&id),
                    None,
                    None,
                    false,
                )
                .await
                .expect("move")
                .vault_warning,
                "RustConn/db (ssh)",
            ),
            _ => {
                let mut detail = get_connection_detail_with_cm(&f.cm, &id).expect("detail");
                detail.name = "cache".to_string();
                detail.group_id = Some(prod.id.to_string());
                (
                    save_connection_detail(&f.vault, &f.cm, detail, None, false)
                        .await
                        .expect("save")
                        .vault_warning,
                    "RustConn/Live/cache (ssh)",
                )
            }
        };
        assert_eq!(warning, None, "step {step}");
        assert_eq!(
            f.password(&conn).await.as_deref(),
            Some("pw"),
            "step {step}"
        );
        assert!(f.entry(new_key).await, "step {step}");
        assert!(!f.entry(old_key).await, "step {step}");
        old_key = new_key;
    }

    let deleted = delete_connections(&f.vault, &f.cm, std::slice::from_ref(&id))
        .await
        .expect("delete");
    assert_eq!(deleted.vault_warning, None);
    assert!(!f.entry(old_key).await);
}

/// `web (ssh)`, as older releases wrote it, is read by every connection of that name.
#[tokio::test]
#[cfg_attr(windows, ignore = "Windows has no such keyring")]
async fn an_entry_another_connection_reads_is_not_removed() {
    let group = ConnectionGroup::new("Prod".to_string());
    let (a, b, c) = (ssh("web", None), ssh("web", Some(&group)), ssh("web", None));
    let shared = Credentials::with_password("u", "shared");

    let f = Fixture::keyring(&[a.clone(), b.clone()], &[group]);
    f.keyring.store("web (ssh)", &shared).await.expect("seed");
    rename_connection(&f.vault, &f.cm, &a.id.to_string(), "renamed", false)
        .await
        .expect("rename");
    assert_eq!(f.password(&a).await.as_deref(), Some("shared"));
    assert_eq!(f.password(&b).await.as_deref(), Some("shared"));

    let f = Fixture::keyring(&[a.clone(), c.clone()], &[]);
    f.keyring.store("web (ssh)", &shared).await.expect("seed");
    delete_connections(&f.vault, &f.cm, &[a.id.to_string()])
        .await
        .expect("delete");
    assert_eq!(f.password(&c).await.as_deref(), Some("shared"));
}

#[tokio::test]
async fn a_locked_vault_blocks_a_rename_until_the_user_insists() {
    let conn = ssh("web", None);
    let f = Fixture::portable(std::slice::from_ref(&conn)).await;
    let id = conn.id.to_string();
    f.store(&conn, "pw").await.expect("store");
    f.lock().await;

    let err = rename_connection(&f.vault, &f.cm, &id, "db", false)
        .await
        .expect_err("blocked");
    assert!(err.starts_with(BLOCKED) && err.contains("locked"), "{err}");
    assert_eq!(f.names(), ["web"]);

    // An edit that keeps the name of the entry needs no vault.
    move_connections(
        &f.vault,
        &f.cm,
        std::slice::from_ref(&id),
        None,
        None,
        false,
    )
    .await
    .expect("move");

    let forced = rename_connection(&f.vault, &f.cm, &id, "db", true)
        .await
        .expect("forced");
    assert!(forced.vault_warning.is_some());
    assert_eq!(f.names(), ["db"]);

    // The password was left alone: it is there again under the old name.
    f.unlock(false).await;
    assert_eq!(f.password(&conn).await, None);
    rename_connection(&f.vault, &f.cm, &id, "web", false)
        .await
        .expect("rename back");
    assert_eq!(f.password(&conn).await.as_deref(), Some("pw"));
}

#[tokio::test]
async fn a_rename_never_replaces_a_different_password() {
    let (a, b) = (ssh("a", None), ssh("b", None));
    let f = Fixture::keyring(&[a.clone(), b.clone()], &[]);
    f.store(&a, "pw-a").await.expect("store");
    f.store(&b, "pw-b").await.expect("store");
    let err = rename_connection(&f.vault, &f.cm, &a.id.to_string(), "b", false)
        .await
        .expect_err("blocked");
    assert!(err.starts_with(BLOCKED), "{err}");
    assert_eq!(f.password(&a).await.as_deref(), Some("pw-a"));
    assert_eq!(f.password(&b).await.as_deref(), Some("pw-b"));
}

/// When the edit itself fails, the copy made for it is removed and the original stays.
#[tokio::test]
async fn a_failed_edit_leaves_the_vault_as_it_was() {
    let conn = ssh("web", None);
    let f = Fixture::keyring(std::slice::from_ref(&conn), &[]);
    f.store(&conn, "pw").await.expect("store");
    let file = f.cm.config_dir().join("connections.toml");
    let saved = std::fs::read(&file).expect("read");
    let err = crate::vault_move::edit(
        &f.vault,
        &f.cm,
        false,
        |connections, _| {
            connections[0].name = "db".to_string();
            Ok(())
        },
        || Err::<(), _>("disk full".to_string()),
    )
    .await
    .expect_err("fails");
    assert_eq!(err, "disk full");
    assert_eq!(std::fs::read(&file).expect("read"), saved);
    assert!(!f.entry("RustConn/db (ssh)").await);
    assert_eq!(f.password(&conn).await.as_deref(), Some("pw"));
}

#[tokio::test]
async fn deleting_with_a_locked_vault_says_the_password_is_still_there() {
    let conn = ssh("web", None);
    let f = Fixture::portable(std::slice::from_ref(&conn)).await;
    f.store(&conn, "pw").await.expect("store");
    f.lock().await;
    let deleted = delete_connections(&f.vault, &f.cm, &[conn.id.to_string()])
        .await
        .expect("delete");
    assert!(f.names().is_empty());
    assert!(deleted.vault_warning.is_some_and(|w| w.contains("locked")));
}

/// Locking used to be undone by the next lookup, which read the remembered secret again.
#[tokio::test]
async fn a_lock_holds_until_the_user_unlocks() {
    let conn = ssh("web", None);
    let f = Fixture::portable(std::slice::from_ref(&conn)).await;
    f.unlock(true).await;
    f.store(&conn, "pw").await.expect("store");
    f.lock().await;
    for _ in 0..2 {
        assert!(f.needs_unlock(&conn).await);
        assert_eq!(f.password(&conn).await, None);
        assert!(f.store(&conn, "new").await.is_err());
    }
    f.unlock(false).await;
    assert!(!f.needs_unlock(&conn).await);
    assert_eq!(f.password(&conn).await.as_deref(), Some("pw"));

    // A new run of the app: the remembered secret opens it, and once it is gone the user
    // is asked instead of being told there is no password.
    let check = async |vault: &VaultState| {
        vault
            .check_connection_secret_with_cm(&f.cm, &conn.id.to_string())
            .await
            .expect("check")
    };
    assert!(check(&VaultState::new()).await.has_password);
    f.replace_remembered(None).await;
    assert!(check(&VaultState::new()).await.needs_unlock);

    // So is a remembered one that no longer fits.
    f.replace_remembered(Some("old")).await;
    assert!(check(&VaultState::new()).await.needs_unlock);
}

#[tokio::test]
async fn deleting_a_profile_forgets_its_remembered_secret() {
    let f = Fixture::keyring(&[], &[]);
    let backend = SecretBackendType::PortableEncryptedFile;
    let mut profile = SecretBackendProfile::new("Work".to_string(), backend, f.cm.config_dir());
    profile.settings.portable_file_path = Some(f.dir.join("work.enc"));
    let id = profile.id.to_string();
    let mut settings = f.cm.load_settings().expect("settings");
    settings.secrets.backend_profiles.push(profile);
    f.cm.save_settings(&settings).expect("settings");

    f.vault
        .unlock_profile_with_cm(&f.cm, &id, SecretString::from("p"), true)
        .await
        .expect("unlock");
    let remembered = vault_remember::load(backend, Some(&id)).await;
    #[cfg(unix)]
    assert_eq!(
        remembered.as_ref().map(ExposeSecret::expose_secret),
        Some("p")
    );
    #[cfg(not(unix))]
    drop(remembered);
    let status = f
        .vault
        .delete_profile_with_cm(&f.cm, &id)
        .await
        .expect("delete");
    assert!(status.backend_profiles.is_empty());
    #[cfg(unix)]
    assert!(vault_remember::load(backend, Some(&id)).await.is_none());
}

/// Any passphrase used to "unlock" a KeePass database, even one that is not there.
#[tokio::test]
async fn keepass_is_not_unlocked_without_opening_the_database() {
    let f = Fixture::keyring(&[], &[]);
    for path in [None, Some(f.dir.join("missing.kdbx"))] {
        let mut settings = f.cm.load_settings().expect("settings");
        settings.secrets.preferred_backend = SecretBackendType::KdbxFile;
        settings.secrets.kdbx_enabled = true;
        settings.secrets.kdbx_path = path;
        f.cm.save_settings(&settings).expect("settings");
        let unlocked = f
            .vault
            .unlock_backend_with_cm(&f.cm, "kdbx_file", SecretString::from("any"), false)
            .await;
        assert!(unlocked.is_err());
        assert!(!f.vault.get_status_with_cm(&f.cm).await.kdbx_unlocked);
    }
}

#[tokio::test]
async fn saving_a_password_keeps_edits_made_meanwhile_and_reports_failures() {
    let mut conn = ssh("web", None);
    conn.password_source = PasswordSource::Prompt;
    let mut f = Fixture::keyring(std::slice::from_ref(&conn), &[]);
    let keyring = |fails| {
        VaultState::with_test_keyring(Arc::new(TestKeyring {
            fails,
            edits: Some(ConfigManager::with_config_dir(f.dir.clone())),
            ..TestKeyring::default()
        }))
    };
    let (failing, slow) = (keyring(true), keyring(false));

    f.vault = failing;
    assert!(f.store(&conn, "pw").await.is_err());
    let source = |f: &Fixture| {
        let connections = f.cm.load_connections().expect("connections");
        connections[0].password_source.clone()
    };
    assert_eq!(source(&f), PasswordSource::Prompt);

    f.vault = slow;
    f.store(&conn, "pw").await.expect("store");
    assert_eq!(f.names(), ["web", "added meanwhile"]);
    assert_eq!(source(&f), PasswordSource::Vault);
}

#[tokio::test]
async fn a_connection_logs_in_with_the_login_of_its_group() {
    use crate::group_login::{self, GroupLoginDto};

    let f = Fixture::keyring(&[], &[]);
    let edit = |name: &str| GroupEdit {
        environment: None,
        theme: None,
        name: name.to_string(),
        parent_id: None,
        description: None,
        icon: None,
    };
    let mut login = GroupLoginDto {
        username: Some("deploy".to_string()),
        domain: None,
        has_password: true,
        ssh_key_path: Some("/keys/team".to_string()),
        ssh_jump_host_id: None,
    };
    let refused = group_login::create_group(&f.vault, &f.cm, edit("Prod"), &login, None).await;
    assert!(refused.is_err(), "no password was given");
    assert!(f.cm.load_groups().expect("groups").is_empty());

    let password = || Some(SecretString::from("team-pw".to_string()));
    group_login::create_group(&f.vault, &f.cm, edit("Prod"), &login, password())
        .await
        .expect("create");
    let group = f.cm.load_groups().expect("groups").remove(0);
    let mut conn = ssh("web", Some(&group));
    conn.username = None;
    conn.password_source = PasswordSource::Inherit;
    if let rustconn_core::models::ProtocolConfig::Ssh(cfg) = &mut conn.protocol_config {
        cfg.auth_method = rustconn_core::models::SshAuthMethod::PublicKey;
    }
    f.cm.save_connections(std::slice::from_ref(&conn))
        .expect("connections");
    let inherited = async || {
        let groups = f.cm.load_groups().expect("groups");
        f.vault
            .resolve_for_connection(&conn, &groups, &f.cm.load_settings().expect("settings"))
            .await
            .expect("resolve")
            .and_then(|c| c.expose_password().map(str::to_string))
    };
    assert_eq!(inherited().await.as_deref(), Some("team-pw"));
    let args = crate::inventory::ssh_login_args(&conn, std::slice::from_ref(&group));
    assert!(
        args.windows(2).any(|a| a == ["-i", "/keys/team"]),
        "{args:?}"
    );

    // A new name keeps the password, and no password leaves none behind.
    let id = group.id.to_string();
    for has_password in [true, false] {
        login.has_password = has_password;
        let edited =
            group_login::update_group(&f.vault, &f.cm, &id, edit("Live"), &login, None, false)
                .await
                .expect("update");
        assert_eq!(edited.vault_warning, None);
        assert_eq!(inherited().await.is_some(), has_password);
    }
    assert!(f.keyring.entries.lock().expect("entries").is_empty());
}

/// An edit of a group that cannot save its password changes nothing, and one that can saves all.
#[tokio::test]
async fn a_group_is_edited_as_a_whole() {
    use crate::group_login::{self, GroupLoginDto};

    let group = ConnectionGroup::new("Old".to_string());
    let id = group.id.to_string();
    let mut heir = ssh("web", Some(&group));
    heir.password_source = PasswordSource::Inherit;
    let mut f = Fixture::keyring(&[heir.clone()], std::slice::from_ref(&group));
    let edit = |name: &str| GroupEdit {
        environment: None,
        theme: None,
        name: name.to_string(),
        parent_id: None,
        description: None,
        icon: None,
    };
    let login = GroupLoginDto {
        username: Some("deploy".to_string()),
        has_password: true,
        ..GroupLoginDto::default()
    };
    let secret = |text: &str| Some(SecretString::from(text.to_string()));
    let saved = |f: &Fixture| {
        let group = f.cm.load_groups().expect("groups").remove(0);
        (group.name, group.username, group.password_source)
    };

    let update = group_login::update_group(&f.vault, &f.cm, &id, edit("New"), &login, None, false);
    assert!(update.await.is_err(), "no password was given");
    assert_eq!(saved(&f), ("Old".to_string(), None, None));

    let working = f.cm.load_settings().expect("settings");
    let mut locked = working.clone();
    locked.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
    locked.secrets.portable_file_path = Some(f.dir.join("portable.enc"));
    locked.secrets.keyring_scope = Some(Uuid::new_v4().to_string());
    f.cm.save_settings(&locked).expect("settings");
    let password = secret("first");
    let update =
        group_login::update_group(&f.vault, &f.cm, &id, edit("New"), &login, password, false);
    assert!(update.await.is_err(), "the vault is locked");
    assert_eq!(saved(&f), ("Old".to_string(), None, None));
    f.cm.save_settings(&working).expect("settings");
    f.vault = VaultState::with_test_keyring(Arc::clone(&f.keyring) as Arc<dyn SecretBackend>);

    for (name, password) in [("New", "first"), ("Newer", "second")] {
        let given = secret(password);
        let update =
            group_login::update_group(&f.vault, &f.cm, &id, edit(name), &login, given, false);
        assert_eq!(update.await.expect("update").vault_warning, None);
        let vault = Some(PasswordSource::Vault);
        assert_eq!(
            saved(&f),
            (name.to_string(), Some("deploy".to_string()), vault)
        );
        let groups = f.cm.load_groups().expect("groups");
        let found = f
            .vault
            .resolve_for_connection(&heir, &groups, &working)
            .await
            .expect("resolve")
            .expect("credentials");
        assert_eq!(found.expose_password(), Some(password));
        assert_eq!(f.keyring.entries.lock().expect("entries").len(), 1);
    }
}

/// Everything goes from one computer to another in an encrypted file, and nothing without its
/// passphrase.
#[tokio::test]
async fn an_encrypted_export_carries_the_passwords() {
    use rustconn_core::export::ExportFormat;

    use crate::exporters::{ExportRequest, export_to};
    use crate::importers::{NEEDS_PASSPHRASE, import_source};

    let mut prod = ConnectionGroup::new("Prod".to_string());
    prod.username = Some("deploy".to_string());
    prod.password_source = Some(PasswordSource::Vault);
    let other = ConnectionGroup::new("Other".to_string());
    let web = ssh("web", Some(&prod));
    let old = Fixture::keyring(
        &[web.clone(), ssh("elsewhere", Some(&other))],
        &[prod.clone(), other],
    );
    old.store(&web, "web-pw").await.expect("store");
    let settings = old.cm.load_settings().expect("settings");
    let groups = old.cm.load_groups().expect("groups");
    let password = Some(SecretString::from("group-pw".to_string()));
    crate::folder_source::store_password(&old.vault, &prod, &groups, &settings, password)
        .await
        .expect("group password");

    let secret = |text: &str| Some(SecretString::from(text.to_string()));
    let request = ExportRequest {
        format: ExportFormat::Native,
        group_id: Some(prod.id),
        connection_ids: None,
    };
    let file = old.dir.join("out.rcn");
    let done = export_to(
        &old.vault,
        &old.cm,
        &request,
        secret("correct horse"),
        file.clone(),
    )
    .await
    .expect("export");
    assert_eq!((done.exported, done.issues), (1, Vec::<String>::new()));
    let text = std::fs::read_to_string(&file).expect("file");
    for private in ["web-pw", "group-pw", "deploy", "Prod"] {
        assert!(!text.contains(private), "{private} is readable");
    }

    let new = Fixture::keyring(&[], &[]);
    let import = |passphrase| {
        import_source(
            &new.vault,
            new.cm.clone(),
            "rustconn_native".to_string(),
            Some(file.display().to_string()),
            passphrase,
            crate::importers::Wanted::All,
            Vec::new(),
        )
    };
    let refused = import(None).await.expect_err("no passphrase");
    assert_eq!(refused, NEEDS_PASSPHRASE);
    assert!(import(secret("wrong horse")).await.is_err());
    assert!(new.cm.load_connections().expect("connections").is_empty());

    let applied = import(secret("correct horse")).await.expect("import");
    assert_eq!(
        (applied.imported_count, applied.passwords_not_imported),
        (1, 0)
    );
    assert_eq!(applied.issues, Vec::<String>::new());
    assert_eq!(new.password(&web).await.as_deref(), Some("web-pw"));
    let groups = new.cm.load_groups().expect("groups");
    assert_eq!(groups.len(), 1, "only the chosen group");
    let mut heir = ssh("heir", Some(&groups[0]));
    heir.password_source = PasswordSource::Inherit;
    let inherited = new
        .vault
        .resolve_for_connection(&heir, &groups, &settings)
        .await
        .expect("resolve")
        .expect("credentials");
    assert_eq!(inherited.expose_password(), Some("group-pw"));
}

/// A connection of the same name on another host is added, but its password does not take the
/// place of the one saved here.
#[tokio::test]
async fn an_imported_password_does_not_replace_a_saved_one() {
    use rustconn_core::export::ExportFormat;

    use crate::exporters::{ExportRequest, export_to};
    use crate::importers::import_source;

    let prod = ConnectionGroup::new("Prod".to_string());
    let mut theirs = ssh("db", Some(&prod));
    theirs.host = "192.0.2.2".to_string();
    let old = Fixture::keyring(&[theirs.clone()], std::slice::from_ref(&prod));
    old.store(&theirs, "their-pw").await.expect("store");
    let secret = || Some(SecretString::from("correct horse".to_string()));
    let request = ExportRequest {
        format: ExportFormat::Native,
        group_id: Some(prod.id),
        connection_ids: None,
    };
    let file = old.dir.join("out.rcn");
    export_to(&old.vault, &old.cm, &request, secret(), file.clone())
        .await
        .expect("export");

    let mine = ssh("db", Some(&prod));
    let new = Fixture::keyring(std::slice::from_ref(&mine), std::slice::from_ref(&prod));
    new.store(&mine, "my-pw").await.expect("store");
    let applied = import_source(
        &new.vault,
        new.cm.clone(),
        "rustconn_native".to_string(),
        Some(file.display().to_string()),
        secret(),
        crate::importers::Wanted::All,
        Vec::new(),
    )
    .await
    .expect("import");

    assert_eq!(
        (applied.imported_count, applied.passwords_not_imported),
        (1, 1)
    );
    assert!(applied.issues[0].contains("another connection with this name"));
    assert_eq!(new.password(&mine).await.as_deref(), Some("my-pw"));
    let saved = new.cm.load_connections().expect("connections");
    let added = saved.iter().find(|c| c.id == theirs.id).expect("added");
    assert_eq!(added.password_source, PasswordSource::Prompt);
}

/// A file for another program has the login that a connection takes from its group, and Nook
/// reads its own files back.
#[tokio::test]
async fn exports_for_other_programs_can_be_read_back() {
    use rustconn_core::export::ExportFormat;

    use crate::exporters::{ExportRequest, export_to};
    use crate::importers::execute_importer;

    let mut group = ConnectionGroup::new("Prod".to_string());
    group.username = Some("deploy".to_string());
    let mut conn = ssh("web", Some(&group));
    conn.username = None;
    let f = Fixture::keyring(std::slice::from_ref(&conn), &[group]);
    for (format, importer) in [
        (ExportFormat::SshConfig, "ssh_config_file"),
        (ExportFormat::Csv, "csv_file"),
        (ExportFormat::Ansible, "ansible_file"),
        (ExportFormat::Asbru, "asbru_file"),
        (ExportFormat::MobaXterm, "mobaxterm_file"),
        (ExportFormat::RoyalTs, "royalts_file"),
        (ExportFormat::Native, "rustconn_native"),
    ] {
        let request = ExportRequest {
            format,
            group_id: None,
            connection_ids: Some(vec![conn.id]),
        };
        let file = f.dir.join(format!("out.{}", format.file_extension()));
        let done = export_to(&f.vault, &f.cm, &request, None, file.clone())
            .await
            .expect("export");
        assert_eq!((done.exported, done.skipped), (1, 0), "{format}");
        let read = execute_importer(importer, Some(&file))
            .unwrap_or_else(|e| panic!("{format}: {e}"))
            .result
            .connections;
        assert_eq!(read.len(), 1, "{format}");
        assert_eq!(read[0].host, conn.host, "{format}");
        if format != ExportFormat::Native {
            assert_eq!(read[0].username.as_deref(), Some("deploy"), "{format}");
        }
    }

    let rdp = ExportRequest {
        format: ExportFormat::RdpFile,
        group_id: None,
        connection_ids: None,
    };
    let folder = f.dir.join("rdp");
    let nothing = export_to(&f.vault, &f.cm, &rdp, None, folder.clone()).await;
    assert!(nothing.is_err());
    assert!(!folder.exists(), "no empty folder is left");
}

/// A group taken out of another one keeps the login it had from it, and what is marked as secret
/// is only in an encrypted file.
#[tokio::test]
async fn an_exported_subgroup_keeps_its_login_and_a_plain_file_has_no_secrets() {
    use rustconn_core::export::ExportFormat;
    use rustconn_core::models::CustomProperty;
    use rustconn_core::variables::Variable;

    use crate::exporters::{ExportRequest, export_to};
    use crate::importers::import_source;

    let mut top = ConnectionGroup::new("Top".to_string());
    top.username = Some("deploy".to_string());
    top.password_source = Some(PasswordSource::Vault);
    top.ssh_key_path = Some("/keys/top".into());
    let sub = ConnectionGroup::with_parent("Sub".to_string(), top.id);
    let mut web = ssh("web", Some(&sub));
    web.username = None;
    web.password_source = PasswordSource::Inherit;
    for variable in [
        Variable::new_secret("TOKEN", "hidden-token"),
        Variable::new("REGION", "eu-south"),
    ] {
        web.local_variables.insert(variable.name.clone(), variable);
    }
    web.custom_properties = vec![CustomProperty::new_protected("PIN", "hidden-pin")];
    let old = Fixture::keyring(&[web], &[top.clone(), sub.clone()]);
    let settings = old.cm.load_settings().expect("settings");
    let groups = old.cm.load_groups().expect("groups");
    let password = Some(SecretString::from("top-pw".to_string()));
    crate::folder_source::store_password(&old.vault, &top, &groups, &settings, password)
        .await
        .expect("group password");

    let request = ExportRequest {
        format: ExportFormat::Native,
        group_id: Some(sub.id),
        connection_ids: None,
    };
    let plain = old.dir.join("plain.rcn");
    let done = export_to(&old.vault, &old.cm, &request, None, plain.clone())
        .await
        .expect("plain export");
    assert_eq!(
        done.issues,
        ["The secret values of \"web\" are not in the file"]
    );
    let text = std::fs::read_to_string(&plain).expect("file");
    assert!(!text.contains("hidden-"));
    for kept in ["TOKEN", "PIN", "eu-south", "deploy", "/keys/top"] {
        assert!(text.contains(kept), "{kept} is missing");
    }

    let secret = || Some(SecretString::from("correct horse".to_string()));
    let sealed = old.dir.join("sealed.rcn");
    let done = export_to(&old.vault, &old.cm, &request, secret(), sealed.clone())
        .await
        .expect("encrypted export");
    assert_eq!(done.issues, Vec::<String>::new());

    let new = Fixture::keyring(&[], &[]);
    let file = Some(sealed.display().to_string());
    let source = "rustconn_native".to_string();
    import_source(
        &new.vault,
        new.cm.clone(),
        source,
        file,
        secret(),
        crate::importers::Wanted::All,
        Vec::new(),
    )
    .await
    .expect("import");
    let connections = new.cm.load_connections().expect("connections");
    assert_eq!(
        connections[0].local_variables["TOKEN"].value,
        "hidden-token"
    );
    let groups = new.cm.load_groups().expect("groups");
    assert_eq!((groups.len(), groups[0].parent_id), (1, None));
    let login = new
        .vault
        .resolve_for_connection(&connections[0], &groups, &settings)
        .await
        .expect("resolve")
        .expect("credentials");
    assert_eq!(login.expose_password(), Some("top-pw"));
}
