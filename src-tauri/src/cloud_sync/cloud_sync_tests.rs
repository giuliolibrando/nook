//! Two computers, each with its own configuration folder, and one folder they both see.

use std::path::Path;
use std::sync::Arc;

use rustconn_core::automation::ConnectionTask;
use rustconn_core::config::SecretBackendType;
use rustconn_core::models::{ConnectionGroup, Credentials, PortForward, PortForwardDirection};
use rustconn_core::secret::{KeysInUse, SecretBackend};

use super::*;
use crate::vault_tests::TestKeyring;

const PASSWORD: &str = "tr0ub4dor-and-3";
const PASSPHRASE: &str = "correct horse battery staple 42";

/// A folder that goes away with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nook-sync-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    fn files(&self) -> Vec<PathBuf> {
        let dir = self.0.join("Nook Sync");
        let entries = std::fs::read_dir(dir).expect("sync folder");
        entries.flatten().map(|e| e.path()).collect()
    }

    /// Everything in the folder, to look for something that must not be there.
    fn text(&self) -> String {
        let read = |p| String::from_utf8_lossy(&std::fs::read(p).expect("read")).into_owned();
        self.files().into_iter().map(read).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Computer {
    dir: Folder,
    cm: ConfigManager,
    vault: VaultState,
    sync: CloudSync,
}

impl Computer {
    fn new() -> Self {
        let dir = Folder::new();
        let cm = ConfigManager::with_config_dir(dir.0.clone());
        let mut settings = AppSettings::default();
        settings.secrets.preferred_backend = SecretBackendType::LibSecret;
        cm.save_settings(&settings).expect("settings");
        let keyring = Arc::new(TestKeyring::default());
        let vault = VaultState::with_test_keyring(keyring as Arc<dyn SecretBackend>);
        Self {
            dir,
            cm,
            vault,
            sync: CloudSync::default(),
        }
    }

    async fn join(&self, folder: &Folder) {
        self.try_join(folder).await.expect("join");
    }

    async fn try_join(&self, folder: &Folder) -> Result<bool, String> {
        // As the page does: with the folder that the preview proposes.
        let chosen = look(&folder.0.display().to_string())?.folder;
        self.sync
            .start(&self.vault, &self.cm, &chosen, "computer", true, true)
            .await
    }

    /// Syncs and returns whether something changed here.
    async fn run(&self) -> bool {
        self.sync
            .run(&self.vault, &self.cm, Deletions::Ask)
            .await
            .expect("sync")
    }

    fn status(&self) -> CloudSyncDto {
        self.sync.status(&self.cm)
    }

    fn connections(&self) -> Vec<Connection> {
        self.cm.load_connections().expect("connections")
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.connections().into_iter().map(|c| c.name).collect();
        names.sort();
        names
    }

    fn add(&self, connection: Connection) {
        let mut all = self.connections();
        all.push(connection);
        self.cm.save_connections(&all).expect("save");
    }

    fn edit(&self, name: &str, change: impl FnOnce(&mut Connection)) {
        let mut all = self.connections();
        change(all.iter_mut().find(|c| c.name == name).expect("found"));
        self.cm.save_connections(&all).expect("save");
    }

    fn delete(&self, name: &str) {
        let mut all = self.connections();
        all.retain(|c| c.name != name);
        self.cm.save_connections(&all).expect("save");
    }

    fn get(&self, name: &str) -> Connection {
        let mut all = self.connections().into_iter();
        all.find(|c| c.name == name).expect("found")
    }

    async fn password(&self, name: &str) -> Option<String> {
        let (connections, groups, settings) = crate::vault::load_config(&self.cm).expect("config");
        let connection = connections.iter().find(|c| c.name == name).expect("found");
        let (store, _) = self
            .vault
            .open_store(None, None, &settings)
            .await
            .expect("vault");
        for key in store.keys(connection, &groups) {
            if let Some(found) = store.read(&key).await.expect("read") {
                return found.expose_password().map(ToString::to_string);
            }
        }
        None
    }

    async fn set_password(&self, name: &str, password: &str) {
        self.edit(name, |c| c.password_source = PasswordSource::Vault);
        let (connections, groups, settings) = crate::vault::load_config(&self.cm).expect("config");
        let connection = connections.iter().find(|c| c.name == name).expect("found");
        let (store, _) = self
            .vault
            .open_store(None, None, &settings)
            .await
            .expect("vault");
        let credentials = Credentials::with_password("admin", password);
        let in_use = KeysInUse::by_others(&connections, &groups, &[connection.id]);
        let saved = store.save(connection, &groups, &credentials, &in_use);
        saved.await.expect("store");
    }

    async fn passwords_on(&self, passphrase: &str) -> Result<Vec<String>, String> {
        let passphrase = SecretString::from(passphrase);
        self.sync
            .passwords_on(&self.vault, &self.cm, &passphrase, false)
            .await
    }
}

fn ssh(name: &str) -> Connection {
    Connection::new_ssh(name.to_string(), "vm.example.com".to_string(), 22)
}

/// Two computers that already have `names` in common.
async fn pair(folder: &Folder, names: &[&str]) -> (Computer, Computer) {
    let (a, b) = (Computer::new(), Computer::new());
    for name in names {
        a.add(ssh(name));
    }
    a.join(folder).await;
    b.join(folder).await;
    a.run().await;
    assert_eq!(a.names(), b.names());
    (a, b)
}

fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("read")
}

#[tokio::test]
async fn a_folder_that_is_not_there_is_not_made() {
    let computer = Computer::new();
    let gone = std::env::temp_dir().join(format!("nook-gone-{}", Uuid::new_v4()));
    for chosen in [gone.clone(), gone.join("Nook Sync")] {
        let chosen = chosen.display().to_string();
        let start = computer.sync.start(
            &computer.vault,
            &computer.cm,
            &chosen,
            "computer",
            true,
            true,
        );
        let refused = start.await.expect_err("no folder");
        assert!(refused.starts_with("Folder not found: "), "{refused}");
    }
    assert!(!gone.exists());
    assert!(!computer.status().enabled);
}

