//! Lists the devices of the private network that this computer is in, such as a Tailscale or
//! `NetBird` one, for a dynamic folder.
//!
//! The program of the network that is installed here is asked, so there is no token to keep, and
//! only the devices that this computer may see are listed.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::Value;
use uuid::Uuid;

use crate::dynamic_folder::stable_connection_id;
use crate::models::{
    DynamicConnectionEntry, DynamicFolderResult, MeshNetwork, MeshSource, ProtocolConfig,
    SshConfig, SshKeySource,
};

/// What a device with an override may be opened with.
pub const PROTOCOLS: &[&str] = &["ssh", "rdp", "vnc"];

/// One of the other devices of the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// What the network knows it by. It stays when the device is renamed, and another device
    /// with the same name has another one.
    pub id: String,
    /// What to show it as
    pub name: String,
    /// Its name in the network, or its address when names do not work there.
    pub host: String,
    /// Its operating system in lower case, where the network says it
    pub system: Option<String>,
    /// `None` when the network connects to it only once it is used.
    pub online: Option<bool>,
}

impl Device {
    fn is_windows(&self) -> bool {
        self.system.as_deref() == Some("windows")
    }

    /// Whether there is nothing to log in to: a phone, a tablet or a television.
    fn is_handheld(&self) -> bool {
        matches!(self.system.as_deref(), Some("ios" | "android" | "tvos"))
    }

    /// Whether the folder shows it.
    #[must_use]
    pub fn is_listed(&self, source: &MeshSource) -> bool {
        !self.is_handheld() && (source.show_offline || self.online != Some(false))
    }

    fn icon(&self) -> &'static str {
        match self.system.as_deref() {
            Some("windows") => "fa-brands fa-windows",
            Some("linux") => "fa-brands fa-linux",
            Some("macos") => "fa-brands fa-apple",
            _ => "fa-solid fa-server",
        }
    }

    /// The connection to it in the folder `base`.
    #[must_use]
    pub fn entry(&self, source: &MeshSource, base: Uuid) -> DynamicConnectionEntry {
        let mut entry = DynamicConnectionEntry {
            name: self.name.clone(),
            host: self.host.clone(),
            port: None,
            protocol: String::new(),
            username: None,
            group: None,
            tags: vec![source.network.id().to_string()],
            description: self.system.clone(),
            protocol_config: None,
            inherit_credentials: false,
            icon: Some(self.icon().to_string()),
            group_icon: None,
            offer_as_jump_host: None,
            stable_id: Some(format!("{}:{}", source.network.id(), self.id)),
            jump_host: None,
            automation: None,
            standalone: false,
        };
        let chosen = source.protocols.get(&stable_connection_id(base, &entry));
        let protocol = chosen
            .map(String::as_str)
            .filter(|p| PROTOCOLS.contains(p))
            .unwrap_or_else(|| if self.is_windows() { "rdp" } else { "ssh" });
        entry.protocol = protocol.to_string();
        if protocol == "ssh" {
            entry.protocol_config = Some(ProtocolConfig::Ssh(SshConfig {
                key_source: SshKeySource::Inherit,
                ..SshConfig::default()
            }));
            entry.port = Some(22);
            entry.username.clone_from(&source.username);
            entry.inherit_credentials = true;
        } else if protocol == "rdp" {
            // The password of the folder is the one of SSH. A Windows computer asks for its own.
            entry.username.clone_from(&source.rdp_username);
        }
        entry
    }
}

/// A name or address that no program can read as anything else.
fn plain_host(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.');
    let is_name = !host.is_empty()
        && host.len() <= 253
        && host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    (is_name || host.parse::<IpAddr>().is_ok()).then(|| host.to_string())
}

/// The first of `addresses`, one of version 4 if there is one.
fn best_address<'a>(addresses: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut found: Vec<IpAddr> = addresses
        .filter_map(|a| a.split('/').next()?.parse().ok())
        .collect();
    found.sort_by_key(IpAddr::is_ipv6);
    found.first().map(ToString::to_string)
}

