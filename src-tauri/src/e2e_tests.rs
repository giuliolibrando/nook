//! Automated unit & Docker end-to-end verification tests for Nook backend features.
//!
//! Offline tests run by default with `cargo test -p nook-app`.
//! Live Docker tests (`#[ignore]`) verify real SSH, `SSH_ASKPASS` password auth,
//! SFTP CRUD, and Remote Host Monitoring against a running Linux OpenSSH container
//! on `127.0.0.1:22222`.

#![allow(
    clippy::unwrap_used,
    reason = "unit and integration tests unwrap expected values directly"
)]

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use rustconn_core::config::ConfigManager;
use rustconn_core::dynamic_folder::{self, plan_dynamic_refresh};
use rustconn_core::export::NativeExport;
use rustconn_core::models::{
    Connection, ConnectionGroup, DynamicFolderConfig, ProtocolConfig, ProxmoxSource, SshConfig,
};
use rustconn_core::monitoring::{
    ExecTarget, MetricsEvent, MonitoringSettings, SshExecSession, start_collector,
};
use rustconn_core::protocol::{
    KubernetesProtocol, MoshProtocol, Protocol, SerialProtocol, SshProtocol, TelnetProtocol,
};
use rustconn_core::proxmox;
use rustconn_core::ssh_askpass::{self, AskpassSlot};
use rustconn_core::vnc_client::{VncClient, VncClientCommand, VncClientConfig, VncClientEvent};
use secrecy::SecretString;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::process::Command;

use crate::conn_detail::test_host_port;
use crate::importers::{execute_importer, list_import_sources};
use crate::inventory::{expand_leading_tilde, parse_quick_connect, parse_quick_connect_as};
use crate::settings_ext::{detect_clients_and_tools, list_terminal_themes};
use crate::sftp_browser::{
    delete_local, list_local_dir, mkdir_local, parse_sftp_ls_output, quote_sftp_arg, rename_local,
};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn quick_connect_parsing_and_askpass_flag() {
    let basic = parse_quick_connect("admin@192.168.1.50:2222").unwrap();
    assert_eq!(basic.program, "ssh");
    assert_eq!(basic.args, vec!["-p", "2222", "admin@192.168.1.50"]);
    assert!(basic.supports_ssh_askpass);

    let domain_user = parse_quick_connect("me@corp.example@mybox:2222").unwrap();
    assert_eq!(domain_user.args, ["-p", "2222", "me@corp.example@mybox"]);

    let default_port = parse_quick_connect("mybox.local").unwrap();
    assert_eq!(default_port.args, vec!["mybox.local"]);
    assert!(default_port.supports_ssh_askpass);

    let ipv6 = parse_quick_connect("root@[::1]:2200").unwrap();
    assert_eq!(ipv6.args, vec!["-p", "2200", "root@::1"]);

    let without_port = parse_quick_connect("root@2001:db8::1").unwrap();
    assert_eq!(without_port.args, vec!["root@2001:db8::1"]);

    let telnet = |target| parse_quick_connect_as(target, Some("telnet")).unwrap().args;
    assert_eq!(telnet("[2001:db8::1]:2323"), vec!["2001:db8::1", "2323"]);
    assert_eq!(telnet("switch"), vec!["switch", "23"]);
    assert_eq!(telnet("switch:22"), vec!["switch", "22"]);
    let mosh = parse_quick_connect_as("root@srv:2222", Some("mosh")).unwrap();
    assert_eq!(mosh.args, vec!["--ssh", "ssh -p 2222", "root@srv"]);

    assert!(parse_quick_connect("   ").is_err());
    assert!(parse_quick_connect("[::1").is_err());
}