#[tokio::test]
async fn a_sync_by_hand_is_not_started_by_nook() {
    let folder = Folder::new();
    let computer = Computer::new();
    computer.join(&folder).await;
    assert!(computer.status().automatic);
    assert!(State::load_automatic(&computer.cm).is_some());

    let by_hand = computer
        .sync
        .configure(&computer.cm, "computer", true, false, false);
    by_hand.await.expect("configured");
    assert!(State::load_automatic(&computer.cm).is_none());
    let status = computer.status();
    assert!(status.enabled && !status.automatic);
    // The button still works, and leaves the choice as it is.
    computer.run().await;
    assert!(!computer.status().automatic);

    // The file of a version that had no choice.
    let path = State::path(&computer.cm);
    let mut old: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("state")).expect("json");
    old.as_object_mut().expect("object").remove("automatic");
    std::fs::write(&path, old.to_string()).expect("written");
    assert!(computer.status().automatic);
}

#[tokio::test]
async fn additions_edits_and_deletions_go_both_ways() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    a.add(ssh("from a"));
    b.add(ssh("from b"));
    b.edit("one", |c| c.host = "192.0.2.7".into());
    a.delete("two");
    a.run().await;
    assert!(b.run().await);
    assert!(a.run().await);
    for computer in [&a, &b] {
        assert_eq!(computer.names(), ["from a", "from b", "one"]);
        assert_eq!(computer.get("one").host, "192.0.2.7");
    }
    let last = b.status().last_change.expect("a change");
    assert_eq!(last.changes.added, ["from a"]);
    assert_eq!(last.changes.deleted, ["two"]);
    assert!(Path::new(&last.backup).is_file());
}

#[tokio::test]
async fn a_sync_without_news_writes_nothing() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    b.run().await;
    let look = |c: &Computer| {
        let config = ["connections.toml", "config.toml", "cloud-sync.json"];
        let mut paths = config.map(|n| c.dir.0.join(n)).to_vec();
        paths.extend(folder.files());
        paths.sort();
        let time = |p: &PathBuf| std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
        paths
            .iter()
            .map(|p| (time(p), p.is_file().then(|| bytes(p))))
            .collect::<Vec<_>>()
    };
    let before = (look(&a), look(&b));
    for _ in 0..3 {
        assert!(!a.run().await);
        assert!(!b.run().await);
    }
    assert_eq!(before, (look(&a), look(&b)));
}

#[tokio::test]
async fn offline_edits_of_the_same_connection_are_combined() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    a.edit("one", |c| {
        c.host = "192.0.2.1".into();
        c.port = 2201;
    });
    b.edit("one", |c| {
        c.host = "192.0.2.2".into();
        c.username = Some("admin".into());
    });
    a.run().await;
    // The later edit of the same field wins; the others stay.
    b.run().await;
    a.run().await;
    for computer in [&a, &b] {
        let one = computer.get("one");
        assert_eq!((one.host.as_str(), one.port), ("192.0.2.2", 2201));
        assert_eq!(one.username.as_deref(), Some("admin"));
    }
}

#[tokio::test]
async fn an_edit_survives_an_older_deletion_and_a_deletion_stays_deleted() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    a.delete("one");
    a.delete("two");
    a.run().await;
    b.edit("one", |c| c.host = "192.0.2.9".into());
    b.run().await;
    a.run().await;
    b.run().await;
    assert_eq!(a.names(), ["one"]);
    assert_eq!(b.names(), ["one"]);
}

#[tokio::test]
async fn everything_that_makes_sense_elsewhere_is_sent_and_nothing_else() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &[]).await;
    let group = ConnectionGroup::new("Servers".into());
    let mut one = ssh("one");
    one.group_id = Some(group.id);
    let home = dirs::home_dir().expect("home");
    if let ProtocolConfig::Ssh(config) = &mut one.protocol_config {
        config.key_path = Some(home.join(".ssh/nook_test_missing_key"));
        config.ssh_agent_socket = Some("/run/agent.sock".into());
    }
    a.cm.save_groups(&[group]).expect("groups");
    a.add(one);
    let workspaces = r#"[{"id":"ws-1","name":"Daily","layout":"grid","connectionIds":[]}]"#;
    crate::settings_ext::save_workspaces_json_with_cm(&a.cm, workspaces).expect("workspaces");
    let script = crate::extras::SaveScriptInput {
        id: "check.sh".into(),
        content: "uptime\n".into(),
        create: true,
    };
    crate::extras::save_script_with_cm(&a.cm, script).expect("script");
    let mut settings = a.cm.load_settings().expect("settings");
    settings.terminal.scrollback_lines = 4321;
    settings.terminal.font_family = "Font of a".into();
    a.cm.save_settings(&settings).expect("settings");

    a.run().await;
    b.run().await;
    let one = b.get("one");
    assert_eq!(b.cm.load_groups().expect("groups")[0].name, "Servers");
    assert_eq!(
        one.group_id,
        Some(b.cm.load_groups().expect("groups")[0].id)
    );
    let ProtocolConfig::Ssh(config) = &one.protocol_config else {
        panic!("not SSH");
    };
    assert_eq!(config.ssh_agent_socket, None);
    assert!(
        config
            .key_path
            .as_ref()
            .is_some_and(|p| p.starts_with(&home))
    );
    assert_eq!(b.status().missing_keys, ["~/.ssh/nook_test_missing_key"]);
    let there = crate::settings_ext::load_workspaces_json_with_cm(&b.cm).expect("workspaces");
    assert!(there.expect("workspaces").contains("Daily"));
    assert_eq!(bytes(&b.dir.0.join("scripts/check.sh")), b"uptime\n");
    let settings = b.cm.load_settings().expect("settings");
    assert_eq!(settings.terminal.scrollback_lines, 4321);
    assert_ne!(settings.terminal.font_family, "Font of a");

    let text = folder.text();
    for local in ["Font of a", "/run/agent.sock", &*home.to_string_lossy()] {
        assert!(!text.contains(local), "{local} was sent");
    }

    // What belongs to `a` is still there after an edit on `b`.
    b.edit("one", |c| {
        if let ProtocolConfig::Ssh(config) = &mut c.protocol_config {
            config.compression = true;
        }
    });
    b.run().await;
    a.run().await;
    let one = a.get("one");
    let ProtocolConfig::Ssh(config) = &one.protocol_config else {
        panic!("not SSH");
    };
    assert!(config.compression);
    assert_eq!(config.ssh_agent_socket.as_deref(), Some("/run/agent.sock"));
}

