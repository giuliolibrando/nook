//! Isolated backend CRUD tests (Block 5) covering `conn_detail`, `inventory`,
//! `extras`, and `settings_ext` against temporary `ConfigManager` directories.
//!
//! 100% offline and sandbox-safe; zero side effects on user config files.

use std::fs;
use std::path::PathBuf;

use rustconn_core::automation::ConnectionTask;
use rustconn_core::config::ConfigManager;
use rustconn_core::models::{
    Connection, ConnectionGroup, ConnectionHistoryEntry, PortForwardDirection, ProtocolConfig,
};
use uuid::Uuid;

use crate::conn_detail::{
    CommandMacroDto, ConnectionDetailDto, CustomPropDto, ExpectRuleDto, LocalVarDto,
    PortForwardDto, get_connection_detail_with_cm, save_connection_copy_with_cm,
    save_connection_detail_with_cm,
};
use crate::extras::{
    HighlightRuleDto, SaveSnippetInput, clear_history_with_cm, delete_snippet_with_cm,
    load_history_with_cm, load_settings_with_cm, load_snippets_with_cm, save_settings_with_cm,
    save_snippet_with_cm,
};
use crate::folder_source::save_folder;
use crate::folder_source_tests::script_folder;
use crate::importers::run_import_source_with_cm;
use crate::inventory::{
    InventorySnapshot, SaveConnectionInput, add_connections_to_favorites_with_cm,
    append_history_with_cm, connection_command_preview_with_cm, create_group_with_cm,
    delete_connections_with_cm, delete_group_with_cm, duplicate_connection_range_with_cm,
    duplicate_connection_with_cm, move_connections_with_cm, rename_connection_with_cm,
    resolve_connection_launch_with_cm, resolve_connection_tool_launch_with_cm,
    save_connection_with_cm, toggle_connection_favorite_with_cm, update_group_with_cm,
};
use crate::ops::refresh_dynamic_folder_with_cm;
use crate::settings_ext::{
    backup_settings_archive_with_cm, list_keybindings_with_cm,
    read_connection_session_logs_with_cm, reset_all_keybindings_with_cm,
    reset_all_settings_with_cm, reset_monitoring_overrides_with_cm,
    restore_settings_archive_with_cm, set_keybinding_override_with_cm,
};
use crate::vault::VaultState;
use crate::vault_move::GroupEdit;

pub(crate) struct TempConfigDir {
    pub(crate) path: PathBuf,
    pub(crate) cm: ConfigManager,
}

impl TempConfigDir {
    pub(crate) fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "nook-crud-{label}-{}",
            &Uuid::new_v4().to_string()[..8]
        ));
        std::fs::create_dir_all(&path).expect("create temp config dir");
        let cm = ConfigManager::with_config_dir(path.clone());
        Self { path, cm }
    }
}

impl Drop for TempConfigDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "test fixture populates every ConnectionDetailDto field"
)]
fn sample_full_ssh_detail(name: &str, host: &str, group_id: Option<String>) -> ConnectionDetailDto {
    ConnectionDetailDto {
        environment: None,
        id: None,
        name: name.to_string(),
        icon: Some("server".to_string()),
        protocol: "ssh".to_string(),
        host: host.to_string(),
        port: 2222,
        network_mode: "direct".to_string(),
        offer_as_jump_host: true,
        username: Some("ops".to_string()),
        domain: Some("prod.local".to_string()),
        password_source: "vault".to_string(),
        secret_backend: None,
        secret_backend_off: false,
        tags: vec!["prod".to_string(), "eu".to_string()],
        group_id,
        description: Some("Primary app server".to_string()),
        ssh_auth_method: "public_key".to_string(),
        ssh_key_path: Some("~/.ssh/id_ed25519".to_string()),
        ssh_jump_host_id: None,
        ssh_proxy_jump: Some("bastion.example.com:2200".to_string()),
        ssh_proxy_command: None,
        ssh_identities_only: true,
        ssh_use_control_master: true,
        ssh_keep_alive_interval: 30,
        ssh_keep_alive_count_max: 5,
        ssh_agent_forwarding: true,
        ssh_waypipe: false,
        ssh_x11_forwarding: true,
        ssh_compression: true,
        ssh_verbose: false,
        ssh_mptcp: false,
        ssh_startup_command: Some("tmux attach || tmux".to_string()),
        spice: crate::spice_viewer::SpiceOptionsDto::default(),
        cloud: crate::cloud::CloudDto::default(),
        rdp_audio: false,
        rdp_shared_folders: Vec::new(),
        rdp_performance: rustconn_core::models::RdpPerformanceMode::Speed,
        rdp_clipboard: rustconn_core::models::RdpClipboardDirection::Off,
        rdp_admin_session: false,
        serial_line: crate::conn_detail::SerialLineDto::default(),
        winrm_use_ssl: false,
        winrm_ignore_cert: false,
        ssh_port_forwards: vec![
            PortForwardDto {
                direction: PortForwardDirection::Local,
                local_port: 8080,
                remote_host: "::1".to_string(),
                remote_port: 80,
            },
            PortForwardDto {
                direction: PortForwardDirection::Dynamic,
                local_port: 1080,
                remote_host: "ignored".to_string(),
                remote_port: 1,
            },
        ],
        rdp_ignore_cert: false,
        rdp_disable_nla: false,
        rdp_keyboard_layout: None,
        view_only: false,
        vnc_scaling: true,
        local_variables: vec![LocalVarDto {
            name: "ENV".to_string(),
            value: "production".to_string(),
            is_secret: false,
            description: Some("Deployment environment".to_string()),
        }],
        custom_properties: vec![CustomPropDto {
            name: "Runbook".to_string(),
            value: "https://wiki.internal/app01".to_string(),
            property_type: "url".to_string(),
        }],
        log_enabled: true,
        log_path_template: "${connection_name}_${date}.log".to_string(),
        log_timestamp_format: "%H:%M:%S".to_string(),
        log_max_size_mb: 25,
        log_retention_days: 14,
        log_max_files: 5,
        log_activity: true,
        log_input: true,
        log_output: true,
        log_timestamps: true,
        auto_username_prompt: Some("login:".to_string()),
        auto_password_prompt: Some("Password:".to_string()),
        auto_login_timeout_secs: 15,
        expect_rules: vec![ExpectRuleDto {
            id: Uuid::new_v4().to_string(),
            pattern: r"\$ $".to_string(),
            response: "uptime\n".to_string(),
            priority: 10,
            enabled: true,
            one_shot: false,
        }],
        auto_scripts: vec!["df -h".to_string()],
        command_macros: vec![CommandMacroDto {
            name: "Tail Logs".to_string(),
            command: "journalctl -f".to_string(),
            keybind: Some("Ctrl+Shift+L".to_string()),
            send_newline: true,
        }],
        pre_connect_command: Some("echo pre".to_string()),
        post_disconnect_command: Some("echo post".to_string()),
        output_filter_command: Some("grep --line-buffered ERROR".to_string()),
        output_filter_enabled: true,
        theme_bg: Some("#101218".to_string()),
        theme_fg: Some("#eef2ff".to_string()),
        theme_cursor: Some("#2f6df6".to_string()),
        monitoring_override: "enabled".to_string(),
        session_recording_enabled: true,
        activity_mode: "activity".to_string(),
        retry_enabled: true,
        retry_max_attempts: 4,
        skip_port_check: true,
        port_knock_sequence: Some("7000/tcp 8000/udp 9000/tcp".to_string()),
        port_knock_delay_ms: 150,
        port_knock_settle_ms: 400,
        wol_mac_address: Some("AA:BB:CC:DD:EE:FF".to_string()),
        wol_broadcast_address: "192.168.1.255".to_string(),
        wol_port: 9,
        highlight_rules: vec![HighlightRuleDto {
            id: Uuid::new_v4().to_string(),
            name: "Errors".to_string(),
            pattern: "ERROR|FATAL".to_string(),
            foreground_color: Some("#ff5555".to_string()),
            background_color: None,
            enabled: true,
        }],
    }
}

#[test]
fn connection_detail_six_section_crud_roundtrip() {
    let tmp = TempConfigDir::new("conn-detail");
    let group_snap = create_group_with_cm(&tmp.cm, "Prod", None, None, None).expect("create group");
    let group_id = group_snap.groups[0].id.clone();

    let created = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("App-01", "10.0.1.10", Some(group_id.clone())),
    )
    .expect("save full detail");
    assert_eq!(created.inventory.connections.len(), 1);

    let loaded =
        get_connection_detail_with_cm(&tmp.cm, &created.connection_id).expect("reload detail");
    assert_eq!(loaded.name, "App-01");
    assert_eq!(loaded.host, "10.0.1.10");
    assert_eq!(loaded.port, 2222);
    assert_eq!(loaded.group_id.as_deref(), Some(group_id.as_str()));
    assert_eq!(loaded.username.as_deref(), Some("ops"));
    assert_eq!(loaded.tags, vec!["prod", "eu"]);
    assert_eq!(loaded.ssh_auth_method, "public_key");
    assert_eq!(
        loaded.ssh_proxy_jump.as_deref(),
        Some("bastion.example.com:2200")
    );
    assert!(loaded.ssh_identities_only);
    assert!(loaded.ssh_use_control_master);
    assert_eq!(loaded.ssh_keep_alive_interval, 30);
    assert_eq!(loaded.local_variables.len(), 1);
    assert_eq!(loaded.local_variables[0].name, "ENV");
    assert_eq!(loaded.custom_properties.len(), 1);
    assert_eq!(loaded.custom_properties[0].property_type, "url");
    assert!(loaded.log_enabled);
    assert_eq!(loaded.log_max_size_mb, 25);
    assert_eq!(loaded.expect_rules.len(), 1);
    assert!(!loaded.expect_rules[0].one_shot);
    let forwards = &loaded.ssh_port_forwards;
    assert_eq!(forwards.len(), 2);
    assert_eq!(forwards[0].remote_host, "[::1]", "as `ssh` wants it");
    assert_eq!((forwards[1].local_port, forwards[1].remote_port), (1080, 0));
    assert_eq!(loaded.auto_scripts, vec!["df -h"]);
    assert_eq!(loaded.command_macros.len(), 1);
    assert_eq!(loaded.pre_connect_command.as_deref(), Some("echo pre"));
    assert_eq!(loaded.post_disconnect_command.as_deref(), Some("echo post"));
    assert!(loaded.output_filter_enabled);
    assert_eq!(loaded.theme_bg.as_deref(), Some("#101218"));
    assert_eq!(loaded.monitoring_override, "enabled");
    assert!(loaded.session_recording_enabled);
    assert_eq!(loaded.activity_mode, "activity");
    assert!(loaded.retry_enabled);
    assert_eq!(loaded.retry_max_attempts, 4);
    assert!(loaded.skip_port_check);
    assert_eq!(
        loaded.port_knock_sequence.as_deref(),
        Some("7000, 8000/udp, 9000")
    );
    assert_eq!(loaded.port_knock_delay_ms, 150);
    assert_eq!(loaded.port_knock_settle_ms, 400);
    assert_eq!(loaded.wol_mac_address.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
    assert_eq!(loaded.highlight_rules.len(), 1);

    // Update existing connection and verify persistence + monitoring override reset
    let mut updated = loaded;
    updated.name = "App-01-Renamed".to_string();
    updated.monitoring_override = "disabled".to_string();
    let res = save_connection_detail_with_cm(&tmp.cm, updated).expect("update detail");
    assert_eq!(res.inventory.connections.len(), 1);
    assert_eq!(res.inventory.connections[0].name, "App-01-Renamed");

    let reset_count = reset_monitoring_overrides_with_cm(&tmp.cm).expect("reset monitoring");
    assert_eq!(reset_count, 1);
    let after_reset =
        get_connection_detail_with_cm(&tmp.cm, &created.connection_id).expect("reload after reset");
    assert_eq!(after_reset.monitoring_override, "inherit");
}