#[test]
fn protocol_builders_produce_valid_commands() {
    let mut ssh_conn = Connection::new_ssh("SSH Box".to_string(), "10.0.0.5".to_string(), 2222);
    ssh_conn.username = Some("ops".to_string());
    let ssh_cmd = SshProtocol::new().build_command(&ssh_conn).unwrap();
    assert_eq!(ssh_cmd[0], "ssh");
    assert!(ssh_cmd.iter().any(|a| a == "2222"));

    let mosh_cfg = rustconn_core::models::MoshConfig {
        ssh_port: Some(2222),
        ..Default::default()
    };
    let mut mosh_conn = Connection::new(
        "Mosh Box".to_string(),
        "10.0.0.6".to_string(),
        2222,
        ProtocolConfig::Mosh(mosh_cfg),
    );
    mosh_conn.username = Some("ops".to_string());
    let mosh_cmd = MoshProtocol::new().build_command(&mosh_conn).unwrap();
    assert_eq!(mosh_cmd[0], "mosh");
    assert!(
        mosh_cmd
            .windows(2)
            .any(|w| w[0] == "--ssh" && w[1] == "ssh -p 2222")
    );

    let telnet_conn = Connection::new(
        "Switch".to_string(),
        "10.0.0.7".to_string(),
        2323,
        ProtocolConfig::Telnet(rustconn_core::models::TelnetConfig::default()),
    );
    let telnet_cmd = TelnetProtocol::new().build_command(&telnet_conn).unwrap();
    assert_eq!(telnet_cmd[0], "telnet");
    assert!(telnet_cmd.iter().any(|a| a == "2323"));

    let k8s_cfg = rustconn_core::models::KubernetesConfig {
        pod: Some("web-0".to_string()),
        ..Default::default()
    };
    let k8s_conn = Connection::new(
        "Cluster".to_string(),
        "web-0".to_string(),
        6443,
        ProtocolConfig::Kubernetes(k8s_cfg),
    );
    let k8s_cmd = KubernetesProtocol::new().build_command(&k8s_conn).unwrap();
    assert_eq!(k8s_cmd[0], "kubectl");
    assert!(k8s_cmd.iter().any(|a| a == "web-0"));

    let serial_cfg = rustconn_core::models::SerialConfig {
        device: "/dev/ttyUSB0".to_string(),
        ..Default::default()
    };
    let serial_conn = Connection::new(
        "Console".to_string(),
        "/dev/ttyUSB0".to_string(),
        0,
        ProtocolConfig::Serial(serial_cfg),
    );
    assert!(SerialProtocol::new().build_command(&serial_conn).is_some());
}

#[tokio::test]
#[ignore = "requires loopback TCP access (run with --ignored outside sandbox)"]
async fn tcp_reachability_detects_open_and_closed_ports() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let open_port = listener.local_addr().unwrap().port();

    let ok_res = test_host_port("127.0.0.1", open_port).await.unwrap();
    assert!(ok_res.online, "bound listener must be reachable");
    assert!(ok_res.latency_ms < 5_000);

    drop(listener);
    let closed_res = test_host_port("127.0.0.1", open_port).await.unwrap();
    assert!(!closed_res.online, "closed port must report offline");
}

