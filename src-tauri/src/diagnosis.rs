//! Why a connection does not work: each thing it needs, looked at in the order in which it is
//! needed. The interface has the words for what is found.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::connection::ssh_inheritance::resolve_ssh_key_path;
use rustconn_core::models::{
    Connection, ConnectionGroup, PasswordSource, ProtocolConfig, ProtocolType, SshAuthMethod,
};
use serde::Serialize;
use tauri::ipc::Channel;

use crate::host_key::{HostKeyStatus, PendingHostKeys, direct_address};
use crate::inventory::{LaunchCommand, expand_leading_tilde, find_connection};
use crate::jump_proxy::destination_args;
use crate::vault::VaultState;

const NETWORK_TIMEOUT: Duration = Duration::from_secs(10);
/// Through a chain of jump hosts that answer slowly.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(40);
/// A vault may ask several programs in turn, each of which waits long for a server that is off.
const VAULT_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 30 });
/// What is done before or around a login, with the vaults of the jump hosts.
const STEP_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FindingStatus {
    Ok,
    /// Something to know, which may not be the reason.
    Note,
    Failed,
}

/// One thing that was looked at.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Finding {
    pub(crate) status: FindingStatus,
    pub(crate) code: &'static str,
    /// What it is about, such as a host or a file.
    pub(crate) subject: String,
    /// More about it, such as an address or a time.
    pub(crate) value: String,
    /// What a program or the system said, in its own words.
    pub(crate) output: String,
}

impl Finding {
    fn new(status: FindingStatus, code: &'static str, subject: impl Into<String>) -> Self {
        Self {
            status,
            code,
            subject: subject.into(),
            value: String::new(),
            output: String::new(),
        }
    }

    fn ok(code: &'static str, subject: impl Into<String>) -> Self {
        Self::new(FindingStatus::Ok, code, subject)
    }

    fn note(code: &'static str, subject: impl Into<String>) -> Self {
        Self::new(FindingStatus::Note, code, subject)
    }

    fn failed(code: &'static str, subject: impl Into<String>) -> Self {
        Self::new(FindingStatus::Failed, code, subject)
    }

    fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    fn output(mut self, output: impl AsRef<str>) -> Self {
        self.output = output.as_ref().trim().chars().take(1500).collect();
        self
    }
}

/// Where the first network connection goes.
enum Entry {
    To {
        host: String,
        port: u16,
    },
    /// A command of the user reaches the server.
    OwnRoute,
}

fn program_finding(program: &str) -> Finding {
    let name = Path::new(program)
        .file_name()
        .map_or_else(|| program.to_string(), |n| n.to_string_lossy().to_string());
    let path = rustconn_core::cli_download::get_extended_path();
    let found = Path::new(program).is_file()
        || std::env::split_paths(&path).any(|dir| {
            let file = dir.join(program);
            file.is_file() || (cfg!(windows) && file.with_extension("exe").is_file())
        });
    if found {
        Finding::ok("program_found", name)
    } else {
        Finding::failed("program_missing", name)
    }
}

/// Looks up `host` and connects to it. Returns whether something answered.
async fn check_entry(host: &str, port: u16, report: &(impl Fn(Finding) + Sync)) -> bool {
    let lookup = tokio::time::timeout(NETWORK_TIMEOUT, tokio::net::lookup_host((host, port)));
    let addresses: Vec<_> = match lookup.await {
        Ok(Ok(found)) => found.collect(),
        Ok(Err(error)) => {
            report(Finding::failed("name_unknown", host).output(error.to_string()));
            return false;
        }
        Err(_) => Vec::new(),
    };
    if addresses.is_empty() {
        report(Finding::failed("name_unknown", host));
        return false;
    }
    if host.parse::<std::net::IpAddr>().is_err() {
        let mut shown: Vec<String> = addresses.iter().map(|a| a.ip().to_string()).collect();
        shown.dedup();
        report(Finding::ok("name_resolved", host).value(shown.join(", ")));
    }
    let subject = rustconn_core::connection::format_address(host, port);
    let started = Instant::now();
    let connect = tokio::net::TcpStream::connect(addresses.as_slice());
    let finding = match tokio::time::timeout(NETWORK_TIMEOUT, connect).await {
        Ok(Ok(_)) => {
            let time = started.elapsed().as_millis();
            report(Finding::ok("port_open", subject).value(time.to_string()));
            return true;
        }
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
            Finding::failed("port_refused", subject)
        }
        Ok(Err(error)) if error.kind() == std::io::ErrorKind::TimedOut => {
            Finding::failed("port_silent", subject)
        }
        Ok(Err(error)) => Finding::failed("port_unreachable", subject).output(error.to_string()),
        Err(_) => Finding::failed("port_silent", subject),
    };
    report(finding);
    false
}