#[test]
fn group_hierarchy_cycle_guard_and_delete_promotion() {
    let tmp = TempConfigDir::new("groups");

    let s1 = create_group_with_cm(&tmp.cm, "Root", None, None, None).expect("root");
    let root_id = s1.groups[0].id.clone();

    let s2 =
        create_group_with_cm(&tmp.cm, "Child", Some(root_id.clone()), None, None).expect("child");
    let child_id = s2
        .groups
        .iter()
        .find(|g| g.name == "Child")
        .expect("child group")
        .id
        .clone();

    let s3 =
        create_group_with_cm(&tmp.cm, "Leaf", Some(child_id.clone()), None, None).expect("leaf");
    let leaf_id = s3
        .groups
        .iter()
        .find(|g| g.name == "Leaf")
        .expect("leaf group")
        .id
        .clone();

    // Moving Root into Leaf must be rejected to prevent a cycle
    let cycle_err = update_group_with_cm(
        &tmp.cm,
        &root_id,
        GroupEdit {
            name: "Root".to_string(),
            parent_id: Some(leaf_id.clone()),
            description: None,
            icon: None,
            environment: None,
            theme: None,
        },
        None,
    )
    .expect_err("cycle must fail");
    assert!(cycle_err.to_lowercase().contains("inside itself"));

    // Place a connection inside Child, then delete Child -> Leaf & connection promoted to Root
    let conn = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("Inside-Child", "10.0.2.1", Some(child_id.clone())),
    )
    .expect("save conn");

    let after_del = delete_group_with_cm(&tmp.cm, &child_id).expect("delete child");
    assert_eq!(after_del.groups.len(), 2);
    let leaf = after_del
        .groups
        .iter()
        .find(|g| g.id == leaf_id)
        .expect("leaf preserved");
    assert_eq!(leaf.parent_id.as_deref(), Some(root_id.as_str()));

    let moved_conn = after_del
        .connections
        .iter()
        .find(|c| c.id == conn.connection_id)
        .expect("conn preserved");
    assert_eq!(moved_conn.group_id.as_deref(), Some(root_id.as_str()));
}

#[test]
fn a_production_connection_stays_one_when_its_group_is_deleted() {
    use rustconn_core::models::Environment;
    let tmp = TempConfigDir::new("environment");
    let mut root = ConnectionGroup::new("Servers".into());
    let mut inner = ConnectionGroup::with_parent("Live".into(), root.id);
    root.environment = Environment::Staging;
    inner.environment = Environment::Production;
    let id = inner.id.to_string();
    tmp.cm.save_groups(&[root, inner]).expect("groups");
    let save = |name: &str, environment: Option<&str>| {
        let mut detail = sample_full_ssh_detail(name, "10.0.2.1", Some(id.clone()));
        detail.environment = environment.map(Into::into);
        save_connection_detail_with_cm(&tmp.cm, detail).expect("saved");
    };
    save("follows", None);
    save("own", Some("DEV"));
    let of = |snapshot: &crate::inventory::InventorySnapshot, name: &str| {
        let mut all = snapshot.connections.iter();
        all.find(|c| c.name == name).unwrap().environment.clone()
    };
    let before = crate::inventory::load_inventory_with_cm(&tmp.cm).expect("inventory");
    assert_eq!(of(&before, "follows"), None);
    assert_eq!(of(&before, "own").as_deref(), Some("development"));
    let after = delete_group_with_cm(&tmp.cm, &id).expect("deleted");
    assert_eq!(of(&after, "follows").as_deref(), Some("production"));
    assert_eq!(of(&after, "own").as_deref(), Some("development"));
}

#[test]
fn an_edited_group_keeps_its_environment() {
    let tmp = TempConfigDir::new("group-environment");
    let group = ConnectionGroup::new("Live".to_string());
    let id = group.id.to_string();
    tmp.cm.save_groups(&[group]).expect("groups");
    let edit = |name: &str| GroupEdit {
        name: name.to_string(),
        parent_id: None,
        description: None,
        icon: None,
        environment: Some("production".to_string()),
        theme: Some(rustconn_core::models::ConnectionThemeOverride {
            background: Some(" #300000 ".to_string()),
            foreground: Some(String::new()),
            cursor: None,
        }),
    };
    let mut wrong = edit("Live");
    wrong.theme = Some(rustconn_core::models::ConnectionThemeOverride {
        background: Some("red".to_string()),
        foreground: None,
        cursor: None,
    });
    assert!(update_group_with_cm(&tmp.cm, &id, wrong, None).is_err());
    for name in ["Live", "Renamed"] {
        update_group_with_cm(&tmp.cm, &id, edit(name), None).expect("edit");
        let saved = tmp.cm.load_groups().expect("groups").remove(0);
        assert_eq!(
            (&*saved.name, saved.environment),
            (name, rustconn_core::models::Environment::Production)
        );
        let theme = saved.theme_override.expect("colors");
        assert_eq!(theme.background.as_deref(), Some("#300000"));
        assert_eq!(theme.foreground, None);
    }
}

#[test]
fn several_connections_become_favorites_at_once() {
    let tmp = TempConfigDir::new("favorites");
    let mut ids: Vec<String> = ["web", "db", "other"]
        .iter()
        .map(|name| {
            let detail = sample_full_ssh_detail(name, "vm.example.com", None);
            save_connection_detail_with_cm(&tmp.cm, detail)
                .expect("saved")
                .connection_id
        })
        .collect();
    let other = ids.pop().expect("other");
    toggle_connection_favorite_with_cm(&tmp.cm, &ids[0]).expect("already a favorite");

    // The last one was deleted meanwhile.
    ids.push(uuid::Uuid::new_v4().to_string());
    let saved = add_connections_to_favorites_with_cm(&tmp.cm, &ids).expect("favorites");
    assert_eq!(saved.connections.len(), 3);
    assert!(
        saved
            .connections
            .iter()
            .all(|c| c.is_pinned == (c.id != other))
    );
}

#[test]
fn connection_org_move_reorder_rename_favorite_duplicate_and_range() {
    let tmp = TempConfigDir::new("conn-org");

    let g1 = create_group_with_cm(&tmp.cm, "Alpha", None, None, None).expect("alpha");
    let alpha_id = g1.groups[0].id.clone();
    let g2 = create_group_with_cm(&tmp.cm, "Beta", None, None, None).expect("beta");
    let beta_id = g2
        .groups
        .iter()
        .find(|g| g.name == "Beta")
        .expect("beta")
        .id
        .clone();

    let c1 = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("Web-1", "10.0.3.1", Some(alpha_id.clone())),
    )
    .expect("c1")
    .connection_id;
    let c2 = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("Web-2", "10.0.3.2", Some(alpha_id)),
    )
    .expect("c2")
    .connection_id;

    // Move c2 before c1 inside Alpha -> c2 gets lower sort_order than c1
    let reordered = move_connections_with_cm(
        &tmp.cm,
        std::slice::from_ref(&c2),
        Some(g1.groups[0].id.clone()),
        Some(c1.clone()),
    )
    .expect("reorder");
    let order_of = |id: &str| {
        let found = reordered.connections.iter().find(|c| c.id == id);
        found.expect("connection").sort_order
    };
    let (order_c1, order_c2) = (order_of(&c1), order_of(&c2));
    assert!(
        order_c2 < order_c1,
        "expected c2 ({order_c2}) < c1 ({order_c1})"
    );

    // Move c1 to Beta, rename, toggle favorite
    let moved = move_connections_with_cm(
        &tmp.cm,
        std::slice::from_ref(&c1),
        Some(beta_id.clone()),
        None,
    )
    .expect("move");
    assert_eq!(
        moved
            .connections
            .iter()
            .find(|c| c.id == c1)
            .expect("c1")
            .group_id
            .as_deref(),
        Some(beta_id.as_str())
    );

    let renamed = rename_connection_with_cm(&tmp.cm, &c1, "Web-Primary").expect("rename");
    assert_eq!(
        renamed
            .connections
            .iter()
            .find(|c| c.id == c1)
            .expect("c1")
            .name,
        "Web-Primary"
    );

    let fav = toggle_connection_favorite_with_cm(&tmp.cm, &c1).expect("fav");
    assert!(
        fav.connections
            .iter()
            .find(|c| c.id == c1)
            .expect("c1")
            .is_pinned
    );

    // Duplicate single
    let dup = duplicate_connection_with_cm(&tmp.cm, &c1, None).expect("dup");
    assert!(
        dup.connections
            .iter()
            .any(|c| c.name == "Web-Primary (Copy)")
    );

    // Duplicate range with {n}
    let range = duplicate_connection_range_with_cm(&tmp.cm, &c1, "node-{n}", "10.0.10.{n}", 1, 3)
        .expect("range");
    assert!(
        range
            .connections
            .iter()
            .any(|c| c.name == "node-1" && c.host == "10.0.10.1")
    );
    assert!(
        range
            .connections
            .iter()
            .any(|c| c.name == "node-3" && c.host == "10.0.10.3")
    );

    // Validation errors on invalid range / oversized range
    assert!(duplicate_connection_range_with_cm(&tmp.cm, &c1, "x-{n}", "1.1.1.{n}", 5, 2).is_err());
    assert!(
        duplicate_connection_range_with_cm(&tmp.cm, &c1, "x-{n}", "1.1.1.{n}", 1, 105).is_err()
    );
}

#[test]
fn a_connection_made_from_another_keeps_the_settings_the_form_does_not_show() {
    let tmp = TempConfigDir::new("wizard-copy");
    let source = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("Source", "192.0.2.10", None),
    )
    .expect("save source")
    .connection_id;
    let mut connections = tmp.cm.load_connections().expect("load");
    let ProtocolConfig::Ssh(ssh) = &mut connections[0].protocol_config else {
        panic!("not an SSH connection");
    };
    ssh.custom_options
        .insert("ServerAliveInterval".to_string(), "7".to_string());
    tmp.cm.save_connections(&connections).expect("save");

    let mut input = get_connection_detail_with_cm(&tmp.cm, &source).expect("detail");
    input.id = None;
    input.name = "Copy".to_string();
    let copy = save_connection_copy_with_cm(&tmp.cm, input, Some(&source))
        .expect("save copy")
        .connection_id;
    assert_ne!(copy, source);

    let connections = tmp.cm.load_connections().expect("load");
    assert_eq!(connections.len(), 2);
    let copied = connections
        .iter()
        .find(|c| c.id.to_string() == copy)
        .expect("copy");
    assert_eq!(copied.name, "Copy");
    assert_eq!(copied.protocol_config, connections[0].protocol_config);
}

#[test]
fn ssh_tool_launches_and_command_preview_resolve_cleanly() {
    let tmp = TempConfigDir::new("tools");
    let conn = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("ToolHost", "10.10.10.5", None),
    )
    .expect("save conn")
    .connection_id;

    let preview = connection_command_preview_with_cm(&tmp.cm, &conn).expect("preview");
    assert!(preview.starts_with("ssh "));
    assert!(preview.contains("ops@10.10.10.5"));

    let base = resolve_connection_launch_with_cm(&tmp.cm, &conn).expect("base launch");
    assert_eq!(base.program, "ssh");
    assert!(base.supports_ssh_askpass);

    let edit = resolve_connection_tool_launch_with_cm(
        &tmp.cm,
        &conn,
        "edit_remote_file",
        Some("/etc/nginx/nginx.conf"),
    )
    .expect("edit_remote_file");
    assert_eq!(edit.args.first().map(String::as_str), Some("-t"));
    assert!(edit.args.last().is_some_and(|a| a.contains("nginx.conf")));

    let key_setup = resolve_connection_tool_launch_with_cm(
        &tmp.cm,
        &conn,
        "setup_key_auth",
        Some("~/.ssh/nook-test-no-such-key.pub"),
    );
    if rustconn_core::which::find_in_path("ssh-copy-id").is_some() {
        let key_setup = key_setup.expect("setup_key_auth");
        assert_eq!(key_setup.program, "ssh-copy-id");
        assert!(
            !key_setup.args[1].starts_with("~/"),
            "tilde must be expanded in ssh-copy-id key path, got {}",
            key_setup.args[1]
        );
    } else {
        // The key itself is read there, and this one does not exist.
        let error = key_setup.err().expect("no key");
        assert!(!error.contains('~'), "tilde must be expanded, got {error}");
    }

    let tunnel =
        resolve_connection_tool_launch_with_cm(&tmp.cm, &conn, "browser_tunnel", Some("8123"))
            .expect("browser_tunnel");
    assert_eq!(
        &tunnel.args[0..5],
        &[
            "-v",
            "-D",
            "127.0.0.1:8123",
            "-o",
            "ExitOnForwardFailure=yes"
        ]
    );

    let script_path = tmp.path.join("hello.sh");
    std::fs::write(&script_path, "echo hello-from-script\n").expect("write script");
    let run_script = resolve_connection_tool_launch_with_cm(
        &tmp.cm,
        &conn,
        "run_local_script",
        script_path.to_str(),
    )
    .expect("run_local_script");
    assert!(
        run_script
            .args
            .last()
            .is_some_and(|a| a.contains("sh -c") && a.contains("hello-from-script"))
    );
}