#[tokio::test]
async fn the_same_connections_on_both_computers_do_not_appear_twice() {
    let folder = Folder::new();
    let (a, b) = (Computer::new(), Computer::new());
    for computer in [&a, &b] {
        let group = ConnectionGroup::new("Servers".into());
        let mut one = ssh("one");
        one.group_id = Some(group.id);
        computer.cm.save_groups(&[group]).expect("groups");
        computer.add(one);
    }
    b.add(ssh("only b"));
    a.join(&folder).await;
    b.join(&folder).await;
    a.run().await;
    for computer in [&a, &b] {
        assert_eq!(computer.names(), ["one", "only b"]);
        assert_eq!(computer.cm.load_groups().expect("groups").len(), 1);
    }
    assert_eq!(a.get("one").id, b.get("one").id);
}

#[tokio::test]
async fn damaged_newer_and_missing_files_change_nothing() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    a.edit("one", |c| c.host = "192.0.2.5".into());
    a.run().await;
    let id = State::load(&a.cm).expect("state").expect("on").device_id;
    let file = folder.0.join("Nook Sync").join(DeviceFile::file_name(id));
    let whole = bytes(&file);

    std::fs::write(&file, &whole[..whole.len() / 2]).expect("write");
    assert!(!b.run().await);
    assert_eq!(b.status().notes.len(), 1);
    assert_eq!(b.names(), ["one", "two"]);

    let newer =
        String::from_utf8_lossy(&whole).replacen("\"sync_version\":1", "\"sync_version\":2", 1);
    std::fs::write(&file, newer).expect("write");
    assert!(!b.run().await);
    assert!(b.status().notes[0].contains("newer Nook"));
    let late = Computer::new();
    late.add(ssh("late"));
    assert!(late.try_join(&folder).await.is_err());
    assert!(!late.status().enabled);

    std::fs::remove_file(&file).expect("remove");
    assert!(!b.run().await);
    assert_eq!(b.names(), ["one", "two"]);

    // `a` finds its file gone and writes it again.
    assert!(!a.run().await);
    assert!(file.is_file());
    assert!(b.run().await);
    assert_eq!(b.get("one").host, "192.0.2.5");
}

#[tokio::test]
async fn a_folder_that_is_gone_or_empty_deletes_nothing_and_keeps_the_edits() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    let (dir, away) = (folder.0.join("Nook Sync"), folder.0.join("away"));
    std::fs::rename(&dir, &away).expect("rename");
    a.edit("one", |c| c.host = "192.0.2.3".into());
    a.delete("two");
    a.run().await;
    assert!(a.status().problem.is_some());
    std::fs::create_dir(&dir).expect("empty folder");
    a.run().await;
    assert!(a.status().problem.is_some());
    assert_eq!(a.names(), ["one"]);
    assert_eq!(std::fs::read_dir(&dir).expect("folder").count(), 0);

    std::fs::remove_dir(&dir).expect("remove");
    std::fs::rename(&away, &dir).expect("rename");
    a.run().await;
    assert_eq!(a.status().problem, None);
    b.run().await;
    assert_eq!(b.names(), ["one"]);
    assert_eq!(b.get("one").host, "192.0.2.3");
}

#[tokio::test]
async fn a_conflict_copy_is_merged_and_removed() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let id = State::load(&a.cm).expect("state").expect("on").device_id;
    let own = folder.0.join("Nook Sync").join(DeviceFile::file_name(id));
    a.add(ssh("two"));
    a.run().await;
    let copy = own.with_file_name(format!("nook-{id} (conflicted copy).json"));
    std::fs::rename(&own, &copy).expect("rename");
    assert!(b.run().await);
    assert_eq!(b.names(), ["one", "two"]);
    assert!(copy.is_file(), "it is not b's to remove");
    a.run().await;
    assert!(own.is_file());
    assert!(!copy.is_file());
}

#[tokio::test]
async fn a_copied_configuration_becomes_a_computer_of_its_own() {
    let folder = Folder::new();
    let (a, _) = pair(&folder, &["one"]).await;
    let clone = Computer::new();
    for name in ["cloud-sync.json", "connections.toml", "config.toml"] {
        std::fs::copy(a.dir.0.join(name), clone.dir.0.join(name)).expect("copy");
    }
    clone.add(ssh("clone"));
    clone.run().await;
    a.add(ssh("two"));
    a.run().await;
    clone.run().await;
    a.run().await;
    assert_eq!(a.names(), ["clone", "one", "two"]);
    assert_eq!(clone.names(), a.names());
    assert_eq!(folder.files().len(), 3);
}

#[tokio::test]
async fn commands_wait_until_they_are_allowed() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    let task = |command: &str| {
        serde_json::from_value::<ConnectionTask>(serde_json::json!({
            "id": Uuid::nil(), "timing": "pre_connect", "command": command,
        }))
        .expect("task")
    };
    a.edit("one", |c| {
        c.host = "192.0.2.8".into();
        c.pre_connect_task = Some(task("touch first"));
    });
    a.edit("two", |c| c.host = "192.0.2.9".into());
    a.run().await;
    b.run().await;
    assert_eq!(b.get("two").host, "192.0.2.9");
    assert_eq!(b.get("one").host, "vm.example.com");
    assert_eq!(b.get("one").pre_connect_task, None);
    let waiting = b.status().waiting;
    assert_eq!(waiting[0].commands[0].command, "touch first");

    let key = waiting[0].key.clone();
    b.sync.allow(&b.cm, &[key]).await.expect("allow");
    assert!(b.run().await);
    assert_eq!(b.get("one").host, "192.0.2.8");
    assert!(b.status().waiting.is_empty());

    // Another command needs another permission; other edits do not.
    a.edit("one", |c| c.port = 2222);
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").port, 2222);
    a.edit("one", |c| c.pre_connect_task = Some(task("touch second")));
    a.run().await;
    b.run().await;
    assert_eq!(b.status().waiting.len(), 1);
    // And one that waits is not taken for an edit of this computer.
    a.run().await;
    assert_eq!(a.get("one").pre_connect_task, Some(task("touch second")));
}

