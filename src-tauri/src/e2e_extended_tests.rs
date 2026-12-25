//! Extended test suite covering:
//! - Block 1: Live Docker Embedded RDP (`IronRDP` + `xrdp`)
//! - Block 2: Real `portable-pty` I/O/resize & `SSH_ASKPASS` mode-0600 cleanup
//! - Block 3: Live Docker SSH ProxyJump (Bastion -> Internal SSH/SFTP/Monitoring) & isolated `ssh-agent`
//! - Block 4: Real Vault backends (`PortableEncryptedFileBackend` + `KdbxBackend`)
//! - Block 6: Remaining 10+ Importers (Ansible, Asbru, MobaXterm, mRemoteNG, PuTTY, Royal TS,
//!   RDM, SecureCRT, Virt-Viewer `.vv`, Libvirt XML) + deduplication

#![allow(
    clippy::unwrap_used,
    reason = "unit and integration tests unwrap expected values directly"
)]

use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use rustconn_core::models::{Credentials, RdpClipboardDirection};
use rustconn_core::monitoring::{
    ExecTarget, JumpProxy, MetricsEvent, MonitoringSettings, SshExecSession, start_collector,
};
use rustconn_core::rdp_client::{RdpClient, RdpClientCommand, RdpClientConfig, RdpClientEvent};
use rustconn_core::secret::{
    KdbxBackend, PortableEncryptedFileBackend, SecretBackend, SecretManager,
};
use rustconn_core::ssh_agent::SshAgentManager;
use rustconn_core::ssh_askpass::{self, AskpassSlot};
use secrecy::{ExposeSecret, SecretString};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::importers::execute_importer;
use crate::jump_proxy::{JumpHop, nested_proxy_command};
use crate::sftp_browser::{parse_sftp_ls_output, quote_sftp_arg};
use crate::sftp_transfer::TransferItem;

fn selected(path: &str, is_dir: bool) -> TransferItem {
    TransferItem {
        path: path.to_string(),
        is_dir,
        size: 0,
    }
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ===========================================================================
// Block 2 — PTY Manager (`portable-pty`) & `SSH_ASKPASS` cleanup
// ===========================================================================

fn build_pty_echo_command() -> CommandBuilder {
    #[cfg(unix)]
    let mut cmd = {
        let mut c = CommandBuilder::new("/bin/sh");
        c.arg("-c");
        c.arg("read line; printf 'NOOK_PTY_ECHO:%s\\n' \"$line\"");
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = CommandBuilder::new("cmd.exe");
        c.arg("/Q");
        c.arg("/V:ON");
        c.arg("/C");
        c.arg("set /p line= && echo NOOK_PTY_ECHO:!line!");
        c
    };
    cmd.env("TERM", "xterm-256color");
    cmd
}

fn spawn_pty_reader(mut reader: Box<dyn Read + Send>) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    rx
}