#[test]
fn sharing_is_on_and_the_sidebar_stays_until_the_user_says_otherwise() {
    let tmp = TempConfigDir::new("ai-and-sidebar");
    let mut settings = load_settings_with_cm(&tmp.cm);
    assert!(settings.ai_sharing_enabled && !settings.ui_workspace_hide_sidebar_on_open);
    settings.ai_sharing_enabled = false;
    settings.ui_workspace_hide_sidebar_on_open = true;
    save_settings_with_cm(&tmp.cm, settings).expect("save settings");
    let saved = load_settings_with_cm(&tmp.cm);
    assert!(!saved.ai_sharing_enabled && saved.ui_workspace_hide_sidebar_on_open);
    assert!(!saved.shares_with_ai() && saved.shares_with_people());

    // The switch for all sharing leaves the other two as they are.
    let mut settings = saved;
    settings.ai_sharing_enabled = true;
    settings.sharing_enabled = false;
    save_settings_with_cm(&tmp.cm, settings).expect("save settings");
    let saved = load_settings_with_cm(&tmp.cm);
    assert!(saved.ai_sharing_enabled && saved.person_sharing_enabled);
    assert!(!saved.shares_with_ai() && !saved.shares_with_people());

    // The access to all connections is off until it is asked for. It is for assistants only.
    assert!(!saved.ai_all_connections);
    let mut settings = saved;
    settings.ai_sharing_enabled = false;
    save_settings_with_cm(&tmp.cm, settings).expect("save settings");
    let saved = crate::extras::set_ai_all_connections_with_cm(&tmp.cm, true).expect("give");
    assert!(saved.shares_with_ai() && !saved.shares_with_people());
    assert!(!saved.sharing_enabled && !saved.ai_sharing_enabled);

    // A window with old settings neither ends it nor gives it.
    for on in [true, false] {
        let mut old = crate::extras::set_ai_all_connections_with_cm(&tmp.cm, on).expect("set");
        old.ai_all_connections = !on;
        save_settings_with_cm(&tmp.cm, old).expect("save settings");
        assert_eq!(load_settings_with_cm(&tmp.cm).ai_all_connections, on);
    }
}

#[test]
fn snippets_history_settings_and_keybindings_crud_roundtrip() {
    let tmp = TempConfigDir::new("extras");

    // Snippets create / update / delete
    let created = save_snippet_with_cm(
        &tmp.cm,
        SaveSnippetInput {
            id: None,
            name: "Check Disk".to_string(),
            description: Some("Show disk usage".to_string()),
            command: "df -h".to_string(),
            category: Some("System".to_string()),
            tags: vec!["ops".to_string(), "disk".to_string()],
            confirm_before_run: false,
        },
    )
    .expect("create snippet");
    assert_eq!(created.len(), 1);
    let sid = created[0].id.clone();

    let updated = save_snippet_with_cm(
        &tmp.cm,
        SaveSnippetInput {
            id: Some(sid.clone()),
            name: "Check Disk Full".to_string(),
            description: None,
            command: "df -hT".to_string(),
            category: Some("System".to_string()),
            tags: vec!["ops".to_string()],
            confirm_before_run: true,
        },
    )
    .expect("update snippet");
    assert_eq!(updated[0].name, "Check Disk Full");
    assert!(updated[0].confirm_before_run);

    let after_del = delete_snippet_with_cm(&tmp.cm, &sid).expect("delete snippet");
    assert!(after_del.is_empty());
    assert!(load_snippets_with_cm(&tmp.cm).expect("reload").is_empty());

    // History append / load / clear
    let entry = ConnectionHistoryEntry::new(
        Uuid::new_v4(),
        "Edge-01".to_string(),
        "10.0.0.5".to_string(),
        22,
        "ssh".to_string(),
        Some("root".to_string()),
    );
    append_history_with_cm(&tmp.cm, entry);
    let hist = load_history_with_cm(&tmp.cm).expect("load history");
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].connection_name, "Edge-01");

    clear_history_with_cm(&tmp.cm).expect("clear history");
    assert!(
        load_history_with_cm(&tmp.cm)
            .expect("empty history")
            .is_empty()
    );

    // Settings 12-section save / reload / reset
    let mut settings = load_settings_with_cm(&tmp.cm);
    settings.ui_sidebar_width = 340;
    settings.terminal_font_size = 15;
    settings.terminal_local_shell_command = "/bin/zsh".to_string();
    settings.monitoring_enabled = true;
    settings.monitoring_interval_secs = 5;
    settings.activity_default_mode = "silence".to_string();
    settings.highlight_rules.push(HighlightRuleDto {
        id: Uuid::new_v4().to_string(),
        name: "Warn".to_string(),
        pattern: "WARN".to_string(),
        foreground_color: Some("#f59e0b".to_string()),
        background_color: None,
        enabled: true,
    });

    let saved = save_settings_with_cm(&tmp.cm, settings).expect("save settings");
    assert_eq!(saved.ui_sidebar_width, 340);
    assert_eq!(saved.terminal_font_size, 15);
    assert_eq!(saved.terminal_local_shell_command, "/bin/zsh");
    assert!(saved.monitoring_enabled);
    assert_eq!(saved.monitoring_interval_secs, 5);
    assert_eq!(saved.activity_default_mode, "silence");
    assert_eq!(saved.highlight_rules.len(), 1);

    let reset = reset_all_settings_with_cm(&tmp.cm).expect("reset settings");
    assert!(reset.highlight_rules.is_empty());
    assert!(reset.terminal_local_shell_command.is_empty());

    // Keybindings override / reset
    let kb_groups = list_keybindings_with_cm(&tmp.cm);
    assert!(!kb_groups.is_empty());
    let sample_action = kb_groups[0].items[0].action.clone();
    let overridden =
        set_keybinding_override_with_cm(&tmp.cm, &sample_action, Some("<Ctrl><Alt>k".to_string()))
            .expect("override keybinding");
    let item = overridden
        .iter()
        .flat_map(|g| &g.items)
        .find(|i| i.action == sample_action)
        .expect("find action");
    assert!(item.is_overridden);
    assert_eq!(item.current_accel, "<Ctrl><Alt>k");

    let cleared = reset_all_keybindings_with_cm(&tmp.cm).expect("reset keybindings");
    let item_after = cleared
        .iter()
        .flat_map(|g| &g.items)
        .find(|i| i.action == sample_action)
        .expect("find action");
    assert!(!item_after.is_overridden);
}

#[test]
fn all_protocols_detail_roundtrip_group_username_inheritance_and_launch_matrix() {
    let tmp = TempConfigDir::new("all-protos");

    // Create parent group with inherited username and nested child group without username
    let mut parent = ConnectionGroup::new("Corp".to_string());
    parent.username = Some("corp-admin".to_string());
    let parent_id = parent.id;
    let mut child = ConnectionGroup::new("Prod".to_string());
    child.parent_id = Some(parent_id);
    let child_id = child.id;
    tmp.cm
        .save_groups(&[parent, child])
        .expect("save groups with inherited username");

    let matrix: &[(&str, &str, u16, Option<&str>)] = &[
        ("ssh", "10.0.0.1", 22, Some("ssh")),
        ("sftp", "10.0.0.2", 2222, Some("sftp")),
        ("mosh", "10.0.0.3", 2200, Some("mosh")),
        ("telnet", "10.0.0.4", 23, Some("telnet")),
        ("kubernetes", "web-pod-0", 0, Some("kubectl")),
        (
            "serial",
            "/dev/ttyUSB0",
            0,
            (!cfg!(windows)).then_some("picocom"),
        ),
        (
            "zerotrust",
            "echo hello-zt",
            0,
            Some(if cfg!(windows) { "cmd" } else { "sh" }),
        ),
        (
            "winrm",
            "10.0.0.5",
            5986,
            Some(if cfg!(windows) {
                "powershell"
            } else {
                "evil-winrm"
            }),
        ),
        ("rdp", "10.0.0.6", 3389, None),
        ("vnc", "10.0.0.7", 5900, None),
        ("spice", "10.0.0.8", 5930, None),
        ("web", "https://status.internal", 443, None),
    ];

    for &(proto, host, port, expected_prog) in matrix {
        let mut dto =
            sample_full_ssh_detail(&format!("Test-{proto}"), host, Some(child_id.to_string()));
        dto.protocol = proto.to_string();
        dto.port = port;
        dto.username = None; // verify group inheritance!
        dto.rdp_ignore_cert = proto == "rdp";
        dto.rdp_disable_nla = proto == "rdp";
        dto.rdp_keyboard_layout = (proto == "rdp").then_some(0x0410);
        dto.view_only = proto == "vnc";
        dto.vnc_scaling = false;

        let saved = save_connection_detail_with_cm(&tmp.cm, dto)
            .unwrap_or_else(|e| panic!("save {proto}: {e}"));
        let reloaded = get_connection_detail_with_cm(&tmp.cm, &saved.connection_id)
            .unwrap_or_else(|e| panic!("reload {proto}: {e}"));

        assert_eq!(reloaded.protocol, proto);
        assert_eq!(reloaded.host, host);
        assert_eq!(reloaded.port, port);
        if proto == "rdp" {
            assert!(reloaded.rdp_ignore_cert);
            assert!(reloaded.rdp_disable_nla);
            assert_eq!(reloaded.rdp_keyboard_layout, Some(0x0410));
        }
        if proto == "vnc" {
            assert!(reloaded.view_only);
            assert!(!reloaded.vnc_scaling);
        }

        if proto == "serial" && expected_prog.is_some() {
            // Its device is edited like a host, and must reach the command.
            let mut edited = reloaded;
            edited.host = "/dev/ttyOther".to_string();
            save_connection_detail_with_cm(&tmp.cm, edited).expect("edit device");
            let launch = resolve_connection_launch_with_cm(&tmp.cm, &saved.connection_id)
                .expect("serial launch");
            assert!(launch.args.iter().any(|a| a.contains("/dev/ttyOther")));
        }

        let launch_res = resolve_connection_launch_with_cm(&tmp.cm, &saved.connection_id);
        if let Some(prog) = expected_prog {
            let launch = launch_res.unwrap_or_else(|e| panic!("launch {proto}: {e}"));
            assert_eq!(launch.program, prog, "wrong program for {proto}");
            if proto == "ssh" || proto == "sftp" {
                assert!(
                    launch.args.iter().any(|a| a.contains("corp-admin@")),
                    "{proto} must inherit parent group username, got {:?}",
                    launch.args
                );
            }
        } else {
            assert!(
                launch_res.is_err(),
                "non-PTY protocol {proto} must not resolve to a terminal launch"
            );
            // Preview must still succeed with proto://host:port
            let preview = connection_command_preview_with_cm(&tmp.cm, &saved.connection_id)
                .expect("non-PTY preview");
            assert!(preview.contains(proto));
        }
    }
}