#[tokio::test]
async fn a_saved_password_goes_to_another_host_only_when_allowed() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    a.edit("one", |c| c.password_source = PasswordSource::Vault);
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").password_source, PasswordSource::Vault);
    a.edit("one", |c| c.host = "192.0.2.66".into());
    a.edit("two", |c| c.host = "192.0.2.67".into());
    a.run().await;
    b.run().await;
    // The other has no password to send.
    assert_eq!(b.get("two").host, "192.0.2.67");
    assert_eq!(b.get("one").host, "vm.example.com");
    let waiting = b.status().waiting;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].commands[0].when, "host");
    let shown = &waiting[0].commands[0].command;
    assert_eq!(shown, "SSH vm.example.com:22\n→ SSH 192.0.2.66:22");

    let key = waiting[0].key.clone();
    b.sync.allow(&b.cm, &[key]).await.expect("allow");
    b.run().await;
    assert_eq!(b.get("one").host, "192.0.2.66");
    assert!(b.status().waiting.is_empty());
}

/// A group with a password in the vault, here and on the other computer.
async fn group_with_password(a: &Computer, b: &Computer) -> ConnectionGroup {
    let mut group = ConnectionGroup::new("Production".into());
    group.password_source = Some(PasswordSource::Vault);
    a.cm.save_groups(std::slice::from_ref(&group))
        .expect("groups");
    a.run().await;
    b.run().await;
    assert_eq!(b.cm.load_groups().expect("groups").len(), 1);
    group
}

fn ssh_to(name: &str, host: &str, source: PasswordSource) -> Connection {
    let mut connection = Connection::new_ssh(name.into(), host.into(), 22);
    connection.password_source = source;
    connection
}

/// The question about a password that `computer` asks, if it is the only thing that waits.
fn asked(computer: &Computer) -> Option<String> {
    let waiting = computer.status().waiting;
    assert!(waiting.len() < 2, "{waiting:?}");
    let commands = &waiting.first()?.commands;
    let asked = commands.iter().find(|c| c.when == "host");
    asked.map(|c| c.command.clone())
}

#[tokio::test]
async fn a_new_connection_gets_the_password_of_a_group_only_when_allowed() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let group = group_with_password(&a, &b).await;
    let mut new = ssh_to("new", "192.0.2.66", PasswordSource::Inherit);
    new.group_id = Some(group.id);
    a.add(new);
    a.run().await;
    b.run().await;
    assert_eq!(b.names(), ["one"]);
    assert_eq!(
        asked(&b).as_deref(),
        Some("Production\n→ SSH 192.0.2.66:22")
    );

    let key = b.status().waiting[0].key.clone();
    b.sync.allow(&b.cm, &[key]).await.expect("allow");
    b.run().await;
    assert_eq!(b.names(), ["new", "one"]);
    // Another one for the same server says nothing new.
    let mut second = ssh_to("second", "192.0.2.66", PasswordSource::Inherit);
    second.group_id = Some(group.id);
    a.add(second);
    a.run().await;
    b.run().await;
    assert_eq!(b.names(), ["new", "one", "second"]);
}

#[tokio::test]
async fn a_connection_named_like_another_does_not_get_its_password_unasked() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    b.set_password("one", PASSWORD).await;
    b.run().await;
    for source in [PasswordSource::Vault, PasswordSource::None] {
        let new = ssh_to("One ", "192.0.2.66", source);
        let id = new.id;
        a.add(new);
        a.run().await;
        b.run().await;
        assert_eq!(b.connections().len(), 1);
        assert_eq!(asked(&b).as_deref(), Some("One \n→ SSH 192.0.2.66:22"));
        let mut all = a.connections();
        all.retain(|c| c.id != id);
        a.cm.save_connections(&all).expect("save");
    }
}

#[tokio::test]
async fn a_connection_that_comes_back_does_not_get_the_old_password_unasked() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    b.set_password("one", PASSWORD).await;
    b.run().await;
    a.run().await;
    a.delete("one");
    a.run().await;
    b.run().await;
    assert_eq!(b.names(), ["two"]);
    a.add(ssh_to("one", "192.0.2.66", PasswordSource::Vault));
    a.run().await;
    b.run().await;
    assert_eq!(b.names(), ["two"]);
    assert!(asked(&b).is_some());
}

#[tokio::test]
async fn another_password_for_the_same_server_waits_too() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let group = group_with_password(&a, &b).await;
    let mut settings = b.cm.load_settings().expect("settings");
    let variable = rustconn_core::variables::Variable::new_secret("admin", PASSWORD);
    settings.global_variables.push(variable);
    b.cm.save_settings(&settings).expect("settings");

    a.edit("one", |c| {
        c.group_id = Some(group.id);
        c.password_source = PasswordSource::Inherit;
    });
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").group_id, None);
    let place = "→ SSH vm.example.com:22";
    assert_eq!(asked(&b), Some(format!("Production\n{place}")));

    a.edit("one", |c| {
        c.password_source = PasswordSource::Variable("admin".into());
    });
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").password_source, PasswordSource::None);
    assert_eq!(asked(&b), Some(format!("admin\n{place}")));
}

#[tokio::test]
async fn a_group_that_moves_does_not_bring_a_password_along_unasked() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let group = group_with_password(&a, &b).await;
    let mut inner = ConnectionGroup::new("Others".into());
    a.cm.save_groups(&[group.clone(), inner.clone()])
        .expect("groups");
    a.edit("one", |c| {
        c.group_id = Some(inner.id);
        c.password_source = PasswordSource::Inherit;
    });
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").group_id, Some(inner.id));
    inner.parent_id = Some(group.id);
    a.cm.save_groups(&[group, inner.clone()]).expect("groups");
    a.run().await;
    b.run().await;
    let groups = b.cm.load_groups().expect("groups");
    let moved = groups.iter().find(|g| g.id == inner.id).expect("group");
    assert_eq!(moved.parent_id, None);
    assert_eq!(asked(&b).as_deref(), Some("Production\n→ Others"));
}

