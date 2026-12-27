//! Dynamic folder model for script-generated connections.
//!
//! A dynamic folder executes a user-defined script that returns a JSON array
//! of connection definitions. The connections are read-only and refreshed
//! on demand or at a configurable interval.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A dynamic folder configuration attached to a [`super::ConnectionGroup`].
///
/// When a group has a `DynamicFolderConfig`, its child connections are generated
/// by executing `script` and parsing the JSON output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicFolderConfig {
    /// Shell script or command to execute (run via `sh -c`)
    pub script: String,

    /// Optional working directory for the script
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_directory: Option<PathBuf>,

    /// Auto-refresh interval in seconds (None = manual only)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_interval_secs: Option<u64>,

    /// Maximum time to wait for the script to complete
    #[serde(default = "DynamicFolderConfig::default_timeout_secs")]
    pub timeout_secs: u64,

    /// Timestamp of the last successful refresh
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_refreshed_at: Option<DateTime<Utc>>,

    /// Error message from the last failed refresh (cleared on success)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,

    /// List the guests of a Proxmox VE host instead of running `script`.
    ///
    /// When set, a refresh runs the Proxmox discovery over SSH with the
    /// folder's credentials and `script` is not used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxmox: Option<ProxmoxSource>,

    /// List the containers of a Docker host instead of running `script`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docker: Option<DockerSource>,

    /// List the namespaces and pods of a Kubernetes cluster instead of running `script`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kubernetes: Option<KubernetesSource>,

    /// List the devices of the private network this computer is in instead of running `script`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshSource>,

    /// The ordinary connections a refresh made from `standalone` entries.
    ///
    /// A later refresh removes those whose entry is gone; the others are left
    /// as the user edited them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub standalone_connections: Vec<uuid::Uuid>,

    /// The variables the last refresh gave to the connections from the folder's session
    /// settings.
    ///
    /// They tell a variable since removed from those settings apart from one the user gave to
    /// a connection.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applied_variables: Vec<String>,

    /// What the last refresh gave each device of a private network, to tell it from what the
    /// user changed there
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub applied_devices: BTreeMap<uuid::Uuid, AppliedDevice>,
}

/// The Proxmox VE host a dynamic folder lists the guests of.
///
/// The key or password comes from the folder the configuration belongs to,
/// so it is entered once and reaches both the discovery and every guest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxmoxSource {
    /// Host name or address of a node of the cluster
    pub host: String,

    /// SSH port of the host
    #[serde(default = "ProxmoxSource::default_port")]
    pub port: u16,

    /// SSH user; `pct` and `qm` need `root`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,

    /// Whether a VM the host reaches over SSH is opened through the host as
    /// jump host. When off, such a VM is only tried directly from this
    /// computer.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub ssh_through_host: bool,

    /// Whether a VM with no SSH route falls back to its serial console
    /// (`qm terminal`). When off, its connection only says how to reach it.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub serial_fallback: bool,

    /// Logging, automation, variables and the like for the sessions of the guests. Only these
    /// settings of the connection matter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Box<crate::models::Connection>>,
}

/// The Docker host a dynamic folder lists the containers of.
///
/// The key or password comes from the folder, as for a [`ProxmoxSource`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerSource {
    /// Host name or address
    pub host: String,

    /// SSH port of the host
    #[serde(default = "ProxmoxSource::default_port")]
    pub port: u16,

    /// SSH user, who may use Docker or `sudo`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,

    /// Whether the containers that are not running are listed too
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub include_stopped: bool,

    /// Logging, automation, variables and the like for the sessions in the containers. Only
    /// these settings of the connection matter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Box<crate::models::Connection>>,
}

impl DockerSource {
    /// A source for `host` with every container.
    #[must_use]
    pub fn new(host: impl Into<String>, port: u16, username: Option<String>) -> Self {
        Self {
            host: host.into(),
            port,
            username,
            include_stopped: true,
            session: None,
        }
    }

    /// Checks that the host and the user can only be read as a destination.
    ///
    /// # Errors
    ///
    /// The same as [`ProxmoxSource::validate`].
    pub fn validate(&self) -> Result<(), ProxmoxSourceError> {
        check_destination(&self.host, self.username.as_deref())
    }
}