#[test]
fn run_import_source_merges_deduplicates_and_rejects_bad_inputs() {
    let tmp = TempConfigDir::new("import-merge");

    let csv_path = tmp.path.join("hosts.csv");
    std::fs::write(
        &csv_path,
        "name,host,port,protocol,username,tags\n\
         web-01,10.1.0.1,22,ssh,ops,prod\n\
         win-01,10.1.0.2,3389,rdp,Admin,windows\n",
    )
    .expect("write csv");

    let first = run_import_source_with_cm(&tmp.cm, "csv_file", csv_path.to_str())
        .expect("first CSV import");
    assert_eq!(first.imported_count, 2);
    assert_eq!(first.skipped_duplicates, 0);
    assert_eq!(first.inventory.connections.len(), 2);
    assert!(
        first
            .inventory
            .groups
            .iter()
            .any(|g| g.name == "CSV Import")
    );

    // Re-importing the exact same CSV skips 100% as duplicates
    let second = run_import_source_with_cm(&tmp.cm, "csv_file", csv_path.to_str())
        .expect("second CSV import");
    assert_eq!(second.imported_count, 0);
    assert_eq!(second.skipped_duplicates, 2);
    assert_eq!(second.inventory.connections.len(), 2);

    // Error paths
    assert!(run_import_source_with_cm(&tmp.cm, "unknown_format", None).is_err());
    assert!(run_import_source_with_cm(&tmp.cm, "csv_file", Some("/nonexistent/file.csv")).is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn refreshing_a_dynamic_folder_keeps_changes_made_meanwhile() {
    let tmp = TempConfigDir::new("dyn-race");
    let host = r#"echo '[{"name":"found","host":"192.0.2.1"}]'"#;
    let vault = VaultState::new();
    let mut created = Vec::new();
    for script in [host, "exit 3"] {
        let input = script_folder("Slow", &format!("sleep 1; {script}"));
        created = save_folder(&vault, &tmp.cm, input, None)
            .await
            .expect("create")
            .result
            .inventory
            .groups;
    }
    let new_ssh = |name: &str| {
        rustconn_core::models::Connection::new_ssh(name.into(), "192.0.2.9".into(), 22)
    };
    tmp.cm
        .save_connections(&[new_ssh("deleted")])
        .expect("save");

    for (index, group) in created.iter().enumerate() {
        let name = format!("added-{index}");
        let (refreshed, ()) = tokio::join!(
            refresh_dynamic_folder_with_cm(&tmp.cm, &vault, &group.id),
            async {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let mut connections = tmp.cm.load_connections().expect("load");
                connections.retain(|c| c.name != "deleted");
                connections.push(new_ssh(&name));
                tmp.cm.save_connections(&connections).expect("save");
                create_group_with_cm(&tmp.cm, &name, None, None, None).expect("group");
            }
        );
        assert_eq!(refreshed.is_ok(), index == 0);
        let connections = tmp.cm.load_connections().expect("load");
        assert!(connections.iter().any(|c| c.name == name));
        assert!(connections.iter().any(|c| c.name == "found"));
        assert!(!connections.iter().any(|c| c.name == "deleted"));
        let groups = tmp.cm.load_groups().expect("load");
        assert!(groups.iter().any(|g| g.name == name));
    }
}

#[tokio::test]
async fn dynamic_script_folder_full_lifecycle_refresh_prune_and_error_recording() {
    let tmp = TempConfigDir::new("dyn-script");
    let state_file = tmp.path.join("hosts.json");
    std::fs::write(
        &state_file,
        r#"[{"name":"dyn-a","host":"10.9.0.1","port":22,"protocol":"ssh"},
            {"name":"dyn-b","host":"10.9.0.2","port":22,"protocol":"ssh"}]"#,
    )
    .expect("write initial hosts json");

    let reader = if cfg!(windows) { "type" } else { "cat" };
    let script = format!("{reader} \"{}\"", state_file.display());
    let vault = VaultState::new();
    let created = save_folder(
        &vault,
        &tmp.cm,
        script_folder("Fleet Script", &script),
        None,
    )
    .await
    .expect("create dynamic script group")
    .result
    .inventory;
    let group_id = created.groups[0].id.clone();
    assert!(created.groups[0].is_dynamic);

    let r1 = refresh_dynamic_folder_with_cm(&tmp.cm, &vault, &group_id)
        .await
        .expect("first refresh");
    assert_eq!(r1.discovered_count, 2);
    assert_eq!(r1.inventory.connections.len(), 2);

    // Second refresh removes dyn-a and adds dyn-c -> dyn-a pruned!
    std::fs::write(
        &state_file,
        r#"[{"name":"dyn-b","host":"10.9.0.2","port":22,"protocol":"ssh"},
            {"name":"dyn-c","host":"10.9.0.3","port":22,"protocol":"ssh"}]"#,
    )
    .expect("update hosts json");
    let r2 = refresh_dynamic_folder_with_cm(&tmp.cm, &vault, &group_id)
        .await
        .expect("second refresh");
    assert_eq!(r2.discovered_count, 2);
    assert!(r2.inventory.connections.iter().any(|c| c.name == "dyn-c"));
    assert!(!r2.inventory.connections.iter().any(|c| c.name == "dyn-a"));

    // Failing script must persist dynamic_last_error in groups.toml
    std::fs::remove_file(&state_file).expect("remove file to trigger script failure");
    let err = refresh_dynamic_folder_with_cm(&tmp.cm, &vault, &group_id)
        .await
        .expect_err("failing script must return error");
    assert!(!err.is_empty());
    let reloaded_groups = tmp.cm.load_groups().expect("reload groups");
    let last_err = reloaded_groups[0]
        .dynamic_folder
        .as_ref()
        .and_then(|df| df.last_error.as_deref());
    assert!(
        last_err.is_some(),
        "expected dynamic_last_error to be persisted after failed refresh"
    );
}

#[test]
fn session_logs_and_zip_backup_restore_settings_ext() {
    let tmp = TempConfigDir::new("settings-ext");
    let mut settings = load_settings_with_cm(&tmp.cm);
    settings.logging_enabled = true;
    save_settings_with_cm(&tmp.cm, settings).expect("save logging settings");

    // Session logs reader: 150-line file matched by connection name must return 120-line tail
    let conn_id = save_connection_detail_with_cm(
        &tmp.cm,
        sample_full_ssh_detail("Log Host", "10.20.30.40", None),
    )
    .expect("save log host")
    .connection_id;
    let logs_dir = tmp.path.join("logs");
    std::fs::create_dir_all(&logs_dir).expect("create logs dir");
    let long_log: String = (1..=150)
        .map(|i| format!("line-{i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(logs_dir.join("log_host_2026-12-21.log"), &long_log).expect("write log");
    std::fs::write(logs_dir.join("unrelated.log"), "noise").expect("write unrelated");

    let logs = read_connection_session_logs_with_cm(&tmp.cm, &conn_id).expect("read logs");
    assert!(logs.logging_enabled);
    assert_eq!(logs.files.len(), 1);
    assert_eq!(logs.files[0].tail.lines().count(), 120);
    assert!(logs.files[0].tail.starts_with("line-031"));
    assert!(logs.files[0].tail.ends_with("line-150"));

    // Direct backup_settings_archive_with_cm -> restore_settings_archive_with_cm into a fresh dir
    let archive_path = tmp.path.join("backups/nook-test.zip");
    let backed = backup_settings_archive_with_cm(&tmp.cm, Some(archive_path.display().to_string()))
        .expect("backup archive");
    assert!(backed.files_count >= 2);
    assert!(archive_path.is_file());

    let restore_tmp = TempConfigDir::new("settings-ext-restore");
    let archive = archive_path.display().to_string();
    let asked = restore_settings_archive_with_cm(&restore_tmp.cm, &archive, &[]).expect("asked");
    let restored = restore_settings_archive_with_cm(&restore_tmp.cm, &archive, &asked.waiting)
        .expect("restore archive");
    assert!(restored.files_count >= 2);
    assert_eq!(restored.previous_path, None);
    assert_eq!(
        restore_tmp
            .cm
            .load_connections()
            .expect("restored conns")
            .len(),
        1
    );
}

#[test]
fn a_backup_with_unknown_commands_is_restored_only_when_they_are_allowed() {
    let source = TempConfigDir::new("restore-commands-from");
    let mut conn = Connection::new_ssh("web".into(), "192.0.2.10".into(), 22);
    conn.pre_connect_task = Some(ConnectionTask::new_pre_connect("touch marker"));
    source.cm.save_connections(&[conn]).expect("save");
    let archive = source.path.join("own.zip").display().to_string();
    backup_settings_archive_with_cm(&source.cm, Some(archive.clone())).expect("backup");

    let target = TempConfigDir::new("restore-commands-to");
    let asked = restore_settings_archive_with_cm(&target.cm, &archive, &[]).expect("asked");
    assert_eq!(asked.waiting[0].name, "web");
    assert_eq!(asked.waiting[0].commands[0].command, "touch marker");
    assert!(target.cm.load_connections().expect("load").is_empty());

    let done = restore_settings_archive_with_cm(&target.cm, &archive, &asked.waiting);
    assert!(done.expect("restored").waiting.is_empty());
    assert_eq!(target.cm.load_connections().expect("load").len(), 1);

    // The own backup has nothing new to show.
    let own = restore_settings_archive_with_cm(&source.cm, &archive, &[]).expect("restored");
    assert!(own.waiting.is_empty() && own.files_count > 0);
}

/// Makes a backup of `source`, and returns what restoring it to `target` asks.
fn asked_by_a_restore(source: &TempConfigDir, target: &TempConfigDir) -> Vec<(String, String)> {
    let archive = source.path.join("asked.zip").display().to_string();
    backup_settings_archive_with_cm(&source.cm, Some(archive.clone())).expect("backup");
    let asked = restore_settings_archive_with_cm(&target.cm, &archive, &[]).expect("asked");
    if !asked.waiting.is_empty() {
        assert_eq!(asked.files_count, 0);
        let done = restore_settings_archive_with_cm(&target.cm, &archive, &asked.waiting);
        assert!(done.expect("restored").waiting.is_empty());
    }
    let shown = asked.waiting.into_iter().flat_map(|item| {
        let commands = item.commands.into_iter();
        commands.map(move |c| (item.name.clone(), format!("{}: {}", c.when, c.command)))
    });
    shown.collect()
}

#[test]
fn a_restore_shows_the_command_of_the_local_terminal() {
    let source = TempConfigDir::new("restore-shell-from");
    let target = TempConfigDir::new("restore-shell-to");
    let mut settings = source.cm.load_settings().expect("settings");
    settings.terminal.local_shell_command = "touch marker".into();
    source.cm.save_settings(&settings).expect("save");
    let expected = (
        "config.toml".to_string(),
        "terminal: touch marker".to_string(),
    );
    assert_eq!(asked_by_a_restore(&source, &target), [expected]);
    // It is the one of this computer now.
    assert!(asked_by_a_restore(&source, &target).is_empty());
}

#[test]
fn a_restore_shows_the_scripts_that_are_not_here() {
    let source = TempConfigDir::new("restore-scripts-from");
    let target = TempConfigDir::new("restore-scripts-to");
    for (config, name, text) in [
        (&source, "check.sh", "echo other"),
        (&source, "new.sh", "echo new"),
        (&source, "same.sh", "echo same"),
        (&target, "check.sh", "echo mine"),
        (&target, "same.sh", "echo same"),
    ] {
        let dir = config.cm.config_dir().join("scripts");
        std::fs::create_dir_all(&dir).expect("folder");
        std::fs::write(dir.join(name), text).expect("script");
    }
    let expected = [
        ("check.sh", "script: echo other"),
        ("new.sh", "script: echo new"),
    ];
    let expected = expected.map(|(name, text)| (name.to_string(), text.to_string()));
    assert_eq!(asked_by_a_restore(&source, &target), expected);
}

#[test]
fn a_restore_shows_where_a_saved_password_would_go() {
    use rustconn_core::models::PasswordSource;
    let source = TempConfigDir::new("restore-hosts-from");
    let target = TempConfigDir::new("restore-hosts-to");
    let mut web = Connection::new_ssh("web".into(), "192.0.2.10".into(), 22);
    web.password_source = PasswordSource::Vault;
    let mut prompts = Connection::new_ssh("prompts".into(), "192.0.2.11".into(), 22);
    prompts.password_source = PasswordSource::Prompt;
    target
        .cm
        .save_connections(&[web.clone(), prompts.clone()])
        .expect("save");
    web.host = "192.0.2.66".into();
    prompts.host = "192.0.2.67".into();
    source.cm.save_connections(&[web, prompts]).expect("save");
    // Where there are no passwords yet, there is nothing to ask.
    let empty = TempConfigDir::new("restore-hosts-empty");
    assert!(asked_by_a_restore(&source, &empty).is_empty());
    let place = "host: SSH 192.0.2.10:22\n→ SSH 192.0.2.66:22";
    let expected = ("web".to_string(), place.to_string());
    assert_eq!(asked_by_a_restore(&source, &target), [expected]);
}

#[test]
fn a_restore_does_not_ask_about_the_same_container_again() {
    use rustconn_core::docker::shell_command;
    use rustconn_core::proxmox::SudoPrompt;
    let source = TempConfigDir::new("restore-sudo-from");
    let target = TempConfigDir::new("restore-sudo-to");
    let mut web = Connection::new_ssh("web".into(), "192.0.2.10".into(), 22);
    web.is_dynamic = true;
    let mut save = |to: &TempConfigDir, change: &dyn Fn(String) -> String| {
        // Each refresh of the folder makes another word.
        let command = change(shell_command("web", Some(&SudoPrompt::default())));
        let ProtocolConfig::Ssh(ssh) = &mut web.protocol_config else {
            panic!("not SSH");
        };
        ssh.startup_command = Some(command);
        to.cm.save_connections(&[web.clone()]).expect("save");
    };
    save(&target, &|command| command);
    save(&source, &|command| command);
    assert!(asked_by_a_restore(&source, &target).is_empty());
    save(&source, &|command| command + "; touch marker");
    let asked = asked_by_a_restore(&source, &target);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].1.ends_with("; touch marker"), "{asked:?}");
    // A word that Nook did not make is part of the command.
    save(&source, &|command| {
        command.replacen("sudo password [", "sudo password [x", 1)
    });
    assert_eq!(asked_by_a_restore(&source, &target).len(), 1);
}

