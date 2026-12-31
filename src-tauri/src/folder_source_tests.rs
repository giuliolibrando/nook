//! Proxmox VE and script folders as their wizards save them.

#![allow(clippy::unwrap_used, reason = "tests unwrap expected values directly")]

use rustconn_core::automation::ExpectRule;
use rustconn_core::models::{
    Connection, MeshNetwork, PasswordSource, ProtocolType, ProxmoxSource, SshAuthMethod,
};
use secrecy::SecretString;

use crate::e2e_crud_tests::TempConfigDir;
use crate::folder_source::{
    FolderDto, SourceKind, apply_session_settings, get_folder, host_key_launch, probe_folder,
    save_folder, set_device_login, set_device_protocol,
};
use crate::inventory::move_connections_with_cm;
use crate::kubernetes::find_target;
use crate::vault::VaultState;

fn folder(kind: SourceKind, name: &str) -> FolderDto {
    FolderDto {
        id: None,
        kind,
        name: name.to_string(),
        icon: None,
        parent_id: None,
        description: None,
        environment: None,
        timeout_secs: 30,
        host: String::new(),
        port: 22,
        username: None,
        auth: "key".to_string(),
        key_path: None,
        jump_host_id: None,
        ssh_through_host: true,
        serial_fallback: true,
        include_stopped: true,
        network: MeshNetwork::Tailscale,
        rdp_username: None,
        show_offline: true,
        session: None,
        script: String::new(),
        working_directory: None,
    }
}

pub(crate) fn script_folder(name: &str, script: &str) -> FolderDto {
    FolderDto {
        script: script.to_string(),
        ..folder(SourceKind::Script, name)
    }
}

pub(crate) fn proxmox_folder(host: &str) -> FolderDto {
    FolderDto {
        host: host.to_string(),
        ..folder(SourceKind::Proxmox, "Homelab")
    }
}

async fn save(tmp: &TempConfigDir, input: FolderDto) -> Result<String, String> {
    save_folder(&VaultState::new(), &tmp.cm, input, None)
        .await
        .map(|saved| saved.result.group_id)
}

#[tokio::test]
async fn a_folder_of_a_private_network_keeps_what_its_devices_are_opened_with() {
    let tmp = TempConfigDir::new("mesh-folder");
    let mesh = |user: &str| FolderDto {
        username: Some(user.to_string()),
        rdp_username: Some("Administrator".to_string()),
        network: MeshNetwork::Netbird,
        show_offline: false,
        ..folder(SourceKind::Mesh, "Devices")
    };
    assert!(save(&tmp, mesh("-oProxyCommand=x")).await.is_err());
    let id = save(&tmp, mesh("ada")).await.unwrap();

    let mut device = Connection::new_ssh("web".into(), "web.netbird.cloud".into(), 22);
    device.is_dynamic = true;
    device.group_id = Some(id.parse().unwrap());
    let other = Connection::new_ssh("other".into(), "other.lan".into(), 22);
    let (device_id, other_id) = (device.id.to_string(), other.id.to_string());
    tmp.cm.save_connections(&[device, other]).unwrap();
    assert!(set_device_protocol(&tmp.cm, &device_id, "telnet").is_err());
    assert!(set_device_protocol(&tmp.cm, &other_id, "rdp").is_err());
    set_device_protocol(&tmp.cm, &device_id, "rdp").unwrap();
    let opened = tmp.cm.load_connections().unwrap().remove(0);
    assert_eq!((opened.protocol, opened.port), (ProtocolType::Rdp, 3389));
    assert_eq!(opened.username.as_deref(), Some("Administrator"));
    // A refresh would list it a second time.
    assert!(
        move_connections_with_cm(&tmp.cm, std::slice::from_ref(&device_id), None, None).is_err()
    );
    move_connections_with_cm(
        &tmp.cm,
        std::slice::from_ref(&device_id),
        Some(id.clone()),
        None,
    )
    .unwrap();

    assert!(set_device_login(&tmp.cm, &device_id, true).is_err());
    set_device_protocol(&tmp.cm, &device_id, "ssh").unwrap();
    for of_folder in [true, false] {
        set_device_login(&tmp.cm, &device_id, of_folder).unwrap();
        let source = tmp.cm.load_connections().unwrap().remove(0).password_source;
        assert_eq!(source == PasswordSource::Inherit, of_folder);
    }

    let mut saved = get_folder(&tmp.cm, &id).unwrap();
    assert_eq!(saved.kind, SourceKind::Mesh);
    assert_eq!(saved.network, MeshNetwork::Netbird);
    assert_eq!(saved.username.as_deref(), Some("ada"));
    assert_eq!(saved.rdp_username.as_deref(), Some("Administrator"));
    assert!(!saved.show_offline && saved.session.is_some());
    saved.username = Some("grace".to_string());
    save(&tmp, saved).await.unwrap();
    let groups = tmp.cm.load_groups().unwrap();
    let source = groups[0]
        .dynamic_folder
        .as_ref()
        .unwrap()
        .mesh
        .as_ref()
        .unwrap();
    assert_eq!(source.username.as_deref(), Some("grace"));
}