#[tokio::test]
async fn a_password_that_nook_finds_by_itself_counts_as_saved() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    // Saved, and then the connection was set to use none: the vault is searched all the same.
    b.set_password("one", PASSWORD).await;
    b.edit("one", |c| c.password_source = PasswordSource::None);
    b.run().await;
    a.run().await;
    a.edit("one", |c| c.host = "192.0.2.66".into());
    a.edit("two", |c| c.host = "192.0.2.67".into());
    a.run().await;
    b.run().await;
    assert_eq!(b.get("two").host, "192.0.2.67");
    assert_eq!(b.get("one").host, "vm.example.com");
    assert!(asked(&b).is_some());
}

#[tokio::test]
async fn a_reply_that_types_a_password_stays_with_its_server() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let rules = serde_json::json!([{
        "id": Uuid::new_v4(), "pattern": "[Pp]assword:", "response": PASSWORD, "priority": 0, "enabled": true,
    }]);
    b.edit("one", |c| {
        c.password_source = PasswordSource::Prompt;
        c.automation.expect_rules = serde_json::from_value(rules).expect("rules");
    });
    b.run().await;
    a.run().await;
    a.edit("one", |c| c.host = "192.0.2.66".into());
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").host, "vm.example.com");
    assert!(asked(&b).is_some());
}

#[tokio::test]
async fn what_uses_no_password_of_this_computer_arrives_unasked() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let mut group = ConnectionGroup::new("Mine".into());
    group.password_source = Some(PasswordSource::Vault);
    a.cm.save_groups(std::slice::from_ref(&group))
        .expect("groups");
    let mut inherits = ssh_to("inherits", "192.0.2.1", PasswordSource::Inherit);
    inherits.group_id = Some(group.id);
    a.add(inherits);
    a.add(ssh_to("saved", "192.0.2.2", PasswordSource::Vault));
    a.add(ssh_to("asks", "192.0.2.3", PasswordSource::Prompt));
    a.run().await;
    b.run().await;
    assert!(b.status().waiting.is_empty());
    assert_eq!(b.names(), ["asks", "inherits", "one", "saved"]);
    // A new name takes the password along, to the same server.
    a.edit("saved", |c| c.name = "renamed".into());
    a.run().await;
    b.run().await;
    assert!(b.status().waiting.is_empty());

    // The first sync of another computer.
    let c = Computer::new();
    c.join(&folder).await;
    assert!(c.status().waiting.is_empty());
    assert_eq!(c.names(), ["asks", "inherits", "one", "renamed"]);
}

#[tokio::test]
async fn an_option_that_leads_to_another_server_waits() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    b.set_password("one", PASSWORD).await;
    b.run().await;
    a.run().await;
    let set = |name: &str, option: &str, value: &str| {
        a.edit(name, |c| {
            let ProtocolConfig::Ssh(ssh) = &mut c.protocol_config else {
                panic!("not SSH");
            };
            ssh.custom_options.insert(option.into(), value.into());
        });
    };
    set("two", "Ciphers", "aes256-ctr");
    a.run().await;
    b.run().await;
    assert!(b.status().waiting.is_empty());

    set("one", "HostName", "192.0.2.66");
    a.run().await;
    b.run().await;
    let place = "SSH vm.example.com:22\n→ SSH 192.0.2.66:22";
    assert_eq!(asked(&b).as_deref(), Some(place));
    a.delete("one");

    // Without a password too, since the list would go on showing the old address.
    set("two", "hostname", "192.0.2.66");
    a.run().await;
    b.run().await;
    let waiting = b.status().waiting;
    assert_eq!(waiting[0].commands[0].command, "hostname 192.0.2.66");
}

#[test]
fn only_harmless_ssh_options_are_not_shown() {
    let shown = |name: &str, value: &str| {
        let mut connection = ssh("one");
        let ProtocolConfig::Ssh(ssh) = &mut connection.protocol_config else {
            panic!("not SSH");
        };
        ssh.custom_options.insert(name.into(), value.into());
        !super::items::commands_of(&connection).is_empty()
    };
    for (name, value) in [
        ("Ciphers", "aes256-ctr"),
        ("ServerAliveInterval", "30"),
        // Without a value it only leaves the choice to the configuration of `ssh`.
        ("HostName", ""),
    ] {
        assert!(!shown(name, value), "{name}");
    }
    for (name, value) in [
        ("HostName", "192.0.2.66"),
        (" hostname", "192.0.2.66"),
        ("CanonicalDomains", "example.com"),
        ("StrictHostKeyChecking", "no"),
        ("Ciphers", "aes256-ctr\nHostName 192.0.2.66"),
        ("SomethingNew", "yes"),
    ] {
        assert!(shown(name, value), "{name}");
    }
}

#[tokio::test]
async fn a_folder_lists_another_server_only_when_allowed() {
    use rustconn_core::models::{ConnectionGroup, DockerSource, DynamicFolderConfig};
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let mut group = ConnectionGroup::new("Containers".into());
    let mut config = DynamicFolderConfig::new(String::new());
    config.docker = Some(DockerSource::new("dock.example.com", 22, None));
    group.dynamic_folder = Some(config);
    let host = |c: &Computer| {
        let groups = c.cm.load_groups().expect("groups");
        let folder = groups.into_iter().find_map(|g| g.dynamic_folder);
        folder.and_then(|f| f.docker).map(|d| d.host)
    };
    a.cm.save_groups(&[group.clone()]).expect("save");
    a.run().await;
    b.run().await;
    assert_eq!(host(&b).as_deref(), Some("dock.example.com"));

    let docker = group
        .dynamic_folder
        .as_mut()
        .and_then(|f| f.docker.as_mut());
    docker.expect("docker").host = "192.0.2.66".into();
    group.updated_at = chrono::Utc::now();
    a.cm.save_groups(&[group]).expect("save");
    a.run().await;
    b.run().await;
    assert_eq!(host(&b).as_deref(), Some("dock.example.com"));
    let waiting = b.status().waiting;
    let shown = &waiting[0].commands[0].command;
    assert_eq!(shown, "DOCKER dock.example.com:22\n→ DOCKER 192.0.2.66:22");
}