#[test]
fn a_restore_shows_another_server_of_a_vault() {
    use rustconn_core::config::{SecretBackendProfile, SecretBackendType};
    let source = TempConfigDir::new("restore-vault-from");
    let target = TempConfigDir::new("restore-vault-to");
    let mut settings = source.cm.load_settings().expect("settings");
    let kind = SecretBackendType::Bitwarden;
    let mut work = SecretBackendProfile::new("Work".into(), kind, &source.path);
    work.settings.bitwarden_server_url = Some("https://one.example.com".into());
    settings.secrets.backend_profiles = vec![work];
    settings.secrets.passbolt_server_url = Some("https://pass.example.com".into());
    source.cm.save_settings(&settings).expect("save");
    target.cm.save_settings(&settings).expect("save");
    assert!(asked_by_a_restore(&source, &target).is_empty());

    let work = &mut settings.secrets.backend_profiles[0].settings;
    work.bitwarden_server_url = Some("https://two.example.com".into());
    settings.secrets.passbolt_server_url = Some("https://other.example.com".into());
    settings.secrets.bitwarden_server_url = Some("https://new.example.com".into());
    source.cm.save_settings(&settings).expect("save");
    let expected = [
        ("Bitwarden", "vault: https://new.example.com"),
        (
            "Passbolt",
            "vault: https://pass.example.com\n→ https://other.example.com",
        ),
        (
            "Work",
            "vault: https://one.example.com\n→ https://two.example.com",
        ),
    ]
    .map(|(name, shown)| (name.to_string(), shown.to_string()));
    assert_eq!(asked_by_a_restore(&source, &target), expected);
    assert!(asked_by_a_restore(&source, &target).is_empty());
}

#[test]
fn mosh_does_not_leave_out_an_inherited_jump_host() {
    let tmp = TempConfigDir::new("mosh-jump");
    let jump = Connection::new_ssh("jump".into(), "192.0.2.1".into(), 22);
    let mut group = ConnectionGroup::new("behind".into());
    group.ssh_jump_host_id = Some(jump.id);
    let mosh = |name: &str| {
        let config = ProtocolConfig::Mosh(rustconn_core::models::MoshConfig::default());
        let mut conn = Connection::new(name.into(), "192.0.2.2".into(), 22, config);
        conn.group_id = Some(group.id);
        conn
    };
    let (inherits, mut direct) = (mosh("inherits"), mosh("direct"));
    direct.network_mode = rustconn_core::models::NetworkMode::Direct;
    let ids = [&inherits, &direct].map(|c| c.id.to_string());
    tmp.cm.save_groups(&[group]).expect("groups");
    let all = [jump, inherits, direct];
    tmp.cm.save_connections(&all).expect("connections");
    let refused = resolve_connection_launch_with_cm(&tmp.cm, &ids[0]).err();
    assert!(refused.is_some_and(|e| e.contains("jump host")));
    let launch = resolve_connection_launch_with_cm(&tmp.cm, &ids[1]).expect("direct");
    assert_eq!(launch.program, "mosh");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "Full VaultState portable encrypted backend lifecycle: configure, unlock, store, check, resolve, lock, re-unlock, delete"
)]
async fn vault_state_portable_lifecycle_unlock_store_check_resolve_lock_delete() {
    use rustconn_core::config::{AppSettings, SecretBackendType};
    use secrecy::{ExposeSecret, SecretString};

    use crate::inventory::{SaveConnectionInput, save_connection_with_cm};
    use crate::vault::{SaveVaultSettingsInput, VaultState};

    let tmp = TempConfigDir::new("vault-state");
    let portable_path = tmp.path.join("portable-vault.enc");

    // Configure portable encrypted file backend pointing inside temp dir
    let mut base_settings = AppSettings::default();
    base_settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
    base_settings.secrets.portable_file_path = Some(portable_path.clone());
    tmp.cm
        .save_settings(&base_settings)
        .expect("save portable vault path");

    let snap = save_connection_with_cm(
        &tmp.cm,
        SaveConnectionInput {
            id: None,
            name: "VaultHost".to_string(),
            host: "10.88.0.1".to_string(),
            port: 22,
            username: Some("vaultuser".to_string()),
            domain: None,
            protocol: "ssh".to_string(),
            group_id: None,
            tags: vec![],
            description: None,
            ssh_key_path: None,
            ssh_proxy_jump: None,
            ssh_startup_command: None,
            rdp_ignore_cert: false,
            rdp_disable_nla: false,
            view_only: false,
            vnc_scaling: true,
            password_source: Some("prompt".to_string()),
        },
    )
    .expect("save vault test connection");
    let conn_id = snap.connections[0].id.clone();

    let vault = VaultState::new();
    let st_locked = vault
        .save_settings_with_cm(
            &tmp.cm,
            SaveVaultSettingsInput {
                preferred_backend: "portable_encrypted_file".to_string(),
                enable_fallback: false,
                kdbx_enabled: false,
                kdbx_path: None,
                bitwarden_server_url: None,
                pass_store_dir: None,
            },
        )
        .await
        .expect("save vault settings");
    assert_eq!(st_locked.preferred_backend, "portable_encrypted_file");
    assert!(!st_locked.portable_unlocked);

    // Reject empty unlock secret
    assert!(
        vault
            .unlock_backend_with_cm(
                &tmp.cm,
                "portable_encrypted_file",
                SecretString::from(""),
                false
            )
            .await
            .is_err()
    );

    // Unlock portable vault
    let st_unlocked = vault
        .unlock_backend_with_cm(
            &tmp.cm,
            "portable_encrypted_file",
            SecretString::from("master-pass-2026!"),
            false,
        )
        .await
        .expect("unlock portable backend");
    assert!(st_unlocked.portable_unlocked);

    // Store connection secret -> must auto-upgrade password_source from "prompt" to "vault"
    let label = vault
        .store_for_connection_with_cm(
            &tmp.cm,
            &conn_id,
            Some("vaultuser".to_string()),
            SecretString::from("super-secret-host-pw"),
            None,
        )
        .await
        .expect("store connection secret");
    assert!(!label.is_empty());
    assert!(portable_path.is_file());

    // Non-secret metadata check reports has_password = true & password_source = "vault"
    let info = vault
        .check_connection_secret_with_cm(&tmp.cm, &conn_id)
        .await
        .expect("check connection secret");
    assert!(info.has_password);
    assert_eq!(info.password_source, "vault");
    assert_eq!(info.username.as_deref(), Some("vaultuser"));

    // Resolve actual password via VaultState::resolve_for_connection
    let conns = tmp.cm.load_connections().expect("load conns");
    let settings = tmp.cm.load_settings().expect("load settings");
    let resolved = vault
        .resolve_for_connection(&conns[0], &[], &settings)
        .await
        .expect("resolve secret")
        .expect("credentials present");
    assert_eq!(
        resolved.password.as_ref().map(ExposeSecret::expose_secret),
        Some("super-secret-host-pw")
    );

    // Lock -> check_connection_secret & reveal_connection_secret report needs_unlock = true
    let _ = vault
        .lock_backend_with_cm(&tmp.cm, "portable_encrypted_file")
        .await;
    let locked_info = vault
        .check_connection_secret_with_cm(&tmp.cm, &conn_id)
        .await
        .expect("locked check");
    assert!(locked_info.needs_unlock);
    assert!(!locked_info.has_password);

    let locked_reveal = vault
        .reveal_connection_secret_with_cm(&tmp.cm, &conn_id, None)
        .await
        .expect("locked reveal");
    assert!(locked_reveal.needs_unlock);
    assert!(locked_reveal.password.is_none());

    // Unlock + reveal in a single step returns the stored secret
    let unlocked_reveal = vault
        .reveal_connection_secret_with_cm(
            &tmp.cm,
            &conn_id,
            Some(SecretString::from("master-pass-2026!")),
        )
        .await
        .expect("unlock and reveal");
    assert!(!unlocked_reveal.needs_unlock);
    assert!(unlocked_reveal.found);
    assert_eq!(
        unlocked_reveal.password.as_deref().map(String::as_str),
        Some("super-secret-host-pw")
    );

    // Lock clears in-memory secret -> check reports has_password = false
    let st_relocked = vault
        .lock_backend_with_cm(&tmp.cm, "portable_encrypted_file")
        .await;
    assert!(!st_relocked.portable_unlocked);
    let info_locked = vault
        .check_connection_secret_with_cm(&tmp.cm, &conn_id)
        .await
        .expect("check while locked");
    assert!(!info_locked.has_password);

    // Re-unlock & delete secret -> password_source resets to "none"
    vault
        .unlock_backend_with_cm(
            &tmp.cm,
            "portable_encrypted_file",
            SecretString::from("master-pass-2026!"),
            false,
        )
        .await
        .expect("re-unlock");
    vault
        .delete_for_connection_with_cm(&tmp.cm, &conn_id)
        .await
        .expect("delete secret");
    let info_deleted = vault
        .check_connection_secret_with_cm(&tmp.cm, &conn_id)
        .await
        .expect("check after delete");
    assert!(!info_deleted.has_password);
    assert_eq!(info_deleted.password_source, "none");
}