#[tokio::test]
async fn a_docker_folder_is_saved_and_edited() {
    let tmp = TempConfigDir::new("docker-folder");
    let docker = |host: &str| FolderDto {
        host: host.to_string(),
        username: Some("ada".to_string()),
        include_stopped: false,
        ..folder(SourceKind::Docker, "Containers")
    };
    for host in ["", "-oProxyCommand=x", "a b"] {
        assert!(save(&tmp, docker(host)).await.is_err());
    }
    let id = save(&tmp, docker("dock.lan")).await.unwrap();
    let mut saved = get_folder(&tmp.cm, &id).unwrap();
    assert_eq!(saved.kind, SourceKind::Docker);
    assert_eq!(saved.host, "dock.lan");
    assert_eq!(saved.username.as_deref(), Some("ada"));
    assert!(!saved.include_stopped);
    assert!(saved.session.is_some());
    saved.include_stopped = true;
    save(&tmp, saved).await.unwrap();
    assert!(get_folder(&tmp.cm, &id).unwrap().include_stopped);
}

#[tokio::test]
async fn a_proxmox_folder_is_saved_and_edited() {
    let tmp = TempConfigDir::new("pve-folder");
    for host in ["", "-oProxyCommand=x", "pve lan"] {
        assert!(save(&tmp, proxmox_folder(host)).await.is_err());
    }
    let id = save(
        &tmp,
        FolderDto {
            key_path: Some("~/.ssh/pve".to_string()),
            serial_fallback: false,
            ..proxmox_folder("pve.lan")
        },
    )
    .await
    .unwrap();

    let saved = get_folder(&tmp.cm, &id).unwrap();
    assert_eq!(saved.kind, SourceKind::Proxmox);
    assert_eq!(saved.username.as_deref(), Some("root"));
    assert_eq!(saved.icon.as_deref(), Some("proxmox"));
    assert_eq!((saved.auth.as_str(), saved.serial_fallback), ("key", false));

    // Its host keys can be checked, and its vault unlocked, as for a connection.
    let groups = tmp.cm.load_groups().unwrap();
    let login = find_target(groups[0].id, &[], &groups).unwrap();
    assert_eq!((login.host.as_str(), login.port), ("pve.lan", 22));
    let launch = host_key_launch(&tmp.cm, &saved).unwrap().unwrap();
    assert!(launch.args.iter().any(|a| a.ends_with(".ssh/pve")));

    // A password for sudo next to the key is not in the wizard, and stays.
    let mut groups = groups;
    groups[0].password_source = Some(PasswordSource::Vault);
    tmp.cm.save_groups(&groups).unwrap();
    let renamed = FolderDto {
        name: "Lab".to_string(),
        ..saved
    };
    save(&tmp, renamed.clone()).await.unwrap();
    let group = &tmp.cm.load_groups().unwrap()[0];
    assert_eq!(group.name, "Lab");
    assert_eq!(group.password_source, Some(PasswordSource::Vault));

    let agent = FolderDto {
        auth: "agent".to_string(),
        ..renamed.clone()
    };
    save(&tmp, agent).await.unwrap();
    let group = &tmp.cm.load_groups().unwrap()[0];
    assert_eq!(group.ssh_auth_method, Some(SshAuthMethod::Agent));
    assert_eq!(
        (&group.password_source, &group.ssh_key_path),
        (&None, &None)
    );

    let password = FolderDto {
        auth: "password".to_string(),
        ..renamed.clone()
    };
    assert_eq!(
        save(&tmp, password).await.unwrap_err(),
        "Enter the SSH password"
    );
    let inside_itself = FolderDto {
        parent_id: Some(id),
        ..renamed
    };
    assert!(save(&tmp, inside_itself).await.is_err());
}

