//! Full per-connection detail load/save and pre-save TCP test for Nook's
//! 6-section Connection Editor modal (`Basic`, `Protocol`, `Variables & Data`,
//! `Logging`, `Automation`, `Advanced`).

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::Utc;
use rustconn_core::activity_monitor::{ActivityMonitorConfig, MonitorMode};
use rustconn_core::automation::{ConnectionTask, ExpectRule};
use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::connection::RetryConfig;
use rustconn_core::connection::knock::KnockSequence;
use rustconn_core::models::{
    CommandMacro, Connection, ConnectionThemeOverride, CustomProperty, HighlightRule,
    KubernetesConfig, MoshConfig, NetworkMode, PortForward, PortForwardDirection, PostpendCommand,
    PropertyType, ProtocolConfig, RdpAudioMode, RdpClipboardDirection, RdpConfig,
    RdpPerformanceMode, SerialBaudRate, SerialConfig, SerialDataBits, SerialFlowControl,
    SerialParity, SerialStopBits, SharedFolder, SpiceConfig, SshAuthMethod, SshConfig,
    SshKeySource, TelnetConfig, VncConfig, WebConfig, WinRmConfig, ZeroTrustConfig,
    ZeroTrustProviderConfig,
};
use rustconn_core::monitoring::MonitoringConfig;
use rustconn_core::session::LogConfig;
use rustconn_core::variables::Variable;
use rustconn_core::wol::{MacAddress, WolConfig};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cloud::CloudDto;
use crate::config_write::config_write_lock;
use crate::extras::HighlightRuleDto;
use crate::inventory::{
    InventorySnapshot, check_may_move, copy_of_connection, environment_from,
    load_inventory_with_cm, refuse_option_as_destination, stored_environment,
};
use crate::port_knock::KnockDto;
use crate::settings_ext::HostOnlineCheckDto;
use crate::spice_viewer::SpiceOptionsDto;
use crate::vault::{
    ensure_backend_profile, native_system_keyring_backend, parse_backend_type,
    parse_password_source, password_source_to_str,
};

/// Local variable entry DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LocalVarDto {
    pub(crate) name: String,
    pub(crate) value: String,
    #[serde(default)]
    pub(crate) is_secret: bool,
    #[serde(default)]
    pub(crate) description: Option<String>,
}

/// Custom property entry DTO (`text`, `url`, `protected`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CustomPropDto {
    pub(crate) name: String,
    pub(crate) value: String,
    #[serde(default = "default_prop_type")]
    pub(crate) property_type: String,
}

fn default_prop_type() -> String {
    "text".to_string()
}

/// Expect rule entry DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ExpectRuleDto {
    pub(crate) id: String,
    pub(crate) pattern: String,
    pub(crate) response: String,
    #[serde(default)]
    pub(crate) priority: i32,
    #[serde(default = "default_true")]
    pub(crate) enabled: bool,
    /// Answers only the first time in a session.
    #[serde(default = "default_true")]
    pub(crate) one_shot: bool,
}

impl From<&ExpectRule> for ExpectRuleDto {
    fn from(rule: &ExpectRule) -> Self {
        Self {
            id: rule.id.to_string(),
            pattern: rule.pattern.clone(),
            response: rule.response.clone(),
            priority: rule.priority,
            enabled: rule.enabled,
            one_shot: rule.one_shot,
        }
    }
}

/// A port that an SSH connection forwards (`local`, `remote` or `dynamic`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PortForwardDto {
    pub(crate) direction: PortForwardDirection,
    pub(crate) local_port: u16,
    #[serde(default)]
    pub(crate) remote_host: String,
    #[serde(default)]
    pub(crate) remote_port: u16,
}

impl From<&PortForward> for PortForwardDto {
    fn from(forward: &PortForward) -> Self {
        Self {
            direction: forward.direction.clone(),
            local_port: forward.local_port,
            remote_host: forward.remote_host.clone(),
            remote_port: forward.remote_port,
        }
    }
}

/// A folder of this computer that an RDP session can use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SharedFolderDto {
    pub(crate) path: String,
    /// The name of the drive in the session.
    pub(crate) name: String,
}

impl From<&SharedFolder> for SharedFolderDto {
    fn from(folder: &SharedFolder) -> Self {
        Self {
            path: folder.local_path.to_string_lossy().into_owned(),
            name: folder.share_name.clone(),
        }
    }
}

/// Checks the shared folders of the form.
fn shared_folders(input: &[SharedFolderDto]) -> Result<Vec<SharedFolder>, String> {
    let mut folders: Vec<SharedFolder> = Vec::with_capacity(input.len());
    for dto in input {
        let path = dto.path.trim();
        if path.is_empty() {
            return Err("Choose the folder to share".to_string());
        }
        let name = dto.name.trim();
        let name = if name.is_empty() {
            std::path::Path::new(path)
                .file_name()
                .map_or_else(|| "Nook".to_string(), |n| n.to_string_lossy().into_owned())
        } else {
            name.to_string()
        };
        if folders
            .iter()
            .any(|f| f.share_name.eq_ignore_ascii_case(&name))
        {
            return Err(format!("Two shared folders have the name '{name}'"));
        }
        folders.push(SharedFolder {
            local_path: path.into(),
            share_name: name,
        });
    }
    Ok(folders)
}

/// The choices of the form that only RDP has.
fn apply_rdp_fields(rdp: &mut RdpConfig, input: &ConnectionDetailDto) -> Result<(), String> {
    rdp.ignore_certificate = input.rdp_ignore_cert;
    rdp.disable_nla = input.rdp_disable_nla;
    rdp.keyboard_layout = input.rdp_keyboard_layout;
    rdp.view_only = input.view_only;
    // Sound left on the server, which the form does not offer, stays as it was.
    if input.rdp_audio != (rdp.effective_audio_mode() == RdpAudioMode::Local) {
        rdp.set_audio_mode(if input.rdp_audio {
            RdpAudioMode::Local
        } else {
            RdpAudioMode::None
        });
    }
    rdp.performance_mode = input.rdp_performance;
    rdp.admin_session = input.rdp_admin_session;
    if input.rdp_clipboard != rdp.effective_clipboard_direction() {
        rdp.set_clipboard_direction(input.rdp_clipboard);
    }
    rdp.shared_folders = shared_folders(&input.rdp_shared_folders)?;
    Ok(())
}

/// How the line of a serial console is set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SerialLineDto {
    pub(crate) baud_rate: SerialBaudRate,
    pub(crate) data_bits: SerialDataBits,
    pub(crate) stop_bits: SerialStopBits,
    pub(crate) parity: SerialParity,
    pub(crate) flow_control: SerialFlowControl,
}

impl From<&SerialConfig> for SerialLineDto {
    fn from(serial: &SerialConfig) -> Self {
        Self {
            baud_rate: serial.baud_rate,
            data_bits: serial.data_bits,
            stop_bits: serial.stop_bits,
            parity: serial.parity,
            flow_control: serial.flow_control,
        }
    }
}

impl SerialLineDto {
    const fn apply(self, serial: &mut SerialConfig) {
        serial.baud_rate = self.baud_rate;
        serial.data_bits = self.data_bits;
        serial.stop_bits = self.stop_bits;
        serial.parity = self.parity;
        serial.flow_control = self.flow_control;
    }
}

/// Checks the forwarded ports of the form. An unchanged one is kept even if it is odd.
fn port_forwards(
    input: &[PortForwardDto],
    current: &[PortForward],
) -> Result<Vec<PortForward>, String> {
    let mut forwards = Vec::with_capacity(input.len());
    for dto in input {
        if let Some(same) = current.iter().find(|f| PortForwardDto::from(*f) == *dto) {
            forwards.push(same.clone());
            continue;
        }
        if dto.local_port == 0 {
            return Err("Enter the port to listen on".to_string());
        }
        let dynamic = dto.direction == PortForwardDirection::Dynamic;
        let host = dto.remote_host.trim();
        if !dynamic && (host.is_empty() || dto.remote_port == 0) {
            return Err(format!(
                "Enter the destination of the forwarded port {}",
                dto.local_port
            ));
        }
        if host.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err("Host cannot contain spaces".to_string());
        }
        // `ssh` separates the parts with colons.
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        forwards.push(PortForward {
            direction: dto.direction.clone(),
            local_port: dto.local_port,
            remote_host: if dynamic { String::new() } else { host },
            remote_port: if dynamic { 0 } else { dto.remote_port },
        });
    }
    Ok(forwards)
}

/// Command macro entry DTO.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CommandMacroDto {
    pub(crate) name: String,
    pub(crate) command: String,
    #[serde(default)]
    pub(crate) keybind: Option<String>,
    #[serde(default = "default_true")]
    pub(crate) send_newline: bool,
}

const fn default_true() -> bool {
    true
}

/// Complete 6-section connection DTO mirroring `rustconn_core::models::Connection`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "DTO mirrors RustConn Connection + SshConfig + LogConfig independent boolean flags 1:1"
)]
pub(crate) struct ConnectionDetailDto {
    pub(crate) id: Option<String>,