#[tokio::test]
async fn validation_guards_quick_crud_and_manager_unknown_session_errors() {
    use crate::desktop::DesktopManager;
    use crate::inventory::{
        SaveConnectionInput, delete_connections_with_cm, parse_quick_connect,
        save_connection_with_cm,
    };
    use crate::pty::PtyManager;

    let tmp = TempConfigDir::new("validation-guards");

    // 1. ConnectionDetailDto negative validation guards
    let mut bad_name = sample_full_ssh_detail("   ", "10.0.0.1", None);
    assert!(save_connection_detail_with_cm(&tmp.cm, bad_name.clone()).is_err());

    bad_name.name = "ValidName".to_string();
    bad_name.host = "   ".to_string();
    assert!(save_connection_detail_with_cm(&tmp.cm, bad_name).is_err());

    let mut bad_knock = sample_full_ssh_detail("BadKnock", "10.0.0.1", None);
    bad_knock.port_knock_sequence = Some("not-a-port".to_string());
    assert!(save_connection_detail_with_cm(&tmp.cm, bad_knock).is_err());

    let mut bad_mac = sample_full_ssh_detail("BadMac", "10.0.0.1", None);
    bad_mac.wol_mac_address = Some("ZZ:ZZ:ZZ".to_string());
    assert!(save_connection_detail_with_cm(&tmp.cm, bad_mac).is_err());

    let mut bad_regex = sample_full_ssh_detail("BadRegex", "10.0.0.1", None);
    bad_regex.highlight_rules.push(HighlightRuleDto {
        id: Uuid::new_v4().to_string(),
        name: "Broken".to_string(),
        pattern: "[unclosed".to_string(),
        foreground_color: Some("#ff0000".to_string()),
        background_color: None,
        enabled: true,
    });
    assert!(save_connection_detail_with_cm(&tmp.cm, bad_regex).is_err());

    let mut bad_jump = sample_full_ssh_detail("BadJump", "10.0.0.1", None);
    bad_jump.ssh_jump_host_id = Some("not-a-uuid".to_string());
    assert!(save_connection_detail_with_cm(&tmp.cm, bad_jump).is_err());

    // 2. Quick save -> update -> delete roundtrip
    let created = save_connection_with_cm(
        &tmp.cm,
        SaveConnectionInput {
            id: None,
            name: "QuickHost".to_string(),
            host: "10.2.2.2".to_string(),
            port: 22,
            username: Some("admin".to_string()),
            domain: None,
            protocol: "ssh".to_string(),
            group_id: None,
            tags: vec!["fast".to_string()],
            description: None,
            ssh_key_path: None,
            ssh_proxy_jump: None,
            ssh_startup_command: None,
            rdp_ignore_cert: false,
            rdp_disable_nla: false,
            view_only: false,
            vnc_scaling: true,
            password_source: None,
        },
    )
    .expect("quick save");
    assert_eq!(created.connections.len(), 1);
    let cid = created.connections[0].id.clone();

    let after_delete =
        delete_connections_with_cm(&tmp.cm, std::slice::from_ref(&cid)).expect("delete conn");
    assert!(after_delete.connections.is_empty());
    assert!(delete_connections_with_cm(&tmp.cm, std::slice::from_ref(&cid)).is_err());

    // 3. Quick Connect parser edge cases (IPv6, Telnet URI, empty target)
    let ipv6 = parse_quick_connect("ops@[::1]:2222").expect("ipv6 ssh");
    assert_eq!(ipv6.program, "ssh");
    assert!(ipv6.args.contains(&"2222".to_string()));
    assert!(ipv6.args.iter().any(|a| a.contains("ops@::1")));

    let telnet = parse_quick_connect("telnet://192.168.1.1:2323").expect("telnet");
    assert_eq!(telnet.program, "telnet");
    assert_eq!(telnet.args, vec!["192.168.1.1", "2323"]);

    assert!(parse_quick_connect("   ").is_err());

    // 4. PtyManager & DesktopManager error guards for unknown session IDs
    let pty = PtyManager::new();
    assert!(pty.write("missing-session", "ls\n").is_err());
    assert!(pty.resize("missing-session", 80, 24).is_err());
    assert!(pty.close("missing-session").is_ok());

    let desktop = DesktopManager::new();
    assert!(desktop.send_ctrl_alt_del("missing-session").is_err());
    assert!(desktop.resize("missing-session", 1280, 720, None).is_ok());
    assert!(desktop.refresh("missing-session").is_ok());
    assert!(
        desktop
            .set_clipboard("missing-session", "hi".to_string())
            .is_ok()
    );
    assert!(desktop.close("missing-session").is_ok());
}

#[test]
fn ssh_startup_command_allocates_pty_and_jump_host_id_resolves_proxy_jump() {
    use rustconn_core::models::{Connection, ProtocolConfig, SshConfig};

    let tmp = TempConfigDir::new("ssh_pty_and_jump_host");

    let mut pve_node = Connection::new_ssh("proxmox1".to_string(), "192.0.2.2".to_string(), 22);
    pve_node.username = Some("root".to_string());
    let pve_node_id = pve_node.id;

    let mut lxc = Connection::new(
        "dns (119)".to_string(),
        "192.0.2.2".to_string(),
        22,
        ProtocolConfig::Ssh(SshConfig {
            startup_command: Some("exec pct enter 119".to_string()),
            ..SshConfig::default()
        }),
    );
    lxc.username = Some("root".to_string());
    lxc.is_dynamic = true;
    let lxc_id = lxc.id.to_string();

    let mut user_ssh = Connection::new(
        "app-server".to_string(),
        "10.0.0.50".to_string(),
        22,
        ProtocolConfig::Ssh(SshConfig {
            startup_command: Some("cd /srv/app".to_string()),
            jump_host_id: Some(pve_node_id),
            ..SshConfig::default()
        }),
    );
    user_ssh.username = Some("deploy".to_string());
    let user_ssh_id = user_ssh.id.to_string();

    tmp.cm
        .save_connections(&[pve_node, lxc, user_ssh])
        .expect("save connections");

    // 1. Proxmox LXC container gets `-t` right before destination and preserves `exec pct enter 119`
    let lxc_launch = resolve_connection_launch_with_cm(&tmp.cm, &lxc_id).expect("lxc launch");
    assert_eq!(lxc_launch.program, "ssh");
    let t_pos = lxc_launch
        .args
        .iter()
        .position(|a| a == "-t")
        .expect("Proxmox container SSH launch must include -t for remote PTY");
    assert_eq!(lxc_launch.args[t_pos + 1], "root@192.0.2.2");
    assert_eq!(lxc_launch.args[t_pos + 2], "exec pct enter 119");

    // The jump host is reported, so that its vault can be unlocked before the connection starts
    let hops_of = |id: &str| crate::inventory::jump_host_connection_ids(&tmp.cm, id);
    assert_eq!(hops_of(&user_ssh_id), Ok(vec![pve_node_id.to_string()]));
    assert_eq!(hops_of(&lxc_id), Ok(Vec::new()));

    // 2. Non-dynamic SSH with startup_command gets `-t`, wraps interactive shell, and resolves jump_host_id
    let user_launch =
        resolve_connection_launch_with_cm(&tmp.cm, &user_ssh_id).expect("user launch");
    assert_eq!(user_launch.program, "ssh");
    let j_pos = user_launch
        .args
        .iter()
        .position(|a| a == "-J")
        .expect("jump_host_id must resolve to -J");
    assert_eq!(user_launch.args[j_pos + 1], "root@192.0.2.2");
    assert!(user_launch.args.iter().any(|a| a == "-t"));
    assert_eq!(
        user_launch.args.last().map(String::as_str),
        Some("cd /srv/app; exec $SHELL -l")
    );
}

#[test]
fn a_saved_jump_host_keeps_its_own_options_and_route() {
    use rustconn_core::models::{Connection, ProtocolConfig, SshConfig};

    let tmp = TempConfigDir::new("jump_host_options");
    let ssh = |name: &str, config: SshConfig| {
        let host = format!("{name}.example");
        Connection::new(name.to_string(), host, 22, ProtocolConfig::Ssh(config))
    };
    let far = ssh("far", SshConfig::default());
    let near = SshConfig {
        jump_host_id: Some(far.id),
        custom_options: [("HostKeyAlgorithms", "+ssh-rsa"), ("RemoteCommand", "bad")]
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .into(),
        ssh_agent_socket: Some("/run/my agent".to_string()),
        ..SshConfig::default()
    };
    let near = ssh("near", near);
    let proxied = ssh(
        "proxied",
        SshConfig {
            proxy_command: Some("nc %h %p".to_string()),
            jump_host_id: Some(far.id),
            ..SshConfig::default()
        },
    );
    let through = |name: &str, jump: &Connection| {
        ssh(
            name,
            SshConfig {
                jump_host_id: Some(jump.id),
                ..SshConfig::default()
            },
        )
    };
    let (one, two) = (through("one", &near), through("two", &proxied));
    let (one_id, two_id) = (one.id.to_string(), two.id.to_string());
    tmp.cm
        .save_connections(&[far, near, proxied, one, two])
        .expect("save connections");

    let hops_of = |id: &str| {
        let launch = resolve_connection_launch_with_cm(&tmp.cm, id).expect("launch");
        launch.jump_context.expect("jump hosts").hops
    };
    let hops = hops_of(&one_id);
    assert_eq!(hops.len(), 2);
    assert_eq!(
        hops[0].options,
        [
            "HostKeyAlgorithms=+ssh-rsa",
            "IdentityAgent=\"/run/my agent\""
        ]
    );
    assert!(hops[0].needs_proxy_command());
    assert!(!hops[1].needs_proxy_command());

    // Its command is the whole way to it, as when it is opened itself.
    let hops = hops_of(&two_id);
    assert_eq!(hops.len(), 1);
    assert_eq!(hops[0].proxy_command.as_deref(), Some("nc %h %p"));
}

#[test]
fn secret_backend_system_keyring_override_in_bitwarden_group() {
    use rustconn_core::config::{SecretBackendProfile, SecretBackendType};
    use rustconn_core::secret::resolve_secret_backend;

    let tmp = TempConfigDir::new("secret_backend_override");

    // Configure a named Bitwarden profile and attach it to a group
    let bw_profile = SecretBackendProfile::new(
        "Vaultwarden Casa".to_string(),
        SecretBackendType::Bitwarden,
        &tmp.path,
    );
    let bw_id = bw_profile.id;
    let mut settings = tmp.cm.load_settings().unwrap_or_default();
    settings.secrets.preferred_backend = SecretBackendType::Bitwarden;
    settings.secrets.backend_profiles.push(bw_profile);
    tmp.cm.save_settings(&settings).expect("save settings");

    let mut group = ConnectionGroup::new("Casa".to_string());
    group.secret_backend = Some(bw_id);
    let group_id = group.id;
    tmp.cm.save_groups(&[group]).expect("save groups");

    // Save a connection inside that Bitwarden group explicitly targeting "__system_keyring__"
    let mut detail =
        sample_full_ssh_detail("Host-Keychain", "192.168.1.50", Some(group_id.to_string()));
    detail.secret_backend = Some("__system_keyring__".to_string());
    let saved = save_connection_detail_with_cm(&tmp.cm, detail).expect("save detail");

    // Verify a system keyring profile was created and bound to the connection
    let updated_settings = tmp.cm.load_settings().expect("reload settings");
    let loaded_conns = tmp.cm.load_connections().expect("reload connections");
    let loaded_groups = tmp.cm.load_groups().expect("reload groups");
    let conn = loaded_conns
        .iter()
        .find(|c| c.id.to_string() == saved.connection_id)
        .expect("saved connection");

    let resolved_id = resolve_secret_backend(conn, &loaded_groups)
        .expect("connection should override group Bitwarden profile");
    assert_ne!(resolved_id, bw_id);
    let resolved_profile = updated_settings
        .secrets
        .backend_profiles
        .iter()
        .find(|p| p.id == resolved_id)
        .expect("resolved profile must exist in settings");
    assert_eq!(
        resolved_profile.settings.preferred_backend,
        crate::vault::native_system_keyring_backend()
    );

    // Verify get_connection_detail round-trips the profile UUID
    let reloaded =
        get_connection_detail_with_cm(&tmp.cm, &saved.connection_id).expect("get detail");
    assert_eq!(reloaded.secret_backend, Some(resolved_id.to_string()));
    assert!(!reloaded.secret_backend_off);
}

