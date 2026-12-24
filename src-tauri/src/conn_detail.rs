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
    KubernetesConfig, MoshConfig, NetworkMode, PostpendCommand, PropertyType, ProtocolConfig,
    RdpConfig, SerialConfig, SpiceConfig, SshAuthMethod, SshConfig, SshKeySource, TelnetConfig,
    VncConfig, WebConfig, WinRmConfig, ZeroTrustConfig,
};
use rustconn_core::monitoring::MonitoringConfig;
use rustconn_core::session::LogConfig;
use rustconn_core::variables::Variable;
use rustconn_core::wol::{MacAddress, WolConfig};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::extras::HighlightRuleDto;
use crate::inventory::{InventorySnapshot, copy_of_connection, load_inventory_with_cm};
use crate::settings_ext::HostOnlineCheckDto;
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
    #[serde(default)]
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

#[expect(
    clippy::too_many_lines,
    reason = "maps all 6 connection detail sections to a flat IPC DTO"
)]
pub(crate) fn get_connection_detail_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<ConnectionDetailDto, String> {
    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm.load_connections().unwrap_or_default();
    let conn = connections
        .iter()
        .find(|c| c.id == target_id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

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
        .map(|r| ExpectRuleDto {
            id: r.id.to_string(),
            pattern: r.pattern.clone(),
            response: r.response.clone(),
            priority: r.priority,
            enabled: r.enabled,
        })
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

    Ok(ConnectionDetailDto {
        id: Some(conn.id.to_string()),
        name: conn.name.clone(),
        icon: conn.icon.clone(),
        protocol: conn.protocol.as_str().to_string(),
        host: match &conn.protocol_config {
            ProtocolConfig::Serial(serial) if !serial.device.is_empty() => serial.device.clone(),
            _ => conn.host.clone(),
        },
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
        ssh_auth_method: ssh
            .map_or("password", |s| ssh_auth_to_str(&s.auth_method))
            .to_string(),
        ssh_key_path: ssh.and_then(|s| s.key_path.as_ref().map(|p| p.display().to_string())),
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
        rdp_ignore_cert,
        rdp_disable_nla,
        rdp_keyboard_layout: match &conn.protocol_config {
            ProtocolConfig::Rdp(rdp) => rdp.keyboard_layout,
            _ => None,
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
        log_output: log.log_output,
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
            if p.args.is_empty() {
                p.command.clone()
            } else {
                format!("{} {}", p.command, p.args.join(" "))
            }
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
        wol_mac_address: conn.wol_config.as_ref().map(|w| w.mac_address.to_string()),
        wol_broadcast_address: conn
            .wol_config
            .as_ref()
            .map_or_else(default_wol_broadcast, |w| w.broadcast_address.clone()),
        wol_port: conn.wol_config.as_ref().map_or(9, |w| w.port),
        highlight_rules,
    })
}

fn apply_ssh_fields(cfg: &mut SshConfig, input: &ConnectionDetailDto) -> Result<(), String> {
    cfg.auth_method = str_to_ssh_auth(&input.ssh_auth_method);
    if let Some(key) = non_empty(input.ssh_key_path.clone()) {
        let path = PathBuf::from(key);
        cfg.key_path = Some(path.clone());
        cfg.key_source = SshKeySource::File { path };
    } else {
        cfg.key_path = None;
        cfg.key_source = SshKeySource::Default;
    }
    cfg.jump_host_id = non_empty(input.ssh_jump_host_id.clone())
        .map(|s| Uuid::parse_str(&s))
        .transpose()
        .map_err(|e| format!("Invalid jump host ID: {e}"))?;
    cfg.proxy_jump = non_empty(input.ssh_proxy_jump.clone());
    cfg.proxy_command = non_empty(input.ssh_proxy_command.clone());
    cfg.identities_only = input.ssh_identities_only;
    cfg.use_control_master = input.ssh_use_control_master;
    cfg.keep_alive_interval =
        (input.ssh_keep_alive_interval > 0).then_some(input.ssh_keep_alive_interval);
    cfg.keep_alive_count_max = Some(input.ssh_keep_alive_count_max.clamp(1, 30));
    cfg.agent_forwarding = input.ssh_agent_forwarding;
    cfg.waypipe = input.ssh_waypipe;
    cfg.x11_forwarding = input.ssh_x11_forwarding;
    cfg.compression = input.ssh_compression;
    cfg.verbose = input.ssh_verbose;
    cfg.mptcp = input.ssh_mptcp;
    cfg.startup_command = non_empty(input.ssh_startup_command.clone());
    Ok(())
}

fn build_detail_protocol_config(input: &ConnectionDetailDto) -> Result<ProtocolConfig, String> {
    match input.protocol.trim().to_ascii_lowercase().as_str() {
        "rdp" => Ok(ProtocolConfig::Rdp(RdpConfig {
            ignore_certificate: input.rdp_ignore_cert,
            disable_nla: input.rdp_disable_nla,
            keyboard_layout: input.rdp_keyboard_layout,
            view_only: input.view_only,
            ..RdpConfig::default()
        })),
        "vnc" => Ok(ProtocolConfig::Vnc(VncConfig {
            view_only: input.view_only,
            scaling: input.vnc_scaling,
            ..VncConfig::default()
        })),
        "spice" => Ok(ProtocolConfig::Spice(SpiceConfig::default())),
        "telnet" => Ok(ProtocolConfig::Telnet(TelnetConfig::default())),
        "sftp" => {
            let mut cfg = SshConfig::default();
            apply_ssh_fields(&mut cfg, input)?;
            Ok(ProtocolConfig::Sftp(cfg))
        }
        "mosh" => Ok(ProtocolConfig::Mosh(MoshConfig::default())),
        "serial" => Ok(ProtocolConfig::Serial(SerialConfig {
            device: input.host.trim().to_string(),
            ..SerialConfig::default()
        })),
        "winrm" => Ok(ProtocolConfig::WinRm(WinRmConfig::default())),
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
        _ => {
            let mut cfg = SshConfig::default();
            apply_ssh_fields(&mut cfg, input)?;
            Ok(ProtocolConfig::Ssh(cfg))
        }
    }
}

fn apply_vars_and_logging(conn: &mut Connection, input: &ConnectionDetailDto) {
    conn.local_variables = input
        .local_variables
        .iter()
        .filter(|v| !v.name.trim().is_empty())
        .map(|v| {
            let name = v.name.trim().to_string();
            (
                name.clone(),
                Variable {
                    name,
                    value: v.value.clone(),
                    is_secret: v.is_secret,
                    description: non_empty(v.description.clone()),
                    kdbx_entry_path: None,
                    vault_entry_name: None,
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

    conn.log_config = if input.log_enabled || input.log_input || input.log_output {
        Some(LogConfig {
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
            log_output: input.log_output,
            log_timestamps: input.log_timestamps,
        })
    } else {
        None
    };
}

fn apply_automation(conn: &mut Connection, input: &ConnectionDetailDto) {
    conn.automation.username_prompt = non_empty(input.auto_username_prompt.clone());
    conn.automation.password_prompt = non_empty(input.auto_password_prompt.clone());
    conn.automation.login_timeout_secs =
        (input.auto_login_timeout_secs > 0).then_some(input.auto_login_timeout_secs);
    conn.automation.expect_rules = input
        .expect_rules
        .iter()
        .filter(|r| !r.pattern.trim().is_empty())
        .map(|r| {
            let mut rule = ExpectRule::new(r.pattern.clone(), r.response.clone());
            if let Ok(uid) = Uuid::parse_str(&r.id) {
                rule.id = uid;
            }
            rule.priority = r.priority;
            rule.enabled = r.enabled;
            rule
        })
        .collect();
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
    apply_automation(conn, input);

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
    conn.activity_monitor_config = match input.activity_mode.trim() {
        "off" => Some(ActivityMonitorConfig {
            mode: Some(MonitorMode::Off),
            quiet_period_secs: None,
            silence_timeout_secs: None,
        }),
        "activity" => Some(ActivityMonitorConfig {
            mode: Some(MonitorMode::Activity),
            quiet_period_secs: None,
            silence_timeout_secs: None,
        }),
        "silence" => Some(ActivityMonitorConfig {
            mode: Some(MonitorMode::Silence),
            quiet_period_secs: None,
            silence_timeout_secs: None,
        }),
        "command" => Some(ActivityMonitorConfig {
            mode: Some(MonitorMode::Command),
            quiet_period_secs: None,
            silence_timeout_secs: None,
        }),
        _ => None,
    };

    conn.retry_config = if input.retry_enabled {
        Some(RetryConfig {
            enabled: true,
            max_attempts: input.retry_max_attempts.clamp(1, 20),
            ..RetryConfig::default()
        })
    } else {
        None
    };

    apply_network_and_highlights(conn, input)
}

fn apply_network_and_highlights(
    conn: &mut Connection,
    input: &ConnectionDetailDto,
) -> Result<(), String> {
    conn.skip_port_check = input.skip_port_check;
    conn.knock_sequence = match non_empty(input.port_knock_sequence.clone()) {
        Some(raw) => Some(
            KnockSequence::parse(&raw).map_err(|e| format!("Invalid Port Knock sequence: {e}"))?,
        ),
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
                wait_seconds: 5,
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
        ProtocolConfig::Rdp(rdp) => {
            rdp.ignore_certificate = input.rdp_ignore_cert;
            rdp.disable_nla = input.rdp_disable_nla;
            rdp.keyboard_layout = input.rdp_keyboard_layout;
            rdp.view_only = input.view_only;
        }
        ProtocolConfig::Vnc(vnc) => {
            vnc.view_only = input.view_only;
            vnc.scaling = input.vnc_scaling;
        }
        ProtocolConfig::Serial(serial) => serial.device = input.host.trim().to_string(),
        _ => {}
    }
    Ok(())
}

/// Saves a full 6-section connection detail (create or update) into `connections.toml`.
///
/// A new connection made from another one (`copy_of`) also gets the settings that the form does not
/// show, such as port forwards.
pub(crate) fn save_connection_detail(
    input: ConnectionDetailDto,
    copy_of: Option<&str>,
) -> Result<SaveConnectionDetailResult, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    save_connection_copy_with_cm(&cm, input, copy_of)
}

#[cfg(test)]
pub(crate) fn save_connection_detail_with_cm(
    cm: &ConfigManager,
    input: ConnectionDetailDto,
) -> Result<SaveConnectionDetailResult, String> {
    save_connection_copy_with_cm(cm, input, None)
}

/// Adds a copy of a connection and returns the ID of the copy.
fn add_copy(connections: &mut Vec<Connection>, source_id: &str) -> Result<String, String> {
    let source = connections
        .iter()
        .find(|c| c.id.to_string() == source_id)
        .ok_or_else(|| format!("Connection not found: {source_id}"))?;
    let copy = copy_of_connection(source);
    let id = copy.id.to_string();
    connections.push(copy);
    Ok(id)
}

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
    if host.is_empty() {
        return Err(if input.protocol.trim().eq_ignore_ascii_case("serial") {
            "Device cannot be empty".to_string()
        } else {
            "Host cannot be empty".to_string()
        });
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

        existing.name = name;
        existing.icon = non_empty(input.icon.clone());
        existing.host = host;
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
        existing.description = non_empty(input.description.clone());
        existing.updated_at = Utc::now();

        let new_proto_cfg = build_detail_protocol_config(&input)?;
        let new_proto = new_proto_cfg.protocol_type();
        if existing.protocol == new_proto {
            update_existing_protocol_config(&mut existing.protocol_config, &input)?;
        } else {
            existing.protocol = new_proto;
            existing.protocol_config = new_proto_cfg;
        }

        apply_automation_and_advanced(existing, &input)?;
        target_id
    } else {
        let proto_cfg = build_detail_protocol_config(&input)?;
        let mut conn = Connection::new(name, host, input.port, proto_cfg);
        conn.icon = non_empty(input.icon.clone());
        conn.network_mode = network_mode;
        conn.offer_as_jump_host = input.offer_as_jump_host;
        conn.username = non_empty(input.username.clone());
        conn.domain = non_empty(input.domain.clone());
        conn.password_source = parse_password_source(&input.password_source, &conn.password_source);
        conn.secret_backend = secret_backend;
        conn.secret_backend_off = secret_backend_off;
        conn.group_id = group_uuid;
        conn.tags = tags;
        conn.description = non_empty(input.description.clone());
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

/// Tests raw TCP reachability for a host & port directly from the modal before saving.
pub(crate) async fn test_host_port(host: &str, port: u16) -> Result<HostOnlineCheckDto, String> {
    let trimmed = host.trim();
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