    // 1. Basic
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) icon: Option<String>,
    pub(crate) protocol: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    #[serde(default = "default_network_mode")]
    pub(crate) network_mode: String,
    #[serde(default = "default_true")]
    pub(crate) offer_as_jump_host: bool,
    #[serde(default)]
    pub(crate) username: Option<String>,
    #[serde(default)]
    pub(crate) domain: Option<String>,
    #[serde(default = "default_password_source")]
    pub(crate) password_source: String,
    #[serde(default)]
    pub(crate) secret_backend: Option<String>,
    #[serde(default)]
    pub(crate) secret_backend_off: bool,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
    #[serde(default)]
    pub(crate) group_id: Option<String>,
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) environment: Option<String>,

    // 2. Protocol (SSH / RDP / VNC)
    #[serde(default = "default_ssh_auth")]
    pub(crate) ssh_auth_method: String,
    #[serde(default)]
    pub(crate) ssh_key_path: Option<String>,
    #[serde(default)]
    pub(crate) ssh_jump_host_id: Option<String>,
    #[serde(default)]
    pub(crate) ssh_proxy_jump: Option<String>,
    #[serde(default)]
    pub(crate) ssh_proxy_command: Option<String>,
    #[serde(default)]
    pub(crate) ssh_identities_only: bool,
    #[serde(default)]
    pub(crate) ssh_use_control_master: bool,
    #[serde(default)]
    pub(crate) ssh_keep_alive_interval: u32,
    #[serde(default = "default_keep_alive_count")]
    pub(crate) ssh_keep_alive_count_max: u32,
    #[serde(default)]
    pub(crate) ssh_agent_forwarding: bool,
    #[serde(default)]
    pub(crate) ssh_waypipe: bool,
    #[serde(default)]
    pub(crate) ssh_x11_forwarding: bool,
    #[serde(default)]
    pub(crate) ssh_compression: bool,
    #[serde(default)]
    pub(crate) ssh_verbose: bool,
    #[serde(default)]
    pub(crate) ssh_mptcp: bool,
    #[serde(default)]
    pub(crate) ssh_startup_command: Option<String>,
    #[serde(default)]
    pub(crate) ssh_port_forwards: Vec<PortForwardDto>,
    /// Plays the sound of the remote computer here.
    #[serde(default)]
    pub(crate) rdp_audio: bool,
    #[serde(default)]
    pub(crate) rdp_shared_folders: Vec<SharedFolderDto>,
    #[serde(default)]
    pub(crate) rdp_performance: RdpPerformanceMode,
    #[serde(default)]
    pub(crate) rdp_clipboard: RdpClipboardDirection,
    #[serde(default)]
    pub(crate) rdp_admin_session: bool,
    #[serde(default)]
    pub(crate) serial_line: SerialLineDto,
    #[serde(default)]
    pub(crate) spice: SpiceOptionsDto,
    #[serde(default)]
    pub(crate) cloud: CloudDto,
    #[serde(default)]
    pub(crate) winrm_use_ssl: bool,
    /// Accept any certificate. Only the PowerShell of Windows checks it at all.
    #[serde(default)]
    pub(crate) winrm_ignore_cert: bool,
    #[serde(default)]
    pub(crate) rdp_ignore_cert: bool,
    #[serde(default)]
    pub(crate) rdp_disable_nla: bool,
    #[serde(default)]
    pub(crate) rdp_keyboard_layout: Option<u32>,
    #[serde(default)]
    pub(crate) view_only: bool,
    #[serde(default = "default_true")]
    pub(crate) vnc_scaling: bool,

    // 3. Variables & Data
    #[serde(default)]
    pub(crate) local_variables: Vec<LocalVarDto>,
    #[serde(default)]
    pub(crate) custom_properties: Vec<CustomPropDto>,

    // 4. Logging
    #[serde(default)]
    pub(crate) log_enabled: bool,
    #[serde(default = "default_log_template")]
    pub(crate) log_path_template: String,
    #[serde(default = "default_timestamp_fmt")]
    pub(crate) log_timestamp_format: String,
    #[serde(default = "default_log_max_size")]
    pub(crate) log_max_size_mb: u32,
    #[serde(default = "default_log_retention")]
    pub(crate) log_retention_days: u32,
    #[serde(default)]
    pub(crate) log_max_files: u32,
    #[serde(default = "default_true")]
    pub(crate) log_activity: bool,
    #[serde(default)]
    pub(crate) log_input: bool,
    /// Off only when the user turned it off, see `LogConfig::omit_output`.
    #[serde(default = "default_true")]
    pub(crate) log_output: bool,
    #[serde(default)]
    pub(crate) log_timestamps: bool,

    // 5. Automation
    #[serde(default)]
    pub(crate) auto_username_prompt: Option<String>,
    #[serde(default)]
    pub(crate) auto_password_prompt: Option<String>,
    #[serde(default)]
    pub(crate) auto_login_timeout_secs: u32,
    #[serde(default)]
    pub(crate) expect_rules: Vec<ExpectRuleDto>,
    #[serde(default)]
    pub(crate) auto_scripts: Vec<String>,
    #[serde(default)]
    pub(crate) command_macros: Vec<CommandMacroDto>,
    #[serde(default)]
    pub(crate) pre_connect_command: Option<String>,
    #[serde(default)]
    pub(crate) post_disconnect_command: Option<String>,
    #[serde(default)]
    pub(crate) output_filter_command: Option<String>,
    #[serde(default)]
    pub(crate) output_filter_enabled: bool,

    // 6. Advanced
    #[serde(default)]
    pub(crate) theme_bg: Option<String>,
    #[serde(default)]
    pub(crate) theme_fg: Option<String>,
    #[serde(default)]
    pub(crate) theme_cursor: Option<String>,
    #[serde(default = "default_monitoring_override")]
    pub(crate) monitoring_override: String,
    #[serde(default)]
    pub(crate) session_recording_enabled: bool,
    #[serde(default = "default_activity_override")]
    pub(crate) activity_mode: String,
    #[serde(default)]
    pub(crate) retry_enabled: bool,
    #[serde(default = "default_retry_attempts")]
    pub(crate) retry_max_attempts: u32,
    #[serde(default)]
    pub(crate) skip_port_check: bool,
    #[serde(default)]
    pub(crate) port_knock_sequence: Option<String>,
    #[serde(default = "default_knock_delay_ms")]
    pub(crate) port_knock_delay_ms: u32,
    #[serde(default = "default_knock_settle_ms")]
    pub(crate) port_knock_settle_ms: u32,
    #[serde(default)]
    pub(crate) wol_mac_address: Option<String>,
    #[serde(default = "default_wol_broadcast")]
    pub(crate) wol_broadcast_address: String,
    #[serde(default = "default_wol_port")]
    pub(crate) wol_port: u16,
    #[serde(default)]
    pub(crate) highlight_rules: Vec<HighlightRuleDto>,
}

/// Result returned when saving a full connection detail.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SaveConnectionDetailResult {
    pub(crate) connection_id: String,
    pub(crate) inventory: InventorySnapshot,
}

fn default_network_mode() -> String {
    "inherit".to_string()
}

fn default_password_source() -> String {
    "prompt".to_string()
}

fn default_ssh_auth() -> String {
    "password".to_string()
}

const fn default_keep_alive_count() -> u32 {
    3
}

fn default_log_template() -> String {
    "${connection_name}_${date}.log".to_string()
}

fn default_timestamp_fmt() -> String {
    "%Y-%m-%d %H:%M:%S".to_string()
}

const fn default_log_max_size() -> u32 {
    10
}

const fn default_log_retention() -> u32 {
    30
}

fn default_monitoring_override() -> String {
    "inherit".to_string()
}

fn default_activity_override() -> String {
    "inherit".to_string()
}

const fn default_retry_attempts() -> u32 {
    3
}

fn default_wol_broadcast() -> String {
    "255.255.255.255".to_string()
}

const fn default_wol_port() -> u16 {
    9
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

const fn ssh_auth_to_str(m: &SshAuthMethod) -> &'static str {
    match m {
        SshAuthMethod::Password => "password",
        SshAuthMethod::PublicKey => "public_key",
        SshAuthMethod::KeyboardInteractive => "keyboard_interactive",
        SshAuthMethod::Agent => "agent",
        SshAuthMethod::SecurityKey => "security_key",
    }
}

fn str_to_ssh_auth(s: &str) -> SshAuthMethod {
    match s.trim().to_ascii_lowercase().as_str() {
        "public_key" | "key" => SshAuthMethod::PublicKey,
        "keyboard_interactive" | "interactive" => SshAuthMethod::KeyboardInteractive,
        "agent" => SshAuthMethod::Agent,
        "security_key" => SshAuthMethod::SecurityKey,
        _ => SshAuthMethod::Password,
    }
}

const fn prop_type_to_str(t: PropertyType) -> &'static str {
    match t {
        PropertyType::Text => "text",
        PropertyType::Url => "url",
        PropertyType::Protected => "protected",
    }
}

fn str_to_prop_type(s: &str) -> PropertyType {
    match s.trim().to_ascii_lowercase().as_str() {
        "url" => PropertyType::Url,
        "protected" => PropertyType::Protected,
        _ => PropertyType::Text,
    }
}

const fn default_knock_delay_ms() -> u32 {
    100
}

const fn default_knock_settle_ms() -> u32 {
    200
}