/// What is wrong with the key file at `path`.
fn key_finding(path: &Path) -> Finding {
    let shown = path.display().to_string();
    let expanded = expand_leading_tilde(&shown);
    match std::fs::File::open(&expanded) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Finding::failed("key_missing", shown);
        }
        Err(error) => return Finding::failed("key_unreadable", shown).output(error.to_string()),
        Ok(_) => {}
    }
    #[cfg(unix)]
    if let Ok(metadata) = std::fs::metadata(&expanded) {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Finding::failed("key_open_to_others", shown);
        }
    }
    Finding::ok("key_found", shown)
}

/// Reports the key, and returns what is wrong with the agent, which matters only for the login.
fn check_ssh_keys(
    conn: &Connection,
    groups: &[ConnectionGroup],
    report: &(impl Fn(Finding) + Sync),
) -> Option<Finding> {
    let method = match &conn.protocol_config {
        ProtocolConfig::Ssh(config) | ProtocolConfig::Sftp(config) => &config.auth_method,
        _ => return None,
    };
    let key: Option<PathBuf> = resolve_ssh_key_path(conn, groups);
    if let Some(path) = &key {
        report(key_finding(path));
    }
    let uses_agent = *method == SshAuthMethod::Agent;
    if uses_agent || (*method == SshAuthMethod::PublicKey && key.is_none()) {
        let agent = crate::settings_ext::get_ssh_agent_info();
        let count = agent.loaded_keys.len();
        if !agent.running {
            return Some(Finding::note("agent_off", ""));
        }
        if count == 0 {
            return Some(Finding::note("agent_empty", ""));
        }
        report(Finding::ok("agent_keys", "").value(count.to_string()));
    }
    None
}

/// Whether there is a saved password for the connection. `None` when the vault does not answer: the
/// login would wait for it too.
async fn check_password(
    vault: &VaultState,
    conn: &Connection,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    report: &(impl Fn(Finding) + Sync),
) -> Option<bool> {
    if matches!(conn.password_source, PasswordSource::None) {
        return Some(false);
    }
    let lookup = Box::pin(vault.resolve_for_connection(conn, groups, settings));
    let Ok(answer) = tokio::time::timeout(VAULT_TIMEOUT, lookup).await else {
        report(Finding::failed("vault_silent", ""));
        return None;
    };
    Some(match answer {
        Ok(Some(found)) if found.password.is_some() => {
            report(Finding::ok("password_saved", ""));
            true
        }
        Ok(_) => {
            // Its own, which was expected to be there.
            let expected = conn.password_source == PasswordSource::Vault;
            let code = if expected {
                "password_not_found"
            } else {
                "password_asked"
            };
            report(Finding::note(code, ""));
            false
        }
        Err(error) => {
            report(Finding::failed("vault_failed", "").output(error));
            false
        }
    })
}

/// What the end of a background login says about it.
fn login_finding(result: Result<String, String>, has_password: bool) -> Finding {
    let Err(error) = result else {
        return Finding::ok("login_worked", "");
    };
    // Its own failures end `ssh` with 255; anything else comes from a server that let it in.
    let lower = error.to_lowercase();
    if lower.starts_with("ssh command failed") && !lower.contains(": 255") {
        return Finding::ok("login_worked", "");
    }
    if lower.contains("timed out after") {
        return Finding::failed("login_silent", "").output(error);
    }
    if let Some((_, methods)) = lower.split_once("permission denied (") {
        let methods = methods.split(')').next().unwrap_or_default();
        let types = methods.contains("password") || methods.contains("keyboard-interactive");
        return if types && !has_password {
            Finding::note("login_wants_typing", "").output(error)
        } else {
            Finding::failed("login_refused", "").output(error)
        };
    }
    Finding::failed("login_failed", "").output(error)
}

async fn ssh_entry(launch: &LaunchCommand) -> Entry {
    // The hops are the nearest to the server first; the last one is where `ssh` starts.
    let first_hop = launch
        .jump_context
        .as_ref()
        .and_then(|jump| jump.hops.last());
    let args = first_hop.map_or_else(
        || launch.ssh_args(),
        |hop| {
            let mut args = hop.own_args(1);
            args.extend(destination_args(&hop.spec));
            args
        },
    );
    match direct_address(&args).await {
        Some((host, port)) => Entry::To { host, port },
        None => Entry::OwnRoute,
    }
}