#[tokio::test]
async fn a_script_folder_is_tried_saved_and_edited() {
    let tmp = TempConfigDir::new("script-folder");
    let vault = VaultState::new();
    std::fs::write(
        tmp.path.join("hosts.json"),
        r#"[{"name":"a","host":"192.0.2.1"},{"name":"","host":"192.0.2.2"}]"#,
    )
    .unwrap();
    let reader = if cfg!(windows) { "type" } else { "cat" };
    let input = FolderDto {
        working_directory: Some(tmp.path.display().to_string()),
        ..script_folder("", &format!("{reader} hosts.json"))
    };
    let none = None::<SecretString>;
    let found = probe_folder(&vault, &tmp.cm, &input, none.clone())
        .await
        .unwrap();
    assert_eq!(
        (found.names, found.warnings.len()),
        (vec!["a".to_string()], 1)
    );
    assert!(host_key_launch(&tmp.cm, &input).unwrap().is_none());
    assert!(tmp.cm.load_groups().unwrap().is_empty());

    let missing = FolderDto {
        working_directory: Some(tmp.path.join("missing").display().to_string()),
        ..input.clone()
    };
    let error = probe_folder(&vault, &tmp.cm, &missing, none)
        .await
        .unwrap_err();
    assert!(error.contains("There is no directory"), "{error}");

    assert!(save(&tmp, input.clone()).await.is_err());
    assert!(save(&tmp, script_folder("Fleet", " ")).await.is_err());
    let id = save(
        &tmp,
        FolderDto {
            name: "Fleet".to_string(),
            ..input
        },
    )
    .await
    .unwrap();
    let saved = get_folder(&tmp.cm, &id).unwrap();
    assert_eq!(saved.kind, SourceKind::Script);
    let edited = FolderDto {
        script: "echo '[]'".to_string(),
        working_directory: None,
        timeout_secs: 5,
        ..saved
    };
    save(&tmp, edited).await.unwrap();
    let group = &tmp.cm.load_groups().unwrap()[0];
    let source = group.dynamic_folder.as_ref().unwrap();
    assert_eq!(
        (source.script.as_str(), source.timeout_secs),
        ("echo '[]'", 5)
    );
    assert_eq!(source.working_directory, None);
    assert!(group.ssh_auth_method.is_none());
}

#[test]
fn the_guests_get_the_session_settings_of_their_folder() {
    let variable = |name: &str, value: &str| {
        let mut v = rustconn_core::variables::Variable::new(name, value);
        v.is_secret = false;
        (name.to_string(), v)
    };
    let mut session = Connection::new_ssh("session".to_string(), String::new(), 22);
    session.session_recording_enabled = true;
    session
        .local_variables
        .extend([variable("vm_user", "admin")]);
    session.automation.expect_rules = vec![ExpectRule::new("more", " ")];
    let mut source = ProxmoxSource::new("pve", 22, None);
    source.session = Some(Box::new(session));

    let mut vm = Connection::new_ssh("web".to_string(), "192.0.2.9".to_string(), 2222);
    vm.is_dynamic = true;
    vm.username = Some("${vm_user}".to_string());
    vm.password_source = PasswordSource::Inherit;
    vm.automation.expect_rules = vec![ExpectRule::new("login:", "root")];
    vm.local_variables
        .extend([variable("own", "1"), variable("gone", "x")]);
    let node = Connection::new_ssh("node".to_string(), "192.0.2.1".to_string(), 22);
    let mut all = vec![vm.clone(), node.clone()];
    apply_session_settings(&mut all, source.session.as_deref(), &["gone".to_string()]);

    let guest = &all[0];
    assert_eq!((guest.id, &guest.name), (vm.id, &vm.name));
    assert_eq!((&guest.host, guest.port), (&vm.host, 2222));
    assert_eq!(guest.username, vm.username);
    assert_eq!(guest.password_source, PasswordSource::Inherit);
    assert!(guest.session_recording_enabled);
    let mut names: Vec<_> = guest.local_variables.keys().cloned().collect();
    names.sort();
    assert_eq!(names, ["own", "vm_user"]);
    let rules = &guest.automation.expect_rules;
    let patterns: Vec<_> = rules.iter().map(|r| r.pattern.as_str()).collect();
    assert_eq!(patterns, ["login:", "more"]);
    // A node is an ordinary connection, which the user edits.
    assert_eq!(all[1], node);

    source.session = None;
    apply_session_settings(
        &mut all,
        source.session.as_deref(),
        &["vm_user".to_string()],
    );
    assert!(!all[0].local_variables.contains_key("vm_user"));
}