fn format_knock_sequence(seq: &KnockSequence) -> String {
    seq.knocks
        .iter()
        .map(|k| match k.protocol {
            rustconn_core::connection::knock::KnockProtocol::Tcp => k.port.to_string(),
            rustconn_core::connection::knock::KnockProtocol::Udp => format!("{}/udp", k.port),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Loads the complete 6-section detail DTO for an existing saved connection.
pub(crate) fn get_connection_detail(connection_id: &str) -> Result<ConnectionDetailDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    get_connection_detail_with_cm(&cm, connection_id)
}

pub(crate) fn get_connection_detail_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<ConnectionDetailDto, String> {
    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let conn = connections
        .iter()
        .find(|c| c.id == target_id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
    Ok(connection_to_detail(conn))
}

#[expect(
    clippy::too_many_lines,
    reason = "maps all 6 connection detail sections to a flat IPC DTO"
)]
pub(crate) fn connection_to_detail(conn: &Connection) -> ConnectionDetailDto {
    let ssh = match &conn.protocol_config {
        ProtocolConfig::Ssh(cfg) | ProtocolConfig::Sftp(cfg) => Some(cfg),
        _ => None,
    };
    let (rdp_ignore_cert, rdp_disable_nla, view_only, vnc_scaling) = match &conn.protocol_config {
        ProtocolConfig::Rdp(r) => (r.ignore_certificate, r.disable_nla, r.view_only, true),
        ProtocolConfig::Vnc(v) => (false, false, v.view_only, v.scaling),
        _ => (false, false, false, true),
    };

    let mut local_variables: Vec<LocalVarDto> = conn
        .local_variables
        .values()
        .map(|v| LocalVarDto {
            name: v.name.clone(),
            value: v.value.clone(),
            is_secret: v.is_secret,
            description: v.description.clone(),
        })
        .collect();
    local_variables.sort_by(|a, b| a.name.cmp(&b.name));

    let custom_properties = conn
        .custom_properties
        .iter()
        .map(|p| CustomPropDto {
            name: p.name.clone(),
            value: p.value.clone(),
            property_type: prop_type_to_str(p.property_type).to_string(),
        })
        .collect();

    let log = conn.log_config.clone().unwrap_or_default();

    let expect_rules = conn
        .automation
        .expect_rules
        .iter()
        .map(ExpectRuleDto::from)
        .collect();

    let command_macros = conn
        .automation
        .command_macros
        .iter()
        .map(|m| CommandMacroDto {
            name: m.name.clone(),
            command: m.command.clone(),
            keybind: m.keybind.clone(),
            send_newline: m.send_newline,
        })
        .collect();

    let monitoring_override = match conn.monitoring_config.as_ref().and_then(|c| c.enabled) {
        None => "inherit",
        Some(true) => "enabled",
        Some(false) => "disabled",
    }
    .to_string();

    let activity_mode = match conn.activity_monitor_config.as_ref().and_then(|a| a.mode) {
        None => "inherit",
        Some(MonitorMode::Off) => "off",
        Some(MonitorMode::Activity) => "activity",
        Some(MonitorMode::Silence) => "silence",
        Some(MonitorMode::Command) => "command",
    }
    .to_string();

    let highlight_rules = conn
        .highlight_rules
        .iter()
        .map(|r| HighlightRuleDto {
            id: r.id.to_string(),
            name: r.name.clone(),
            pattern: r.pattern.clone(),
            foreground_color: r.foreground_color.clone(),
            background_color: r.background_color.clone(),
            enabled: r.enabled,
        })
        .collect();

    let rdp = match &conn.protocol_config {
        ProtocolConfig::Rdp(rdp) => Some(rdp),
        _ => None,
    };

    ConnectionDetailDto {
        id: Some(conn.id.to_string()),
        name: conn.name.clone(),
        icon: conn.icon.clone(),
        protocol: crate::cloud::protocol_name(conn).to_string(),
        host: shown_host(conn),
        port: conn.port,
        network_mode: match conn.network_mode {
            NetworkMode::Direct => "direct".to_string(),
            NetworkMode::Inherit => "inherit".to_string(),
        },
        offer_as_jump_host: conn.offer_as_jump_host,
        username: conn.username.clone(),
        domain: conn.domain.clone(),
        password_source: password_source_to_str(&conn.password_source).to_string(),
        secret_backend: conn.secret_backend.map(|id| id.to_string()),
        secret_backend_off: conn.secret_backend_off,
        tags: conn.tags.clone(),
        group_id: conn.group_id.map(|g| g.to_string()),
        description: conn.description.clone(),
        environment: stored_environment(&conn.environment),
        ssh_auth_method: ssh
            .map_or("password", |s| ssh_auth_to_str(&s.auth_method))
            .to_string(),
        ssh_key_path: ssh.and_then(shown_key_path),
        ssh_jump_host_id: ssh.and_then(|s| s.jump_host_id.map(|id| id.to_string())),
        ssh_proxy_jump: ssh.and_then(|s| s.proxy_jump.clone()),
        ssh_proxy_command: ssh.and_then(|s| s.proxy_command.clone()),
        ssh_identities_only: ssh.is_some_and(|s| s.identities_only),
        ssh_use_control_master: ssh.is_some_and(|s| s.use_control_master),
        ssh_keep_alive_interval: ssh.and_then(|s| s.keep_alive_interval).unwrap_or(0),
        ssh_keep_alive_count_max: ssh.and_then(|s| s.keep_alive_count_max).unwrap_or(3),
        ssh_agent_forwarding: ssh.is_some_and(|s| s.agent_forwarding),
        ssh_waypipe: ssh.is_some_and(|s| s.waypipe),
        ssh_x11_forwarding: ssh.is_some_and(|s| s.x11_forwarding),
        ssh_compression: ssh.is_some_and(|s| s.compression),
        ssh_verbose: ssh.is_some_and(|s| s.verbose),
        ssh_mptcp: ssh.is_some_and(|s| s.mptcp),
        ssh_startup_command: ssh.and_then(|s| s.startup_command.clone()),
        ssh_port_forwards: ssh.map_or_else(Vec::new, |s| {
            s.port_forwards.iter().map(PortForwardDto::from).collect()
        }),
        rdp_ignore_cert,
        rdp_disable_nla,
        rdp_keyboard_layout: match &conn.protocol_config {
            ProtocolConfig::Rdp(rdp) => rdp.keyboard_layout,
            _ => None,
        },
        rdp_performance: rdp.map_or_else(Default::default, |r| r.performance_mode),
        rdp_clipboard: rdp.map_or_else(Default::default, RdpConfig::effective_clipboard_direction),
        rdp_admin_session: rdp.is_some_and(|r| r.admin_session),
        serial_line: match &conn.protocol_config {
            ProtocolConfig::Serial(serial) => SerialLineDto::from(serial),
            _ => SerialLineDto::default(),
        },
        spice: match &conn.protocol_config {
            ProtocolConfig::Spice(spice) => SpiceOptionsDto::from(spice),
            _ => SpiceOptionsDto::default(),
        },
        cloud: CloudDto::of(&conn.protocol_config),
        winrm_use_ssl: matches!(
            &conn.protocol_config,
            ProtocolConfig::WinRm(winrm) if winrm.use_ssl
        ),
        winrm_ignore_cert: matches!(
            &conn.protocol_config,
            ProtocolConfig::WinRm(winrm) if winrm.accept_invalid_certs
        ),
        rdp_audio: matches!(
            &conn.protocol_config,
            ProtocolConfig::Rdp(rdp) if rdp.effective_audio_mode() == RdpAudioMode::Local
        ),
        rdp_shared_folders: match &conn.protocol_config {
            ProtocolConfig::Rdp(rdp) => rdp
                .shared_folders
                .iter()
                .map(SharedFolderDto::from)
                .collect(),
            _ => Vec::new(),
        },
        view_only,
        vnc_scaling,
        local_variables,
        custom_properties,
        log_enabled: log.enabled,
        log_path_template: log.path_template,
        log_timestamp_format: log.timestamp_format,
        log_max_size_mb: log.max_size_mb,
        log_retention_days: log.retention_days,
        log_max_files: log.max_files.unwrap_or(0),
        log_activity: log.log_activity,
        log_input: log.log_input,
        log_output: !log.omit_output,
        log_timestamps: log.log_timestamps,
        auto_username_prompt: conn.automation.username_prompt.clone(),
        auto_password_prompt: conn.automation.password_prompt.clone(),
        auto_login_timeout_secs: conn.automation.login_timeout_secs.unwrap_or(0),
        expect_rules,
        auto_scripts: conn.automation.auto_scripts.clone(),
        command_macros,
        pre_connect_command: conn.pre_connect_task.as_ref().map(|t| t.command.clone()),
        post_disconnect_command: conn
            .post_disconnect_task
            .as_ref()
            .map(|t| t.command.clone()),
        output_filter_command: conn.postpend.as_ref().map(|p| {
            std::iter::once(&p.command)
                .chain(&p.args)
                .map(|word| quote_shell_word(word))
                .collect::<Vec<_>>()
                .join(" ")
        }),
        output_filter_enabled: conn.postpend.as_ref().is_some_and(|p| p.enabled),
        theme_bg: conn
            .theme_override
            .as_ref()
            .and_then(|t| t.background.clone()),
        theme_fg: conn
            .theme_override
            .as_ref()
            .and_then(|t| t.foreground.clone()),
        theme_cursor: conn.theme_override.as_ref().and_then(|t| t.cursor.clone()),
        monitoring_override,
        session_recording_enabled: conn.session_recording_enabled,
        activity_mode,
        retry_enabled: conn.retry_config.as_ref().is_some_and(|r| r.enabled),
        retry_max_attempts: conn.retry_config.as_ref().map_or(3, |r| r.max_attempts),
        skip_port_check: conn.skip_port_check,
        port_knock_sequence: conn.knock_sequence.as_ref().map(format_knock_sequence),
        port_knock_delay_ms: conn
            .knock_sequence
            .as_ref()
            .map_or_else(default_knock_delay_ms, |k| k.delay_ms),
        port_knock_settle_ms: conn
            .knock_sequence
            .as_ref()
            .map_or_else(default_knock_settle_ms, |k| k.settle_ms),
        wol_mac_address: conn.wol_config.as_ref().map(|w| w.mac_address.to_string()),
        wol_broadcast_address: conn
            .wol_config
            .as_ref()
            .map_or_else(default_wol_broadcast, |w| w.broadcast_address.clone()),
        wol_port: conn.wol_config.as_ref().map_or(9, |w| w.port),
        highlight_rules,
    }
}

/// Stores a text field, leaving a value the user did not touch exactly as it was.
fn apply_text(current: &mut Option<String>, input: Option<&String>) {
    if current.as_ref() != input {
        *current = non_empty(input.cloned());
    }
}

fn shown_key_path(cfg: &SshConfig) -> Option<String> {
    let from_source = match &cfg.key_source {
        SshKeySource::File { path } => Some(path),
        _ => None,
    };
    cfg.key_path
        .as_ref()
        .or(from_source)
        .map(|p| p.display().to_string())
}

/// Applies the key file of a form. The forms show only a path, so an unchanged one leaves the key
/// source alone: it can also be an agent key or the key of the group.
pub(crate) fn apply_key_path(cfg: &mut SshConfig, input: Option<String>) {
    let input = non_empty(input);
    if input == non_empty(shown_key_path(cfg)) {
        return;
    }
    cfg.key_path = input.map(PathBuf::from);
    cfg.key_source = cfg
        .key_path
        .clone()
        .map_or(SshKeySource::Default, |path| SshKeySource::File { path });
}

/// The inverse of `split_shell_words` for one word.
fn quote_shell_word(word: &str) -> String {
    quote_shell_word_for(word, cfg!(windows))
}

fn quote_shell_word_for(word: &str, windows: bool) -> String {
    let plain = !word.is_empty()
        && !word
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '\'' | '"') || (c == '\\' && !windows));
    if plain {
        word.to_string()
    } else if windows {
        // Outside quotes a backslash is a plain character there, so it cannot escape the `'`.
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// The part of a provider's configuration that says what to connect to.
pub(crate) fn zero_trust_target(config: &mut ZeroTrustProviderConfig) -> &mut String {
    match config {
        ZeroTrustProviderConfig::AwsSsm(c) => &mut c.target,
        ZeroTrustProviderConfig::GcpIap(c) => &mut c.instance,
        ZeroTrustProviderConfig::AzureBastion(c) => &mut c.target_resource_id,
        ZeroTrustProviderConfig::AzureSsh(c) => &mut c.vm_name,
        ZeroTrustProviderConfig::OciBastion(c) => &mut c.target_resource_id,
        ZeroTrustProviderConfig::CloudflareAccess(c) => &mut c.hostname,
        ZeroTrustProviderConfig::Teleport(c) => &mut c.host,
        ZeroTrustProviderConfig::TailscaleSsh(c) => &mut c.host,
        ZeroTrustProviderConfig::Boundary(c) => &mut c.target,
        ZeroTrustProviderConfig::HoopDev(c) => &mut c.connection_name,
        ZeroTrustProviderConfig::Generic(c) => &mut c.command_template,
    }
}

/// What the "Host" field shows: the device, pod, target or command that a launch really uses.
fn shown_host(conn: &Connection) -> String {
    let used = match &conn.protocol_config {
        ProtocolConfig::Serial(serial) => serial.device.clone(),
        ProtocolConfig::Kubernetes(k8s) if !k8s.use_busybox => k8s.pod.clone().unwrap_or_default(),
        ProtocolConfig::ZeroTrust(zt) => {
            std::mem::take(zero_trust_target(&mut zt.provider_config.clone()))
        }
        _ => String::new(),
    };
    if used.trim().is_empty() {
        conn.host.clone()
    } else {
        used
    }
}

/// Applies an edited "Host" field, also to the device, pod, target or command that is launched.
pub(crate) fn apply_host(conn: &mut Connection, host: &str) -> Result<(), String> {
    let host = host.trim();
    let is_busybox =
        matches!(&conn.protocol_config, ProtocolConfig::Kubernetes(k) if k.use_busybox);
    if host.is_empty() && !is_busybox {
        return Err(match &conn.protocol_config {
            ProtocolConfig::Serial(_) => "Device cannot be empty".to_string(),
            _ => "Host cannot be empty".to_string(),
        });
    }
    if host == shown_host(conn).trim() {
        return Ok(());
    }
    conn.host = host.to_string();
    match &mut conn.protocol_config {
        ProtocolConfig::Serial(serial) => serial.device = host.to_string(),
        ProtocolConfig::Kubernetes(k8s) if !k8s.use_busybox => k8s.pod = Some(host.to_string()),
        ProtocolConfig::ZeroTrust(zt) => {
            *zero_trust_target(&mut zt.provider_config) = host.to_string();
        }
        _ => {}
    }
    Ok(())
}

fn apply_ssh_fields(cfg: &mut SshConfig, input: &ConnectionDetailDto) -> Result<(), String> {
    cfg.auth_method = str_to_ssh_auth(&input.ssh_auth_method);
    apply_key_path(cfg, input.ssh_key_path.clone());
    cfg.jump_host_id = non_empty(input.ssh_jump_host_id.clone())
        .map(|s| Uuid::parse_str(&s))
        .transpose()
        .map_err(|e| format!("Invalid jump host ID: {e}"))?;
    cfg.proxy_jump = non_empty(input.ssh_proxy_jump.clone());
    cfg.proxy_command = non_empty(input.ssh_proxy_command.clone());
    cfg.identities_only = input.ssh_identities_only;
    cfg.use_control_master = input.ssh_use_control_master;
    if cfg.keep_alive_interval.unwrap_or(0) != input.ssh_keep_alive_interval {
        cfg.keep_alive_interval =
            (input.ssh_keep_alive_interval > 0).then_some(input.ssh_keep_alive_interval);
    }
    if cfg
        .keep_alive_count_max
        .unwrap_or_else(default_keep_alive_count)
        != input.ssh_keep_alive_count_max
    {
        cfg.keep_alive_count_max = Some(input.ssh_keep_alive_count_max.clamp(1, 30));
    }
    cfg.agent_forwarding = input.ssh_agent_forwarding;
    cfg.waypipe = input.ssh_waypipe;
    cfg.x11_forwarding = input.ssh_x11_forwarding;
    cfg.compression = input.ssh_compression;
    cfg.verbose = input.ssh_verbose;
    cfg.mptcp = input.ssh_mptcp;
    apply_text(&mut cfg.startup_command, input.ssh_startup_command.as_ref());
    cfg.port_forwards = port_forwards(&input.ssh_port_forwards, &cfg.port_forwards)?;
    Ok(())
}

fn build_detail_protocol_config(input: &ConnectionDetailDto) -> Result<ProtocolConfig, String> {
    match input.protocol.trim().to_ascii_lowercase().as_str() {
        "rdp" => {
            let mut rdp = RdpConfig::default();
            apply_rdp_fields(&mut rdp, input)?;
            Ok(ProtocolConfig::Rdp(rdp))
        }
        "vnc" => Ok(ProtocolConfig::Vnc(VncConfig {
            view_only: input.view_only,
            scaling: input.vnc_scaling,
            ..VncConfig::default()
        })),
        "spice" => {
            let mut spice = SpiceConfig::default();
            input.spice.apply(&mut spice);
            Ok(ProtocolConfig::Spice(spice))
        }
        "telnet" => Ok(ProtocolConfig::Telnet(TelnetConfig::default())),
        "sftp" => {
            let mut cfg = SshConfig::default();
            apply_ssh_fields(&mut cfg, input)?;
            Ok(ProtocolConfig::Sftp(cfg))
        }
        "mosh" => Ok(ProtocolConfig::Mosh(MoshConfig::default())),
        "serial" => {
            let mut serial = SerialConfig {
                device: input.host.trim().to_string(),
                ..SerialConfig::default()
            };
            input.serial_line.apply(&mut serial);
            Ok(ProtocolConfig::Serial(serial))
        }
        "winrm" => Ok(ProtocolConfig::WinRm(WinRmConfig {
            use_ssl: input.winrm_use_ssl,
            accept_invalid_certs: input.winrm_ignore_cert,
            ..WinRmConfig::default()
        })),
        "kubernetes" => Ok(ProtocolConfig::Kubernetes(KubernetesConfig {
            pod: (!input.host.trim().is_empty()).then(|| input.host.trim().to_string()),
            ..KubernetesConfig::default()
        })),
        "zerotrust" | "custom" => Ok(ProtocolConfig::ZeroTrust(ZeroTrustConfig {
            provider: rustconn_core::models::ZeroTrustProvider::Generic,
            provider_config: rustconn_core::models::ZeroTrustProviderConfig::Generic(
                rustconn_core::models::GenericZeroTrustConfig {
                    command_template: input.host.trim().to_string(),
                },
            ),
            custom_args: Vec::new(),
        })),
        "web" => Ok(ProtocolConfig::Web(WebConfig::default())),
        other => {
            if let Some(mut config) = crate::cloud::new_config(other, &input.host) {
                input.cloud.apply(&mut config);
                return Ok(ProtocolConfig::ZeroTrust(config));
            }
            let mut cfg = SshConfig::default();
            apply_ssh_fields(&mut cfg, input)?;
            Ok(ProtocolConfig::Ssh(cfg))
        }
    }
}

fn apply_vars_and_logging(conn: &mut Connection, input: &ConnectionDetailDto) {
    let old_variables = std::mem::take(&mut conn.local_variables);
    conn.local_variables = input
        .local_variables
        .iter()
        .filter(|v| !v.name.trim().is_empty())
        .map(|v| {
            let name = v.name.trim().to_string();
            let old = old_variables.get(&name);
            (
                name.clone(),
                Variable {
                    name,
                    value: v.value.clone(),
                    is_secret: v.is_secret,
                    description: non_empty(v.description.clone()),
                    kdbx_entry_path: old.and_then(|o| o.kdbx_entry_path.clone()),
                    vault_entry_name: old.and_then(|o| o.vault_entry_name.clone()),
                },
            )
        })
        .collect::<HashMap<_, _>>();

    conn.custom_properties = input
        .custom_properties
        .iter()
        .filter(|p| !p.name.trim().is_empty())
        .map(|p| CustomProperty {
            name: p.name.trim().to_string(),
            value: p.value.clone(),
            property_type: str_to_prop_type(&p.property_type),
        })
        .collect();

    let log = LogConfig {
        enabled: input.log_enabled,
        path_template: if input.log_path_template.trim().is_empty() {
            default_log_template()
        } else {
            input.log_path_template.trim().to_string()
        },
        timestamp_format: if input.log_timestamp_format.trim().is_empty() {
            default_timestamp_fmt()
        } else {
            input.log_timestamp_format.trim().to_string()
        },
        max_size_mb: input.log_max_size_mb,
        retention_days: input.log_retention_days,
        max_files: (input.log_max_files > 0).then_some(input.log_max_files),
        log_activity: input.log_activity,
        log_input: input.log_input,
        // Older files have it off although the output was recorded; `omit_output` decides.
        log_output: conn
            .log_config
            .as_ref()
            .map_or_else(|| LogConfig::default().log_output, |log| log.log_output),
        log_timestamps: input.log_timestamps,
        omit_output: !input.log_output,
    };
    // What the form shows for a connection without settings of its own.
    let untouched = [LogConfig::default().path_template, default_log_template()]
        .into_iter()
        .any(|path_template| {
            log == LogConfig {
                path_template,
                ..LogConfig::default()
            }
        });
    conn.log_config = (conn.log_config.is_some() || !untouched).then_some(log);
}

fn apply_automation(conn: &mut Connection, input: &ConnectionDetailDto) -> Result<(), String> {
    apply_text(
        &mut conn.automation.username_prompt,
        input.auto_username_prompt.as_ref(),
    );
    apply_text(
        &mut conn.automation.password_prompt,
        input.auto_password_prompt.as_ref(),
    );
    conn.automation.login_timeout_secs =
        (input.auto_login_timeout_secs > 0).then_some(input.auto_login_timeout_secs);
    let old_rules = std::mem::take(&mut conn.automation.expect_rules);
    conn.automation.expect_rules = input
        .expect_rules
        .iter()
        .filter(|r| !r.pattern.trim().is_empty())
        .map(|r| {
            let id = Uuid::parse_str(&r.id).ok();
            let mut rule = old_rules
                .iter()
                .find(|old| Some(old.id) == id)
                .cloned()
                .unwrap_or_else(|| ExpectRule::new(r.pattern.clone(), r.response.clone()));
            rule.id = id.unwrap_or(rule.id);
            rule.pattern.clone_from(&r.pattern);
            rule.response.clone_from(&r.response);
            rule.priority = r.priority;
            rule.enabled = r.enabled;
            rule.one_shot = r.one_shot;
            rule.validate_pattern()
                .map_err(|e| format!("Automatic reply '{}': {e}", r.pattern))?;
            Ok(rule)
        })
        .collect::<Result<_, String>>()?;
    conn.automation.auto_scripts = input
        .auto_scripts
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    conn.automation.command_macros = input
        .command_macros
        .iter()
        .filter(|m| !m.name.trim().is_empty() && !m.command.trim().is_empty())
        .map(|m| CommandMacro {
            name: m.name.trim().to_string(),
            command: m.command.clone(),
            keybind: non_empty(m.keybind.clone()),
            send_newline: m.send_newline,
        })
        .collect();

    conn.pre_connect_task = edited_task(
        conn.pre_connect_task.take(),
        input.pre_connect_command.clone(),
        ConnectionTask::new_pre_connect,
    );
    conn.post_disconnect_task = edited_task(
        conn.post_disconnect_task.take(),
        input.post_disconnect_command.clone(),
        ConnectionTask::new_post_disconnect,
    );
    conn.postpend = non_empty(input.output_filter_command.clone()).map(|raw| {
        let mut parts = crate::pty::split_shell_words(&raw).into_iter();
        let command = parts.next().unwrap_or_default();
        let args = parts.collect();
        PostpendCommand {
            command,
            args,
            enabled: input.output_filter_enabled,
        }
    });
    Ok(())
}

/// Applies the command from the form, keeping the conditions, time limit and failure handling of
/// the task, which the form does not show.
fn edited_task(
    current: Option<ConnectionTask>,
    command: Option<String>,
    new: fn(String) -> ConnectionTask,
) -> Option<ConnectionTask> {
    let command = non_empty(command)?;
    Some(match current {
        Some(task) => ConnectionTask { command, ..task },
        None => new(command),
    })
}

fn resolve_saved_secret_backend(
    cm: &ConfigManager,
    group_uuid: Option<Uuid>,
    raw_backend: Option<&str>,
    off: bool,
) -> Result<(Option<Uuid>, bool), String> {
    let trimmed = raw_backend.map(str::trim).filter(|s| !s.is_empty());
    let Some(val) = trimmed else {
        return Ok((None, false));
    };
    let synthetic_backend = if val == "__system_keyring__" {
        Some(native_system_keyring_backend())
    } else {
        val.strip_prefix("__backend__:").map(parse_backend_type)
    };
    if let Some(target_backend) = synthetic_backend {
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?;
        let group_overrides =
            rustconn_core::secret::resolve_group_secret_backend(group_uuid, &groups).is_some();
        if !group_overrides && settings.secrets.preferred_backend == target_backend {
            return Ok((None, false));
        }
        let id = ensure_backend_profile(cm, target_backend)?;
        return Ok((Some(id), false));
    }
    let id = Uuid::parse_str(val).map_err(|e| format!("Invalid secret backend ID: {e}"))?;
    Ok((Some(id), off))
}

fn apply_automation_and_advanced(
    conn: &mut Connection,
    input: &ConnectionDetailDto,
) -> Result<(), String> {
    apply_vars_and_logging(conn, input);
    apply_automation(conn, input)?;

    let bg = non_empty(input.theme_bg.clone());
    let fg = non_empty(input.theme_fg.clone());
    let cursor = non_empty(input.theme_cursor.clone());
    conn.theme_override = if bg.is_some() || fg.is_some() || cursor.is_some() {
        Some(ConnectionThemeOverride {
            background: bg,
            foreground: fg,
            cursor,
        })
    } else {
        None
    };

    conn.monitoring_config = match input.monitoring_override.trim() {
        "enabled" => Some(MonitoringConfig {
            enabled: Some(true),
            interval_secs: conn
                .monitoring_config
                .as_ref()
                .and_then(|c| c.interval_secs),
        }),
        "disabled" => Some(MonitoringConfig {
            enabled: Some(false),
            interval_secs: conn
                .monitoring_config
                .as_ref()
                .and_then(|c| c.interval_secs),
        }),
        _ => conn.monitoring_config.take().and_then(|mut c| {
            c.enabled = None;
            c.interval_secs.map(|_| c)
        }),
    };

    conn.session_recording_enabled = input.session_recording_enabled;
    let mode = match input.activity_mode.trim() {
        "off" => Some(MonitorMode::Off),
        "activity" => Some(MonitorMode::Activity),
        "silence" => Some(MonitorMode::Silence),
        "command" => Some(MonitorMode::Command),
        _ => None,
    };
    if mode.is_some() || conn.activity_monitor_config.is_some() {
        conn.activity_monitor_config
            .get_or_insert(ActivityMonitorConfig {
                mode: None,
                quiet_period_secs: None,
                silence_timeout_secs: None,
            })
            .mode = mode;
    }

    if input.retry_enabled || conn.retry_config.is_some() {
        let is_new = conn.retry_config.is_none();
        let retry = conn.retry_config.get_or_insert_with(RetryConfig::default);
        retry.enabled = input.retry_enabled;
        if is_new || retry.max_attempts != input.retry_max_attempts {
            retry.max_attempts = input.retry_max_attempts.clamp(1, 20);
        }
    }

    apply_network_and_highlights(conn, input)
}

fn apply_network_and_highlights(
    conn: &mut Connection,
    input: &ConnectionDetailDto,
) -> Result<(), String> {
    conn.skip_port_check = input.skip_port_check;
    conn.knock_sequence = match non_empty(input.port_knock_sequence.clone()) {
        Some(sequence) => {
            let knock = KnockDto {
                sequence,
                delay_ms: input.port_knock_delay_ms,
                settle_ms: input.port_knock_settle_ms,
            };
            Some(knock.parse()?)
        }
        None => None,
    };

    conn.wol_config = match non_empty(input.wol_mac_address.clone()) {
        Some(mac_str) => {
            let mac = MacAddress::parse(&mac_str)
                .map_err(|e| format!("Invalid Wake-on-LAN MAC address: {e}"))?;
            let broadcast = if input.wol_broadcast_address.trim().is_empty() {
                default_wol_broadcast()
            } else {
                input.wol_broadcast_address.trim().to_string()
            };
            Some(WolConfig {
                mac_address: mac,
                broadcast_address: broadcast,
                port: if input.wol_port == 0 {
                    9
                } else {
                    input.wol_port
                },
                wait_seconds: conn.wol_config.as_ref().map_or(5, |old| old.wait_seconds),
            })
        }
        None => None,
    };

    let mut rules = Vec::with_capacity(input.highlight_rules.len());
    for dto in &input.highlight_rules {
        if dto.name.trim().is_empty() || dto.pattern.trim().is_empty() {
            continue;
        }
        let rule = HighlightRule {
            id: Uuid::parse_str(&dto.id).unwrap_or_else(|_| Uuid::new_v4()),
            name: dto.name.trim().to_string(),
            pattern: dto.pattern.clone(),
            foreground_color: non_empty(dto.foreground_color.clone()),
            background_color: non_empty(dto.background_color.clone()),
            enabled: dto.enabled,
        };
        rule.validate_pattern()
            .map_err(|e| format!("Highlight rule '{}': {e}", rule.name))?;
        rules.push(rule);
    }
    conn.highlight_rules = rules;
    Ok(())
}

fn update_existing_protocol_config(
    proto_cfg: &mut ProtocolConfig,
    input: &ConnectionDetailDto,
) -> Result<(), String> {
    match proto_cfg {
        ProtocolConfig::Ssh(cfg) | ProtocolConfig::Sftp(cfg) => apply_ssh_fields(cfg, input)?,
        ProtocolConfig::Rdp(rdp) => apply_rdp_fields(rdp, input)?,
        ProtocolConfig::Vnc(vnc) => {
            vnc.view_only = input.view_only;
            vnc.scaling = input.vnc_scaling;
        }
        ProtocolConfig::Serial(serial) => input.serial_line.apply(serial),
        ProtocolConfig::Spice(spice) => input.spice.apply(spice),
        ProtocolConfig::WinRm(winrm) => {
            winrm.use_ssl = input.winrm_use_ssl;
            winrm.accept_invalid_certs = input.winrm_ignore_cert;
        }
        ProtocolConfig::ZeroTrust(zt) => input.cloud.apply(zt),
        _ => {}
    }
    Ok(())
}

/// Changes in `conn` what [`save_connection_detail_with_cm`] will change of the fields that
/// decide which vault entry holds its password.
pub(crate) fn preview_connection_detail(
    cm: &ConfigManager,
    conn: &mut Connection,
    input: &ConnectionDetailDto,
) -> Result<(), String> {
    let name = input.name.trim();
    let host = input.host.trim();
    if name.is_empty() || host.is_empty() {
        // Refused by the save itself.
        return Ok(());
    }
    conn.name = name.to_string();
    conn.group_id = non_empty(input.group_id.clone())
        .map(|raw| Uuid::parse_str(&raw))
        .transpose()
        .map_err(|e| format!("Invalid group ID: {e}"))?;
    conn.protocol = build_detail_protocol_config(input)?.protocol_type();
    conn.password_source = parse_password_source(&input.password_source, &conn.password_source);
    // May add a profile to the settings.
    let _lock = crate::config_write::config_write_lock();
    (conn.secret_backend, conn.secret_backend_off) = resolve_saved_secret_backend(
        cm,
        conn.group_id,
        input.secret_backend.as_deref(),
        input.secret_backend_off,
    )?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn save_connection_detail_with_cm(
    cm: &ConfigManager,
    input: ConnectionDetailDto,
) -> Result<SaveConnectionDetailResult, String> {
    save_connection_copy_with_cm(cm, input, None)
}

/// Applies the protocol and its settings, keeping those the form does not show where it can.
fn apply_protocol_config(conn: &mut Connection, input: &ConnectionDetailDto) -> Result<(), String> {
    let new_proto_cfg = build_detail_protocol_config(input)?;
    let new_proto = new_proto_cfg.protocol_type();
    let is_same_cloud = !matches!(new_proto_cfg, ProtocolConfig::ZeroTrust(_))
        || input
            .protocol
            .trim()
            .eq_ignore_ascii_case(crate::cloud::protocol_name(conn));
    if conn.protocol == new_proto && is_same_cloud {
        update_existing_protocol_config(&mut conn.protocol_config, input)?;
    } else {
        conn.protocol = new_proto;
        // Its new settings may name the target already, so `apply_host` would see no change.
        if !input.host.trim().is_empty() {
            conn.host = input.host.trim().to_string();
        }
        // SSH and SFTP share their settings, including the ones the form does not show.
        conn.protocol_config = match (&mut conn.protocol_config, new_proto_cfg) {
            (ProtocolConfig::Ssh(cfg), ProtocolConfig::Sftp(_)) => {
                apply_ssh_fields(cfg, input)?;
                ProtocolConfig::Sftp(std::mem::take(cfg))
            }
            (ProtocolConfig::Sftp(cfg), ProtocolConfig::Ssh(_)) => {
                apply_ssh_fields(cfg, input)?;
                ProtocolConfig::Ssh(std::mem::take(cfg))
            }
            (_, new) => new,
        };
    }
    Ok(())
}

/// Adds a copy of a connection and returns the ID of the copy.
fn add_copy(connections: &mut Vec<Connection>, source_id: &str) -> Result<String, String> {
    let source = connections
        .iter()
        .find(|c| c.id.to_string() == source_id)
        .ok_or_else(|| format!("Connection not found: {source_id}"))?;
    let copy = copy_of_connection(source, connections);
    let id = copy.id.to_string();
    connections.push(copy);
    Ok(id)
}

/// Saves a full 6-section connection detail (create or update) into `connections.toml`.
///
/// A new connection made from another one (`copy_of`) also gets the settings that the form does not
/// show, such as port forwards.
pub(crate) fn save_connection_copy_with_cm(
    cm: &ConfigManager,
    mut input: ConnectionDetailDto,
    copy_of: Option<&str>,
) -> Result<SaveConnectionDetailResult, String> {
    let name = input.name.trim().to_string();
    let host = input.host.trim().to_string();
    if name.is_empty() {
        return Err("Connection name cannot be empty".to_string());
    }
    let group_uuid = non_empty(input.group_id.clone())
        .map(|raw| Uuid::parse_str(&raw))
        .transpose()
        .map_err(|e| format!("Invalid group ID: {e}"))?;

    let tags: Vec<String> = input
        .tags
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    let network_mode = match input.network_mode.trim().to_ascii_lowercase().as_str() {
        "direct" => NetworkMode::Direct,
        _ => NetworkMode::Inherit,
    };

    let (secret_backend, secret_backend_off) = resolve_saved_secret_backend(
        cm,
        group_uuid,
        input.secret_backend.as_deref(),
        input.secret_backend_off,
    )?;

    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;

    if let Some(source_id) = copy_of.filter(|_| input.id.is_none()) {
        input.id = Some(add_copy(&mut connections, source_id)?);
    }

    let saved_id = if let Some(raw_id) = non_empty(input.id.clone()) {
        let target_id =
            Uuid::parse_str(&raw_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let existing = connections
            .iter_mut()
            .find(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {raw_id}"))?;
        check_may_move(existing, group_uuid)?;

        existing.name = name;
        existing.icon = non_empty(input.icon.clone());
        existing.port = input.port;
        existing.network_mode = network_mode;
        existing.offer_as_jump_host = input.offer_as_jump_host;
        existing.username = non_empty(input.username.clone());
        existing.domain = non_empty(input.domain.clone());
        existing.password_source =
            parse_password_source(&input.password_source, &existing.password_source);
        existing.secret_backend = secret_backend;
        existing.secret_backend_off = secret_backend_off;
        existing.group_id = group_uuid;
        existing.tags = tags;
        apply_text(&mut existing.description, input.description.as_ref());
        existing.environment = environment_from(input.environment.as_ref());
        existing.updated_at = Utc::now();

        apply_protocol_config(existing, &input)?;
        apply_host(existing, &host)?;
        crate::cloud::check(existing)?;
        refuse_option_as_destination(&existing.host, existing.username.as_deref())?;

        apply_automation_and_advanced(existing, &input)?;
        target_id
    } else {
        let proto_cfg = build_detail_protocol_config(&input)?;
        let mut conn = Connection::new(name, host.clone(), input.port, proto_cfg);
        apply_host(&mut conn, &host)?;
        conn.icon = non_empty(input.icon.clone());
        conn.network_mode = network_mode;
        conn.offer_as_jump_host = input.offer_as_jump_host;
        conn.username = non_empty(input.username.clone());
        refuse_option_as_destination(&conn.host, conn.username.as_deref())?;
        crate::cloud::check(&conn)?;
        conn.domain = non_empty(input.domain.clone());
        conn.password_source = parse_password_source(&input.password_source, &conn.password_source);
        conn.secret_backend = secret_backend;
        conn.secret_backend_off = secret_backend_off;
        conn.group_id = group_uuid;
        conn.tags = tags;
        conn.description = non_empty(input.description.clone());
        conn.environment = environment_from(input.environment.as_ref());
        apply_automation_and_advanced(&mut conn, &input)?;
        let id = conn.id;
        connections.push(conn);
        id
    };

    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connection: {e}"))?;

    Ok(SaveConnectionDetailResult {
        connection_id: saved_id.to_string(),
        inventory: load_inventory_with_cm(cm)?,
    })
}

/// The session settings of a cluster that has none yet.
pub(crate) fn blank_session() -> Connection {
    let config = ProtocolConfig::Kubernetes(KubernetesConfig::default());
    Connection::new("session".to_string(), String::new(), 0, config)
}

/// The settings for the sessions of a folder: `old`, with what the form says about variables,
/// logging, automation and the advanced options.
pub(crate) fn session_settings(
    mut session: Connection,
    input: &ConnectionDetailDto,
) -> Result<Connection, String> {
    session.tags.clone_from(&input.tags);
    apply_automation_and_advanced(&mut session, input)?;
    Ok(session)
}

/// Tests raw TCP reachability for a host & port directly from the modal before saving.
/// The server and port of what is in the host field, which for a web page is an address such as
/// `https://host:8443/path`.
pub(crate) fn server_address(raw: &str, port: u16) -> (String, u16) {
    let raw = raw.trim();
    let (usual_port, rest) = if let Some(rest) = raw.strip_prefix("https://") {
        (443, rest)
    } else if let Some(rest) = raw.strip_prefix("http://") {
        (80, rest)
    } else {
        (port, raw)
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if let Some((host, after)) = authority
        .strip_prefix('[')
        .and_then(|inside| inside.split_once(']'))
    {
        let port = after.strip_prefix(':').and_then(|p| p.parse().ok());
        return (host.to_string(), port.unwrap_or(usual_port));
    }
    match authority.split_once(':') {
        Some((host, port)) if !port.contains(':') => {
            (host.to_string(), port.parse().unwrap_or(usual_port))
        }
        _ => (authority.to_string(), usual_port),
    }
}

pub(crate) async fn test_host_port(host: &str, port: u16) -> Result<HostOnlineCheckDto, String> {
    let (address, port) = server_address(host, port);
    let trimmed = address.as_str();
    if trimmed.is_empty() {
        return Err("Enter a host or IP address to test".to_string());
    }
    let timeout_secs = ConfigManager::new()
        .ok()
        .and_then(|cm| cm.load_settings().ok())
        .map_or(3, |s: AppSettings| {
            u64::from(s.connection.port_check_timeout_secs.clamp(1, 30))
        });

    let started = std::time::Instant::now();
    match rustconn_core::host_check::check_host_online(trimmed, port, timeout_secs).await {
        Ok(true) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            Ok(HostOnlineCheckDto {
                online: true,
                latency_ms,
                host: trimmed.to_string(),
                port,
                message: format!("Reachable — {trimmed}:{port} ({latency_ms} ms)"),
            })
        }
        Ok(false) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            Ok(HostOnlineCheckDto {
                online: false,
                latency_ms,
                host: trimmed.to_string(),
                port,
                message: format!("Unreachable — {trimmed}:{port} refused or timed out"),
            })
        }
        Err(err) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            Ok(HostOnlineCheckDto {
                online: false,
                latency_ms,
                host: trimmed.to_string(),
                port,
                message: err.to_string(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use rustconn_core::activity_monitor::{ActivityMonitorConfig, MonitorMode};
    use rustconn_core::automation::{ConnectionTask, ExpectRule, KeySequence, TaskCondition};
    use rustconn_core::connection::RetryConfig;
    use rustconn_core::connection::knock::{KnockSequence, SpaConfig};
    use rustconn_core::models::{
        AwsSsmConfig, CommandMacro, Connection, ConnectionThemeOverride, CustomProperty,
        ElevatedCredentials, GenericZeroTrustConfig, HighlightRule, KubernetesConfig, MoshConfig,
        NetworkMode, PasswordSource, PostpendCommand, PropertyType, ProtocolConfig, RdpConfig,
        RdpPerformanceMode, SerialBaudRate, SerialConfig, SerialDataBits, SerialFlowControl,
        SerialParity, SerialStopBits, SpiceConfig, SpiceImageCompression, SshAuthMethod, SshConfig,
        SshKeySource, TelnetConfig, VaultEntryRef, VncConfig, WebConfig, WinRmConfig,
        ZeroTrustConfig, ZeroTrustProvider, ZeroTrustProviderConfig,
    };
    use rustconn_core::monitoring::MonitoringConfig;
    use rustconn_core::session::LogConfig;
    use rustconn_core::variables::Variable;
    use rustconn_core::wol::{MacAddress, WolConfig};
    use uuid::Uuid;

    use super::{get_connection_detail_with_cm, save_connection_detail_with_cm};
    use crate::e2e_crud_tests::TempConfigDir;
    use crate::inventory::resolve_connection_launch_with_cm;

    #[test]
    fn finds_the_server_of_a_web_address() {
        let of = |raw: &str, port| super::server_address(raw, port);
        let is = |host: &str, port: u16| (host.to_string(), port);
        assert_eq!(
            of("https://wiki.example/a?b=c:1", 80),
            is("wiki.example", 443)
        );
        assert_eq!(
            of("http://wiki.example:8080/a", 443),
            is("wiki.example", 8080)
        );
        assert_eq!(of("https://me@[fe80::1]:8443/", 443), is("fe80::1", 8443));
        assert_eq!(of(" host.example ", 22), is("host.example", 22));
        assert_eq!(of("fe80::1", 22), is("fe80::1", 22));
    }

    fn ssh_with_key(key_source: SshKeySource) -> SshConfig {
        SshConfig {
            auth_method: SshAuthMethod::PublicKey,
            key_path: match &key_source {
                SshKeySource::File { path } => Some(path.clone()),
                _ => None,
            },
            key_source,
            agent_key_fingerprint: Some("SHA256:example".into()),
            custom_options: [("Ciphers".to_string(), "aes256-ctr".to_string())].into(),
            startup_command: Some("tmux attach ".into()),
            jump_host_id: Some(Uuid::new_v4()),
            ssh_agent_socket: Some("/tmp/agent.sock".into()),
            pkcs11_provider: Some("/usr/lib/pkcs11.so".into()),
            keep_alive_interval: Some(0),
            keep_alive_count_max: None,
            remote_path: Some("/srv".into()),
            elevated: Some(ElevatedCredentials {
                enabled: true,
                custom_prompts: vec!["Password for".into()],
                delay_ms: 70,
            }),
            ..SshConfig::default()
        }
    }

    fn generic(command: &str) -> ProtocolConfig {
        ProtocolConfig::ZeroTrust(ZeroTrustConfig {
            provider: ZeroTrustProvider::Generic,
            provider_config: ZeroTrustProviderConfig::Generic(GenericZeroTrustConfig {
                command_template: command.into(),
            }),
            custom_args: vec!["--extra".into()],
        })
    }

    fn protocol_configs() -> Vec<ProtocolConfig> {
        let agent = SshKeySource::Agent {
            fingerprint: "SHA256:example".into(),
            comment: "laptop".into(),
        };
        let file = SshKeySource::File {
            path: "/keys/id".into(),
        };
        vec![
            ProtocolConfig::Ssh(ssh_with_key(SshKeySource::Inherit)),
            ProtocolConfig::Ssh(ssh_with_key(agent)),
            ProtocolConfig::Ssh(ssh_with_key(file)),
            ProtocolConfig::Sftp(ssh_with_key(SshKeySource::Inherit)),
            ProtocolConfig::Rdp(RdpConfig {
                performance_mode: RdpPerformanceMode::Speed,
                clipboard_enabled: false,
                admin_session: true,
                color_depth: Some(16),
                gateway: None,
                ..RdpConfig::default()
            }),
            ProtocolConfig::Vnc(VncConfig::default()),
            ProtocolConfig::Spice(SpiceConfig {
                skip_cert_verify: true,
                tls_enabled: true,
                ca_cert_path: Some("/certs/ca.pem".into()),
                host_subject: Some("O=Example,CN=vm".into()),
                usb_redirection: true,
                clipboard_enabled: false,
                image_compression: Some(SpiceImageCompression::Quic),
                proxy: Some("http://proxy.example.com:3128".into()),
                show_local_cursor: false,
                jump_host_id: Some(Uuid::new_v4()),
                unix_socket_path: Some("/run/vm.sock".into()),
                shared_folders: ["one", "two"]
                    .map(|name| rustconn_core::models::SharedFolder {
                        local_path: format!("/srv/{name}").into(),
                        share_name: format!("{name} share"),
                    })
                    .to_vec(),
            }),
            ProtocolConfig::Spice(SpiceConfig {
                skip_cert_verify: true,
                ..SpiceConfig::default()
            }),
            ProtocolConfig::Telnet(TelnetConfig::default()),
            ProtocolConfig::Mosh(MoshConfig::default()),
            ProtocolConfig::Serial(SerialConfig {
                device: "/dev/ttyUSB7".into(),
                baud_rate: SerialBaudRate::B9600,
                data_bits: SerialDataBits::Seven,
                stop_bits: SerialStopBits::Two,
                parity: SerialParity::Even,
                flow_control: SerialFlowControl::Software,
                ..SerialConfig::default()
            }),
            ProtocolConfig::Kubernetes(KubernetesConfig {
                namespace: Some("prod".into()),
                pod: Some("web-0".into()),
                custom_args: vec!["--v=2".into()],
                ..KubernetesConfig::default()
            }),
            ProtocolConfig::Kubernetes(KubernetesConfig {
                use_busybox: true,
                ..KubernetesConfig::default()
            }),
            generic("ssh box"),
            ProtocolConfig::ZeroTrust(ZeroTrustConfig {
                provider: ZeroTrustProvider::AwsSsm,
                provider_config: ZeroTrustProviderConfig::AwsSsm(AwsSsmConfig {
                    target: "i-0123".into(),
                    profile: "ops".into(),
                    region: Some("eu-west-1".into()),
                }),
                custom_args: Vec::new(),
            }),
            ProtocolConfig::WinRm(WinRmConfig {
                use_ssl: true,
                accept_invalid_certs: true,
                ..WinRmConfig::default()
            }),
            ProtocolConfig::Web(WebConfig::default()),
        ]
    }

    /// A connection where every field that the editor shows, or could disturb, is set.
    #[expect(clippy::too_many_lines, reason = "test fixture sets every field")]
    fn full_connection(config: ProtocolConfig) -> Connection {
        let mut c = Connection::new("Full".into(), "label.example".into(), 2222, config);
        c.description = Some("Two\nlines \n".into());
        c.username = Some("ops".into());
        c.domain = Some("EXAMPLE".into());
        c.group_id = Some(Uuid::new_v4());
        c.tags = vec!["a".into(), "b c".into()];
        c.automation.expect_rules = vec![ExpectRule {
            timeout_ms: Some(1500),
            one_shot: false,
            delay_ms: Some(20),
            priority: 4,
            enabled: false,
            ..ExpectRule::new("user: ".to_string(), "ops\n".to_string())
        }];
        c.automation.post_login_scripts = vec!["uptime".into()];
        c.automation.auto_scripts = vec!["df -h".into()];
        c.automation.username_prompt = Some("login: ".into());
        c.automation.password_prompt = Some("Password: ".into());
        c.automation.login_timeout_secs = Some(12);
        c.automation.command_macros = vec![CommandMacro {
            name: "Logs".into(),
            command: "journalctl -f".into(),
            keybind: Some("Ctrl+L".into()),
            send_newline: false,
        }];
        c.sort_order = 3;
        c.password_source = PasswordSource::Variable("PW".into());
        c.secret_backend = Some(Uuid::new_v4());
        c.secret_backend_off = true;
        c.vault_entry = Some(VaultEntryRef {
            id: "1".into(),
            name: "entry".into(),
        });
        c.network_mode = NetworkMode::Direct;
        c.fallback_jump_host_ids = vec![Uuid::new_v4()];
        c.offer_as_jump_host = false;
        c.custom_properties = vec![CustomProperty {
            name: "Runbook".into(),
            value: " https://docs.example ".into(),
            property_type: PropertyType::Url,
        }];
        c.pre_connect_task = Some(ConnectionTask {
            condition: TaskCondition {
                only_first_in_folder: true,
                only_last_in_folder: false,
            },
            timeout_ms: Some(900),
            abort_on_failure: false,
            ..ConnectionTask::new_pre_connect("echo pre")
        });
        c.post_disconnect_task = Some(ConnectionTask::new_post_disconnect("echo post"));
        c.wol_config = Some(WolConfig {
            mac_address: MacAddress::parse("AA:BB:CC:DD:EE:FF").expect("mac"),
            broadcast_address: "192.0.2.255".into(),
            port: 7,
            wait_seconds: 40,
        });
        c.local_variables = [(
            "TOKEN".to_string(),
            Variable {
                name: "TOKEN".into(),
                value: "v".into(),
                is_secret: true,
                description: Some("d".into()),
                kdbx_entry_path: Some("Root/token".into()),
                vault_entry_name: Some("token".into()),
            },
        )]
        .into();
        c.log_config = Some(LogConfig {
            enabled: false,
            path_template: "/logs/${connection_name}.log".into(),
            timestamp_format: "%H:%M".into(),
            max_size_mb: 3,
            retention_days: 4,
            max_files: Some(5),
            log_activity: false,
            log_input: false,
            log_output: false,
            log_timestamps: true,
            omit_output: true,
        });
        c.key_sequence = Some(KeySequence::parse("{ENTER}").expect("keys"));
        c.remember_window_position = true;
        c.skip_port_check = true;
        c.is_pinned = true;
        c.pin_order = 2;
        c.icon = Some("server".into());
        c.monitoring_config = Some(MonitoringConfig {
            enabled: None,
            interval_secs: Some(9),
        });
        c.activity_monitor_config = Some(ActivityMonitorConfig {
            mode: Some(MonitorMode::Silence),
            quiet_period_secs: Some(11),
            silence_timeout_secs: Some(22),
        });
        c.theme_override = Some(ConnectionThemeOverride {
            background: Some("#000000".into()),
            foreground: None,
            cursor: Some("#ffffff".into()),
        });
        c.session_recording_enabled = true;
        c.highlight_rules = vec![HighlightRule {
            id: Uuid::new_v4(),
            name: "Errors".into(),
            pattern: "ERROR".into(),
            foreground_color: Some("#ff0000".into()),
            background_color: None,
            enabled: false,
        }];
        c.is_dynamic = true;
        c.retry_config = Some(RetryConfig {
            enabled: false,
            max_attempts: 30,
            initial_delay_ms: 10,
            max_delay_ms: 20,
            backoff_multiplier: 1.5,
        });
        c.knock_sequence = Some(KnockSequence {
            delay_ms: 77,
            settle_ms: 88,
            ..KnockSequence::parse("7000, 8000/udp").expect("knock")
        });
        c.spa_config = Some(SpaConfig::default());
        c.postpend = Some(PostpendCommand {
            command: "grep".into(),
            args: ["-v", "foo bar", "it's", r"a\b", ""]
                .map(String::from)
                .into(),
            enabled: false,
        });
        c.sync_origin_id = Some(Uuid::new_v4());
        c
    }

    #[test]
    fn saving_an_unchanged_connection_changes_nothing() {
        let tmp = TempConfigDir::new("conn-edit");
        let cm = &tmp.cm;
        for config in protocol_configs() {
            for conn in [
                full_connection(config.clone()),
                Connection::new("Plain".into(), "host.example".into(), 22, config),
            ] {
                cm.save_connections(std::slice::from_ref(&conn))
                    .expect("save");
                let before = cm.load_connections().expect("load").remove(0);
                let detail = get_connection_detail_with_cm(cm, &conn.id.to_string()).expect("get");
                save_connection_detail_with_cm(cm, detail).expect("save unchanged");
                let mut after = cm.load_connections().expect("load").remove(0);
                after.updated_at = before.updated_at;
                assert_eq!(
                    serde_json::to_value(&after).expect("json"),
                    serde_json::to_value(&before).expect("json"),
                    "{:?}",
                    conn.protocol
                );
            }
        }
    }

    #[test]
    fn a_winrm_certificate_is_checked_unless_the_connection_says_otherwise() {
        let tmp = TempConfigDir::new("conn-winrm");
        let cm = &tmp.cm;
        let conn = Connection::new(
            "W".into(),
            "win.example".into(),
            5986,
            ProtocolConfig::WinRm(WinRmConfig {
                use_ssl: true,
                ..WinRmConfig::default()
            }),
        );
        let id = conn.id.to_string();
        cm.save_connections(&[conn]).expect("save");
        for ignore in [true, false] {
            let mut detail = get_connection_detail_with_cm(cm, &id).expect("get");
            assert_eq!(detail.winrm_ignore_cert, !ignore);
            detail.winrm_ignore_cert = ignore;
            save_connection_detail_with_cm(cm, detail.clone()).expect("edit");
            detail.id = None;
            save_connection_detail_with_cm(cm, detail).expect("create");
            let saved = cm.load_connections().expect("load");
            let edited = saved.iter().find(|c| c.id.to_string() == id);
            for conn in [edited, saved.last()].into_iter().flatten() {
                assert!(matches!(
                    &conn.protocol_config,
                    ProtocolConfig::WinRm(w) if w.use_ssl && w.accept_invalid_certs == ignore
                ));
            }
        }
    }

    #[test]
    fn an_edited_command_target_or_pod_is_what_runs() {
        let tmp = TempConfigDir::new("conn-edit");
        let cm = &tmp.cm;
        for config in protocol_configs() {
            if !matches!(
                &config,
                ProtocolConfig::ZeroTrust(_) | ProtocolConfig::Kubernetes(_)
            ) || matches!(&config, ProtocolConfig::Kubernetes(k) if k.use_busybox)
            {
                continue;
            }
            // Imported connections of these kinds have no host.
            let conn = Connection::new("C".into(), String::new(), 0, config);
            let id = conn.id.to_string();
            cm.save_connections(&[conn]).expect("save");
            let mut detail = get_connection_detail_with_cm(cm, &id).expect("get");
            detail.host = "edited-value".into();
            save_connection_detail_with_cm(cm, detail).expect("edit");
            let launch = resolve_connection_launch_with_cm(cm, &id).expect("launch");
            assert!(
                launch
                    .args
                    .iter()
                    .chain(launch.env.values())
                    .any(|a| a.contains("edited-value")),
                "{:?} {:?}",
                launch.args,
                launch.env
            );
        }
    }

    #[test]
    fn a_host_or_username_that_is_an_option_is_refused() {
        let tmp = TempConfigDir::new("conn-option");
        let cm = &tmp.cm;
        let ssh = || ProtocolConfig::Ssh(SshConfig::default());
        let conn = Connection::new("C".into(), "host.example".into(), 22, ssh());
        cm.save_connections(std::slice::from_ref(&conn))
            .expect("save");
        let detail = || get_connection_detail_with_cm(cm, &conn.id.to_string()).expect("get");

        let mut bad_host = detail();
        bad_host.host = "-oProxyCommand=true".into();
        assert!(save_connection_detail_with_cm(cm, bad_host).is_err());
        let mut bad_user = detail();
        bad_user.username = Some("-oProxyCommand=true".into());
        bad_user.id = None;
        assert!(save_connection_detail_with_cm(cm, bad_user).is_err());

        // One that is already in the file does not start.
        let stored = Connection::new("S".into(), "-oProxyCommand=true".into(), 22, ssh());
        let id = stored.id.to_string();
        cm.save_connections(&[stored]).expect("save");
        assert!(resolve_connection_launch_with_cm(cm, &id).is_err());
    }

    #[test]
    fn quoted_words_split_back() {
        for word in ["grep", "foo bar", "it's", r"C:\x", "", "\"q\"", "$HOME"] {
            for windows in [false, true] {
                let quoted = super::quote_shell_word_for(word, windows);
                assert_eq!(crate::pty::split_shell_words_for(&quoted, windows), [word]);
            }
        }
    }
}