/// The Kubernetes cluster a dynamic folder lists the pods of, through `kubectl`.
///
/// With a `host`, `kubectl` runs there over SSH. The key or password then comes from the folder
/// the configuration belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KubernetesSource {
    /// The server that has `kubectl`; this computer when unset
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,

    /// SSH port of the server
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,

    /// SSH user
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,

    /// The command to run instead of `kubectl`, such as `k3s kubectl`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kubectl: Option<String>,

    /// Kubeconfig file, where `kubectl` runs; `kubectl` looks for it itself when unset
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kubeconfig: Option<String>,

    /// Kubeconfig context; the current one when unset
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,

    /// The user or service account to act as (`--as`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_as: Option<String>,

    /// The namespaces to list; all of them when empty
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub namespaces: Vec<String>,

    /// The shell to start in a container; bash or else sh when unset
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,

    /// Whether pods that have finished are listed too
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_finished: bool,

    /// What the cluster is for, such as `production`. Only shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,

    /// How long to wait before listing again after a failure; never when unset
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_interval_secs: Option<u64>,

    /// The settings every pod's sessions get: logging, automation, variables and the like
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Box<super::Connection>>,
}

/// What a private network says of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceState {
    /// Whether it is online. `None` when the network connects to it only once it is used.
    pub online: Option<bool>,
    /// Whether it belongs to the user or to the network, and not to somebody else
    pub own: bool,
}

/// What a refresh gave the connection to a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedDevice {
    /// Its name
    pub name: String,
    /// Its address
    pub host: String,
    /// What it was opened with
    pub protocol: String,
    /// Its port
    pub port: u16,
    /// The user of the folder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Whether it belonged to the user or to the network
    #[serde(default)]
    pub own: bool,
    /// Whether it had a login of its own when it was listed last, and not that of the folder
    #[serde(default)]
    pub own_login: bool,
}

impl AppliedDevice {
    /// What `connection` is before the changes of the user are put back.
    #[must_use]
    pub fn new(connection: &crate::models::Connection, own: bool) -> Self {
        Self {
            name: connection.name.clone(),
            host: connection.host.clone(),
            protocol: connection.protocol.as_str().to_string(),
            port: connection.port,
            username: connection.username.clone(),
            own,
            own_login: connection.password_source != crate::models::PasswordSource::Inherit,
        }
    }
}

/// A private network whose program can list its devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshNetwork {
    /// Tailscale, or a Headscale server used through it
    Tailscale,
    /// `NetBird`
    Netbird,
}

impl MeshNetwork {
    /// Its short name, which is also that of its program.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Tailscale => "tailscale",
            Self::Netbird => "netbird",
        }
    }

    /// Its name for people.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tailscale => "Tailscale",
            Self::Netbird => "NetBird",
        }
    }
}

/// The private network a dynamic folder lists the devices of.
///
/// The key or password for SSH comes from the folder, as for a [`ProxmoxSource`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshSource {
    /// Which network
    pub network: MeshNetwork,

    /// The user for SSH
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,

    /// The user for RDP
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rdp_username: Option<String>,

    /// Whether the devices that are offline are listed too
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub show_offline: bool,

    /// Logging, automation, variables and the like for the sessions. Only these settings of the
    /// connection matter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Box<crate::models::Connection>>,
}

impl MeshSource {
    /// A source for `network` with every device.
    #[must_use]
    pub const fn new(network: MeshNetwork) -> Self {
        Self {
            network,
            username: None,
            rdp_username: None,
            show_offline: true,
            session: None,
        }
    }

    /// Checks that the users can only be read as such.
    ///
    /// # Errors
    ///
    /// The same as [`ProxmoxSource::validate`].
    pub fn validate(&self) -> Result<(), ProxmoxSourceError> {
        if let Some(user) = &self.username {
            check_login_field("user", user)?;
        }
        // One of Windows may have spaces, and no command gets it.
        let rdp = self.rdp_username.as_deref().unwrap_or_default();
        if rdp.chars().any(char::is_control) {
            return Err(ProxmoxSourceError::BadCharacter("user"));
        }
        Ok(())
    }
}

/// Helper for serde defaults.
const fn default_true() -> bool {
    true
}

/// `skip_serializing_if` helper: leaves the default (`true`) out of the file.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "signature fixed by serde's skip_serializing_if"
)]
const fn is_true(value: &bool) -> bool {
    *value
}