#[test]
fn import_sources_and_file_importers_work() {
    let sources = list_import_sources();
    assert_eq!(sources.len(), 18);
    assert!(
        sources
            .iter()
            .any(|s| s.id == "rustconn_native" && s.available)
    );
    assert!(sources.iter().any(|s| s.id == "csv_file" && s.available));
    assert!(
        sources
            .iter()
            .any(|s| s.id == "ssh_config_file" && s.available)
    );

    let dir = unique_temp_dir("nook-import-test");

    // 1. CSV import
    let csv_path = dir.join("hosts.csv");
    std::fs::write(
        &csv_path,
        "name,host,port,protocol,username\nWeb01,10.1.0.10,22,ssh,deploy\nWin01,10.1.0.20,3389,rdp,Administrator\n",
    )
    .unwrap();
    let csv_conns = execute_importer("csv_file", Some(&csv_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(csv_conns.len(), 2);

    // 2. SSH config import
    let ssh_cfg_path = dir.join("ssh_config");
    std::fs::write(
        &ssh_cfg_path,
        "Host prod-app\n  HostName 10.2.0.15\n  User ubuntu\n  Port 2202\n",
    )
    .unwrap();
    let ssh_conns = execute_importer("ssh_config_file", Some(&ssh_cfg_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(ssh_conns.len(), 1);
    assert_eq!(ssh_conns[0].host, "10.2.0.15");
    assert_eq!(ssh_conns[0].port, 2202);

    // 3. RDP file import
    let rdp_path = dir.join("office.rdp");
    std::fs::write(
        &rdp_path,
        "full address:s:10.3.0.40:3390\nusername:s:alice\n",
    )
    .unwrap();
    let rdp_conns = execute_importer("rdp_file", Some(&rdp_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(rdp_conns.len(), 1);
    assert_eq!(rdp_conns[0].host, "10.3.0.40");
    assert_eq!(rdp_conns[0].port, 3390);

    // 4. RustConn Native (.rcn) export + re-import round-trip
    let rcn_path = dir.join("export.rcn");
    let mut native = NativeExport::new();
    let grp = ConnectionGroup::new("Lab".to_string());
    let mut conn = Connection::new_ssh("Node1".to_string(), "10.4.0.1".to_string(), 22);
    conn.group_id = Some(grp.id);
    native.groups.push(grp);
    native.connections.push(conn);
    native.to_file(&rcn_path).unwrap();
    let rcn = execute_importer("rustconn_native", Some(&rcn_path))
        .unwrap()
        .result;
    let rcn_conns = rcn.connections;
    assert_eq!(rcn.groups.len(), 1);
    assert_eq!(rcn_conns.len(), 1);
    assert_eq!(rcn_conns[0].name, "Node1");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn backup_and_restore_archive_roundtrip_isolated() {
    let dir = unique_temp_dir("nook-backup-test");
    let cfg_dir = dir.join("config");
    let archive_path = dir.join("backup.zip");

    let cm = ConfigManager::with_config_dir(cfg_dir);
    let grp = ConnectionGroup::new("Servers".to_string());
    let mut conn = Connection::new(
        "App Server".to_string(),
        "10.9.9.1".to_string(),
        22,
        ProtocolConfig::Ssh(SshConfig::default()),
    );
    conn.group_id = Some(grp.id);
    cm.save_groups(&[grp]).unwrap();
    cm.save_connections(&[conn]).unwrap();

    let count = cm.backup_to_archive(&archive_path).unwrap();
    assert!(
        count >= 2,
        "expected groups + connections in backup archive"
    );
    assert!(archive_path.is_file());

    // Restore into a completely empty config directory and verify contents.
    let restored_dir = dir.join("restored");
    let cm_restored = ConfigManager::with_config_dir(restored_dir);
    let restored_files = cm_restored.restore_from_archive(&archive_path).unwrap();
    assert!(restored_files.files >= 2);
    let loaded_conns = cm_restored.load_connections().unwrap();
    let loaded_groups = cm_restored.load_groups().unwrap();
    assert_eq!(loaded_conns.len(), 1);
    assert_eq!(loaded_conns[0].name, "App Server");
    assert_eq!(loaded_groups.len(), 1);
    assert_eq!(loaded_groups[0].name, "Servers");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn local_sftp_crud_and_tilde_expansion() {
    let dir = unique_temp_dir("nook-local-sftp");
    let sub = dir.join("alpha");
    mkdir_local(&sub.display().to_string()).unwrap();

    let listing = list_local_dir(Some(dir.display().to_string())).unwrap();
    assert!(
        listing
            .entries
            .iter()
            .any(|e| e.name == "alpha" && e.is_dir)
    );

    let renamed = dir.join("beta");
    rename_local(
        &sub.display().to_string(),
        &renamed.display().to_string(),
        false,
    )
    .unwrap();
    assert!(renamed.is_dir());

    delete_local(&renamed.display().to_string()).unwrap();
    assert!(!renamed.exists());

    let expanded = expand_leading_tilde("~/.ssh/id_ed25519");
    if let Some(home) = dirs::home_dir() {
        assert_eq!(expanded, home.join(".ssh/id_ed25519"));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clients_detection_and_themes_are_populated() {
    let clients = detect_clients_and_tools();
    assert!(!clients.core_clients.is_empty());
    assert!(clients.core_clients.iter().any(|c| c.id == "ssh"));

    let themes = list_terminal_themes();
    assert!(themes.iter().any(|t| t == "Follow System"));
    assert!(themes.len() >= 3);
}

#[tokio::test]
async fn dynamic_script_folder_executes_and_plans_hosts() {
    let tmp = unique_temp_dir("nook-dyn-json");
    let json_file = tmp.join("hosts.json");
    std::fs::write(
        &json_file,
        r#"[{"name":"app-01","host":"10.20.0.11","port":22,"protocol":"ssh","username":"deploy","group":"prod"},{"name":"db-01","host":"10.20.0.12","port":22,"protocol":"ssh","username":"postgres","group":"prod"}]"#,
    )
    .unwrap();
    #[cfg(unix)]
    let script = format!("cat '{}'", json_file.display());
    #[cfg(windows)]
    let script = format!("type \"{}\"", json_file.display());
    let cfg = DynamicFolderConfig {
        script,
        working_directory: None,
        refresh_interval_secs: None,
        timeout_secs: 10,
        last_refreshed_at: None,
        last_error: None,
        proxmox: None,
        docker: None,
        kubernetes: None,
        mesh: None,
        standalone_connections: Vec::new(),
        applied_variables: Vec::new(),
        applied_devices: std::collections::BTreeMap::new(),
    };

    let result = dynamic_folder::execute(&cfg, &proxmox::SshLogin::default())
        .await
        .unwrap();
    assert_eq!(result.entries.len(), 2);

    let base_id = uuid::Uuid::new_v4();
    let plan = plan_dynamic_refresh(base_id, &result.entries);
    assert_eq!(plan.connections.len(), 2);
    assert_eq!(plan.subgroups.len(), 1);
    assert_eq!(plan.subgroups[0].name, "prod");
    let _ = std::fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// Live Docker E2E Tests (run with `-- --ignored --nocapture`)
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
async fn live_docker_tcp_online_check() {
    let res = test_host_port("127.0.0.1", 22222).await.unwrap();
    assert!(
        res.online,
        "Docker SSH container must be reachable: {res:?}"
    );
}

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
async fn live_docker_ssh_key_and_askpass_password_auth() {
    // 1. Key-based auth using our generated Ed25519 key
    let key_out = Command::new("ssh")
        .args([
            "-i",
            "/tmp/nook_e2e_key",
            "-p",
            "22222",
            "-o",
            "StrictHostKeyChecking=no",
            "-o",
            "UserKnownHostsFile=/dev/null",
            "-o",
            "IdentitiesOnly=yes",
            "testuser@127.0.0.1",
            "echo NOOK_KEY_OK && uname -s",
        ])
        .output()
        .await
        .unwrap();
    let stdout = String::from_utf8_lossy(&key_out.stdout);
    let stderr = String::from_utf8_lossy(&key_out.stderr);
    assert!(
        key_out.status.success() && stdout.contains("NOOK_KEY_OK"),
        "SSH key auth failed: stdout={stdout} stderr={stderr}"
    );

    // 2. Password-only auth via rustconn_core::ssh_askpass (identical to Nook Quick Connect & Vault)
    let secret = SecretString::from("NookTestPass2026".to_string());
    let script = ssh_askpass::helper_script(AskpassSlot::Target).unwrap();
    let (secret_env, cleanup_paths) = ssh_askpass::child_env(&[], Some((&secret, &script)));

    let mut cmd = Command::new("ssh");
    cmd.args([
        "-p",
        "22222",
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "UserKnownHostsFile=/dev/null",
        "-o",
        "PubkeyAuthentication=no",
        "-o",
        "PreferredAuthentications=password",
        "testuser@127.0.0.1",
        "echo NOOK_ASKPASS_OK",
    ]);
    for entry in &secret_env {
        if let Some((k, v)) = entry.split_once('=') {
            cmd.env(k, v);
        }
    }
    let pw_out = cmd.output().await.unwrap();
    for path in &cleanup_paths {
        let _ = std::fs::remove_file(path);
    }
    let pw_stdout = String::from_utf8_lossy(&pw_out.stdout);
    let pw_stderr = String::from_utf8_lossy(&pw_out.stderr);
    assert!(
        pw_out.status.success() && pw_stdout.contains("NOOK_ASKPASS_OK"),
        "SSH_ASKPASS password auth failed: stdout={pw_stdout} stderr={pw_stderr}"
    );
}

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
async fn live_docker_sftp_crud_with_askpass() {
    let local_dir = unique_temp_dir("nook-docker-sftp");
    let upload_src = local_dir.join("hello.txt");
    std::fs::write(&upload_src, "nook-sftp-payload-42\n").unwrap();
    let download_dest = local_dir.join("hello-back.txt");

    let secret = SecretString::from("NookTestPass2026".to_string());
    let script = ssh_askpass::helper_script(AskpassSlot::Target).unwrap();
    let (secret_env, cleanup_paths) = ssh_askpass::child_env(&[], Some((&secret, &script)));

    let batch = format!(
        "mkdir nook_e2e_dir\nput {} nook_e2e_dir/hello.txt\nrename nook_e2e_dir/hello.txt nook_e2e_dir/renamed.txt\ncd nook_e2e_dir\npwd\nls -la\ncd ..\nget nook_e2e_dir/renamed.txt {}\nrm nook_e2e_dir/renamed.txt\nrmdir nook_e2e_dir\n",
        quote_sftp_arg(&upload_src.display().to_string()).unwrap(),
        quote_sftp_arg(&download_dest.display().to_string()).unwrap(),
    );

    let mut cmd = Command::new("sftp");
    cmd.args([
        "-o",
        "BatchMode=no",
        "-o",
        "StrictHostKeyChecking=no",
        "-o",
        "UserKnownHostsFile=/dev/null",
        "-o",
        "PubkeyAuthentication=no",
        "-o",
        "PreferredAuthentications=password",
        "-P",
        "22222",
        "-b",
        "-",
        "testuser@127.0.0.1",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    for entry in &secret_env {
        if let Some((k, v)) = entry.split_once('=') {
            cmd.env(k, v);
        }
    }

    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(batch.as_bytes())
        .await
        .unwrap();
    let output = child.wait_with_output().await.unwrap();
    for path in &cleanup_paths {
        let _ = std::fs::remove_file(path);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "SFTP batch CRUD failed: stdout={stdout} stderr={stderr}"
    );

    let parsed = parse_sftp_ls_output(&stdout, "/config/nook_e2e_dir");
    assert!(
        parsed.iter().any(|e| e.name == "renamed.txt"),
        "Expected renamed.txt in parsed SFTP listing, got: {parsed:?}"
    );

    let downloaded = std::fs::read_to_string(&download_dest).unwrap();
    assert_eq!(downloaded, "nook-sftp-payload-42\n");
    let _ = std::fs::remove_dir_all(&local_dir);
}

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
async fn live_docker_remote_host_monitoring_collects_metrics() {
    // Monitoring uses `StrictHostKeyChecking=yes` so it only talks to hosts the
    // user already accepted in an interactive terminal. Seed the Docker host key
    // into known_hosts for this test and clean it up immediately afterwards.
    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22222"])
        .output()
        .await;
    let seed = Command::new("ssh")
        .args([
            "-i",
            "/tmp/nook_e2e_key",
            "-p",
            "22222",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "IdentitiesOnly=yes",
            "testuser@127.0.0.1",
            "true",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        seed.status.success(),
        "Failed to accept Docker host key: {}",
        String::from_utf8_lossy(&seed.stderr)
    );

    let settings = MonitoringSettings {
        enabled: true,
        interval_secs: 1,
        ..MonitoringSettings::default()
    };

    let target = ExecTarget {
        host: "127.0.0.1".to_string(),
        port: 22222,
        username: Some("testuser".to_string()),
        identity_file: Some("/tmp/nook_e2e_key".to_string()),
        jump_host: None,
        agent_socket: None,
    };
    let ssh = SshExecSession::new(target, None, None);
    let exec_ssh = ssh.clone();
    let exec = move |command| {
        let ssh = exec_ssh.clone();
        async move { ssh.exec(command).await }
    };

    let (handle, mut rx) = start_collector(settings, exec);
    let mut got_sysinfo = false;
    let mut got_update = false;
    let mut errors = Vec::new();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(18);
    while tokio::time::Instant::now() < deadline && !(got_sysinfo && got_update) {
        match tokio::time::timeout(Duration::from_secs(12), rx.recv()).await {
            Ok(Some(MetricsEvent::SystemInfoReady(info))) => {
                assert!(!info.hostname.is_empty());
                assert!(info.cpu_cores >= 1);
                got_sysinfo = true;
            }
            Ok(Some(MetricsEvent::Update(m))) => {
                assert!(m.memory.total_kib > 0);
                got_update = true;
            }
            Ok(Some(MetricsEvent::ParseError(err))) => {
                errors.push(err);
            }
            Ok(Some(MetricsEvent::Stopped) | None) | Err(_) => break,
        }
    }
    handle.stop().await;
    ssh.close().await;

    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22222"])
        .output()
        .await;

    assert!(
        got_sysinfo && got_update,
        "Monitoring did not yield both sysinfo ({got_sysinfo}) and metrics update ({got_update}); errors={errors:?}"
    );
}

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-pve on 127.0.0.1:22223"]
async fn live_docker_proxmox_ve_dynamic_discovery() {
    // Seed fakepve host key into known_hosts for SSH discovery, clean up afterwards.
    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22223"])
        .output()
        .await;
    let seed = Command::new("ssh")
        .args([
            "-i",
            "/tmp/nook_e2e_pve_key",
            "-p",
            "22223",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "IdentitiesOnly=yes",
            "root@127.0.0.1",
            "true",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        seed.status.success(),
        "Failed to accept fakepve host key: {}",
        String::from_utf8_lossy(&seed.stderr)
    );

    let source = ProxmoxSource {
        host: "127.0.0.1".to_string(),
        port: 22223,
        username: Some("root".to_string()),
        ssh_through_host: true,
        serial_fallback: true,
        session: None,
    };
    let cfg = DynamicFolderConfig {
        script: String::new(),
        working_directory: None,
        refresh_interval_secs: None,
        timeout_secs: 20,
        last_refreshed_at: None,
        last_error: None,
        proxmox: Some(source),
        docker: None,
        kubernetes: None,
        mesh: None,
        standalone_connections: Vec::new(),
        applied_variables: Vec::new(),
        applied_devices: std::collections::BTreeMap::new(),
    };
    let login = proxmox::SshLogin {
        identity_file: Some("/tmp/nook_e2e_pve_key".to_string()),
        ..proxmox::SshLogin::default()
    };

    let result = dynamic_folder::execute(&cfg, &login).await;

    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22223"])
        .output()
        .await;

    let res = result.expect("Proxmox VE discovery should succeed against fakepve");
    assert!(
        !res.entries.is_empty(),
        "Expected fakepve to yield at least one node/VM/LXC entry"
    );

    let base_id = uuid::Uuid::new_v4();
    let plan = plan_dynamic_refresh(base_id, &res.entries);
    assert!(
        !plan.connections.is_empty(),
        "Expected planned Proxmox connections"
    );
}

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-vnc on 127.0.0.1:5999"]
async fn live_docker_vnc_embedded_client_connects_and_receives_frames() {
    let mut cfg = VncClientConfig::new("127.0.0.1".to_string()).with_port(5999);
    cfg.password = Some(SecretString::from("nookvnc".to_string()));

    let mut client = VncClient::new(cfg);
    client.connect().expect("VncClient::connect should start");

    let cmd_tx = client
        .command_sender()
        .expect("VncClient must expose command sender");
    let rx = client
        .event_receiver()
        .expect("VncClient must expose event receiver");

    let mut connected = false;
    let mut resolution = (0u32, 0u32);
    let mut frames_received = 0usize;
    let mut last_err: Option<String> = None;

    let deadline = std::time::Instant::now() + Duration::from_secs(12);
    while std::time::Instant::now() < deadline && !(connected && frames_received > 0) {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(VncClientEvent::Connected) => {
                connected = true;
                let _ = cmd_tx.try_send(VncClientCommand::RefreshScreen);
            }
            Ok(VncClientEvent::ResolutionChanged { width, height }) => {
                resolution = (width, height);
            }
            Ok(VncClientEvent::FrameUpdate { rect, data }) => {
                assert!(rect.width > 0 && rect.height > 0);
                assert!(data.len() >= usize::from(rect.width) * usize::from(rect.height) * 4);
                frames_received += 1;
            }
            Ok(VncClientEvent::Error(msg)) => {
                last_err = Some(msg);
                break;
            }
            Ok(VncClientEvent::Disconnected) => break,
            Ok(_) | Err(_) => {}
        }
    }

    // Exercise real pointer, keyboard, and clipboard commands before disconnect.
    let _ = cmd_tx.try_send(VncClientCommand::PointerEvent {
        x: 100,
        y: 100,
        buttons: 0,
    });
    let _ = cmd_tx.try_send(VncClientCommand::ClipboardText("nook-vnc-ok".to_string()));
    let _ = cmd_tx.try_send(VncClientCommand::Disconnect);
    client.disconnect();

    assert!(
        connected && frames_received > 0,
        "VNC embedded client failed: connected={connected}, resolution={resolution:?}, frames={frames_received}, err={last_err:?}"
    );
    assert_eq!(resolution, (640, 480));
}