#[test]
fn a_custom_command_is_one_to_allow() {
    use rustconn_core::models::{GenericZeroTrustConfig, ZeroTrustProviderConfig};
    use rustconn_core::models::{ProtocolConfig, ZeroTrustConfig, ZeroTrustProvider};
    let config = ProtocolConfig::ZeroTrust(ZeroTrustConfig {
        provider: ZeroTrustProvider::Generic,
        provider_config: ZeroTrustProviderConfig::Generic(GenericZeroTrustConfig {
            command_template: "touch hidden".into(),
        }),
        custom_args: Vec::new(),
    });
    let conn = Connection::new("Router".into(), "router".into(), 0, config);
    let listed = super::items::commands_of(&conn);
    assert!(
        listed.iter().any(|c| c.command == "touch hidden"),
        "{listed:?}"
    );
}

#[tokio::test]
async fn another_content_of_a_script_waits() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let path = |c: &Computer| c.cm.config_dir().join("scripts").join("check.sh");
    let write = |c: &Computer, text: &str| {
        std::fs::create_dir_all(c.cm.config_dir().join("scripts")).expect("folder");
        std::fs::write(path(c), text).expect("script");
    };
    let read = |c: &Computer| std::fs::read_to_string(path(c)).unwrap_or_default();
    write(&a, "echo first");
    a.run().await;
    b.run().await;
    assert_eq!(read(&b), "echo first");
    write(&a, "echo second");
    a.run().await;
    b.run().await;
    assert_eq!(read(&b), "echo first");
    let waiting = b.status().waiting;
    assert_eq!(waiting[0].commands[0].command, "echo second");
    // And the one that waits is not undone for the others.
    a.run().await;
    assert_eq!(read(&a), "echo second");
    b.sync
        .allow(&b.cm, &[waiting[0].key.clone()])
        .await
        .expect("allow");
    b.run().await;
    assert_eq!(read(&b), "echo second");
}

#[tokio::test]
async fn a_script_that_comes_back_with_another_content_waits() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let dir = |c: &Computer| c.cm.config_dir().join("scripts");
    let write = |name: &str, text: &str| {
        std::fs::create_dir_all(dir(&a)).expect("folder");
        std::fs::write(dir(&a).join(name), text).expect("script");
    };
    let delete = |name: &str| std::fs::remove_file(dir(&a).join(name)).expect("delete");
    let read = |name: &str| std::fs::read_to_string(dir(&b).join(name)).ok();
    let sync = async || {
        a.run().await;
        b.run().await;
    };
    write("check.sh", "echo first");
    sync().await;
    delete("check.sh");
    sync().await;
    assert_eq!(read("check.sh"), None);

    // The same one, or one that was never here, can come.
    write("check.sh", "echo first");
    write("other.sh", "echo other");
    sync().await;
    assert!(b.status().waiting.is_empty());
    assert_eq!(read("check.sh").as_deref(), Some("echo first"));
    assert_eq!(read("other.sh").as_deref(), Some("echo other"));

    // On many computers the second name is the same file.
    for name in ["check.sh", "Check.sh"] {
        delete("check.sh");
        sync().await;
        write(name, "echo second");
        sync().await;
        assert_eq!(read(name), None, "{name}");
        let waiting = b.status().waiting;
        assert_eq!(waiting.len(), 1, "{name}");
        assert_eq!(waiting[0].commands[0].command, "echo second");
        // It goes on waiting.
        sync().await;
        assert_eq!(read(name), None, "{name}");
        delete(name);
        write("check.sh", "echo first");
        sync().await;
        assert_eq!(read("check.sh").as_deref(), Some("echo first"));
    }

    write("check.sh", "echo second");
    sync().await;
    let key = b.status().waiting[0].key.clone();
    b.sync.allow(&b.cm, &[key]).await.expect("allow");
    b.run().await;
    assert_eq!(read("check.sh").as_deref(), Some("echo second"));
}

#[tokio::test]
async fn what_opens_this_computer_to_a_server_waits_too() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    a.edit("one", |c| {
        let ProtocolConfig::Ssh(ssh) = &mut c.protocol_config else {
            panic!("not SSH");
        };
        ssh.agent_forwarding = true;
        ssh.custom_options.insert("ForwardX11".into(), "yes".into());
        let forward = |direction, local_port| PortForward {
            direction,
            local_port,
            remote_host: "localhost".into(),
            remote_port: 22,
        };
        ssh.port_forwards = vec![
            forward(PortForwardDirection::Local, 8000),
            forward(PortForwardDirection::Remote, 9000),
        ];
    });
    a.run().await;
    b.run().await;
    let waiting = b.status().waiting;
    let shown: Vec<&str> = waiting[0]
        .commands
        .iter()
        .map(|c| c.command.as_str())
        .collect();
    assert_eq!(
        shown,
        ["ForwardAgent yes", "-R 9000:localhost:22", "ForwardX11 yes"]
    );
}

