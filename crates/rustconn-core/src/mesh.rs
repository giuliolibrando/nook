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

use crate::dynamic_folder::{entry_to_connection, stable_connection_id};
use crate::models::{
    AppliedDevice, AutomationConfig, Connection, DeviceState, DynamicConnectionEntry,
    DynamicFolderResult, MeshNetwork, MeshSource, PasswordSource, ProtocolConfig, SshAuthMethod,
    SshConfig, SshKeySource,
};

/// How much the program may print. A network of ten thousand devices needs less.
const MAX_OUTPUT: u64 = 32 * 1024 * 1024;

/// What a device may be opened with.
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
    /// Whether it belongs to the user or to the network. One of somebody else does not get the
    /// login of the folder until the user says so.
    pub own: bool,
}

impl Device {
    fn is_windows(&self) -> bool {
        self.system.as_deref() == Some("windows")
    }

    /// Whether there is nothing to log in to: a phone, a tablet or a television.
    fn is_handheld(&self) -> bool {
        matches!(self.system.as_deref(), Some("ios" | "android" | "tvos"))
    }

    fn icon(&self) -> &'static str {
        match self.system.as_deref() {
            Some("windows") => "fa-brands fa-windows",
            Some("linux") => "fa-brands fa-linux",
            Some("macos") => "fa-brands fa-apple",
            _ => "fa-solid fa-server",
        }
    }

    /// The connection to it, before [`settle`].
    #[must_use]
    pub fn entry(&self, source: &MeshSource) -> DynamicConnectionEntry {
        let mut entry = DynamicConnectionEntry {
            tags: vec![source.network.id().to_string()],
            description: self.system.clone(),
            icon: Some(self.icon().to_string()),
            stable_id: Some(format!("{}:{}", source.network.id(), self.id)),
            ..blank_entry(&self.name, &self.host)
        };
        let protocol = if self.is_windows() { "rdp" } else { "ssh" };
        set_protocol(&mut entry, source, protocol);
        entry
    }
}

/// Gives `entry` what the folder has for `protocol`.
fn set_protocol(entry: &mut DynamicConnectionEntry, source: &MeshSource, protocol: &str) {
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
}

/// A connection to `host` that nothing is chosen for yet.
fn blank_entry(name: &str, host: &str) -> DynamicConnectionEntry {
    DynamicConnectionEntry {
        name: name.to_string(),
        host: host.to_string(),
        port: None,
        protocol: String::new(),
        username: None,
        group: None,
        tags: Vec::new(),
        description: None,
        protocol_config: None,
        inherit_credentials: false,
        icon: None,
        group_icon: None,
        offer_as_jump_host: None,
        stable_id: None,
        jump_host: None,
        automation: None,
        standalone: false,
    }
}

/// Opens a device with `protocol` from now on. It gets the login of the folder if it is `own`.
pub fn open_with(connection: &mut Connection, source: &MeshSource, protocol: &str, own: bool) {
    let mut entry = blank_entry(&connection.name, &connection.host);
    set_protocol(&mut entry, source, protocol);
    let fresh = entry_to_connection(&entry, Uuid::nil());
    connection.protocol = fresh.protocol;
    connection.port = fresh.port;
    connection.protocol_config = fresh.protocol_config;
    connection.username = fresh.username;
    connection.password_source = fresh.password_source;
    connection.domain = None;
    if !own {
        use_folder_login(connection, false);
    }
    never_search_vault(connection);
}

/// Logs in to a device with the key or password of its folder, or makes it ask for its own.
pub fn use_folder_login(connection: &mut Connection, of_folder: bool) {
    let (from, to, password) = if of_folder {
        (
            SshKeySource::Default,
            SshKeySource::Inherit,
            PasswordSource::Inherit,
        )
    } else {
        (
            SshKeySource::Inherit,
            SshKeySource::Default,
            PasswordSource::Prompt,
        )
    };
    if !of_folder {
        // The replies of the folder can type its password.
        connection.automation = AutomationConfig::default();
    }
    if of_folder || connection.password_source == PasswordSource::Inherit {
        connection.password_source = password;
    }
    if let ProtocolConfig::Ssh(ssh) = &mut connection.protocol_config
        && (of_folder || ssh.key_source == from)
    {
        ssh.key_source = to;
        ssh.auth_method = SshAuthMethod::default();
    }
}

/// Without a source the vault is searched by the name, which another device can have had before.
fn never_search_vault(connection: &mut Connection) {
    if connection.password_source == PasswordSource::None {
        connection.password_source = PasswordSource::Prompt;
    }
}