/// Looks at everything that `ssh` needs, up to the login.
async fn diagnose_ssh(
    cm: &ConfigManager,
    vault: &VaultState,
    mut launch: LaunchCommand,
    report: &(impl Fn(Finding) + Sync),
) {
    let Some((conn, groups, settings)) = launch.vault_context.clone() else {
        return;
    };
    let Ok(entry) = tokio::time::timeout(NETWORK_TIMEOUT, ssh_entry(&launch)).await else {
        return report(Finding::failed("ssh_config_silent", ""));
    };
    if launch.jump_context.is_some() {
        crate::strip_proxy_jump_args(&mut launch.args);
    }
    let first_hop = launch
        .jump_context
        .as_ref()
        .and_then(|jump| jump.chain.hops.last());
    if let Some(hop) = first_hop {
        report(Finding::ok("through_jump_host", hop.clone()));
    }
    let agent = check_ssh_keys(&conn, &groups, report);
    match entry {
        Entry::To { host, port } => {
            Box::pin(crate::knock_before_connecting(&launch)).await;
            if !check_entry(&host, port, report).await {
                return;
            }
        }
        Entry::OwnRoute => report(Finding::note("own_route", conn.host.clone())),
    }
    // Only now: a server that is off needs no password, and its vault may be off with it.
    let Some(has_password) = check_password(vault, &conn, &groups, &settings, report).await else {
        return;
    };

    // The keys that are read here are not offered to the user: that is for the connection itself.
    let pending = PendingHostKeys::default();
    let reading = Box::pin(crate::check_launch_host_keys(&launch, vault, &pending));
    let key = match tokio::time::timeout(STEP_TIMEOUT, reading).await {
        Ok(Ok(key)) => key,
        Err(_) => return report(Finding::failed("host_key_unreadable", "")),
        Ok(Err(error)) => return report(Finding::failed("host_key_unreadable", "").output(error)),
    };
    let detail = key.detail.clone().unwrap_or_default();
    let host = key.known_hosts_name.clone();
    match key.status {
        HostKeyStatus::Known => report(Finding::ok("host_key_known", host)),
        HostKeyStatus::Unknown => {
            let fingerprint = key.fingerprint.unwrap_or_default();
            return report(Finding::note("host_key_new", host).value(fingerprint));
        }
        HostKeyStatus::Changed => return report(Finding::failed("host_key_changed", host)),
        HostKeyStatus::Revoked => return report(Finding::failed("host_key_revoked", host)),
        HostKeyStatus::Unreachable => {
            return report(Finding::failed("server_silent", host).output(detail));
        }
        HostKeyStatus::Unverified => {
            return report(Finding::note("host_key_unverified", host).output(detail));
        }
    }

    if let Some(agent) = agent {
        report(agent);
    }
    let connections = cm.load_connections().unwrap_or_default();
    let login = Box::pin(crate::ops::background_ssh(
        vault,
        &conn,
        &connections,
        &groups,
        &settings,
        None,
    ));
    report(match tokio::time::timeout(STEP_TIMEOUT, login).await {
        Err(_) => Finding::failed("login_silent", ""),
        Ok(Ok(ssh)) => {
            let result = ssh.exec_within("exit 0".to_string(), LOGIN_TIMEOUT).await;
            ssh.close().await;
            login_finding(result, has_password)
        }
        Ok(Err(error)) => Finding::failed("login_failed", "").output(error),
    });
}

/// Looks at what a saved connection needs, and reports each thing as soon as it is known.
pub(crate) async fn diagnose(
    vault: &VaultState,
    connection_id: &str,
    on_finding: &Channel<Finding>,
) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let report = |finding| {
        let _ = on_finding.send(finding);
    };
    Box::pin(diagnose_with_cm(&cm, vault, connection_id, &report)).await
}