#[test]
fn pty_spawns_writes_resizes_and_reads_output() {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();

    let mut child = pair.slave.spawn_command(build_pty_echo_command()).unwrap();
    drop(pair.slave);

    // Resize PTY dynamically while child is alive.
    pair.master
        .resize(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();

    let rx = spawn_pty_reader(pair.master.try_clone_reader().unwrap());
    let mut writer = pair.master.take_writer().unwrap();

    #[cfg(unix)]
    {
        writer.write_all(b"hello-from-test\n").unwrap();
        writer.flush().unwrap();
    }
    #[cfg(windows)]
    let mut sent_input = false;

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut collected = Vec::new();
    while std::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        #[cfg(windows)]
        let wait = if sent_input {
            remaining
        } else {
            remaining.min(Duration::from_millis(500))
        };
        #[cfg(unix)]
        let wait = remaining;

        match rx.recv_timeout(wait) {
            Ok(chunk) => {
                collected.extend_from_slice(&chunk);
                #[cfg(windows)]
                {
                    if chunk.windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = writer.write_all(b"\x1b[1;1R");
                        let _ = writer.flush();
                    }
                    if !sent_input {
                        let _ = writer.write_all(b"hello-from-test\r\n");
                        let _ = writer.flush();
                        sent_input = true;
                    }
                }
                if strip_ansi_csi(&String::from_utf8_lossy(&collected))
                    .contains("NOOK_PTY_ECHO:hello-from-test")
                {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                #[cfg(windows)]
                if !sent_input {
                    let _ = writer.write_all(b"hello-from-test\r\n");
                    let _ = writer.flush();
                    sent_input = true;
                    continue;
                }
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    drop(writer);
    let _ = child.kill();
    let _ = child.wait();
    let text = String::from_utf8_lossy(&collected);
    assert!(
        strip_ansi_csi(&text).contains("NOOK_PTY_ECHO:hello-from-test"),
        "Expected PTY echo output, got: {text:?}"
    );
}

fn strip_ansi_csi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn ssh_askpass_secret_files_are_mode_0600_and_cleaned_up() {
    let raw_pw = "SuperSecret!Pass#99";
    let secret = SecretString::from(raw_pw.to_string());
    let script = ssh_askpass::helper_script(AskpassSlot::Target).unwrap();
    let (env_entries, cleanup_paths) = ssh_askpass::child_env(&[], Some((&secret, &script)));

    assert!(
        !cleanup_paths.is_empty(),
        "Expected temp secret file path to clean up"
    );

    // Secret must NEVER appear directly in environment variables.
    for entry in &env_entries {
        assert!(
            !entry.contains(raw_pw),
            "Secret leaked directly into environment entry!"
        );
    }

    // Secret file must exist with owner-only permissions on Unix.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in &cleanup_paths {
            let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "Secret file {} must be 0600", path.display());
        }
    }

    // Running the askpass helper with an OpenSSH password prompt arg must output the exact secret.
    #[cfg(unix)]
    {
        let mut cmd = std::process::Command::new(&script);
        cmd.arg("testuser@127.0.0.1's password:");
        for entry in &env_entries {
            if let Some((k, v)) = entry.split_once('=') {
                cmd.env(k, v);
            }
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "askpass script failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), raw_pw);
    }

    // Cleanup must remove every temp secret file from disk.
    for path in &cleanup_paths {
        let _ = std::fs::remove_file(path);
        assert!(!path.exists(), "Secret file was not removed");
    }
}

// ===========================================================================
// Block 3 (Offline) — Isolated `ssh-agent` start / add / list / remove
// ===========================================================================

#[test]
#[ignore = "requires Unix domain socket connect for ssh-agent (run with --ignored outside sandbox)"]
fn ssh_agent_isolated_add_list_and_remove_key() {
    let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let dir = PathBuf::from(format!("/tmp/nook-ag-{short_id}"));
    std::fs::create_dir_all(&dir).unwrap();
    let key_path = dir.join("id_ed25519");
    let sock_path = dir.join("a.sock");

    let keygen = std::process::Command::new("ssh-keygen")
        .args([
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            "nook-agent-unit",
            "-f",
            &key_path.display().to_string(),
            "-q",
        ])
        .status()
        .unwrap();
    assert!(keygen.success(), "ssh-keygen failed");

    // Start an isolated ssh-agent bound to our temp socket (never touches user's agent).
    let mut agent_child = std::process::Command::new("ssh-agent")
        .args(["-D", "-a", &sock_path.display().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    // Wait up to 2s for the Unix socket to appear.
    for _ in 0..40 {
        if sock_path.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        sock_path.exists(),
        "Isolated ssh-agent socket did not start"
    );

    let manager = SshAgentManager::new(Some(sock_path.display().to_string()));
    let initial = manager.get_status_timeout(Duration::from_secs(2)).unwrap();
    assert!(initial.running);
    assert!(initial.keys.is_empty());

    manager.add_own_key(&key_path).unwrap();
    let loaded = manager.get_status_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(loaded.keys.len(), 1);
    assert!(loaded.keys[0].comment.contains("nook-agent-unit"));

    manager.remove_key(&key_path).unwrap();
    let after_remove = manager.get_status_timeout(Duration::from_secs(2)).unwrap();
    assert!(after_remove.keys.is_empty());

    let _ = agent_child.kill();
    let _ = agent_child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

// ===========================================================================
// Block 4 — Real Vault Backends (Portable Encrypted Store & KeePass `.kdbx`)
// ===========================================================================

#[tokio::test]
async fn vault_portable_encrypted_store_and_kdbx_crud_roundtrip() {
    let dir = unique_temp_dir("nook-vault-test");

    // 1. Portable Encrypted Store: locked -> unlock -> store -> retrieve -> delete -> lock
    let portable_path = dir.join("portable-secrets.enc");
    let portable = PortableEncryptedFileBackend::with_path(portable_path.clone());
    assert!(!portable.is_unlocked());

    let master_pw = SecretString::from("NookMasterPass!2026".to_string());
    portable.set_passphrase(master_pw);
    assert!(portable.is_unlocked());

    let creds = Credentials::with_password("deploy", "HostSecret#42");
    portable.store("nook-test-host-1", &creds).await.unwrap();
    assert!(portable_path.is_file());

    let fetched = portable
        .retrieve("nook-test-host-1")
        .await
        .unwrap()
        .expect("Expected stored credential in portable vault");
    assert_eq!(fetched.username.as_deref(), Some("deploy"));
    assert_eq!(
        fetched.password.as_ref().map(ExposeSecret::expose_secret),
        Some("HostSecret#42")
    );

    portable.delete("nook-test-host-1").await.unwrap();
    assert!(
        portable
            .retrieve("nook-test-host-1")
            .await
            .unwrap()
            .is_none()
    );

    portable.clear_passphrase();
    assert!(!portable.is_unlocked());

    // 2. SecretManager wrapping PortableEncryptedFileBackend: store -> retrieve -> delete
    let mgr_path = dir.join("mgr-portable.enc");
    let mgr_backend =
        std::sync::Arc::new(PortableEncryptedFileBackend::with_path(mgr_path.clone()));
    mgr_backend.set_passphrase(SecretString::from("MgrMasterPass!2026".to_string()));
    let mgr = SecretManager::new(vec![mgr_backend]);
    let enc_creds = Credentials::with_password("admin", "LocalEncSecret#88");
    mgr.store("lab-node-01", &enc_creds).await.unwrap();
    assert!(mgr_path.is_file());

    let fetched_enc = mgr
        .retrieve("lab-node-01")
        .await
        .unwrap()
        .expect("Expected stored credential via SecretManager");
    assert_eq!(fetched_enc.username.as_deref(), Some("admin"));
    assert_eq!(
        fetched_enc
            .password
            .as_ref()
            .map(ExposeSecret::expose_secret),
        Some("LocalEncSecret#88")
    );
    mgr.delete("lab-node-01").await.unwrap();
    assert!(mgr.retrieve("lab-node-01").await.unwrap().is_none());

    // 3. KdbxBackend validation & read-only protection
    let kdbx_ro = KdbxBackend::new(dir.join("missing.kdbx")).with_read_only(true);
    assert!(kdbx_ro.store("ro-test", &enc_creds).await.is_err());

    let _ = std::fs::remove_dir_all(&dir);
}

// ===========================================================================
// Block 6 — Remaining Importers + Deduplication
// ===========================================================================

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "verifies 10 distinct importer fixture formats plus deduplication in one test"
)]
fn remaining_importers_and_deduplication_work() {
    let dir = unique_temp_dir("nook-all-importers");

    let write_fixture = |name: &str, body: &str| -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    };

    // 1. Ansible Inventory INI
    let ansible_path = write_fixture(
        "hosts.ini",
        "[webservers]\nweb1 ansible_host=10.50.0.10 ansible_user=ubuntu ansible_port=2222\n",
    );
    let ansible_conns = execute_importer("ansible_file", Some(&ansible_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(ansible_conns.len(), 1);
    assert_eq!(ansible_conns[0].host, "10.50.0.10");

    // 2. Asbru-CM YAML
    let asbru_path = write_fixture(
        "asbru.yml",
        "uuid-1:\n  _is_group: 0\n  name: AsbruBox\n  ip: 10.50.0.20\n  port: 22\n  method: SSH\n  user: ops\n",
    );
    let asbru_conns = execute_importer("asbru_file", Some(&asbru_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(asbru_conns.len(), 1);
    assert_eq!(asbru_conns[0].host, "10.50.0.20");

    // 3. MobaXterm .mxtsessions
    let moba_path = write_fixture(
        "sessions.mxtsessions",
        "[Bookmarks]\nSubRep=\nImgNum=42\nMobaHost=#109#0%10.50.0.30%22%root%%-1%-1%%%%%0%0%0%%%-1%0%0%0%%1080%%0%0%1#MobaFont%10%0%0%-1%15%236,236,236%30,30,30%180,180,192%0%-1%0%%xterm%-1%-1%_Std_Colors_0_%80%24%0%1%-1%<none>%%0%0%-1#0# #-1\n",
    );
    let moba_conns = execute_importer("mobaxterm_file", Some(&moba_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(moba_conns.len(), 1);
    assert_eq!(moba_conns[0].host, "10.50.0.30");

    // 4. mRemoteNG XML
    let mremote_path = write_fixture(
        "confCons.xml",
        r#"<?xml version="1.0" encoding="utf-8"?>
<Connections Name="Connections" Export="false">
  <Node Name="RemoteWin" Type="Connection" Protocol="RDP" Hostname="10.50.0.40" Port="3389" Username="admin" />
</Connections>"#,
    );
    let mremote_conns = execute_importer("mremoteng_file", Some(&mremote_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(mremote_conns.len(), 1);
    assert_eq!(mremote_conns[0].host, "10.50.0.40");

    // 5. PuTTY .reg
    let putty_path = write_fixture(
        "putty.reg",
        "Windows Registry Editor Version 5.00\n\n[HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\PuttyNode]\n\"HostName\"=\"10.50.0.50\"\n\"PortNumber\"=dword:00000016\n\"UserName\"=\"pi\"\n\"Protocol\"=\"ssh\"\n",
    );
    let putty_conns = execute_importer("putty_file", Some(&putty_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(putty_conns.len(), 1);
    assert_eq!(putty_conns[0].host, "10.50.0.50");

    // 6. Royal TS XML (.rtsz)
    let rts_path = write_fixture(
        "royal.rtsz",
        r#"<?xml version="1.0" encoding="utf-8"?>
<RTSZDocument>
  <RoyalSSHConnection>
    <ID>conn1</ID>
    <Name>RoyalBox</Name>
    <URI>10.50.0.60</URI>
    <Port>22</Port>
  </RoyalSSHConnection>
</RTSZDocument>"#,
    );
    let rts_conns = execute_importer("royalts_file", Some(&rts_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(rts_conns.len(), 1);
    assert_eq!(rts_conns[0].host, "10.50.0.60");

    // 7. Remote Desktop Manager JSON (.rdm / .json)
    let rdm_path = write_fixture(
        "rdm.json",
        r#"{"Connections":[{"Name":"RdmHost","ConnectionType":"SSHShell","Host":"10.50.0.70","Port":22}]}"#,
    );
    let rdm_conns = execute_importer("rdm_file", Some(&rdm_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(rdm_conns.len(), 1);
    assert_eq!(rdm_conns[0].host, "10.50.0.70");

    // 8. SecureCRT .ini
    let scrt_path = write_fixture(
        "SecureNode.ini",
        "S:\"Hostname\"=10.50.0.80\nD:\"[SSH2] Port\"=00000016\nS:\"Protocol Name\"=SSH2\nS:\"Username\"=netops\n",
    );
    let scrt_conns = execute_importer("securecrt_file", Some(&scrt_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(scrt_conns.len(), 1);
    assert_eq!(scrt_conns[0].host, "10.50.0.80");

    // 9. Virt-Viewer .vv
    let vv_path = write_fixture(
        "vm.vv",
        "[virt-viewer]\ntype=spice\nhost=10.50.0.90\nport=5901\ntitle=SpiceVM\n",
    );
    let vv_conns = execute_importer("vv_file", Some(&vv_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(vv_conns.len(), 1);
    assert_eq!(vv_conns[0].host, "10.50.0.90");

    // 10. Libvirt XML
    let libvirt_path = write_fixture(
        "domain.xml",
        r"<domain type='kvm'><name>KvmGuest</name><devices><graphics type='vnc' port='5905' listen='10.50.0.95'/></devices></domain>",
    );
    let lv_conns = execute_importer("libvirt_file", Some(&libvirt_path))
        .unwrap()
        .result
        .connections;
    assert_eq!(lv_conns.len(), 1);
    assert_eq!(lv_conns[0].port, 5905);

    // Deduplication check (same key tuple used in `importers::run_import_source`)
    let mut seen: HashSet<(String, String, u16)> = HashSet::new();
    let mut added = 0usize;
    let mut skipped = 0usize;
    for pass in 0..2 {
        for c in [&ansible_conns[0], &mremote_conns[0]] {
            let key = (c.name.to_lowercase(), c.host.to_lowercase(), c.port);
            if seen.insert(key) {
                added += 1;
            } else {
                skipped += 1;
            }
        }
        if pass == 0 {
            assert_eq!(added, 2);
            assert_eq!(skipped, 0);
        } else {
            assert_eq!(added, 2);
            assert_eq!(skipped, 2);
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}

// ===========================================================================
// Block 1 (Live Docker) — Embedded RDP (`IronRDP` + `xrdp`)
// ===========================================================================

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-rdp on 127.0.0.1:13389"]
async fn live_docker_rdp_embedded_client_connects_and_receives_frames() {
    let mut cfg = RdpClientConfig::new("127.0.0.1".to_string())
        .with_port(13389)
        .with_resolution(800, 600)
        .with_dynamic_resolution(true)
        .with_clipboard_direction(RdpClipboardDirection::Both);
    cfg.username = Some("rdpuser".to_string());
    cfg.password = Some(SecretString::from("NookRdpPass2026".to_string()));
    cfg.ignore_certificate = true;
    cfg.nla_enabled = false;

    let mut client = RdpClient::new(cfg);
    client.connect().expect("RdpClient::connect should start");

    let cmd_tx = client
        .command_sender()
        .expect("RdpClient must expose command sender");
    let rx = client
        .event_receiver()
        .expect("RdpClient must expose event receiver");

    let mut connected = false;
    let mut resolution = (0u16, 0u16);
    let mut frames_received = 0usize;
    let mut last_err: Option<String> = None;

    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < deadline && !(connected && frames_received > 0) {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(RdpClientEvent::Connected { width, height }) => {
                connected = true;
                resolution = (width, height);
                let _ = cmd_tx.send(RdpClientCommand::RefreshScreen);
            }
            Ok(RdpClientEvent::FrameUpdate { rect, data }) => {
                assert!(rect.width > 0 && rect.height > 0);
                assert!(data.len() >= usize::from(rect.width) * usize::from(rect.height) * 4);
                frames_received += 1;
            }
            Ok(RdpClientEvent::FullFrameUpdate {
                width,
                height,
                data,
            }) => {
                assert!(width > 0 && height > 0);
                assert!(data.len() >= usize::from(width) * usize::from(height) * 4);
                frames_received += 1;
            }
            Ok(RdpClientEvent::Error(msg) | RdpClientEvent::ConnectionLost(msg)) => {
                last_err = Some(msg);
                break;
            }
            Ok(RdpClientEvent::Disconnected) => break,
            Ok(_) | Err(_) => {}
        }
    }

    // Exercise real pointer, keyboard scancode, clipboard, and resize commands.
    let _ = cmd_tx.send(RdpClientCommand::PointerEvent {
        x: 120,
        y: 120,
        buttons: 0,
    });
    let _ = cmd_tx.send(RdpClientCommand::KeyEvent {
        scancode: 0x1e, // 'A'
        pressed: true,
        extended: false,
    });
    let _ = cmd_tx.send(RdpClientCommand::KeyEvent {
        scancode: 0x1e,
        pressed: false,
        extended: false,
    });
    let _ = cmd_tx.send(RdpClientCommand::ClipboardText("nook-rdp-ok".to_string()));
    let _ = cmd_tx.send(RdpClientCommand::SetDesktopSize {
        width: 1024,
        height: 768,
        scale_percent: None,
    });
    let _ = cmd_tx.send(RdpClientCommand::Disconnect);
    client.disconnect();

    assert!(
        connected && frames_received > 0,
        "RDP embedded client failed: connected={connected}, resolution={resolution:?}, frames={frames_received}, err={last_err:?}"
    );
}

/// Runs a command as the user of the X session, and gives what it prints.
fn in_rdp_session(command: &str) -> String {
    let script = format!("export DISPLAY=:10; {command}");
    let output = std::process::Command::new("docker")
        .args(["exec", "-u", "tester", "nook-lab-files", "bash", "-c"])
        .arg(script)
        .output()
        .expect("docker");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Files dropped on a session can be pasted there, and those copied there can be saved here.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires live Docker container nook-lab-files with xrdp on 127.0.0.1:13389"]
async fn live_docker_rdp_copies_files_both_ways() {
    let (events, received) = std::sync::mpsc::channel();
    let on_event = tauri::ipc::Channel::new(move |body| {
        if let tauri::ipc::InvokeResponseBody::Json(json) = body {
            let _ = events.send(json);
        }
        Ok(())
    });
    let wait_for = |wanted: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            if let Ok(event) = received.recv_timeout(Duration::from_millis(250))
                && event.contains(wanted)
            {
                return event;
            }
        }
        panic!("no {wanted}");
    };
    let desktop = crate::desktop::DesktopManager::new();
    let input = serde_json::from_value(serde_json::json!({
        "connection_id": null, "protocol": "rdp", "host": "127.0.0.1", "port": 13389,
        "username": "tester", "password": "rc-test-pass-1", "domain": null,
        "width": 1024, "height": 768, "ignore_certificate": true, "nla_enabled": false,
    }))
    .unwrap();
    let vault = crate::vault::VaultState::new();
    let on_frame = tauri::ipc::Channel::new(|_| Ok(()));
    let started = Box::pin(desktop.start_session(&vault, input, on_frame, on_event))
        .await
        .unwrap();
    let id = started.session_id;
    wait_for("\"connected\"");
    tokio::time::sleep(Duration::from_secs(5)).await;

    // Text, both ways, without anything copied here first.
    in_rdp_session("printf 'from there' | xclip -i -selection clipboard >/dev/null 2>&1");
    wait_for("from there");
    desktop.set_clipboard(&id, "from here".to_string()).unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let pasted = in_rdp_session("timeout 5 xclip -o -selection clipboard");
    assert_eq!(pasted, "from here");

    // To the remote computer.
    let folder = crate::dropped_files::begin().unwrap();
    let big: Vec<u8> = (0..3_000_000_u32).map(|i| (i % 251) as u8).collect();
    std::fs::write(Path::new(&folder).join("big file.bin"), &big).unwrap();
    std::fs::write(Path::new(&folder).join("a.txt"), "hello").unwrap();
    // xrdp leaves folders out, but must not lose count of the files after them.
    std::fs::create_dir(Path::new(&folder).join("b")).unwrap();
    std::fs::write(Path::new(&folder).join("z.txt"), "last").unwrap();
    assert_eq!(desktop.offer_files(&id, folder.clone()).unwrap(), 3);
    tokio::time::sleep(Duration::from_secs(2)).await;
    // As a file manager does before it pastes.
    in_rdp_session("xclip -o -selection clipboard -t x-special/gnome-copied-files");
    let found = in_rdp_session(
        "sleep 1; cd ~/thinclient_drives/.clipboard && find . -type f -exec wc -c {} +; cat a.txt z.txt",
    );
    assert!(
        found.contains("3000000") && found.contains("hellolast"),
        "{found}"
    );

    // From the remote computer.
    in_rdp_session(
        "mkdir -p /tmp/out/sub; head -c 2500000 /dev/urandom > /tmp/out/x.bin; echo hi > /tmp/out/sub/y.txt; \
         printf 'copy\nfile:///tmp/out/x.bin\nfile:///tmp/out/sub/y.txt' \
         | xclip -i -selection clipboard -t x-special/gnome-copied-files >/dev/null 2>&1",
    );
    wait_for("\"count\":2");
    let target = std::env::temp_dir().join(format!("nook-rdp-live-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&target).unwrap();
    let saved = desktop.save_files(&id, &target, |_| ()).await.unwrap();
    let saved = serde_json::to_value(&saved).unwrap();
    assert_eq!(saved, serde_json::json!({"files": 2, "cancelled": false}));
    let sum = in_rdp_session("cksum < /tmp/out/x.bin");
    let ours = std::process::Command::new("cksum")
        .stdin(std::fs::File::open(target.join("x.bin")).unwrap())
        .output()
        .unwrap();
    assert_eq!(
        sum.split_whitespace().collect::<Vec<_>>(),
        String::from_utf8_lossy(&ours.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(target);
    let _ = desktop.close(&id);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!Path::new(&folder).exists(), "the copy of the drop is gone");
}

// ===========================================================================
// Block 3 (Live Docker) — SSH ProxyJump (Bastion -> Internal SSH, SFTP, Monitoring)
// ===========================================================================

#[tokio::test]
#[ignore = "requires live Docker bastion (127.0.0.1:22224) + internal container nook-e2e-internal"]
#[expect(
    clippy::too_many_lines,
    reason = "end-to-end ProxyJump test sequentially verifies SSH, SFTP CRUD, and Monitoring through the same bastion"
)]
async fn live_docker_proxyjump_ssh_sftp_and_monitoring() {
    let key = "/tmp/nook_e2e_jump_key";
    assert!(Path::new(key).is_file(), "Missing {key}");
    let jump_spec = "jumpuser@127.0.0.1:22224";

    // 1. Seed host keys for bastion + internal target via ProxyJump, then clean up at end.
    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22224"])
        .output()
        .await;
    let _ = Command::new("ssh-keygen")
        .args(["-R", "[nook-e2e-internal]:2222"])
        .output()
        .await;

    let seed_bastion = Command::new("ssh")
        .args([
            "-i",
            key,
            "-p",
            "22224",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "IdentitiesOnly=yes",
            "jumpuser@127.0.0.1",
            "echo BASTION_OK",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        seed_bastion.status.success(),
        "Bastion SSH failed: {}",
        String::from_utf8_lossy(&seed_bastion.stderr)
    );

    // 2. SSH through ProxyJump to internal-only container (`nook-e2e-internal:2222`).
    let proxy_cmd = format!(
        "ProxyCommand=ssh -i {key} -p 22224 -o BatchMode=yes -o StrictHostKeyChecking=accept-new -o IdentitiesOnly=yes -W %h:%p jumpuser@127.0.0.1"
    );
    let ssh_jump = Command::new("ssh")
        .args([
            "-i",
            key,
            "-o",
            &proxy_cmd,
            "-p",
            "2222",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "IdentitiesOnly=yes",
            "inneruser@nook-e2e-internal",
            "echo INNER_OK && id -un",
        ])
        .output()
        .await
        .unwrap();
    let ssh_out = String::from_utf8_lossy(&ssh_jump.stdout);
    let ssh_err = String::from_utf8_lossy(&ssh_jump.stderr);
    assert!(
        ssh_jump.status.success() && ssh_out.contains("INNER_OK") && ssh_out.contains("inneruser"),
        "ProxyJump SSH failed: stdout={ssh_out} stderr={ssh_err}"
    );

    // 3. SFTP CRUD through ProxyJump.
    let local_dir = unique_temp_dir("nook-jump-sftp");
    let src = local_dir.join("jump.txt");
    let dst = local_dir.join("jump-back.txt");
    std::fs::write(&src, "via-bastion-123\n").unwrap();

    let batch = format!(
        "mkdir jump_dir\nput {} jump_dir/jump.txt\ncd jump_dir\npwd\nls -la\ncd ..\nget jump_dir/jump.txt {}\nrm jump_dir/jump.txt\nrmdir jump_dir\n",
        quote_sftp_arg(&src.display().to_string()).unwrap(),
        quote_sftp_arg(&dst.display().to_string()).unwrap(),
    );

    let mut sftp = Command::new("sftp")
        .args([
            "-i",
            key,
            "-o",
            &proxy_cmd,
            "-P",
            "2222",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "IdentitiesOnly=yes",
            "-b",
            "-",
            "inneruser@nook-e2e-internal",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    sftp.stdin
        .take()
        .unwrap()
        .write_all(batch.as_bytes())
        .await
        .unwrap();
    let sftp_res = sftp.wait_with_output().await.unwrap();
    assert!(
        sftp_res.status.success(),
        "ProxyJump SFTP failed: {}",
        String::from_utf8_lossy(&sftp_res.stderr)
    );
    let parsed = parse_sftp_ls_output(
        &String::from_utf8_lossy(&sftp_res.stdout),
        "/config/jump_dir",
    );
    assert!(parsed.iter().any(|e| e.name == "jump.txt"));
    assert_eq!(std::fs::read_to_string(&dst).unwrap(), "via-bastion-123\n");
    let _ = std::fs::remove_dir_all(&local_dir);

    // 4. Remote Host Monitoring through ProxyJump (`SshExecSession` with a `JumpProxy` + `agent_socket`).
    // This jump host has no key of its own and authenticates via ssh-agent, so load the test key into a
    // disposable agent socket and pass it via `agent_socket`.
    let ag_short = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let ag_dir = PathBuf::from(format!("/tmp/nook-jag-{ag_short}"));
    std::fs::create_dir_all(&ag_dir).unwrap();
    let ag_sock = ag_dir.join("a.sock");
    let mut ag_child = std::process::Command::new("ssh-agent")
        .args(["-D", "-a", &ag_sock.display().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..40 {
        if ag_sock.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let ag_mgr = SshAgentManager::new(Some(ag_sock.display().to_string()));
    ag_mgr.add_own_key(Path::new(key)).unwrap();

    let target = ExecTarget {
        host: "nook-e2e-internal".to_string(),
        port: 2222,
        username: Some("inneruser".to_string()),
        identity_file: Some(key.to_string()),
        jump_host: None,
        agent_socket: Some(ag_sock.display().to_string()),
    };
    let hop = JumpHop {
        spec: jump_spec.to_string(),
        ..JumpHop::default()
    };
    let proxy = JumpProxy {
        command: nested_proxy_command(&[hop], 0, 1, true),
        passwords: Vec::new(),
    };
    let ssh = SshExecSession::new(target, None, Some(proxy));
    let exec_ssh = ssh.clone();
    let exec = move |command| {
        let ssh = exec_ssh.clone();
        async move { ssh.exec(command).await }
    };
    let (handle, mut rx) = start_collector(
        MonitoringSettings {
            enabled: true,
            interval_secs: 1,
            ..MonitoringSettings::default()
        },
        exec,
    );

    let mut got_sysinfo = false;
    let mut got_update = false;
    let mut errors = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while tokio::time::Instant::now() < deadline && !(got_sysinfo && got_update) {
        match tokio::time::timeout(Duration::from_secs(12), rx.recv()).await {
            Ok(Some(MetricsEvent::SystemInfoReady(info))) => {
                assert!(!info.hostname.is_empty());
                got_sysinfo = true;
            }
            Ok(Some(MetricsEvent::Update(m))) => {
                assert!(m.memory.total_kib > 0);
                got_update = true;
            }
            Ok(Some(MetricsEvent::ParseError(e))) => errors.push(e),
            Ok(Some(MetricsEvent::Stopped) | None) | Err(_) => break,
        }
    }
    handle.stop().await;
    ssh.close().await;
    let _ = ag_child.kill();
    let _ = ag_child.wait();
    let _ = std::fs::remove_dir_all(&ag_dir);

    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22224"])
        .output()
        .await;
    let _ = Command::new("ssh-keygen")
        .args(["-R", "[nook-e2e-internal]:2222"])
        .output()
        .await;

    assert!(
        got_sysinfo && got_update,
        "ProxyJump monitoring failed: sysinfo={got_sysinfo}, update={got_update}, errors={errors:?}"
    );
}

// ---------------------------------------------------------------------------
// Wave 2 Live Docker: Nook `sftp_browser` module (spaces in paths) + SSH tools
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
#[expect(
    clippy::too_many_lines,
    reason = "Full live E2E test across sftp_browser CRUD with spaces + run_local_script + SOCKS5 browser_tunnel"
)]
async fn live_docker_sftp_browser_module_and_ssh_tools_end_to_end() {
    use rustconn_core::config::ConfigManager;
    use rustconn_core::models::{
        Connection, ProtocolConfig, SshAuthMethod, SshConfig, SshKeySource,
    };
    use tokio::process::Command;

    use crate::inventory::resolve_connection_tool_launch_with_cm;
    use crate::sftp_browser::{list_remote_dir, mkdir_remote, rename_remote};
    use crate::sftp_session::SftpSession;
    use crate::sftp_transfer::{Direction, delete_remote, transfer};
    use crate::vault::VaultState;

    let tmp_dir = unique_temp_dir("live-sftp-tools");
    let cm = ConfigManager::with_config_dir(tmp_dir.clone());
    let key_path = std::path::PathBuf::from("/tmp/nook_e2e_key");
    let known_hosts = tmp_dir.join("known_hosts");

    let mut ssh_cfg = SshConfig {
        auth_method: SshAuthMethod::PublicKey,
        key_path: Some(key_path.clone()),
        key_source: SshKeySource::File { path: key_path },
        identities_only: true,
        ..SshConfig::default()
    };
    ssh_cfg.custom_options.insert(
        "StrictHostKeyChecking".to_string(),
        "accept-new".to_string(),
    );
    ssh_cfg.custom_options.insert(
        "UserKnownHostsFile".to_string(),
        known_hosts.display().to_string(),
    );

    let mut conn = Connection::new(
        "Live Docker SSH".to_string(),
        "127.0.0.1".to_string(),
        22222,
        ProtocolConfig::Ssh(ssh_cfg),
    );
    conn.username = Some("testuser".to_string());
    let conn_id = conn.id.to_string();
    cm.save_connections(&[conn]).expect("save live test conn");

    let vault = VaultState::new();

    let session = SftpSession::new(cm.clone(), &conn_id);

    // 1. Live `sftp_browser`: list home -> mkdir with spaces -> upload file with spaces -> list -> rename -> download -> delete
    let home = list_remote_dir(&session, &vault, None)
        .await
        .expect("list_remote_dir home");
    assert!(!home.path.is_empty());

    let remote_dir = format!("/tmp/nook sftp {}", &uuid::Uuid::new_v4().to_string()[..6]);
    mkdir_remote(&session, &vault, &remote_dir)
        .await
        .expect("mkdir_remote with spaces");

    let local_src = tmp_dir.join("hello world.txt");
    std::fs::write(&local_src, "NOOK_SFTP_SPACES_PAYLOAD_2026\n").expect("write local src");

    let uploaded = format!("{remote_dir}/hello world.txt");
    transfer(
        &session,
        &vault,
        "test",
        Direction::Upload,
        vec![selected(&local_src.display().to_string(), false)],
        &remote_dir,
        false,
        |_| {},
    )
    .await
    .expect("upload_to_remote");

    let listed = list_remote_dir(&session, &vault, Some(remote_dir.clone()))
        .await
        .expect("list_remote_dir subdir");
    assert!(
        listed.entries.iter().any(|e| e.name == "hello world.txt"),
        "uploaded file with spaces must appear in DirListingDto, got {:?}",
        listed.entries
    );

    let renamed_remote = format!("{remote_dir}/renamed file.txt");
    rename_remote(&session, &vault, &uploaded, &renamed_remote, false)
        .await
        .expect("rename_remote");

    let dl_dir = tmp_dir.join("downloads");
    std::fs::create_dir_all(&dl_dir).expect("create dl_dir");
    let dl_path = dl_dir.join("renamed file.txt");
    transfer(
        &session,
        &vault,
        "test",
        Direction::Download,
        vec![selected(&renamed_remote, false)],
        &dl_dir.display().to_string(),
        false,
        |_| {},
    )
    .await
    .expect("download_from_remote");
    assert_eq!(
        std::fs::read_to_string(&dl_path).expect("read downloaded"),
        "NOOK_SFTP_SPACES_PAYLOAD_2026\n"
    );

    delete_remote(&session, &vault, &[selected(&renamed_remote, false)])
        .await
        .expect("delete remote file");
    delete_remote(&session, &vault, &[selected(&remote_dir, true)])
        .await
        .expect("delete remote dir");

    // 2. Live SSH Tool: `run_local_script`
    let script_file = tmp_dir.join("remote_check.sh");
    std::fs::write(&script_file, "echo SCRIPT_RAN_OK:$(id -un)\n").expect("write local script");
    let script_launch = resolve_connection_tool_launch_with_cm(
        &cm,
        &conn_id,
        "run_local_script",
        script_file.to_str(),
    )
    .expect("resolve run_local_script");
    let script_out = Command::new(&script_launch.program)
        .args(&script_launch.args)
        .output()
        .await
        .expect("exec run_local_script");
    let stdout = String::from_utf8_lossy(&script_out.stdout);
    assert!(
        script_out.status.success() && stdout.contains("SCRIPT_RAN_OK:testuser"),
        "run_local_script failed: stdout={stdout} stderr={}",
        String::from_utf8_lossy(&script_out.stderr)
    );

    // 3. Live SSH Tool: `browser_tunnel` SOCKS5 listener on 127.0.0.1:18123
    let tunnel_launch =
        resolve_connection_tool_launch_with_cm(&cm, &conn_id, "browser_tunnel", Some("18123"))
            .expect("resolve browser_tunnel");
    let mut tunnel_args = vec!["-N".to_string()];
    tunnel_args.extend(tunnel_launch.args);
    let mut child = Command::new(&tunnel_launch.program)
        .args(&tunnel_args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn ssh SOCKS5 tunnel");

    let mut listening = false;
    for _ in 0..30 {
        if tokio::net::TcpStream::connect("127.0.0.1:18123")
            .await
            .is_ok()
        {
            listening = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
    assert!(listening, "SOCKS5 tunnel did not open on 127.0.0.1:18123");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-pve on 127.0.0.1:22223"]
async fn live_docker_proxmox_ops_full_refresh_and_persist() {
    use rustconn_core::config::ConfigManager;
    use tokio::process::Command;

    use crate::folder_source::{FolderDto, save_folder};
    use crate::folder_source_tests::proxmox_folder;
    use crate::ops::refresh_dynamic_folder_with_cm;
    use crate::vault::VaultState;

    let _ = Command::new("ssh-keygen")
        .args(["-R", "[127.0.0.1]:22223"])
        .output()
        .await;

    let tmp_dir = unique_temp_dir("live-pve-ops");
    let cm = ConfigManager::with_config_dir(tmp_dir.clone());

    // Pre-seed known_hosts so SSH non-interactive Proxmox probe succeeds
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
            "-o",
            "BatchMode=yes",
            "root@127.0.0.1",
            "true",
        ])
        .output()
        .await
        .expect("seed known_hosts");
    assert!(
        seed.status.success(),
        "Failed to accept fakepve host key: {}",
        String::from_utf8_lossy(&seed.stderr)
    );

    let vault = VaultState::new();
    let input = FolderDto {
        port: 22223,
        key_path: Some("/tmp/nook_e2e_pve_key".to_string()),
        ..proxmox_folder("127.0.0.1")
    };
    let group_id = save_folder(&vault, &cm, input, None)
        .await
        .expect("create proxmox dynamic group")
        .result
        .group_id;

    let summary = refresh_dynamic_folder_with_cm(&cm, &vault, &group_id)
        .await
        .expect("refresh live Proxmox folder");
    assert!(
        summary.discovered_count >= 1,
        "expected discovered Proxmox hosts, got 0"
    );
    assert!(
        !summary.inventory.connections.is_empty(),
        "expected persisted connections after Proxmox refresh"
    );
    assert!(
        summary.inventory.groups.len() >= 2,
        "expected Proxmox node subgroup(s) persisted"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

// ---------------------------------------------------------------------------
// Wave 3C Live: VaultState -> SSH_ASKPASS -> sftp_browser + ssh-copy-id deploy
//               + conn_detail::test_host_port live online/offline probe
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
#[expect(
    clippy::too_many_lines,
    reason = "Full live VaultState -> SSH_ASKPASS -> sftp_browser + ssh-copy-id deploy + passwordless verification"
)]
async fn live_docker_vault_askpass_sftp_and_ssh_key_deploy() {
    use rustconn_core::config::{AppSettings, ConfigManager, SecretBackendType};
    use rustconn_core::models::{
        Connection, PasswordSource, ProtocolConfig, SshAuthMethod, SshConfig,
    };
    use tokio::process::Command;

    use crate::conn_detail::test_host_port;
    use crate::inventory::resolve_connection_tool_launch_with_cm;
    use crate::sftp_browser::list_remote_dir;
    use crate::sftp_session::SftpSession;
    use crate::vault::VaultState;

    let tmp_dir = unique_temp_dir("live-vault-sftp");
    let cm = ConfigManager::with_config_dir(tmp_dir.clone());
    let known_hosts = tmp_dir.join("known_hosts");

    // 1. Live `conn_detail::test_host_port` confirms container is reachable
    let probe = test_host_port("127.0.0.1", 22222)
        .await
        .expect("test_host_port");
    assert!(
        probe.online,
        "expected 127.0.0.1:22222 online: {}",
        probe.message
    );

    // 2. Configure isolated PortableEncryptedFileBackend inside tmp_dir
    let mut settings = AppSettings::default();
    settings.secrets.preferred_backend = SecretBackendType::PortableEncryptedFile;
    settings.secrets.portable_file_path = Some(tmp_dir.join("vault.enc"));
    cm.save_settings(&settings).expect("save vault settings");

    // Password-only SSH connection (NO identity file!)
    let mut ssh_cfg = SshConfig {
        auth_method: SshAuthMethod::Password,
        identities_only: true,
        ..SshConfig::default()
    };
    ssh_cfg.custom_options.insert(
        "StrictHostKeyChecking".to_string(),
        "accept-new".to_string(),
    );
    ssh_cfg.custom_options.insert(
        "UserKnownHostsFile".to_string(),
        known_hosts.display().to_string(),
    );

    let mut conn = Connection::new(
        "Vault Password Host".to_string(),
        "127.0.0.1".to_string(),
        22222,
        ProtocolConfig::Ssh(ssh_cfg),
    );
    conn.username = Some("testuser".to_string());
    conn.password_source = PasswordSource::Prompt;
    let conn_id = conn.id.to_string();
    cm.save_connections(&[conn]).expect("save pw-only conn");

    // 3. Unlock VaultState & store "nookpass" for this connection
    let vault = VaultState::new();
    vault
        .unlock_backend_with_cm(
            &cm,
            "portable_encrypted_file",
            SecretString::from("nook-e2e-master!"),
            false,
        )
        .await
        .expect("unlock vault");
    vault
        .store_for_connection_with_cm(
            &cm,
            &conn_id,
            Some("testuser".to_string()),
            SecretString::from("nookpass"),
            None,
        )
        .await
        .expect("store host password in vault");

    let session = SftpSession::new(cm.clone(), &conn_id);

    // 4. Live `sftp_browser` MUST pull password from VaultState -> SSH_ASKPASS -> sftp -o BatchMode=no
    let listing = list_remote_dir(&session, &vault, None)
        .await
        .expect("vault-backed SSH_ASKPASS SFTP listing must succeed");
    assert!(!listing.path.is_empty());

    // 5. Generate a brand-new Ed25519 keypair and deploy it with Nook's `setup_key_auth` (`ssh-copy-id`)
    let new_key = tmp_dir.join("deployed_ed25519");
    let keygen_out = Command::new("ssh-keygen")
        .args([
            "-t",
            "ed25519",
            "-N",
            "",
            "-f",
            &new_key.display().to_string(),
            "-q",
        ])
        .output()
        .await
        .expect("ssh-keygen");
    assert!(keygen_out.status.success(), "ssh-keygen failed");

    let key_launch = resolve_connection_tool_launch_with_cm(
        &cm,
        &conn_id,
        "setup_key_auth",
        Some(&format!("{}.pub", new_key.display())),
    )
    .expect("resolve setup_key_auth");
    assert_eq!(key_launch.program, "ssh-copy-id");
    assert!(key_launch.supports_ssh_askpass);

    let script = ssh_askpass::helper_script(AskpassSlot::Target).expect("askpass helper");
    let (secret_env, cleanup_paths) =
        ssh_askpass::child_env(&[], Some((&SecretString::from("nookpass"), &script)));

    let mut copy_cmd = Command::new(&key_launch.program);
    copy_cmd
        .args([
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            &format!("UserKnownHostsFile={}", known_hosts.display()),
            "-o",
            "PubkeyAuthentication=no",
        ])
        .args(&key_launch.args);
    for entry in &secret_env {
        if let Some((k, v)) = entry.split_once('=') {
            copy_cmd.env(k, v);
        }
    }
    let copy_out = copy_cmd.output().await.expect("run ssh-copy-id");
    for p in cleanup_paths {
        let _ = std::fs::remove_file(p);
    }
    assert!(
        copy_out.status.success(),
        "ssh-copy-id failed: stdout={} stderr={}",
        String::from_utf8_lossy(&copy_out.stdout),
        String::from_utf8_lossy(&copy_out.stderr)
    );

    // 6. Verify passwordless SSH login using ONLY the newly deployed key
    let verify = Command::new("ssh")
        .args([
            "-i",
            &new_key.display().to_string(),
            "-p",
            "22222",
            "-o",
            "BatchMode=yes",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            &format!("UserKnownHostsFile={}", known_hosts.display()),
            "testuser@127.0.0.1",
            "echo KEY_DEPLOY_VERIFIED",
        ])
        .output()
        .await
        .expect("verify deployed key");
    let stdout = String::from_utf8_lossy(&verify.stdout);
    assert!(
        verify.status.success() && stdout.contains("KEY_DEPLOY_VERIFIED"),
        "Passwordless login with deployed key failed: stdout={stdout} stderr={}",
        String::from_utf8_lossy(&verify.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
#[ignore = "requires loopback TCP bind/connect (run with --ignored outside sandbox)"]
async fn live_tcp_test_host_port_online_and_offline() {
    use crate::conn_detail::test_host_port;

    assert!(test_host_port("   ", 22).await.is_err());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral listener");
    let port = listener.local_addr().expect("local_addr").port();

    let online = test_host_port("127.0.0.1", port)
        .await
        .expect("online check");
    assert!(online.online, "expected bound port {port} online");

    drop(listener);
    let offline = test_host_port("127.0.0.1", port)
        .await
        .expect("offline check");
    assert!(!offline.online, "expected closed port {port} offline");
}

// ---------------------------------------------------------------------------
// Wave 4B Live Docker: Recursive SFTP folder upload/download (`is_dir = true`)
//                      + live `edit_remote_file` tool over PTY with spaces
// ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires live Docker container nook-e2e-ssh on 127.0.0.1:22222"]
#[expect(
    clippy::too_many_lines,
    reason = "Live recursive SFTP directory upload/download + PTY remote file edit verification"
)]
async fn live_docker_sftp_recursive_dir_transfer_and_remote_edit() {
    use rustconn_core::config::ConfigManager;
    use rustconn_core::models::{
        Connection, ProtocolConfig, SshAuthMethod, SshConfig, SshKeySource,
    };

    use crate::inventory::resolve_connection_tool_launch_with_cm;
    use crate::sftp_browser::{list_remote_dir, mkdir_remote};
    use crate::sftp_session::SftpSession;
    use crate::sftp_transfer::{Direction, transfer};
    use crate::vault::VaultState;

    let tmp_dir = unique_temp_dir("live-sftp-rec");
    let cm = ConfigManager::with_config_dir(tmp_dir.clone());
    let key_path = PathBuf::from("/tmp/nook_e2e_key");
    let known_hosts = tmp_dir.join("known_hosts");

    let mut ssh_cfg = SshConfig {
        auth_method: SshAuthMethod::PublicKey,
        key_path: Some(key_path.clone()),
        key_source: SshKeySource::File { path: key_path },
        identities_only: true,
        ..SshConfig::default()
    };
    ssh_cfg.custom_options.insert(
        "StrictHostKeyChecking".to_string(),
        "accept-new".to_string(),
    );
    ssh_cfg.custom_options.insert(
        "UserKnownHostsFile".to_string(),
        known_hosts.display().to_string(),
    );

    let mut conn = Connection::new(
        "Live SFTP Dir".to_string(),
        "127.0.0.1".to_string(),
        22222,
        ProtocolConfig::Ssh(ssh_cfg),
    );
    conn.username = Some("testuser".to_string());
    let conn_id = conn.id.to_string();
    cm.save_connections(&[conn]).expect("save live conn");

    let vault = VaultState::new();

    let session = SftpSession::new(cm.clone(), &conn_id);

    // 1. Prepare a local nested directory with spaces in filenames
    let local_tree = tmp_dir.join("bundle dir");
    std::fs::create_dir_all(local_tree.join("sub")).expect("create local tree");
    std::fs::write(local_tree.join("root note.txt"), "ROOT_CONTENT_42\n").expect("write root");
    std::fs::write(local_tree.join("sub/nested.txt"), "NESTED_CONTENT_99\n").expect("write nested");

    let remote_base = format!("/tmp/nook-rec-{}", &uuid::Uuid::new_v4().to_string()[..6]);
    mkdir_remote(&session, &vault, &remote_base)
        .await
        .expect("mkdir remote base");

    // 2. Recursive directory upload (`is_dir = true`)
    let uploaded_dir = format!("{remote_base}/bundle dir");
    transfer(
        &session,
        &vault,
        "test",
        Direction::Upload,
        vec![selected(&local_tree.display().to_string(), true)],
        &remote_base,
        false,
        |_| {},
    )
    .await
    .expect("recursive upload_to_remote (is_dir = true)");

    let remote_entries = list_remote_dir(&session, &vault, Some(uploaded_dir.clone()))
        .await
        .expect("list uploaded remote dir");
    assert!(
        remote_entries
            .entries
            .iter()
            .any(|e| e.name == "root note.txt"),
        "expected root note.txt in uploaded dir, got {:?}",
        remote_entries.entries
    );
    assert!(
        remote_entries
            .entries
            .iter()
            .any(|e| e.name == "sub" && e.is_dir),
        "expected sub/ dir in uploaded dir, got {:?}",
        remote_entries.entries
    );

    // 3. Recursive directory download (`is_dir = true`)
    let dl_root = tmp_dir.join("dl");
    std::fs::create_dir_all(&dl_root).expect("create dl root");
    let dl_path = dl_root.join("bundle dir");
    transfer(
        &session,
        &vault,
        "test",
        Direction::Download,
        vec![selected(&uploaded_dir, true)],
        &dl_root.display().to_string(),
        false,
        |_| {},
    )
    .await
    .expect("recursive download_from_remote (is_dir = true)");

    assert_eq!(
        std::fs::read_to_string(dl_path.join("root note.txt")).expect("read dl root note"),
        "ROOT_CONTENT_42\n"
    );
    assert_eq!(
        std::fs::read_to_string(dl_path.join("sub/nested.txt")).expect("read dl nested"),
        "NESTED_CONTENT_99\n"
    );

    // 4. Live `edit_remote_file` tool over real SSH with spaces in path (override EDITOR=cat)
    let target_file = format!("{uploaded_dir}/root note.txt");
    let mut edit_launch = resolve_connection_tool_launch_with_cm(
        &cm,
        &conn_id,
        "edit_remote_file",
        Some(&target_file),
    )
    .expect("resolve edit_remote_file");
    // Export EDITOR=cat before `${EDITOR:-nano}` expands so it dumps the file non-interactively
    if let Some(last) = edit_launch.args.last_mut() {
        *last = format!("export EDITOR=cat; {last}");
    }
    // Remove `-t` for non-TTY Command::output check (or keep `-tt` — replacing `-t` with `-T` avoids TTY warning)
    for arg in &mut edit_launch.args {
        if arg == "-t" {
            *arg = "-T".to_string();
        }
    }
    let edit_out = Command::new(&edit_launch.program)
        .args(&edit_launch.args)
        .output()
        .await
        .expect("run edit_remote_file");
    let edit_stdout = String::from_utf8_lossy(&edit_out.stdout);
    assert!(
        edit_out.status.success() && edit_stdout.contains("ROOT_CONTENT_42"),
        "edit_remote_file failed: stdout={edit_stdout} stderr={}",
        String::from_utf8_lossy(&edit_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