/// Puts what the user changed back into the connections to the devices, which a refresh makes
/// again, and decides which of them may use a saved login.
///
/// `applied` is what the refresh before gave them: what differs from it is the user's. Returns
/// the same for this one. A login stays with a device only as long as it has the same address
/// and owner, and a device cannot get that of the folder by saying it has another system.
pub fn settle(
    planned: &mut [Connection],
    existing: &[Connection],
    source: &MeshSource,
    devices: &BTreeMap<Uuid, DeviceState>,
    applied: &BTreeMap<Uuid, AppliedDevice>,
) -> BTreeMap<Uuid, AppliedDevice> {
    // One that is gone for a while is not a new one when it is back.
    let mut now = applied.clone();
    for (id, given) in &mut now {
        if let Some(last) = existing.iter().find(|c| c.id == *id) {
            given.protocol = last.protocol.as_str().to_string();
            given.own_login = last.password_source != PasswordSource::Inherit;
        }
    }
    for new in planned {
        let own = devices.get(&new.id).is_some_and(|d| d.own);
        if !own {
            use_folder_login(new, false);
        }
        let old = existing.iter().find(|c| c.id == new.id);
        let given = applied.get(&new.id);
        let before = old
            .map(|c| c.protocol.as_str())
            .or_else(|| given.map(|g| g.protocol.as_str()));
        if let Some(before) = before
            && before != new.protocol.as_str()
            && PROTOCOLS.contains(&before)
        {
            open_with(new, source, before, own);
        }
        if old.is_none() && given.is_some_and(|g| g.own_login) {
            use_folder_login(new, false);
        }
        now.insert(new.id, AppliedDevice::new(new, own));
        if let (Some(old), Some(given)) = (old, given) {
            keep_edits(new, old, given, own);
        }
        never_search_vault(new);
    }
    now
}