pub(crate) async fn diagnose_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
    report: &(impl Fn(Finding) + Sync),
) -> Result<(), String> {
    let conn = find_connection(cm, connection_id)?;
    if conn.pre_connect_task.is_some() {
        report(Finding::note("task_not_run", ""));
    }
    let address = match &conn.protocol_config {
        ProtocolConfig::Rdp(config) if config.gateway.is_some() => {
            let gateway = config.gateway.as_ref();
            gateway.map(|g| (g.hostname.clone(), g.port, true))
        }
        _ => match conn.protocol {
            ProtocolType::Rdp
            | ProtocolType::Vnc
            | ProtocolType::Spice
            | ProtocolType::Telnet
            | ProtocolType::Web
            | ProtocolType::WinRm => {
                let (host, port) = crate::conn_detail::server_address(&conn.host, conn.port);
                Some((host, port, false))
            }
            _ => None,
        },
    };
    if let Some((host, port, is_gateway)) = address {
        if host.is_empty() {
            report(Finding::failed("no_host", ""));
            return Ok(());
        }
        if is_gateway {
            report(Finding::ok("through_gateway", host.clone()));
        }
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm.load_settings().unwrap_or_default();
        Box::pin(crate::port_knock::knock_on_the_way(&conn, &groups, None)).await;
        if !check_entry(&host, port, report).await {
            return Ok(());
        }
        let takes_password = !matches!(conn.protocol, ProtocolType::Telnet | ProtocolType::Web);
        if takes_password
            && check_password(vault, &conn, &groups, &settings, report)
                .await
                .is_none()
        {
            return Ok(());
        }
        report(Finding::note("rest_not_checked", ""));
        return Ok(());
    }

    let launch =
        match crate::inventory::resolve_connection_launch_internal(cm, connection_id, false, false)
        {
            Ok(launch) => launch,
            Err(error) => {
                report(Finding::failed("cannot_start", "").output(error));
                return Ok(());
            }
        };
    let program = program_finding(&launch.program);
    let is_there = program.status == FindingStatus::Ok;
    report(program);
    if !is_there {
        return Ok(());
    }
    if launch.supports_ssh_askpass {
        Box::pin(diagnose_ssh(cm, vault, launch, report)).await;
    } else {
        report(Finding::note("rest_not_checked", ""));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::e2e_crud_tests::TempConfigDir;

    async fn codes(conn: &Connection, dir: &TempConfigDir) -> Vec<&'static str> {
        dir.cm
            .save_connections(std::slice::from_ref(conn))
            .expect("saved");
        dir.cm
            .save_groups(&[] as &[ConnectionGroup])
            .expect("saved");
        let found = Mutex::new(Vec::new());
        let vault = VaultState::default();
        let id = conn.id.to_string();
        let report = |f: Finding| found.lock().unwrap().push(f.code);
        Box::pin(diagnose_with_cm(&dir.cm, &vault, &id, &report))
            .await
            .expect("a diagnosis");
        found.into_inner().unwrap()
    }

    #[tokio::test]
    async fn it_stops_at_the_first_thing_that_does_not_answer() {
        let dir = TempConfigDir::new("diagnosis");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("address").port();
        let mut conn = Connection::new_vnc("v".into(), "127.0.0.1".into(), port);
        conn.password_source = PasswordSource::None;
        assert_eq!(codes(&conn, &dir).await, ["port_open", "rest_not_checked"]);
        drop(listener);
        assert_eq!(codes(&conn, &dir).await, ["port_refused"]);
        conn.host = "no-such-host.invalid".into();
        assert_eq!(codes(&conn, &dir).await, ["name_unknown"]);
        conn.host = String::new();
        assert_eq!(codes(&conn, &dir).await, ["no_host"]);
    }

    #[tokio::test]
    async fn the_vault_is_not_asked_about_a_server_that_does_not_answer() {
        let dir = TempConfigDir::new("diagnosis-vault");
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            listener.local_addr().expect("address").port()
        };
        let mut conn = Connection::new_vnc("v".into(), "127.0.0.1".into(), port);
        conn.password_source = PasswordSource::Vault;
        assert_eq!(codes(&conn, &dir).await, ["port_refused"]);
        conn = Connection::new_ssh("s".into(), "127.0.0.1".into(), port);
        conn.password_source = PasswordSource::Vault;
        let found = codes(&conn, &dir).await;
        assert_eq!(found.last(), Some(&"port_refused"));
        assert!(!found.iter().any(|code| code.contains("password")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_vault_that_does_not_answer_ends_the_diagnosis() {
        let dir = TempConfigDir::new("diagnosis-slow-vault");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("address").port();
        let mut conn = Connection::new_vnc("v".into(), "127.0.0.1".into(), port);
        conn.password_source = PasswordSource::Script("sleep 20".into());
        let started = Instant::now();
        assert_eq!(codes(&conn, &dir).await, ["port_open", "vault_silent"]);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[test]
    fn a_key_file_that_ssh_would_refuse_is_told() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempConfigDir::new("diagnosis-key");
        let path = dir.path.join("id_test");
        assert_eq!(key_finding(&path).code, "key_missing");
        std::fs::write(&path, "x").expect("written");
        for (mode, code) in [(0o644, "key_open_to_others"), (0o600, "key_found")] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("mode");
            assert_eq!(key_finding(&path).code, code);
        }
    }

    #[test]
    fn a_failed_login_says_why() {
        let failed = |text: &str, has_password: bool| {
            let error = format!("SSH command failed (exit status: {text}");
            login_finding(Err(error), has_password).code
        };
        let denied = "255): ada@web: Permission denied (publickey,password).";
        assert_eq!(failed(denied, false), "login_wants_typing");
        assert_eq!(failed(denied, true), "login_refused");
        assert_eq!(
            failed("255): ada@web: Permission denied (publickey).", false),
            "login_refused"
        );
        assert_eq!(failed("255): Connection closed", true), "login_failed");
        // Such as a server that takes only SFTP.
        assert_eq!(
            failed("1): This service allows sftp only", true),
            "login_worked"
        );
        assert_eq!(login_finding(Ok(String::new()), false).code, "login_worked");
    }
}