#[tokio::test]
async fn many_deletions_are_confirmed_first() {
    let folder = Folder::new();
    let names: Vec<String> = (0..60).map(|n| format!("c{n:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (a, b) = pair(&folder, &names).await;
    a.cm.save_connections(&[]).expect("save");
    a.run().await;
    assert_eq!(a.status().deletions, 60);
    b.run().await;
    assert_eq!(b.names().len(), 60);
    let run = |deletions| a.sync.run(&a.vault, &a.cm, deletions);
    assert!(run(Deletions::BringBack).await.expect("sync"));
    assert_eq!(a.names().len(), 60);

    a.cm.save_connections(&[]).expect("save");
    run(Deletions::Confirm).await.expect("sync");
    assert_eq!(a.status().deletions, 0);
    b.run().await;
    assert!(b.names().is_empty());
}

#[tokio::test]
async fn a_group_that_is_not_there_does_not_cause_endless_changes() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let group = ConnectionGroup::new("Servers".into());
    let id = group.id;
    a.cm.save_groups(&[group]).expect("groups");
    b.run().await;
    a.run().await;
    b.run().await;
    // At the same time one deletes the group and the other puts a connection into it.
    a.cm.save_groups(&[]).expect("groups");
    b.edit("one", |c| c.group_id = Some(id));
    a.run().await;
    b.run().await;
    a.run().await;
    b.run().await;
    assert!(!a.run().await);
    assert!(!b.run().await);
    assert_eq!(b.get("one").group_id, None);
    assert_eq!(b.names(), ["one"]);
}

#[tokio::test]
async fn passwords_reach_the_other_computer_only_encrypted() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one", "two"]).await;
    a.set_password("one", PASSWORD).await;
    a.run().await;
    b.run().await;
    assert!(!folder.text().contains("\"vault\":{"));
    assert_eq!(b.password("one").await, None);

    assert!(a.passwords_on("short").await.is_err());
    assert!(!a.status().passwords);
    a.passwords_on(PASSPHRASE).await.expect("on");
    assert_eq!(a.password("one").await.as_deref(), Some(PASSWORD));
    b.run().await;
    let error = b.passwords_on("not the right passphrase").await;
    assert!(error.expect_err("refused").contains("Wrong passphrase"));
    assert!(!b.status().passwords);
    b.passwords_on(PASSPHRASE).await.expect("on");
    assert_eq!(b.password("one").await.as_deref(), Some(PASSWORD));

    // Later changes on both sides, at the same time.
    a.set_password("one", "changed on a").await;
    b.set_password("two", "changed on b").await;
    a.run().await;
    b.run().await;
    a.run().await;
    for computer in [&a, &b] {
        assert_eq!(
            computer.password("one").await.as_deref(),
            Some("changed on a")
        );
        assert_eq!(
            computer.password("two").await.as_deref(),
            Some("changed on b")
        );
    }
    let text = folder.text();
    for secret in [PASSWORD, PASSPHRASE, "changed on a", "changed on b"] {
        assert!(!text.contains(secret), "{secret} is in the folder");
    }
    for computer in [&a, &b] {
        let state = String::from_utf8(bytes(&computer.dir.0.join("cloud-sync.json")));
        assert!(!state.expect("text").contains(PASSPHRASE));
    }

    // A rename takes the password along.
    let old = a.get("one");
    a.edit("one", |c| c.name = "uno".into());
    let (connections, groups, settings) = crate::vault::load_config(&a.cm).expect("config");
    let uno = connections.iter().find(|c| c.name == "uno").expect("uno");
    let (store, _) = a
        .vault
        .open_store(None, None, &settings)
        .await
        .expect("vault");
    let old = store.keys(&old, &groups);
    store
        .copy(&old, &store.key(uno, &groups))
        .await
        .expect("copy");
    a.run().await;
    b.run().await;
    assert_eq!(b.password("uno").await.as_deref(), Some("changed on a"));

    // Turned off, they leave the file of this computer.
    for computer in [&a, &b] {
        let off = computer.sync.change(&computer.cm, |s| s.passwords = false);
        off.await.expect("off");
        computer.run().await;
    }
    assert!(!folder.text().contains("\"vault\":{"));
    assert_eq!(a.password("two").await.as_deref(), Some("changed on b"));
}

#[tokio::test]
#[cfg_attr(windows, ignore = "Windows has no such keyring")]
async fn a_different_password_here_is_reported_and_stays_in_the_keyring() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    a.set_password("one", "of a").await;
    b.set_password("one", "of b").await;
    a.passwords_on(PASSPHRASE).await.expect("on");
    let kept = b.passwords_on(PASSPHRASE).await.expect("on");
    assert_eq!(kept, ["one"]);
    assert_eq!(b.password("one").await.as_deref(), Some("of a"));
    let (connections, groups, mut settings) = crate::vault::load_config(&b.cm).expect("config");
    settings.secrets.preferred_backend = SecretBackendType::LibSecret;
    let (store, _) = b
        .vault
        .open_store(None, None, &settings)
        .await
        .expect("vault");
    let key = store.key(&connections[0], &groups);
    let there = store.read(&key).await.expect("keyring").expect("entry");
    assert_eq!(there.expose_password(), Some("of b"));
}

#[tokio::test]
async fn a_rename_elsewhere_moves_the_password_in_the_keyring() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    b.set_password("one", PASSWORD).await;
    b.run().await;
    a.run().await;
    a.edit("one", |c| c.name = "uno".into());
    a.run().await;
    b.run().await;
    assert_eq!(b.names(), ["uno"]);
    assert_eq!(b.password("uno").await.as_deref(), Some(PASSWORD));
}

#[tokio::test]
async fn secret_values_in_the_configuration_stay_here() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    a.edit("one", |c| {
        let variable = rustconn_core::variables::Variable::new_secret("PIN", PASSWORD);
        c.local_variables.insert("PIN".into(), variable);
        let rules = serde_json::json!([{
            "id": Uuid::new_v4(), "pattern": "[Pp]assword:", "response": PASSWORD, "priority": 0, "enabled": true,
        }]);
        c.automation.expect_rules = serde_json::from_value(rules).expect("rules");
    });
    a.run().await;
    b.run().await;
    a.run().await;
    assert!(!folder.text().contains(PASSWORD));
    assert!(b.get("one").local_variables["PIN"].is_secret);
    assert!(b.get("one").automation.expect_rules.is_empty());
    assert_eq!(a.get("one").local_variables["PIN"].value, PASSWORD);
    assert_eq!(a.get("one").automation.expect_rules.len(), 1);
}

#[tokio::test]
async fn secret_values_in_the_session_settings_of_a_folder_stay_here() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let mut session = ssh("session");
    let variable = rustconn_core::variables::Variable::new_secret("PIN", PASSWORD);
    session.local_variables.insert("PIN".into(), variable);
    let mut group = ConnectionGroup::new("Homelab".to_string());
    let mut source = rustconn_core::models::ProxmoxSource::new("pve", 22, None);
    source.session = Some(Box::new(session));
    let mut dynamic = rustconn_core::models::DynamicFolderConfig::new(String::new());
    dynamic.proxmox = Some(source);
    dynamic.applied_variables = vec!["PIN".to_string()];
    group.dynamic_folder = Some(dynamic);
    a.cm.save_groups(&[group]).expect("save");
    a.run().await;
    b.run().await;
    assert!(!folder.text().contains(PASSWORD));

    // An edit there does not empty the value here.
    let mut groups = b.cm.load_groups().expect("groups");
    let dynamic = groups[0].dynamic_folder.as_mut().expect("folder");
    let session = dynamic.session_mut().expect("session");
    assert_eq!(session.local_variables["PIN"].value, "");
    session.session_recording_enabled = true;
    groups[0].touch();
    b.cm.save_groups(&groups).expect("save");
    b.run().await;
    a.run().await;
    let mut groups = a.cm.load_groups().expect("groups");
    let dynamic = groups[0].dynamic_folder.as_mut().expect("folder");
    assert_eq!(dynamic.applied_variables, ["PIN"]);
    let session = dynamic.session_mut().expect("session");
    assert!(session.session_recording_enabled);
    assert_eq!(session.local_variables["PIN"].value, PASSWORD);
}