fn keep_edits(new: &mut Connection, old: &Connection, given: &AppliedDevice, own: bool) {
    // Whatever it leads to, its place in the lists is the user's.
    new.is_pinned = old.is_pinned;
    new.pin_order = old.pin_order;
    new.sort_order = old.sort_order;
    new.environment = old.environment.clone();
    new.last_connected = old.last_connected;
    if old.name != given.name {
        new.name.clone_from(&old.name);
    }
    if old.protocol != new.protocol {
        // The user chose one that the menu of a device does not have.
        new.protocol = old.protocol;
        new.protocol_config = old.protocol_config.clone();
        use_folder_login(new, false);
    }
    if old.port != given.port {
        new.port = old.port;
    }
    if old.host != given.host {
        new.host.clone_from(&old.host);
    }
    let changed_hands = given.own && !own;
    if old.host != new.host || changed_hands {
        if old.password_source != PasswordSource::Inherit {
            use_folder_login(new, false);
        }
        return;
    }
    if old.username != given.username {
        new.username.clone_from(&old.username);
    }
    new.domain.clone_from(&old.domain);
    new.password_source = old.password_source.clone();
    new.protocol_config = old.protocol_config.clone();
    new.description.clone_from(&old.description);
    new.icon.clone_from(&old.icon);
    new.tags.clone_from(&old.tags);
    new.offer_as_jump_host = old.offer_as_jump_host;
    new.local_variables.clone_from(&old.local_variables);
    if new.password_source == PasswordSource::Vault && new.name != old.name {
        // The vault has the password under the name it had.
        new.password_source = PasswordSource::Prompt;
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

/// The system a device says it has, if it is one that is known.
fn known_system(value: &str) -> Option<String> {
    const KNOWN: &[&str] = &[
        "linux", "windows", "macos", "freebsd", "openbsd", "illumos", "ios", "android", "tvos",
    ];
    let value = value.to_lowercase();
    KNOWN.contains(&value.as_str()).then_some(value)
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn waits_for_login(label: &str) -> String {
    format!("{label} waits for you to log in. Log in there, then try again")
}

fn not_connected(label: &str) -> String {
    format!("{label} is not connected. Connect it, then try again")
}

/// Reads `tailscale status --json`.
fn read_tailscale(status: &Value) -> Result<Vec<Device>, String> {
    match text(status, "BackendState") {
        "Running" => {}
        "NeedsLogin" => return Err(waits_for_login("Tailscale")),
        "NeedsMachineAuth" => {
            return Err(
                "Tailscale waits for an administrator to approve this computer".to_string(),
            );
        }
        _ => return Err(not_connected("Tailscale")),
    }
    let names_work = status
        .pointer("/CurrentTailnet/MagicDNSEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let network = text(&status["CurrentTailnet"], "MagicDNSSuffix").trim_matches('.');
    let network = format!(".{}", network.to_lowercase());
    let user = status.pointer("/Self/UserID");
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
        // One that somebody shared has the name of the other network, which is shown in full.
        let is_of_network = full_name
            .as_deref()
            .is_some_and(|name| network.len() > 1 && name.to_lowercase().ends_with(&network));
        // One with a tag belongs to the network, not to a user.
        let has_tag = peer
            .get("Tags")
            .and_then(Value::as_array)
            .is_some_and(|t| !t.is_empty());
        let name = full_name
            .as_deref()
            .map(|name| {
                if is_of_network {
                    short_name(name)
                } else {
                    name
                }
            })
            .or(address.as_deref())?
            .to_string();
        let host = full_name.filter(|_| names_work).or(address)?;
        let id = text(peer, "ID");
        Some(Device {
            id: (!id.is_empty()).then(|| id.to_string())?,
            name,
            host,
            system: known_system(text(peer, "OS")),
            online: Some(peer.get("Online") == Some(&Value::Bool(true))),
            own: is_of_network && (has_tag || (user.is_some() && peer.get("UserID") == user)),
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
            // It does not say whose a device is, and has none of other networks.
            own: true,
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
    source.validate().map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut states = BTreeMap::new();
    for device in devices(source.network, timeout).await? {
        if device.is_handheld() {
            continue;
        }
        let entry = device.entry(source);
        let state = DeviceState {
            online: device.online,
            own: device.own,
        };
        states.insert(stable_connection_id(base, &entry), state);
        entries.push(entry);
    }
    if entries.is_empty() {
        // While a network starts it may know none: what the user changed in them must not go.
        return Err(format!("{} lists no other device", source.network.label()));
    }
    Ok(DynamicFolderResult {
        entries,
        warnings: Vec::new(),
        duration: start.elapsed(),
        keep_unlisted_standalone: false,
        folders: Vec::new(),
        devices: states,
    })
}

/// Reads at most `limit` bytes. The rest is not read, which ends the program.
async fn read_some(
    pipe: Option<impl tokio::io::AsyncRead + Unpin>,
    limit: u64,
) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut read = Vec::new();
    if let Some(pipe) = pipe {
        pipe.take(limit).read_to_end(&mut read).await?;
    }
    Ok(read)
}

/// Asks the program of the network for the other devices.
///
/// # Errors
///
/// Returns whether the program is missing, not running or not logged in.
pub async fn devices(network: MeshNetwork, timeout: Duration) -> Result<Vec<Device>, String> {
    let label = network.label();
    let program = find_program(network).ok_or_else(|| {
        format!("{label} is not installed on this computer. Install and connect it, then try again")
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
    let run = async {
        let mut child = command.spawn()?;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let (out, err) = tokio::try_join!(read_some(out, MAX_OUTPUT), read_some(err, 4096))?;
        Ok::<_, std::io::Error>((child.wait().await?, out, err))
    };
    let (status, out, err) = tokio::time::timeout(timeout, run)
        .await
        .map_err(|_| format!("{label} did not answer in time"))?
        .map_err(|e| format!("{label} could not be started: {e}"))?;
    if !status.success() {
        let said = String::from_utf8_lossy(&err);
        let said = said.lines().map(str::trim).find(|line| !line.is_empty());
        return Err(match said {
            Some(said) => {
                let said: String = said.chars().take(300).collect();
                format!("{label} could not list the devices: {said}")
            }
            None => format!("{label} is not running. Start it, then try again"),
        });
    }
    read_status(network, &String::from_utf8_lossy(&out))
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
            .filter(|d| !d.is_handheld())
            .map(|d| {
                let entry = d.entry(source);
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
        let source = MeshSource::new(MeshNetwork::Tailscale);
        let found = listed(&source, TAILSCALE);
        assert_eq!(
            found,
            [
                row("100.64.0.5", "100.64.0.5", "ssh", Some(true)),
                row("office", "office.example.ts.net", "rdp", Some(false)),
                row("web", "web.example.ts.net", "ssh", Some(true)),
            ]
        );
        // Without the names of the network the addresses are left.
        let output = TAILSCALE.replace("\"MagicDNSEnabled\": true", "\"MagicDNSEnabled\": false");
        assert_eq!(listed(&source, &output)[2].1, "100.64.0.1");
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
        assert!(tailscale("NeedsMachineAuth").contains("administrator"));
        let text = "Daemon status: NeedsLogin\n\nRun UP command to log in";
        assert!(of(MeshNetwork::Netbird, text).contains("log in"));
        assert!(of(MeshNetwork::Netbird, r#"{"daemonStatus":"Idle"}"#).contains("not connected"));
        assert!(of(MeshNetwork::Netbird, "nonsense").contains("could not be read"));
    }

    /// What a refresh of a folder with `devices` leaves of `old`.
    struct Folder {
        source: MeshSource,
        connections: Vec<Connection>,
        applied: BTreeMap<Uuid, AppliedDevice>,
    }

    impl Folder {
        fn new() -> Self {
            let mut source = MeshSource::new(MeshNetwork::Tailscale);
            source.username = Some("ada".into());
            source.rdp_username = Some("Administrator".into());
            Self {
                source,
                connections: Vec::new(),
                applied: BTreeMap::new(),
            }
        }

        fn read(&mut self, devices: &[Device]) {
            let base = Uuid::from_u128(7);
            let mut states = BTreeMap::new();
            let mut planned = Vec::new();
            for device in devices {
                let entry = device.entry(&self.source);
                let state = DeviceState {
                    online: device.online,
                    own: device.own,
                };
                states.insert(stable_connection_id(base, &entry), state);
                planned.push(entry_to_connection(&entry, base));
            }
            let old = &self.connections;
            self.applied = settle(&mut planned, old, &self.source, &states, &self.applied);
            self.connections = planned;
        }

        fn login(&self, index: usize) -> (&str, Option<&str>, &PasswordSource) {
            let c = &self.connections[index];
            (
                c.protocol.as_str(),
                c.username.as_deref(),
                &c.password_source,
            )
        }
    }

    fn device(id: &str, system: &str) -> Device {
        Device {
            id: id.into(),
            name: "office".into(),
            host: "office.example".into(),
            system: Some(system.into()),
            online: Some(true),
            own: true,
        }
    }

    #[test]
    fn only_ssh_has_the_login_of_the_folder() {
        let mut folder = Folder::new();
        folder.read(&[device("1", "linux"), device("2", "windows")]);
        assert_eq!(
            folder.login(0),
            ("ssh", Some("ada"), &PasswordSource::Inherit)
        );
        assert_eq!(
            folder.login(1),
            ("rdp", Some("Administrator"), &PasswordSource::Prompt)
        );
    }

    #[test]
    fn a_refresh_keeps_what_the_user_changed_and_the_rest_follows_the_folder() {
        let mut folder = Folder::new();
        folder.read(&[device("1", "linux")]);
        folder.source.username = Some("grace".into());
        folder.read(&[device("1", "linux")]);
        assert_eq!(folder.login(0).1, Some("grace"));

        let edited = &mut folder.connections[0];
        edited.name = "My server".into();
        edited.port = 2222;
        edited.username = Some("root".into());
        edited.password_source = PasswordSource::Vault;
        edited.is_pinned = true;
        for _ in 0..2 {
            folder.read(&[device("1", "linux")]);
            let kept = &folder.connections[0];
            assert_eq!((kept.name.as_str(), kept.port), ("My server", 2222));
            assert!(kept.is_pinned);
            assert_eq!(
                folder.login(0),
                ("ssh", Some("root"), &PasswordSource::Vault)
            );
        }

        // At another address the login of the user stays behind, and that of the folder too.
        let mut moved = device("1", "linux");
        moved.host = "other.example".into();
        folder.read(&[moved]);
        assert_eq!(
            folder.login(0),
            ("ssh", Some("grace"), &PasswordSource::Prompt)
        );
        assert_eq!(folder.connections[0].host, "other.example");
    }

    #[test]
    fn a_device_that_comes_back_does_not_get_a_login_it_was_refused() {
        let mut folder = Folder::new();
        let both = [device("1", "linux"), device("2", "linux")];
        folder.read(&both);
        use_folder_login(&mut folder.connections[0], false);
        // It is away for more than one refresh.
        folder.read(&[]);
        folder.read(&[]);
        folder.read(&both);
        assert_eq!(folder.login(0).2, &PasswordSource::Prompt);
        assert_eq!(folder.login(1).2, &PasswordSource::Inherit);

        // Allowed again, it has the login when it is back as well.
        use_folder_login(&mut folder.connections[0], true);
        folder.read(&[]);
        folder.read(&both);
        assert_eq!(folder.login(0).2, &PasswordSource::Inherit);
    }

    #[test]
    fn a_protocol_from_the_editor_stays() {
        let mut folder = Folder::new();
        folder.read(&[device("1", "linux")]);
        let telnet = Connection::new_telnet("office".into(), "office.example".into(), 23);
        let edited = &mut folder.connections[0];
        edited.protocol = telnet.protocol;
        edited.protocol_config = telnet.protocol_config;
        edited.port = 23;
        edited.password_source = PasswordSource::Prompt;
        for _ in 0..2 {
            folder.read(&[device("1", "linux")]);
            let kept = &folder.connections[0];
            assert_eq!((kept.protocol.as_str(), kept.port), ("telnet", 23));
            assert!(matches!(kept.protocol_config, ProtocolConfig::Telnet(_)));
        }
    }

    #[test]
    fn a_saved_password_does_not_follow_the_name() {
        let mut folder = Folder::new();
        folder.read(&[device("1", "windows")]);
        folder.connections[0].password_source = PasswordSource::Vault;
        folder.read(&[device("1", "windows"), device("2", "windows")]);
        assert_eq!(folder.login(0).2, &PasswordSource::Vault);
        assert_eq!(folder.login(1).2, &PasswordSource::Prompt);
        folder.read(&[device("2", "windows")]);
        assert_eq!(folder.login(0).2, &PasswordSource::Prompt);

        // The first one gets a name that may have been that of another one.
        folder.connections[0].password_source = PasswordSource::Vault;
        let mut renamed = device("2", "windows");
        renamed.name = "server".into();
        folder.read(&[renamed]);
        assert_eq!(folder.login(0).2, &PasswordSource::Prompt);
    }

    #[test]
    fn a_device_does_not_get_the_login_by_saying_it_is_another_one() {
        let mut folder = Folder::new();
        folder.read(&[device("1", "windows")]);
        folder.read(&[device("1", "linux")]);
        assert_eq!(folder.login(0).0, "rdp");
        folder.read(&[]);
        folder.read(&[device("1", "linux")]);
        assert_eq!(folder.login(0).0, "rdp");

        let mut lent = device("3", "linux");
        lent.own = false;
        folder.read(std::slice::from_ref(&lent));
        assert_eq!(folder.login(0).2, &PasswordSource::Prompt);
        assert!(matches!(
            &folder.connections[0].protocol_config,
            ProtocolConfig::Ssh(ssh) if ssh.key_source == SshKeySource::Default
        ));
        // Another protocol is no way around it, and what the user allows stays.
        open_with(&mut folder.connections[0], &folder.source, "ssh", false);
        assert_eq!(folder.login(0).2, &PasswordSource::Prompt);
        use_folder_login(&mut folder.connections[0], true);
        folder.read(std::slice::from_ref(&lent));
        assert_eq!(folder.login(0).2, &PasswordSource::Inherit);

        // One that is given to somebody else asks again.
        lent.own = true;
        folder.read(std::slice::from_ref(&lent));
        assert_eq!(folder.login(0).2, &PasswordSource::Inherit);
        lent.own = false;
        folder.read(&[lent]);
        assert_eq!(folder.login(0).2, &PasswordSource::Prompt);
    }

    #[test]
    fn the_devices_of_others_are_known_by_their_network_and_owner() {
        let output = r#"{ "BackendState": "Running",
          "CurrentTailnet": { "MagicDNSSuffix": "mine.example", "MagicDNSEnabled": true },
          "Self": { "UserID": 1 }, "Peer": {
            "a": { "ID": "1", "UserID": 1, "DNSName": "db.mine.example.", "OS": "linux" },
            "b": { "ID": "2", "UserID": 9, "DNSName": "db.other.example.", "OS": "<b>x</b>" },
            "c": { "ID": "3", "UserID": 2, "DNSName": "laptop.mine.example." },
            "d": { "ID": "4", "UserID": 3, "DNSName": "web.mine.example.", "Tags": ["tag:web"] },
            "e": { "ID": "5", "UserID": 1, "DNSName": "db.notmine.example." } } }"#;
        let devices = read_status(MeshNetwork::Tailscale, output).expect("devices");
        let found: Vec<_> = devices.iter().map(|d| (d.name.as_str(), d.own)).collect();
        assert_eq!(
            found,
            [
                ("db", true),
                ("db.notmine.example", false),
                ("db.other.example", false),
                ("laptop", false),
                ("web", true),
            ]
        );
        assert_eq!(devices[2].system, None);
    }
}