/// Why a Proxmox VE or Docker host or its user cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProxmoxSourceError {
    /// No host was given.
    #[error("The host is empty")]
    EmptyHost,
    /// The field starts with "-", which ssh would read as an option.
    #[error("The {0} must not start with \"-\"")]
    LeadingDash(&'static str),
    /// The field holds whitespace or a control character.
    #[error("The {0} must not contain spaces or control characters")]
    BadCharacter(&'static str),
}

fn check_destination(host: &str, username: Option<&str>) -> Result<(), ProxmoxSourceError> {
    if host.is_empty() {
        return Err(ProxmoxSourceError::EmptyHost);
    }
    check_login_field("host", host)?;
    username.map_or(Ok(()), |user| check_login_field("user", user))
}

/// Checks one field that ends up in ssh's destination.
fn check_login_field(field: &'static str, value: &str) -> Result<(), ProxmoxSourceError> {
    if value.starts_with('-') {
        return Err(ProxmoxSourceError::LeadingDash(field));
    }
    if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ProxmoxSourceError::BadCharacter(field));
    }
    Ok(())
}

impl ProxmoxSource {
    /// Checks that the host and the user can only be read as a destination.
    ///
    /// The source comes from the folder's config, which can be edited by hand
    /// or imported, so this runs before every refresh as well as where the
    /// user types it.
    ///
    /// # Errors
    ///
    /// Returns which field is wrong: an empty host, or a host or user that
    /// starts with "-" or holds whitespace or a control character.
    pub fn validate(&self) -> Result<(), ProxmoxSourceError> {
        check_destination(&self.host, self.username.as_deref())
    }

    /// A source for `host` with the default port and routes.
    #[must_use]
    pub fn new(host: impl Into<String>, port: u16, username: Option<String>) -> Self {
        Self {
            host: host.into(),
            port,
            username,
            ssh_through_host: true,
            serial_fallback: true,
            session: None,
        }
    }

    /// The SSH port used when none is set.
    #[must_use]
    pub const fn default_port() -> u16 {
        22
    }
}

impl DynamicFolderConfig {
    /// Creates a new dynamic folder config with the given script
    #[must_use]
    pub fn new(script: String) -> Self {
        Self {
            script,
            working_directory: None,
            refresh_interval_secs: None,
            timeout_secs: Self::default_timeout_secs(),
            last_refreshed_at: None,
            last_error: None,
            proxmox: None,
            docker: None,
            kubernetes: None,
            mesh: None,
            standalone_connections: Vec::new(),
            applied_variables: Vec::new(),
            applied_devices: BTreeMap::new(),
        }
    }

    /// The settings for the sessions of the folder's connections, when it has some.
    pub fn session_mut(&mut self) -> Option<&mut crate::models::Connection> {
        let guests = self.proxmox.as_mut().and_then(|s| s.session.as_deref_mut());
        let containers = self.docker.as_mut().and_then(|s| s.session.as_deref_mut());
        let devices = self.mesh.as_mut().and_then(|s| s.session.as_deref_mut());
        let pods = self.kubernetes.as_mut();
        guests
            .or(containers)
            .or(devices)
            .or_else(|| pods.and_then(|s| s.session.as_deref_mut()))
    }

    /// Default script timeout: 30 seconds
    #[must_use]
    pub const fn default_timeout_secs() -> u64 {
        30
    }

    /// Returns the refresh interval as a `Duration`, if configured
    #[must_use]
    pub fn refresh_interval(&self) -> Option<Duration> {
        self.refresh_interval_secs.map(Duration::from_secs)
    }

    /// Returns the timeout as a `Duration`
    #[must_use]
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_secs)
    }
}