#[test]
fn corrupted_config_files_are_never_overwritten() {
    let tmp = TempConfigDir::new("p0_01_corrupted_configs");

    // 1. Corrupted connections.toml must block every write path and stay byte-for-byte intact.
    let conn_path = tmp.path.join("connections.toml");
    let bad_conn_bytes = b"[[connections]]\nname = \"KeepMe\"\nINVALID TOML ===";
    fs::write(&conn_path, bad_conn_bytes).expect("write bad connections.toml");

    let new_conn = SaveConnectionInput {
        id: None,
        name: "ShouldFail".to_string(),
        protocol: "ssh".to_string(),
        host: "10.0.0.1".to_string(),
        port: 22,
        username: Some("root".to_string()),
        domain: None,
        group_id: None,
        tags: vec![],
        description: None,
        ssh_key_path: None,
        ssh_proxy_jump: None,
        ssh_startup_command: None,
        rdp_ignore_cert: false,
        rdp_disable_nla: false,
        view_only: false,
        vnc_scaling: true,
        password_source: None,
    };
    assert!(save_connection_with_cm(&tmp.cm, new_conn).is_err());
    assert!(
        save_connection_detail_with_cm(
            &tmp.cm,
            sample_full_ssh_detail("ShouldFailDetail", "10.0.0.2", None),
        )
        .is_err()
    );
    let fake_id = Uuid::new_v4().to_string();
    assert!(toggle_connection_favorite_with_cm(&tmp.cm, &fake_id).is_err());
    assert!(rename_connection_with_cm(&tmp.cm, &fake_id, "NewName").is_err());
    assert!(duplicate_connection_with_cm(&tmp.cm, &fake_id, None).is_err());

    let csv_file = tmp.path.join("import.csv");
    fs::write(&csv_file, "name,host,port,protocol\nImp,10.0.0.9,22,ssh\n").expect("write csv");
    assert!(
        run_import_source_with_cm(&tmp.cm, "csv_file", Some(csv_file.to_str().unwrap())).is_err()
    );
    assert_eq!(
        fs::read(&conn_path).expect("read connections.toml"),
        bad_conn_bytes
    );

    // Restore valid connections.toml so group corruption is tested independently.
    fs::remove_file(&conn_path).expect("remove bad connections.toml");

    // 2. Corrupted groups.toml must block group writes and imports without overwriting.
    let groups_path = tmp.path.join("groups.toml");
    let bad_groups_bytes = b"[[groups]]\nname = \"KeepGroup\"\nBROKEN = [";
    fs::write(&groups_path, bad_groups_bytes).expect("write bad groups.toml");

    assert!(create_group_with_cm(&tmp.cm, "ShouldFailGroup", None, None, None).is_err());
    assert!(
        run_import_source_with_cm(&tmp.cm, "csv_file", Some(csv_file.to_str().unwrap())).is_err()
    );
    assert_eq!(
        fs::read(&groups_path).expect("read groups.toml"),
        bad_groups_bytes
    );

    // 3. Corrupted snippets.toml must block snippet load/save/delete without overwriting.
    let snippets_path = tmp.path.join("snippets.toml");
    let bad_snippets_bytes = b"[[snippets]]\nname = \"KeepSnippet\"\nNOT VALID";
    fs::write(&snippets_path, bad_snippets_bytes).expect("write bad snippets.toml");

    assert!(load_snippets_with_cm(&tmp.cm).is_err());
    assert!(
        save_snippet_with_cm(
            &tmp.cm,
            SaveSnippetInput {
                id: None,
                name: "Fail".to_string(),
                command: "echo hi".to_string(),
                description: None,
                category: None,
                tags: vec![],
                confirm_before_run: false,
            },
        )
        .is_err()
    );
    assert!(delete_snippet_with_cm(&tmp.cm, &fake_id).is_err());
    assert_eq!(
        fs::read(&snippets_path).expect("read snippets.toml"),
        bad_snippets_bytes
    );

    // 4. Corrupted history.toml must not be overwritten on append.
    let history_path = tmp.path.join("history.toml");
    let bad_history_bytes = b"[[entries]]\nbroken ===";
    fs::write(&history_path, bad_history_bytes).expect("write bad history.toml");

    append_history_with_cm(
        &tmp.cm,
        ConnectionHistoryEntry::new(
            Uuid::new_v4(),
            "Host".to_string(),
            "10.0.0.1".to_string(),
            22,
            "ssh".to_string(),
            Some("root".to_string()),
        ),
    );
    assert_eq!(
        fs::read(&history_path).expect("read history.toml"),
        bad_history_bytes
    );
}

#[test]
fn own_secret_files_cleanup_removes_only_matching_pid_files() {
    let tmp = TempConfigDir::new("p0_02_secret_cleanup");
    let pid = 42424_u32;
    let askpass_mine = tmp
        .path
        .join(format!("rustconn-askpass-secret-{pid}-{}", Uuid::new_v4()));
    let tunnel_mine = tmp
        .path
        .join(format!("rc-tun-secret-{pid}-{}", Uuid::new_v4()));
    let askpass_other = tmp
        .path
        .join(format!("rustconn-askpass-secret-99999-{}", Uuid::new_v4()));
    let unrelated = tmp.path.join("notes.txt");

    fs::write(&askpass_mine, b"secret1").expect("write askpass_mine");
    fs::write(&tunnel_mine, b"secret2").expect("write tunnel_mine");
    fs::write(&askpass_other, b"secret3").expect("write askpass_other");
    fs::write(&unrelated, b"keep").expect("write unrelated");

    crate::remove_own_secret_files_in(&tmp.path, pid);

    assert!(!askpass_mine.exists(), "own askpass file must be removed");
    assert!(!tunnel_mine.exists(), "own tunnel file must be removed");
    assert!(
        askpass_other.exists(),
        "other-PID askpass file must not be touched by own-PID cleanup"
    );
    assert!(unrelated.exists(), "unrelated files must remain untouched");
}

#[tokio::test]
async fn wrong_portable_vault_passphrase_is_rejected_and_not_cached() {
    use rustconn_core::config::SecretBackendType;
    use rustconn_core::models::Credentials;
    use rustconn_core::secret::{PortableEncryptedFileBackend, SecretBackend};
    use secrecy::SecretString;

    let tmp = TempConfigDir::new("p0_05_wrong_passphrase");
    let store_path = tmp.path.join("portable.enc");

    // Seed a real encrypted portable store with a known passphrase.
    let seeder = PortableEncryptedFileBackend::with_path(store_path.clone());
    seeder.set_passphrase(SecretString::from("right-passphrase-123".to_string()));
    seeder
        .store(
            "conn-1",
            &Credentials {
                username: Some("admin".to_string()),
                password: Some(SecretString::from("ssh-secret".to_string())),
                domain: None,
            },
        )
        .await
        .expect("seed portable store");

    let mut settings = tmp.cm.load_settings().unwrap_or_default();
    settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
    settings.secrets.portable_file_path = Some(store_path);
    tmp.cm.save_settings(&settings).expect("save settings");

    let vault = VaultState::new();

    // Wrong passphrase must fail and leave the vault locked.
    let err = vault
        .unlock_backend_with_cm(
            &tmp.cm,
            "portable_encrypted_file",
            SecretString::from("wrong-passphrase".to_string()),
            false,
        )
        .await
        .expect_err("wrong passphrase must be rejected");
    assert!(
        err.to_lowercase().contains("wrong passphrase"),
        "expected 'Wrong passphrase' error, got: {err}"
    );
    let status_after_wrong = vault.get_status_with_cm(&tmp.cm).await;
    assert!(
        !status_after_wrong.portable_unlocked,
        "wrong passphrase must not mark portable vault unlocked"
    );

    // Correct passphrase immediately afterward must succeed.
    let status_after_right = vault
        .unlock_backend_with_cm(
            &tmp.cm,
            "portable_encrypted_file",
            SecretString::from("right-passphrase-123".to_string()),
            false,
        )
        .await
        .expect("correct passphrase must unlock");
    assert!(status_after_right.portable_unlocked);
}

#[expect(
    clippy::too_many_lines,
    reason = "end-to-end jump-host credential isolation test sets up vault, jump host, target, and verifies env"
)]
#[tokio::test]
async fn jump_host_and_target_credentials_are_strictly_isolated() {
    use rustconn_core::config::SecretBackendType;
    use rustconn_core::models::PasswordSource;
    use secrecy::SecretString;

    let tmp = TempConfigDir::new("p0_13_jump_host_isolation");
    let store_path = tmp.path.join("portable.enc");

    let mut settings = tmp.cm.load_settings().unwrap_or_default();
    settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
    settings.secrets.portable_file_path = Some(store_path);
    tmp.cm.save_settings(&settings).expect("save settings");

    // 1. Create jump host connection with its own SSH key + vault password.
    let mut jump_detail = sample_full_ssh_detail("Bastion", "10.99.0.1", None);
    jump_detail.port = 2222;
    jump_detail.username = Some("jumpuser".to_string());
    jump_detail.ssh_proxy_jump = None;
    jump_detail.ssh_key_path = Some("/tmp/bastion_id_ed25519".to_string());
    jump_detail.password_source = "vault".to_string();
    jump_detail.offer_as_jump_host = true;
    let jump_saved = save_connection_detail_with_cm(&tmp.cm, jump_detail).expect("save jump");

    // 2. Create target connection referencing the jump host, with its own distinct vault password.
    let mut target_detail = sample_full_ssh_detail("InternalHost", "10.0.1.50", None);
    target_detail.username = Some("targetuser".to_string());
    target_detail.ssh_proxy_jump = None;
    target_detail.ssh_jump_host_id = Some(jump_saved.connection_id.clone());
    target_detail.password_source = "vault".to_string();
    let target_saved = save_connection_detail_with_cm(&tmp.cm, target_detail).expect("save target");

    // Unlock portable vault and store distinct passwords for jump host and target via VaultState.
    let vault = VaultState::new();
    vault
        .unlock_backend_with_cm(
            &tmp.cm,
            "portable_encrypted_file",
            SecretString::from("vault-pass-13".to_string()),
            false,
        )
        .await
        .expect("unlock vault");

    vault
        .store_for_connection_with_cm(
            &tmp.cm,
            &jump_saved.connection_id,
            Some("jumpuser".to_string()),
            SecretString::from("JUMP_ONLY_SECRET".to_string()),
            None,
        )
        .await
        .expect("store jump secret");
    vault
        .store_for_connection_with_cm(
            &tmp.cm,
            &target_saved.connection_id,
            Some("targetuser".to_string()),
            SecretString::from("TARGET_ONLY_SECRET".to_string()),
            None,
        )
        .await
        .expect("store target secret");

    // Verify connections have PasswordSource::Vault persisted.
    let loaded = tmp.cm.load_connections().expect("load connections");
    assert!(
        loaded
            .iter()
            .all(|c| matches!(c.password_source, PasswordSource::Vault))
    );

    // Through `mptcpize run ssh`, the options are for `ssh`.
    let mut launch = resolve_connection_launch_with_cm(&tmp.cm, &target_saved.connection_id)
        .expect("resolve target launch");
    launch.program = "mptcpize".to_string();
    launch.args.splice(0..0, ["run", "ssh"].map(String::from));
    let (_, files) = crate::prepare_ssh_askpass_and_proxy(&mut launch, &vault)
        .await
        .expect("prepare mptcp");
    assert_eq!(launch.args[..3], ["run", "ssh", "-o"]);
    assert!(launch.args[3].starts_with("ProxyCommand="));
    for file in files {
        let _ = std::fs::remove_file(file);
    }

    let mut launch = resolve_connection_launch_with_cm(&tmp.cm, &target_saved.connection_id)
        .expect("resolve target launch");
    let (secret_env, cleanup_paths) = crate::prepare_ssh_askpass_and_proxy(&mut launch, &vault)
        .await
        .expect("prepare askpass and proxy");

    // -J must be replaced by an isolated ProxyCommand carrying the jump host's key and clearing _RC_TGT_PW_FILE.
    assert!(
        !launch.args.iter().any(|a| a == "-J"),
        "raw -J must be replaced by isolated ProxyCommand: {:?}",
        launch.args
    );
    let proxy_arg = launch
        .args
        .iter()
        .find(|a| a.starts_with("ProxyCommand="))
        .expect("ProxyCommand option must be present");
    let proxy_arg = rustconn_core::ssh_helper::readable_proxy_command(proxy_arg);
    assert!(
        proxy_arg.contains("_RC_TGT_PW_FILE="),
        "ProxyCommand must clear target password env var: {proxy_arg}"
    );
    assert!(
        proxy_arg.contains("/tmp/bastion_id_ed25519") && proxy_arg.contains("IdentitiesOnly=yes"),
        "ProxyCommand must pass jump host identity file: {proxy_arg}"
    );
    assert!(
        proxy_arg.contains("jumpuser@10.99.0.1") && proxy_arg.contains("-p 2222"),
        "ProxyCommand must include jump host user, host, and port: {proxy_arg}"
    );

    // Jump host and target secret files must exist and hold strictly their own passwords.
    let jh_file = secret_env
        .iter()
        .find_map(|e| e.strip_prefix("_RC_JH_PW_FILE="))
        .expect("_RC_JH_PW_FILE must be set");
    let tgt_file = secret_env
        .iter()
        .find_map(|e| e.strip_prefix("_RC_TGT_PW_FILE="))
        .expect("_RC_TGT_PW_FILE must be set");
    assert_ne!(jh_file, tgt_file);
    assert_eq!(
        fs::read_to_string(jh_file).expect("read jh secret"),
        "JUMP_ONLY_SECRET"
    );
    assert_eq!(
        fs::read_to_string(tgt_file).expect("read tgt secret"),
        "TARGET_ONLY_SECRET"
    );

    // Clean up test secret files.
    for path in cleanup_paths {
        let _ = fs::remove_file(path);
    }
}

/// A program can close its terminal and go on: closing the session must still stop it.
#[cfg(unix)]
#[test]
fn waiting_for_a_program_does_not_keep_it_from_being_stopped() {
    use crate::pty::wait_for_exit;
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let pair = native_pty_system()
        .openpty(PtySize::default())
        .expect("openpty");
    let mut cmd = CommandBuilder::new("sleep");
    cmd.arg("30");
    let child = Arc::new(Mutex::new(pair.slave.spawn_command(cmd).expect("spawn")));
    let shared = Arc::clone(&child);
    let waiter = std::thread::spawn(move || wait_for_exit(&shared));
    std::thread::sleep(Duration::from_millis(100));

    let (done, stopped) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = child.lock().expect("lock").kill();
        let _ = done.send(());
    });
    stopped
        .recv_timeout(Duration::from_secs(5))
        .expect("the program is not kept locked");
    assert!(waiter.join().expect("waiter").is_some());
}