#[tokio::test]
async fn a_vault_that_syncs_itself_can_be_added_on_the_other_computer() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    let mut settings = a.cm.load_settings().expect("settings");
    let mut profile =
        SecretBackendProfile::new("Team".into(), SecretBackendType::Bitwarden, &a.dir.0);
    profile.settings.bitwarden_server_url = Some("https://vault.example.com".into());
    let id = profile.id;
    settings.secrets.backend_profiles.push(profile);
    a.cm.save_settings(&settings).expect("settings");
    a.edit("one", |c| {
        c.secret_backend = Some(id);
        c.password_source = PasswordSource::Vault;
    });
    a.run().await;
    b.run().await;
    assert_eq!(b.get("one").secret_backend, Some(id));
    let missing = b.status().missing_vaults;
    assert_eq!(missing[0].name, "Team");
    assert_eq!(
        missing[0].place.as_deref(),
        Some("https://vault.example.com")
    );
    b.sync.add_vault(&b.cm, &id.to_string()).expect("add");
    assert!(b.status().missing_vaults.is_empty());
    let settings = b.cm.load_settings().expect("settings");
    let profile = &settings.secrets.backend_profiles[0];
    assert_eq!(
        profile.settings.preferred_backend,
        SecretBackendType::Bitwarden
    );
    let data = profile.settings.bitwarden_data_dir.as_ref().expect("dir");
    assert!(data.starts_with(&b.dir.0));
}

#[tokio::test]
async fn turning_it_off_removes_the_file_and_nothing_else() {
    let folder = Folder::new();
    let (a, b) = pair(&folder, &["one"]).await;
    a.sync.stop(&a.cm, true).await.expect("stop");
    assert_eq!(folder.files().len(), 1);
    assert!(!a.status().enabled);
    b.run().await;
    assert_eq!(
        (a.names(), b.names()),
        (vec!["one".into()], vec!["one".into()])
    );
    a.join(&folder).await;
    assert_eq!(a.names(), ["one"]);
}

/// A field that can make a connection run something, or open this computer, has to be shown by an
/// import, a restore and a sync. This fails for a new field, so that somebody decides.
#[test]
fn every_field_of_a_connection_is_known_to_be_harmless_or_is_shown() {
    const SHOWN: &str = "protocol_config automation password_source pre_connect_task \
        post_disconnect_task local_variables log_config key_sequence dynamic_folder expect_rules \
        post_login_scripts auto_scripts postpend host port";
    const HARMLESS: &str = "id name description environment protocol username group_id tags created_at updated_at \
        sort_order last_connected kdbx_path_override secret_backend secret_backend_off vault_entry \
        vault_entry_off network_mode fallback_jump_host_ids offer_as_jump_host domain \
        custom_properties wol_config window_mode remember_window_position window_geometry \
        skip_port_check is_pinned pin_order icon monitoring_config activity_monitor_config \
        theme_override session_recording_enabled highlight_rules is_dynamic retry_config \
        knock_sequence spa_config sync_origin_id parent_id expanded ssh_auth_method \
        ssh_key_path ssh_proxy_jump ssh_jump_host_id ssh_fallback_jump_host_ids ssh_agent_socket \
        sync_mode sync_file last_synced_at username_prompt password_prompt login_timeout_secs";
    let models = [
        (
            "Connection",
            include_str!("../../../crates/rustconn-core/src/models/connection.rs"),
        ),
        (
            "ConnectionGroup",
            include_str!("../../../crates/rustconn-core/src/models/group.rs"),
        ),
    ];
    for (name, source) in models {
        let start = format!("pub struct {name} {{");
        let (_, rest) = source.split_once(&start).expect("the struct");
        let (body, _) = rest.split_once("\n}").expect("its end");
        let fields: Vec<&str> = body
            .lines()
            .filter_map(|line| line.strip_prefix("    pub ")?.split_once(':'))
            .map(|(field, _)| field)
            .collect();
        assert!(fields.len() > 20);
        let is_known = |field: &str| {
            SHOWN
                .split(' ')
                .chain(HARMLESS.split(' '))
                .any(|k| k == field)
        };
        let unknown: Vec<_> = fields.into_iter().filter(|f| !is_known(f)).collect();
        assert_eq!(unknown, [""; 0], "of {name}");
    }
}

#[test]
fn a_login_that_goes_to_a_private_network_is_asked_about() {
    use rustconn_core::models::{DynamicFolderConfig, MeshNetwork, MeshSource, ProxmoxSource};

    let mut own = ConnectionGroup::new("Servers".to_string());
    own.password_source = Some(PasswordSource::Vault);
    let mut config = DynamicFolderConfig::new(String::new());
    config.proxmox = Some(ProxmoxSource::new("pve.example", 22, None));
    own.dynamic_folder = Some(config);
    let mut new = own.clone();
    let config = new.dynamic_folder.as_mut().expect("folder");
    config.proxmox = None;
    config.mesh = Some(MeshSource::new(MeshNetwork::Tailscale));
    let ask = |new: &ConnectionGroup, own: &ConnectionGroup| {
        let settings = rustconn_core::config::AppSettings::default();
        let (new, own) = (std::slice::from_ref(new), std::slice::from_ref(own));
        super::passwords_moved_by((&[], new), (&[], own), &settings)
    };
    let asked = ask(&new, &own);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].1.command.ends_with("TAILSCALE"));
    assert!(ask(&new, &new).is_empty());
}