/// A single connection entry returned by a dynamic folder script.
///
/// Scripts output a JSON array of these objects. Only `name` and `host`
/// are required; everything else has sensible defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DynamicConnectionEntry {
    /// Connection display name (required)
    pub name: String,

    /// Hostname or IP address (required)
    pub host: String,

    /// Port number (defaults to protocol default)
    #[serde(default)]
    pub port: Option<u16>,

    /// Protocol: "ssh", "rdp", "vnc", "telnet", etc. (default: "ssh")
    #[serde(default = "DynamicConnectionEntry::default_protocol")]
    pub protocol: String,

    /// Username for authentication
    #[serde(default)]
    pub username: Option<String>,

    /// Sub-group path within the dynamic folder (e.g. "web-servers/production")
    #[serde(default)]
    pub group: Option<String>,

    /// Tags for filtering
    #[serde(default)]
    pub tags: Vec<String>,

    /// Optional description
    #[serde(default)]
    pub description: Option<String>,

    /// Full protocol-specific configuration, in the native RustConn
    /// [`ProtocolConfig`](super::ProtocolConfig) shape (issue
    /// [#410](https://github.com/totoshko88/RustConn/issues/410)).
    ///
    /// When present it is the base configuration the generated connection is
    /// built from, so a script can set anything the connection editor can — an
    /// SSH `startup_command` (e.g. `tmux new-session -A -s my-session`), an
    /// `auth_method`, RDP display options, and so on — instead of being limited
    /// to host/port/username. The JSON is the same tagged shape the config file
    /// uses, e.g. `{"type": "Ssh", "startup_command": "...", "auth_method":
    /// "agent"}`.
    ///
    /// When absent (the default, and every entry written before this field
    /// existed), the connection is built from the protocol defaults exactly as
    /// before. When present, its tag decides the protocol; the `protocol`
    /// string is then only used to warn on a mismatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_config: Option<super::ProtocolConfig>,

    /// Take the password (and, for SSH, the key) from the dynamic folder
    /// instead of leaving the connection without credentials.
    ///
    /// Off by default, so every entry written before this field existed is
    /// built as before. When on, the connection's password source is
    /// `Inherit` and an SSH key source left at its default becomes `Inherit`,
    /// so credentials set once on the folder reach every generated connection.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inherit_credentials: bool,

    /// Icon of the generated connection, as in the connection editor's
    /// **Icon** field: an icon name such as `computer-symbolic` or an emoji.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,

    /// Icon of the sub-folder the entry lands in (the last segment of its
    /// `group` path). A sub-folder that already has an icon keeps it, so one
    /// the user picked is never overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_icon: Option<String>,
    /// Whether the connection is listed in the Jump Host pickers. Unset keeps
    /// the default (listed); a script whose connections are no gateway (a
    /// guest console, say) sets `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_as_jump_host: Option<bool>,

    /// A stable identity for the entry, such as a guest id. When set, the
    /// connection's id comes from it (and the folder) instead of from the
    /// name, host and protocol, so a connection whose address or name changes
    /// between refreshes is still the same connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stable_id: Option<String>,

    /// The `name` of another entry in the same output to use as this SSH
    /// connection's jump host. Resolved to that entry's connection on each
    /// refresh; a name no entry has is ignored with a warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump_host: Option<String>,

    /// Automation of the connection (expect rules and the rest of the
    /// editor's **Automation** tab), in the native
    /// [`AutomationConfig`](super::AutomationConfig) shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<super::AutomationConfig>,

    /// Make an ordinary connection instead of a generated one.
    ///
    /// The first refresh that lists the entry creates the connection; later
    /// ones leave it as the user edits it (startup command, credentials,
    /// automation and the rest) and remove it once the entry is no longer
    /// listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub standalone: bool,
}

impl DynamicConnectionEntry {
    fn default_protocol() -> String {
        "ssh".to_string()
    }
}

/// Result of executing a dynamic folder script
#[derive(Debug, Clone)]
pub struct DynamicFolderResult {
    /// Successfully parsed connection entries
    pub entries: Vec<DynamicConnectionEntry>,

    /// Warnings encountered during parsing (non-fatal)
    pub warnings: Vec<String>,

    /// Execution duration
    pub duration: Duration,

    /// Whether the source could not say which standalone entries are gone
    /// (a Proxmox host whose node list could not be read): the refresh then
    /// keeps the standalone connections it made before instead of deleting
    /// the ones missing from `entries`.
    pub keep_unlisted_standalone: bool,

    /// Sub-folders to show even when no entry is in them, such as an empty namespace
    pub folders: Vec<String>,

    /// What a private network says of its devices, by the id of their connection
    pub devices: BTreeMap<uuid::Uuid, DeviceState>,
}

#[cfg(test)]
mod tests {
    use super::{ProxmoxSource, ProxmoxSourceError};

    #[test]
    fn a_proxmox_host_or_user_cannot_pass_for_an_ssh_option() {
        let source =
            |host: &str, user: Option<&str>| ProxmoxSource::new(host, 22, user.map(str::to_string));
        assert_eq!(source("pve.lan", Some("root")).validate(), Ok(()));
        assert_eq!(source("192.0.2.10", None).validate(), Ok(()));
        assert_eq!(
            source("", Some("root")).validate(),
            Err(ProxmoxSourceError::EmptyHost)
        );
        assert_eq!(
            source("-oProxyCommand=x", Some("root")).validate(),
            Err(ProxmoxSourceError::LeadingDash("host"))
        );
        assert_eq!(
            source("pve.lan", Some("-lroot")).validate(),
            Err(ProxmoxSourceError::LeadingDash("user"))
        );
        assert_eq!(
            source("pve.lan\n-o", Some("root")).validate(),
            Err(ProxmoxSourceError::BadCharacter("host"))
        );
        assert_eq!(
            source("pve.lan", Some("root user")).validate(),
            Err(ProxmoxSourceError::BadCharacter("user"))
        );
    }
}