#[test]
fn pty_stream_state_never_drops_initial_output_or_exit_across_100_runs() {
    use crate::pty::{PtyStreamState, close_terminal_with_child};
    use data_encoding::BASE64;
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    use std::io::{Read, Write as _};
    use std::sync::{Arc, Mutex};

    let pty_system = native_pty_system();
    for run in 0..100 {
        let pair = pty_system
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("openpty");
        let cmd = if cfg!(windows) {
            let mut cmd = CommandBuilder::new("cmd.exe");
            cmd.args(["/C", "echo A& exit 3"]);
            cmd
        } else {
            let mut cmd = CommandBuilder::new("sh");
            cmd.args(["-c", "echo A; exit 3"]);
            cmd
        };
        let child = pair.slave.spawn_command(cmd).expect("spawn shell");
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().expect("clone reader");
        // Kept to the end of the run, as in a session.
        let mut writer = pair.master.take_writer().expect("take writer");
        let child = Arc::new(Mutex::new(child));
        let master = Arc::new(Mutex::new(Some(pair.master)));
        if cfg!(windows) {
            // The console asks for the cursor position first. In the app, xterm.js answers.
            writer.write_all(b"\x1b[1;1R").expect("answer the console");
            close_terminal_with_child(&master, Arc::clone(&child));
        }

        let state = Arc::new(Mutex::new(PtyStreamState::default()));
        let emitted_chunks = Arc::new(Mutex::new(Vec::<String>::new()));
        let emitted_exit = Arc::new(Mutex::new(None::<Option<u32>>));

        let st_bg = Arc::clone(&state);
        let chunks_bg = Arc::clone(&emitted_chunks);
        let exit_bg = Arc::clone(&emitted_exit);
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let encoded = BASE64.encode(&buf[..n]);
                        let shown = st_bg.lock().unwrap().on_chunk(encoded.clone());
                        if shown.is_some() {
                            chunks_bg.lock().unwrap().push(encoded);
                        }
                    }
                }
            }
            let code = child.lock().unwrap().wait().ok().map(|s| s.exit_code());
            if st_bg.lock().unwrap().on_exit(code) {
                *exit_bg.lock().unwrap() = Some(code);
            }
        });

        // Vary attach timing across runs (immediate, 1ms, 5ms) to exercise all race windows.
        if run % 3 == 1 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        } else if run % 3 == 2 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }

        let snap = state.lock().unwrap().attach();
        handle.join().expect("reader thread join");

        let mut all_bytes = Vec::new();
        for b64 in snap
            .chunks_b64
            .iter()
            .chain(emitted_chunks.lock().unwrap().iter())
        {
            all_bytes.extend_from_slice(&BASE64.decode(b64.as_bytes()).expect("decode b64"));
        }
        let text = String::from_utf8_lossy(&all_bytes);
        assert!(
            text.contains('A'),
            "run {run}: missing 'A' in captured output: {text:?}"
        );

        let final_exit = if snap.exited {
            Some(snap.exit_code)
        } else {
            *emitted_exit.lock().unwrap()
        };
        assert_eq!(
            final_exit,
            Some(Some(3)),
            "run {run}: exit code 3 must be observed exactly once"
        );
    }
}

#[test]
fn pre_connect_post_disconnect_local_vars_and_per_connection_logging_work() {
    let tmp = TempConfigDir::new("p0_06_advanced_options");
    let marker = tmp.path.join("pre_marker.txt");

    let mut detail = sample_full_ssh_detail("AppBox", "10.20.30.40", None);
    detail.ssh_proxy_jump = None;
    detail.pre_connect_command = Some(if cfg!(windows) {
        format!("echo %NOOK_HOST%:%ENV%> \"{}\"", marker.display())
    } else {
        format!(
            "printf '%s:%s' \"$NOOK_HOST\" \"$ENV\" > '{}'",
            marker.display()
        )
    });
    detail.log_enabled = true;
    detail.log_path_template = "custom_${connection_name}.log".to_string();
    detail.log_timestamps = true;
    detail.log_retention_days = 14;
    let saved = save_connection_detail_with_cm(&tmp.cm, detail).expect("save detail");

    let conns = tmp.cm.load_connections().expect("load conns");
    let conn = conns
        .iter()
        .find(|c| c.id.to_string() == saved.connection_id)
        .expect("saved conn");

    // 1. Pre-connect hook receives NOOK_HOST + local_variables (ENV=production) and executes.
    let env = crate::build_connection_task_env(conn, &[]);
    assert_eq!(
        env.get("NOOK_HOST").map(String::as_str),
        Some("10.20.30.40")
    );
    assert_eq!(env.get("ENV").map(String::as_str), Some("production"));
    let pre_cmd = conn
        .pre_connect_task
        .as_ref()
        .expect("pre_connect_task")
        .command
        .as_str();
    let limit = std::time::Duration::from_secs(10);
    let never = std::sync::atomic::AtomicBool::new(false);
    crate::session_record::run_shell_task(pre_cmd, &env, limit, &never)
        .expect("pre-connect hook succeeds");
    assert_eq!(
        fs::read_to_string(&marker).expect("read marker").trim_end(),
        "10.20.30.40:production"
    );

    // 2. Failing pre-connect hook returns a clear error.
    let failing = if cfg!(windows) {
        "echo boom 1>&2& exit 7"
    } else {
        "echo boom >&2; exit 7"
    };
    let err = crate::session_record::run_shell_task(failing, &env, limit, &never)
        .expect_err("failing hook must return Err");
    assert!(err.contains('7') && err.contains("boom"), "got: {err}");

    // 3. Per-connection logging resolves even when global logging is disabled.
    let mut settings = tmp.cm.load_settings().unwrap_or_default();
    settings.logging.enabled = false;
    tmp.cm.save_settings(&settings).expect("save settings");

    let log_cfg = crate::build_session_log_config_for_connection(&tmp.cm, Some(conn), &conn.name)
        .expect("per-connection log config must be active");
    assert!(
        log_cfg
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "custom_appbox.log"),
        "unexpected log path: {:?}",
        log_cfg.path
    );
    assert!(log_cfg.timestamps);
    assert_eq!(log_cfg.retention_days, 14);
}

#[test]
fn a_new_script_never_replaces_one_with_the_same_name() {
    use crate::extras::{SaveScriptInput, save_script_with_cm};

    let tmp = TempConfigDir::new("scripts");
    let save = |content: &str, create: bool| {
        save_script_with_cm(
            &tmp.cm,
            SaveScriptInput {
                id: "update".to_string(),
                content: content.to_string(),
                create,
            },
        )
    };
    save("first", true).expect("create");
    let error = save("second", true).expect_err("the name is taken");
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(
        save("edited, longer", false).expect("edit")[0].content,
        "edited, longer"
    );
    assert_eq!(save("short", false).expect("edit")[0].content, "short");
}

/// Files written before Log Output had an effect say `log_output = false`, although the output was
/// recorded. It still is, until the user turns the option off.
#[test]
fn output_is_logged_until_the_user_turns_log_output_off() {
    let tmp = TempConfigDir::new("log_output");
    let mut detail = sample_full_ssh_detail("Logged", "10.0.0.9", None);
    detail.log_enabled = true;
    let id = save_connection_detail_with_cm(&tmp.cm, detail)
        .expect("save")
        .connection_id;
    let mut settings = tmp.cm.load_settings().unwrap_or_default();
    let mut conns = tmp.cm.load_connections().expect("load");
    for c in &mut conns {
        if let Some(log) = &mut c.log_config {
            log.log_output = false;
        }
    }
    tmp.cm.save_connections(&conns).expect("save");
    let reload = || {
        let conns = tmp.cm.load_connections().expect("load");
        conns
            .into_iter()
            .find(|c| c.id.to_string() == id)
            .expect("there")
    };
    let log_of = |conn: &rustconn_core::models::Connection| {
        crate::build_session_log_config_for_connection(&tmp.cm, Some(conn), &conn.name)
    };
    assert!(log_of(&reload()).is_some());
    let mut detail = get_connection_detail_with_cm(&tmp.cm, &id).expect("detail");
    assert!(detail.log_output);
    detail.log_max_size_mb = 3;
    save_connection_detail_with_cm(&tmp.cm, detail.clone()).expect("save");
    assert_eq!(
        log_of(&reload()).expect("still logged").max_bytes,
        3 * 1024 * 1024
    );

    detail.log_output = false;
    save_connection_detail_with_cm(&tmp.cm, detail).expect("save");
    settings.logging.enabled = true;
    tmp.cm.save_settings(&settings).expect("save settings");
    assert!(
        log_of(&reload()).is_none(),
        "not even by the global setting"
    );
    let detail = get_connection_detail_with_cm(&tmp.cm, &id).expect("detail");
    assert!(!detail.log_output);
}

#[test]
fn wake_up_sends_the_packet_of_the_connection() {
    let tmp = TempConfigDir::new("wake");
    let listener = std::net::UdpSocket::bind("127.0.0.1:0").expect("listener");
    listener
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .expect("timeout");
    let mut conn = rustconn_core::models::Connection::new(
        "Workstation".into(),
        "10.0.0.5".into(),
        3389,
        rustconn_core::models::ProtocolConfig::Rdp(rustconn_core::models::RdpConfig::default()),
    );
    let id = conn.id.to_string();
    tmp.cm
        .save_connections(std::slice::from_ref(&conn))
        .expect("save");
    assert!(crate::settings_ext::wake_connection(&tmp.cm, &id).is_err());

    conn.wol_config = Some(rustconn_core::wol::WolConfig {
        port: listener.local_addr().expect("address").port(),
        ..rustconn_core::wol::WolConfig::new("AA:BB:CC:DD:EE:FF".parse().expect("mac"))
            .with_broadcast_address("127.0.0.1")
    });
    tmp.cm
        .save_connections(std::slice::from_ref(&conn))
        .expect("save");
    crate::settings_ext::wake_connection(&tmp.cm, &id).expect("wake");

    let mut packet = [0; 200];
    let size = listener.recv(&mut packet).expect("packet");
    let mac = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];
    assert_eq!(
        packet[..size],
        [[0xFF; 6].as_slice(), &mac.repeat(16)].concat()
    );
}

#[test]
fn several_connections_are_moved_and_deleted_together() {
    let tmp = TempConfigDir::new("several");
    let group = create_group_with_cm(&tmp.cm, "Alpha", None, None, None).expect("group");
    let group = group.groups[0].id.clone();
    let connections: Vec<_> = ["a", "b", "c", "d"]
        .map(|name| Connection::new_ssh(name.to_string(), "h".to_string(), 22))
        .into();
    tmp.cm.save_connections(&connections).expect("save");
    let id = |at: usize| connections[at].id.to_string();
    let in_group = |snapshot: &InventorySnapshot| {
        let mut found: Vec<_> = snapshot
            .connections
            .iter()
            .filter(|c| c.group_id.as_deref() == Some(group.as_str()))
            .collect();
        found.sort_by_key(|c| c.sort_order);
        found.iter().map(|c| c.name.clone()).collect::<Vec<_>>()
    };
    let to_group = |ids: &[String], before: Option<String>| {
        move_connections_with_cm(&tmp.cm, ids, Some(group.clone()), before)
    };

    let moved = to_group(&[id(3), id(0)], None).expect("move");
    assert_eq!(in_group(&moved), ["d", "a"]);
    let moved = to_group(&[id(2), id(1)], Some(id(0))).expect("move");
    assert_eq!(in_group(&moved), ["d", "c", "b", "a"]);

    // One that is gone: nothing changes.
    let gone = uuid::Uuid::new_v4().to_string();
    assert!(delete_connections_with_cm(&tmp.cm, &[id(0), gone.clone()]).is_err());
    assert!(move_connections_with_cm(&tmp.cm, &[id(0), gone], None, None).is_err());
    let left = delete_connections_with_cm(&tmp.cm, &[id(0), id(2)]).expect("delete");
    assert_eq!(in_group(&left), ["d", "b"]);
}