#[tokio::test]
async fn the_session_settings_of_a_proxmox_folder_are_saved() {
    let tmp = TempConfigDir::new("pve-session");
    let id = save(&tmp, proxmox_folder("pve.lan")).await.unwrap();
    let mut form = get_folder(&tmp.cm, &id).unwrap();
    let session = form.session.as_mut().expect("a form for the session");
    assert!(!session.session_recording_enabled);
    session.session_recording_enabled = true;
    session.pre_connect_command = Some("true".to_string());
    save(&tmp, form).await.unwrap();

    let form = get_folder(&tmp.cm, &id).unwrap();
    let session = form.session.expect("session");
    assert!(session.session_recording_enabled);
    assert_eq!(session.pre_connect_command.as_deref(), Some("true"));
    let group = &tmp.cm.load_groups().unwrap()[0];
    let commands = crate::cloud_sync::commands_of(group);
    assert_eq!(
        commands.len(),
        1,
        "it is asked about when it comes from outside"
    );
}

#[test]
fn ssh_does_not_get_the_variables_of_a_connection() {
    let mut conn = Connection::new_ssh("a".to_string(), "192.0.2.1".to_string(), 22);
    for name in ["BASH_ENV", "PATH", "SHELL", "LD_PRELOAD"] {
        let variable = rustconn_core::variables::Variable::new(name, "x");
        conn.local_variables.insert(name.to_string(), variable);
    }
    let env = crate::build_connection_task_env(&conn, &[]);
    assert!(env.contains_key("PATH"));
    let given: Vec<_> = crate::client_env(&conn, &env).map(|(k, _)| k).collect();
    assert_eq!(given.len(), 3);
    assert!(given.iter().all(|name| name.starts_with("NOOK_")));
    conn.protocol_config = rustconn_core::models::ProtocolConfig::Kubernetes(
        rustconn_core::models::KubernetesConfig::default(),
    );
    assert_eq!(crate::client_env(&conn, &env).count(), 7);
}

#[test]
fn each_copy_has_its_own_name() {
    let web = Connection::new_ssh("web".to_string(), "192.0.2.1".to_string(), 22);
    let mut all = vec![web.clone()];
    for expected in ["web (Copy)", "web (Copy 2)", "web (Copy 3)"] {
        let copy = crate::inventory::copy_of_connection(&web, &all);
        assert_eq!(copy.name, expected);
        all.push(copy);
    }
}

#[test]
fn a_deleted_folder_takes_its_list_along_but_not_what_the_user_added() {
    use rustconn_core::models::{Connection, ConnectionGroup, DockerSource, DynamicFolderConfig};
    let docker = |name: &str| {
        let mut group = ConnectionGroup::new(name.into());
        let mut config = DynamicFolderConfig::new(String::new());
        config.docker = Some(DockerSource::new("h", 22, None));
        group.dynamic_folder = Some(config);
        group
    };
    let (folder, mut inner) = (docker("Outer"), docker("Inner"));
    inner.parent_id = Some(folder.id);
    let of = |name: &str, group: &ConnectionGroup, is_dynamic: bool| {
        let mut conn = Connection::new_ssh(name.into(), "h".into(), 22);
        conn.group_id = Some(group.id);
        conn.is_dynamic = is_dynamic;
        conn
    };
    let mut connections = vec![
        of("listed", &folder, true),
        of("mine", &folder, false),
        of("inner", &inner, true),
    ];
    let id = folder.id;
    let mut groups = vec![folder, inner];
    crate::inventory::remove_refreshed(id, &mut groups, &mut connections);
    let names: Vec<_> = connections.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["mine", "inner"]);
    assert_eq!(groups.len(), 2);
}