/// The first part of a full name, which is what people call the device.
fn short_name(host: &str) -> &str {
    host.split('.').next().unwrap_or(host)
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn waits_for_login(label: &str) -> String {
    format!("{label} waits for you to log in. Log in there, then refresh")
}

fn not_connected(label: &str) -> String {
    format!("{label} is not connected. Connect it, then refresh")
}

/// Reads `tailscale status --json`.
fn read_tailscale(status: &Value) -> Result<Vec<Device>, String> {
    match text(status, "BackendState") {
        "Running" => {}
        "NeedsLogin" | "NeedsMachineAuth" => {
            return Err(waits_for_login("Tailscale"));
        }
        _ => return Err(not_connected("Tailscale")),
    }
    let names_work = status
        .pointer("/CurrentTailnet/MagicDNSEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let peers = status.get("Peer").and_then(Value::as_object);
    let device = |peer: &Value| {
        let tags = peer.get("Tags").and_then(Value::as_array);
        let is_exit_of_a_provider = tags
            .into_iter()
            .flatten()
            .any(|tag| tag.as_str() == Some("tag:mullvad-exit-node"));
        if is_exit_of_a_provider || peer.get("ShareeNode") == Some(&Value::Bool(true)) {
            return None;
        }
        let addresses = peer.get("TailscaleIPs").and_then(Value::as_array);
        let address = best_address(addresses.into_iter().flatten().filter_map(Value::as_str));
        let full_name = plain_host(text(peer, "DNSName"));
        let name = full_name
            .as_deref()
            .map(short_name)
            .or(address.as_deref())?
            .to_string();
        let host = full_name.filter(|_| names_work).or(address)?;
        let id = text(peer, "ID");
        let system = text(peer, "OS").to_lowercase();
        Some(Device {
            id: (!id.is_empty()).then(|| id.to_string())?,
            name,
            host,
            system: (!system.is_empty()).then_some(system),
            online: Some(peer.get("Online") == Some(&Value::Bool(true))),
        })
    };
    Ok(peers
        .into_iter()
        .flat_map(|p| p.values())
        .filter_map(device)
        .collect())
}

/// Reads `netbird status --json`.
fn read_netbird(status: &Value) -> Result<Vec<Device>, String> {
    match text(status, "daemonStatus") {
        // Versions before 0.36 do not say it.
        "Connected" | "" => {}
        "NeedsLogin" | "LoginFailed" | "SessionExpired" => {
            return Err(waits_for_login("NetBird"));
        }
        _ => return Err(not_connected("NetBird")),
    }
    let connected = status
        .pointer("/management/connected")
        .and_then(Value::as_bool);
    if connected == Some(false) {
        return Err(not_connected("NetBird"));
    }
    let peers = status.pointer("/peers/details").and_then(Value::as_array);
    let device = |peer: &Value| {
        let address = best_address(std::iter::once(text(peer, "netbirdIp")));
        let full_name = plain_host(text(peer, "fqdn"));
        let host = full_name.clone().or_else(|| address.clone())?;
        let id = text(peer, "publicKey");
        Some(Device {
            id: (!id.is_empty()).then(|| id.to_string())?,
            name: full_name.map_or_else(|| host.clone(), |n| short_name(&n).to_string()),
            host,
            system: None,
            online: match text(peer, "status") {
                "Connected" => Some(true),
                "Idle" => None,
                _ => Some(false),
            },
        })
    };
    Ok(peers.into_iter().flatten().filter_map(device).collect())
}

/// Reads what the program of `network` printed.
fn read_status(network: MeshNetwork, output: &str) -> Result<Vec<Device>, String> {
    let label = network.label();
    // Warnings may come before it.
    let json = output.find('{').map_or("", |start| &output[start..]);
    let Ok(status) = serde_json::from_str::<Value>(json) else {
        // Older versions of NetBird answer in words when there is no login.
        let waits = ["NeedsLogin", "LoginFailed", "SessionExpired"];
        return Err(if waits.iter().any(|state| output.contains(state)) {
            waits_for_login(label)
        } else {
            format!("The answer of {label} could not be read")
        });
    };
    let mut devices = match network {
        MeshNetwork::Tailscale => read_tailscale(&status),
        MeshNetwork::Netbird => read_netbird(&status),
    }?;
    devices.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(devices)
}

/// Where the program of the network is. That of the Mac app is not on the `PATH`.
fn find_program(network: MeshNetwork) -> Option<PathBuf> {
    if let Some(found) = crate::which::find_in_path(network.id()) {
        return Some(found);
    }
    let elsewhere: &[&str] = match network {
        MeshNetwork::Tailscale if cfg!(target_os = "macos") => {
            &["/Applications/Tailscale.app/Contents/MacOS/Tailscale"]
        }
        MeshNetwork::Netbird if cfg!(target_os = "macos") => &[
            "/usr/local/bin/netbird",
            "/opt/homebrew/bin/netbird",
            "/Applications/NetBird.app/Contents/MacOS/netbird",
        ],
        MeshNetwork::Tailscale if cfg!(windows) => &[r"C:\Program Files\Tailscale\tailscale.exe"],
        MeshNetwork::Netbird if cfg!(windows) => &[r"C:\Program Files\Netbird\netbird.exe"],
        _ => &[],
    };
    elsewhere.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Lists what the folder `base` shows of its network.
///
/// # Errors
///
/// The same as [`devices`].
pub async fn discover(
    source: &MeshSource,
    base: Uuid,
    timeout: Duration,
) -> Result<DynamicFolderResult, String> {
    let start = Instant::now();
    let mut entries = Vec::new();
    let mut online = BTreeMap::new();
    for device in devices(source.network, timeout).await? {
        if !device.is_listed(source) {
            continue;
        }
        let entry = device.entry(source, base);
        if let Some(is_online) = device.online {
            online.insert(stable_connection_id(base, &entry), is_online);
        }
        entries.push(entry);
    }
    Ok(DynamicFolderResult {
        entries,
        warnings: Vec::new(),
        duration: start.elapsed(),
        keep_unlisted_standalone: false,
        folders: Vec::new(),
        online,
    })
}

/// Asks the program of the network for the other devices.
///
/// # Errors
///
/// Returns whether the program is missing, not running or not logged in.
pub async fn devices(network: MeshNetwork, timeout: Duration) -> Result<Vec<Device>, String> {
    let label = network.label();
    let program = find_program(network).ok_or_else(|| {
        format!("{label} is not installed on this computer. Install and connect it, then refresh")
    })?;
    let mut command = tokio::process::Command::new(program);
    command
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = tokio::time::timeout(timeout, command.output())
        .await
        .map_err(|_| format!("{label} did not answer in time"))?
        .map_err(|e| format!("{label} could not be started: {e}"))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.lines().map(str::trim).find(|line| !line.is_empty());
        return Err(match said {
            Some(said) => format!("{label} is not running: {said}"),
            None => format!("{label} is not running. Start it, then refresh"),
        });
    }
    read_status(network, &String::from_utf8_lossy(&output.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAILSCALE: &str = r#"{
      "BackendState": "Running",
      "CurrentTailnet": { "MagicDNSSuffix": "example.ts.net", "MagicDNSEnabled": true },
      "Self": { "ID": "n0", "DNSName": "me.example.ts.net.", "OS": "macOS", "Online": true },
      "Peer": {
        "nodekey:1": { "ID": "n1", "HostName": "Web", "DNSName": "web.example.ts.net.", "OS": "linux",
                       "TailscaleIPs": ["fd7a::1", "100.64.0.1"], "Online": true, "Tags": ["tag:web"] },
        "nodekey:2": { "ID": "n2", "DNSName": "office.example.ts.net.", "OS": "windows",
                       "TailscaleIPs": ["100.64.0.2"], "Online": false },
        "nodekey:3": { "ID": "n3", "DNSName": "phone.example.ts.net.", "OS": "iOS",
                       "TailscaleIPs": ["100.64.0.3"], "Online": true },
        "nodekey:4": { "ID": "n4", "DNSName": "it-exit.mullvad.ts.net.", "OS": "",
                       "TailscaleIPs": ["100.64.0.4"], "Online": true, "Tags": ["tag:mullvad-exit-node"] },
        "nodekey:5": { "ID": "n5", "DNSName": "-oProxyCommand=id.", "OS": "linux",
                       "TailscaleIPs": ["100.64.0.5"], "Online": true }
      }
    }"#;

    const NETBIRD: &str = r#"{
      "daemonStatus": "Connected",
      "management": { "connected": true },
      "peers": { "total": 3, "details": [
        { "fqdn": "db.netbird.cloud", "netbirdIp": "100.90.0.1", "publicKey": "k1", "status": "Connected" },
        { "fqdn": "", "netbirdIp": "100.90.0.2/16", "publicKey": "k2", "status": "Idle" },
        { "fqdn": "old.netbird.cloud", "netbirdIp": "100.90.0.3", "publicKey": "k3", "status": "Connecting" }
      ] }
    }"#;

    fn listed(source: &MeshSource, output: &str) -> Vec<(String, String, String, Option<bool>)> {
        read_status(source.network, output)
            .expect("devices")
            .into_iter()
            .filter(|d| d.is_listed(source))
            .map(|d| {
                let entry = d.entry(source, Uuid::nil());
                (entry.name, entry.host, entry.protocol, d.online)
            })
            .collect()
    }

    fn row(
        name: &str,
        host: &str,
        protocol: &str,
        online: Option<bool>,
    ) -> (String, String, String, Option<bool>) {
        (name.into(), host.into(), protocol.into(), online)
    }

    #[test]
    fn the_devices_of_tailscale_are_servers_with_a_safe_name() {
        let mut source = MeshSource::new(MeshNetwork::Tailscale);
        let found = listed(&source, TAILSCALE);
        assert_eq!(
            found,
            [
                row("100.64.0.5", "100.64.0.5", "ssh", Some(true)),
                row("office", "office.example.ts.net", "rdp", Some(false)),
                row("web", "web.example.ts.net", "ssh", Some(true)),
            ]
        );
        source.show_offline = false;
        assert_eq!(listed(&source, TAILSCALE).len(), 2);
        // Without the names of the network the addresses are left.
        let output = TAILSCALE.replace("\"MagicDNSEnabled\": true", "\"MagicDNSEnabled\": false");
        assert_eq!(listed(&source, &output)[1].1, "100.64.0.1");
    }

    #[test]
    fn the_devices_of_netbird_have_an_address_without_a_name() {
        let found = listed(&MeshSource::new(MeshNetwork::Netbird), NETBIRD);
        assert_eq!(
            found,
            [
                row("100.90.0.2", "100.90.0.2", "ssh", None),
                row("db", "db.netbird.cloud", "ssh", Some(true)),
                row("old", "old.netbird.cloud", "ssh", Some(false)),
            ]
        );
    }

    #[test]
    fn a_network_that_is_off_says_what_to_do() {
        let of = |network, output: &str| read_status(network, output).expect_err("off");
        let tailscale = |state: &str| {
            of(
                MeshNetwork::Tailscale,
                &format!(r#"{{"BackendState":"{state}"}}"#),
            )
        };
        assert!(tailscale("Stopped").contains("not connected"));
        assert!(tailscale("NeedsLogin").contains("log in"));
        let text = "Daemon status: NeedsLogin\n\nRun UP command to log in";
        assert!(of(MeshNetwork::Netbird, text).contains("log in"));
        assert!(of(MeshNetwork::Netbird, r#"{"daemonStatus":"Idle"}"#).contains("not connected"));
        assert!(of(MeshNetwork::Netbird, "nonsense").contains("could not be read"));
    }

    #[test]
    fn a_device_is_opened_with_what_was_chosen_for_it_and_only_ssh_has_the_password() {
        let mut source = MeshSource::new(MeshNetwork::Netbird);
        source.username = Some("root".into());
        source.rdp_username = Some("Administrator".into());
        let base = Uuid::from_u128(7);
        let device = read_status(MeshNetwork::Netbird, NETBIRD)
            .expect("devices")
            .remove(1);
        let ssh = device.entry(&source, base);
        assert_eq!(
            (ssh.username.as_deref(), ssh.inherit_credentials),
            (Some("root"), true)
        );
        source
            .protocols
            .insert(stable_connection_id(base, &ssh), "rdp".into());
        let rdp = device.entry(&source, base);
        assert_eq!(rdp.protocol, "rdp");
        assert_eq!(
            (rdp.username.as_deref(), rdp.inherit_credentials),
            (Some("Administrator"), false)
        );
        // It stays the same connection.
        assert_eq!(
            stable_connection_id(base, &ssh),
            stable_connection_id(base, &rdp)
        );
    }
}
