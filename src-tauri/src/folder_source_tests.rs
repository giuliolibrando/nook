//! Proxmox VE and script folders as their wizards save them.

#![allow(clippy::unwrap_used, reason = "tests unwrap expected values directly")]

use rustconn_core::models::{PasswordSource, SshAuthMethod};
use secrecy::SecretString;

use crate::e2e_crud_tests::TempConfigDir;
use crate::folder_source::{
    FolderDto, SourceKind, get_folder, host_key_launch, probe_folder, save_folder,
};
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
        timeout_secs: 30,
        host: String::new(),
        port: 22,
        username: None,
        auth: "key".to_string(),
        key_path: None,
        jump_host_id: None,
        ssh_through_host: true,
        serial_fallback: true,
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
