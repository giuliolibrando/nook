//! Inventory CRUD and protocol launch command resolution backed by `rustconn-core`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use chrono::Utc;
use rustconn_core::config::{AppSettings, ConfigManager, NetworkSettings};
use rustconn_core::connection::jump_chain::{DanglingReason, find_dangling_bastions};
use rustconn_core::connection::ssh_inheritance::{
    resolve_ssh_agent_socket, resolve_ssh_jump_host_id, resolve_ssh_key_path,
    resolve_ssh_proxy_jump,
};
use rustconn_core::connection::{JumpChain, resolve_jump_chain, resolve_proxy_jump_value};
use rustconn_core::models::{
    Connection, ConnectionGroup, ConnectionHistoryEntry, ConnectionThemeOverride, Environment,
    KubernetesConfig, MeshNetwork, MoshConfig, PasswordSource, ProtocolConfig, ProtocolType,
    RdpConfig, SerialConfig, SpiceConfig, SshConfig, SshKeySource, TelnetConfig, VncConfig,
    WebConfig, WinRmConfig, ZeroTrustConfig, effective_group_environment,
};
use rustconn_core::protocol::{
    KubernetesProtocol, MoshProtocol, Protocol, SerialProtocol, SshProtocol, TelnetProtocol,
    WinRmProtocol,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config_write::config_write_lock;
use crate::group_login::GroupLoginDto;
use crate::jump_proxy::JumpHop;
use crate::kubernetes::{PodSession, PodView, find_target, pod_session};
use crate::vault::{parse_password_source, password_source_to_str};
use crate::vault_move::GroupEdit;

/// Lightweight group DTO sent to the frontend tree.
#[derive(Debug, Clone, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing about the group to the sidebar"
)]
pub(crate) struct GroupDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) parent_id: Option<String>,
    pub(crate) expanded: bool,
    pub(crate) sort_order: i32,
    pub(crate) icon: Option<String>,
    pub(crate) description: Option<String>,
    /// Its own environment label, not the one of the group above.
    pub(crate) environment: Option<String>,
    /// Its own terminal colors, not those of the group above.
    pub(crate) theme: Option<ConnectionThemeOverride>,
    pub(crate) is_dynamic: bool,
    pub(crate) is_proxmox: bool,
    pub(crate) is_docker: bool,
    /// The private network whose devices a dynamic folder lists.
    pub(crate) mesh: Option<MeshNetwork>,
    /// Whether the devices that are offline there are not shown.
    pub(crate) hides_offline: bool,
    /// Whether the login of a dynamic folder has its password in the vault.
    pub(crate) uses_vault: bool,
    /// What its connections inherit where they have none of their own.
    pub(crate) login: crate::group_login::GroupLoginDto,
    /// Set for a Kubernetes cluster.
    pub(crate) cluster: Option<ClusterSummaryDto>,
    pub(crate) dynamic_last_error: Option<String>,
}

/// What the tree shows of a Kubernetes cluster, and when to list its pods again.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ClusterSummaryDto {
    pub(crate) is_remote: bool,
    pub(crate) uses_vault: bool,
    pub(crate) environment: Option<String>,
    pub(crate) refresh_interval_secs: Option<u64>,
    pub(crate) retry_interval_secs: Option<u64>,
}

/// Lightweight connection DTO sent to the frontend tree and editor.
#[expect(
    clippy::struct_excessive_bools,
    reason = "IPC DTO mirrors independent per-connection settings flags"
)]
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ConnectionDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    pub(crate) domain: Option<String>,
    pub(crate) protocol: String,
    pub(crate) group_id: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) is_pinned: bool,
    pub(crate) sort_order: i32,
    pub(crate) icon: Option<String>,
    pub(crate) description: Option<String>,
    /// Its own environment label, not the one of the group above.
    pub(crate) environment: Option<String>,
    pub(crate) is_dynamic: bool,
    pub(crate) ssh_key_path: Option<String>,
    pub(crate) ssh_proxy_jump: Option<String>,
    pub(crate) ssh_startup_command: Option<String>,
    pub(crate) rdp_ignore_cert: bool,
    pub(crate) rdp_disable_nla: bool,
    pub(crate) view_only: bool,
    pub(crate) vnc_scaling: bool,
    pub(crate) password_source: String,
    /// Whether its computer can be woken up over the network.
    pub(crate) can_wake: bool,
    /// The Docker container of its host that it opens.
    pub(crate) docker_container: Option<String>,
}

/// Snapshot of the user's RustConn inventory for the Nook UI.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct InventorySnapshot {
    pub(crate) config_dir: String,
    pub(crate) platform: String,
    pub(crate) groups: Vec<GroupDto>,
    pub(crate) connections: Vec<ConnectionDto>,
    pub(crate) warnings: Vec<String>,
}

/// Input payload from the frontend to create or update a connection.
#[expect(
    clippy::struct_excessive_bools,
    reason = "IPC input mirrors independent per-connection settings flags"
)]
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SaveConnectionInput {
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    #[serde(default)]
    pub(crate) domain: Option<String>,
    pub(crate) protocol: String,
    pub(crate) group_id: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) description: Option<String>,
    pub(crate) ssh_key_path: Option<String>,
    pub(crate) ssh_proxy_jump: Option<String>,
    pub(crate) ssh_startup_command: Option<String>,
    #[serde(default)]
    pub(crate) rdp_ignore_cert: bool,
    #[serde(default)]
    pub(crate) rdp_disable_nla: bool,
    #[serde(default)]
    pub(crate) view_only: bool,
    #[serde(default = "default_true")]
    pub(crate) vnc_scaling: bool,
    #[serde(default)]
    pub(crate) password_source: Option<String>,
}

const fn default_true() -> bool {
    true
}

/// Resolved jump-host chain and per-hop metadata for isolated SSH key & askpass wiring.
pub(crate) struct JumpLaunchContext {
    pub(crate) chain: JumpChain,
    pub(crate) hop_connections: Vec<Option<Connection>>,
    /// The hops with their keys and options, still without passwords.
    pub(crate) hops: Vec<JumpHop>,
}

/// Resolved command and environment to spawn in a PTY session.
pub(crate) struct LaunchCommand {
    pub(crate) title: String,
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
    pub(crate) env: HashMap<String, String>,
    pub(crate) history_entry: Option<ConnectionHistoryEntry>,
    pub(crate) supports_ssh_askpass: bool,
    pub(crate) vault_context: Option<(Connection, Vec<ConnectionGroup>, AppSettings)>,
    pub(crate) jump_context: Option<JumpLaunchContext>,
}

impl LaunchCommand {
    /// The arguments with which plain `ssh` reaches the same server.
    pub(crate) fn ssh_args(&self) -> Vec<String> {
        match self.program.as_str() {
            "mosh" => {
                let port = self
                    .args
                    .windows(2)
                    .find(|w| w[0] == "--ssh")
                    .and_then(|w| w[1].strip_prefix("ssh -p "));
                port.map(|p| ["-p".to_string(), p.to_string()])
                    .into_iter()
                    .flatten()
                    .chain(self.args.last().cloned())
                    .collect()
            }
            // `mptcpize run ssh …`
            "mptcpize" => self.args.iter().skip(2).cloned().collect(),
            "sftp" => self
                .args
                .iter()
                .map(|a| {
                    if a == "-P" {
                        "-p".to_string()
                    } else {
                        a.clone()
                    }
                })
                .map(|a| match a.split_once('[') {
                    // The brackets are for `sftp` only, see `sftp_host`.
                    Some((user, host))
                        if (user.is_empty() || user.ends_with('@')) && host.ends_with(']') =>
                    {
                        format!("{user}{}", &host[..host.len() - 1])
                    }
                    _ => a,
                })
                .collect(),
            _ => self.args.clone(),
        }
    }
}

/// Returns the current platform identifier for frontend chrome adjustments.
#[must_use]
pub(crate) const fn current_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(crate) fn stored_environment(environment: &Environment) -> Option<String> {
    (!environment.is_inherit()).then(|| environment.as_stored().to_string())
}

/// Terminal colors as the user typed them. `None` when all are empty.
pub(crate) fn theme_from(
    input: Option<ConnectionThemeOverride>,
) -> Result<Option<ConnectionThemeOverride>, String> {
    let Some(input) = input else {
        return Ok(None);
    };
    let color = |text: Option<String>| non_empty(text.map(|t| t.trim().to_string()));
    let theme = ConnectionThemeOverride {
        background: color(input.background),
        foreground: color(input.foreground),
        cursor: color(input.cursor),
    };
    theme
        .validate()
        .map_err(|_| "A color has to be written like #1e1e2e".to_string())?;
    Ok((!theme.is_empty()).then_some(theme))
}

pub(crate) fn environment_from(input: Option<&String>) -> Environment {
    Environment::from_label(input.map_or("", String::as_str))
}

fn connection_to_dto(c: Connection) -> ConnectionDto {
    let protocol = crate::cloud::protocol_name(&c).to_string();
    let (ssh_key_path, ssh_proxy_jump, ssh_startup_command) = match &c.protocol_config {
        ProtocolConfig::Ssh(cfg) | ProtocolConfig::Sftp(cfg) => {
            let key = match &cfg.key_source {
                SshKeySource::File { path } if !path.as_os_str().is_empty() => {
                    Some(path.display().to_string())
                }
                _ => cfg.key_path.as_ref().map(|p| p.display().to_string()),
            };
            (key, cfg.proxy_jump.clone(), cfg.startup_command.clone())
        }
        _ => (None, None, None),
    };

    let (rdp_ignore_cert, rdp_disable_nla, view_only, vnc_scaling) = match &c.protocol_config {
        ProtocolConfig::Rdp(cfg) => (cfg.ignore_certificate, cfg.disable_nla, cfg.view_only, true),
        ProtocolConfig::Vnc(cfg) => (false, false, cfg.view_only, cfg.scaling),
        _ => (false, false, false, true),
    };

    let docker_container = crate::ops::docker_container(&c).map(|container| container.name);
    ConnectionDto {
        id: c.id.to_string(),
        name: c.name,
        host: c.host,
        port: c.port,
        username: c.username,
        domain: c.domain,
        protocol,
        group_id: c.group_id.map(|id| id.to_string()),
        tags: c.tags,
        is_pinned: c.is_pinned,
        sort_order: c.sort_order,
        icon: c.icon,
        description: c.description,
        environment: stored_environment(&c.environment),
        is_dynamic: c.is_dynamic,
        ssh_key_path,
        ssh_proxy_jump,
        ssh_startup_command,
        rdp_ignore_cert,
        rdp_disable_nla,
        view_only,
        vnc_scaling,
        password_source: password_source_to_str(&c.password_source).to_string(),
        can_wake: c.wol_config.is_some(),
        docker_container,
    }
}

/// Loads groups and connections from the existing RustConn config directory.
pub(crate) fn load_inventory() -> Result<InventorySnapshot, String> {
    let config_manager = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    load_inventory_with_cm(&config_manager)
}

/// Loads groups and connections from a specific [`ConfigManager`] directory.
pub(crate) fn load_inventory_with_cm(
    config_manager: &ConfigManager,
) -> Result<InventorySnapshot, String> {
    let config_dir = config_manager.config_dir().display().to_string();

    let mut warnings = Vec::new();

    let groups_raw = match config_manager.load_groups() {
        Ok(g) => g,
        Err(e) => {
            warnings.push(format!("Could not load groups: {e}"));
            Vec::new()
        }
    };

    let connections_raw = match config_manager.load_connections() {
        Ok(c) => c,
        Err(e) => {
            warnings.push(format!("Could not load connections: {e}"));
            Vec::new()
        }
    };

    let groups = groups_raw
        .into_iter()
        .map(|g| GroupDto {
            cluster: crate::kubernetes::source_of(&g).map(|source| ClusterSummaryDto {
                is_remote: source.host.is_some(),
                uses_vault: g.password_source == Some(PasswordSource::Vault),
                environment: source.environment.clone(),
                refresh_interval_secs: g
                    .dynamic_folder
                    .as_ref()
                    .and_then(|df| df.refresh_interval_secs),
                retry_interval_secs: source.retry_interval_secs,
            }),
            login: crate::group_login::GroupLoginDto::from(&g),
            id: g.id.to_string(),
            name: g.name,
            parent_id: g.parent_id.map(|id| id.to_string()),
            expanded: g.expanded,
            sort_order: g.sort_order,
            icon: g.icon,
            description: g.description,
            theme: g.theme_override,
            environment: stored_environment(&g.environment).or_else(|| {
                let source = g.dynamic_folder.as_ref()?.kubernetes.as_ref()?;
                non_empty(source.environment.clone())
            }),
            is_dynamic: g.dynamic_folder.is_some(),
            uses_vault: g.password_source == Some(PasswordSource::Vault),
            is_docker: g
                .dynamic_folder
                .as_ref()
                .is_some_and(|df| df.docker.is_some()),
            mesh: g
                .dynamic_folder
                .as_ref()
                .and_then(|df| Some(df.mesh.as_ref()?.network)),
            hides_offline: g
                .dynamic_folder
                .as_ref()
                .and_then(|df| df.mesh.as_ref())
                .is_some_and(|mesh| !mesh.show_offline),
            is_proxmox: g
                .dynamic_folder
                .as_ref()
                .is_some_and(|df| df.proxmox.is_some()),
            dynamic_last_error: g.dynamic_folder.and_then(|df| df.last_error),
        })
        .collect();

    let connections = connections_raw.into_iter().map(connection_to_dto).collect();

    Ok(InventorySnapshot {
        config_dir,
        platform: current_platform().to_string(),
        groups,
        connections,
        warnings,
    })
}

fn build_protocol_config(input: &SaveConnectionInput) -> ProtocolConfig {
    let build_ssh = || {
        let mut cfg = SshConfig::default();
        if let Some(key) = non_empty(input.ssh_key_path.clone()) {
            let path = PathBuf::from(key);
            cfg.key_path = Some(path.clone());
            cfg.key_source = SshKeySource::File { path };
        }
        cfg.proxy_jump = non_empty(input.ssh_proxy_jump.clone());
        cfg.startup_command = non_empty(input.ssh_startup_command.clone());
        cfg
    };

    match input.protocol.to_lowercase().as_str() {
        "rdp" => ProtocolConfig::Rdp(RdpConfig {
            ignore_certificate: input.rdp_ignore_cert,
            disable_nla: input.rdp_disable_nla,
            view_only: input.view_only,
            ..RdpConfig::default()
        }),
        "vnc" => ProtocolConfig::Vnc(VncConfig {
            view_only: input.view_only,
            scaling: input.vnc_scaling,
            ..VncConfig::default()
        }),
        "spice" => ProtocolConfig::Spice(SpiceConfig::default()),
        "telnet" => ProtocolConfig::Telnet(TelnetConfig::default()),
        "sftp" => ProtocolConfig::Sftp(build_ssh()),
        "mosh" => ProtocolConfig::Mosh(MoshConfig::default()),
        "serial" => ProtocolConfig::Serial(SerialConfig {
            device: input.host.trim().to_string(),
            ..SerialConfig::default()
        }),
        "winrm" => ProtocolConfig::WinRm(WinRmConfig::default()),
        "kubernetes" => ProtocolConfig::Kubernetes(KubernetesConfig {
            pod: (!input.host.trim().is_empty()).then(|| input.host.trim().to_string()),
            ..KubernetesConfig::default()
        }),
        "zerotrust" | "custom" => ProtocolConfig::ZeroTrust(ZeroTrustConfig {
            provider: rustconn_core::models::ZeroTrustProvider::Generic,
            provider_config: rustconn_core::models::ZeroTrustProviderConfig::Generic(
                rustconn_core::models::GenericZeroTrustConfig {
                    command_template: input.host.trim().to_string(),
                },
            ),
            custom_args: Vec::new(),
        }),
        "web" => ProtocolConfig::Web(WebConfig::default()),
        _ => ProtocolConfig::Ssh(build_ssh()),
    }
}

/// Creates a new connection or updates an existing one in `connections.toml`.
pub(crate) fn save_connection(input: SaveConnectionInput) -> Result<InventorySnapshot, String> {
    let config_manager = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    save_connection_with_cm(&config_manager, input)
}

pub(crate) fn save_connection_with_cm(
    config_manager: &ConfigManager,
    input: SaveConnectionInput,
) -> Result<InventorySnapshot, String> {
    let name = input.name.trim().to_string();
    let host = input.host.trim().to_string();
    if name.is_empty() {
        return Err("Connection name cannot be empty".to_string());
    }

    let group_uuid = match non_empty(input.group_id.clone()) {
        Some(raw) => Some(Uuid::parse_str(&raw).map_err(|e| format!("Invalid group ID: {e}"))?),
        None => None,
    };

    let _lock = config_write_lock();
    let mut connections = config_manager
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;

    let tags: Vec<String> = input
        .tags
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    if let Some(raw_id) = non_empty(input.id.clone()) {
        let target_id =
            Uuid::parse_str(&raw_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let existing = connections
            .iter_mut()
            .find(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {raw_id}"))?;
        check_may_move(existing, group_uuid)?;

        existing.name = name;
        existing.port = input.port;
        existing.username = non_empty(input.username.clone());
        existing.domain = non_empty(input.domain.clone());
        existing.group_id = group_uuid;
        existing.tags = tags;
        existing.description = non_empty(input.description.clone());
        if let Some(ref ps) = input.password_source {
            existing.password_source = parse_password_source(ps, &existing.password_source);
        }
        existing.updated_at = Utc::now();

        let new_proto_cfg = build_protocol_config(&input);
        let new_proto = new_proto_cfg.protocol_type();
        if existing.protocol == new_proto {
            match &mut existing.protocol_config {
                ProtocolConfig::Ssh(ssh_cfg) | ProtocolConfig::Sftp(ssh_cfg) => {
                    crate::conn_detail::apply_key_path(ssh_cfg, input.ssh_key_path.clone());
                    ssh_cfg.proxy_jump = non_empty(input.ssh_proxy_jump);
                    ssh_cfg.startup_command = non_empty(input.ssh_startup_command);
                }
                ProtocolConfig::Rdp(rdp_cfg) => {
                    rdp_cfg.ignore_certificate = input.rdp_ignore_cert;
                    rdp_cfg.disable_nla = input.rdp_disable_nla;
                    rdp_cfg.view_only = input.view_only;
                }
                ProtocolConfig::Vnc(vnc_cfg) => {
                    vnc_cfg.view_only = input.view_only;
                    vnc_cfg.scaling = input.vnc_scaling;
                }
                _ => {}
            }
        } else {
            existing.protocol = new_proto;
            existing.protocol_config = new_proto_cfg;
        }
        crate::conn_detail::apply_host(existing, &host)?;
        refuse_option_as_destination(&existing.host, existing.username.as_deref())?;
    } else {
        let proto_cfg = build_protocol_config(&input);
        let mut conn = Connection::new(name, host.clone(), input.port, proto_cfg);
        crate::conn_detail::apply_host(&mut conn, &host)?;
        conn.username = non_empty(input.username);
        refuse_option_as_destination(&conn.host, conn.username.as_deref())?;
        conn.domain = non_empty(input.domain);
        conn.group_id = group_uuid;
        conn.tags = tags;
        conn.description = non_empty(input.description);
        if let Some(ref ps) = input.password_source {
            conn.password_source = parse_password_source(ps, &conn.password_source);
        }
        connections.push(conn);
    }

    config_manager
        .save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;

    load_inventory_with_cm(config_manager)
}

pub(crate) fn parse_connection_ids(connection_ids: &[String]) -> Result<Vec<Uuid>, String> {
    connection_ids
        .iter()
        .map(|id| Uuid::parse_str(id).map_err(|e| format!("Invalid connection ID: {e}")))
        .collect()
}

/// Fails when one of the connections is no longer there, so that all are changed or none.
pub(crate) fn check_all_exist(connections: &[Connection], ids: &[Uuid]) -> Result<(), String> {
    let known: HashSet<Uuid> = connections.iter().map(|c| c.id).collect();
    ids.iter()
        .find(|id| !known.contains(id))
        .map_or(Ok(()), |id| Err(format!("Connection not found: {id}")))
}

/// Deletes connections by ID and writes `connections.toml` once.
pub(crate) fn delete_connections_with_cm(
    config_manager: &ConfigManager,
    connection_ids: &[String],
) -> Result<InventorySnapshot, String> {
    let ids = parse_connection_ids(connection_ids)?;
    let _lock = config_write_lock();
    let mut connections = config_manager
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;

    check_all_exist(&connections, &ids)?;
    let ids: HashSet<Uuid> = ids.into_iter().collect();
    connections.retain(|c| !ids.contains(&c.id));

    config_manager
        .save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;

    load_inventory_with_cm(config_manager)
}

#[cfg(test)]
pub(crate) fn create_group_with_cm(
    config_manager: &ConfigManager,
    name: &str,
    parent_id: Option<String>,
    description: Option<String>,
    icon: Option<String>,
) -> Result<InventorySnapshot, String> {
    add_group(
        config_manager,
        new_group(name, parent_id, description, icon, None)?,
    )
}

/// A group as the user filled it in, not saved yet.
pub(crate) fn new_group(
    name: &str,
    parent_id: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    environment: Option<&String>,
) -> Result<ConnectionGroup, String> {
    let clean_name = name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Group name cannot be empty".to_string());
    }
    let mut group = ConnectionGroup::new(clean_name);
    group.parent_id = non_empty(parent_id)
        .map(|raw| Uuid::parse_str(&raw))
        .transpose()
        .map_err(|e| format!("Invalid parent ID: {e}"))?;
    group.expanded = true;
    group.description = non_empty(description);
    group.icon = non_empty(icon);
    group.environment = environment_from(environment);
    Ok(group)
}

pub(crate) fn add_group(
    config_manager: &ConfigManager,
    group: ConnectionGroup,
) -> Result<InventorySnapshot, String> {
    let _lock = config_write_lock();
    let mut groups = config_manager
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    groups.push(group);
    config_manager
        .save_groups(&groups)
        .map_err(|e| format!("Failed to save groups: {e}"))?;
    load_inventory_with_cm(config_manager)
}

/// Persists a group's expanded/collapsed state in `groups.toml`.
pub(crate) fn set_group_expanded(group_id: &str, expanded: bool) -> Result<(), String> {
    let target_id = Uuid::parse_str(group_id).map_err(|e| format!("Invalid group ID: {e}"))?;
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let _lock = config_write_lock();
    let mut groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    if let Some(group) = groups.iter_mut().find(|g| g.id == target_id)
        && group.expanded != expanded
    {
        group.expanded = expanded;
        cm.save_groups(&groups)
            .map_err(|e| format!("Failed to save groups: {e}"))?;
    }
    Ok(())
}

/// Updates the fields of an existing group, and its parent if that makes no circle.
pub(crate) fn update_group_with_cm(
    cm: &ConfigManager,
    group_id: &str,
    edit: GroupEdit,
    login: Option<&GroupLoginDto>,
) -> Result<InventorySnapshot, String> {
    let _lock = config_write_lock();
    let mut groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    edit_group(&mut groups, group_id, edit, login)?;
    cm.save_groups(&groups)
        .map_err(|e| format!("Failed to save groups: {e}"))?;

    load_inventory_with_cm(cm)
}

/// Makes the changes of [`update_group_with_cm`] in `groups` only. Returns the changed group.
pub(crate) fn edit_group<'a>(
    groups: &'a mut [ConnectionGroup],
    group_id: &str,
    edit: GroupEdit,
    login: Option<&GroupLoginDto>,
) -> Result<&'a ConnectionGroup, String> {
    let target_id = Uuid::parse_str(group_id).map_err(|e| format!("Invalid group ID: {e}"))?;
    let clean_name = edit.name.trim().to_string();
    if clean_name.is_empty() {
        return Err("Group name cannot be empty".to_string());
    }

    let theme = theme_from(edit.theme)?;

    let parent_uuid = match non_empty(edit.parent_id) {
        Some(raw) => Some(Uuid::parse_str(&raw).map_err(|e| format!("Invalid parent ID: {e}"))?),
        None => None,
    };

    // Guard against moving a group into itself or one of its descendants.
    if let Some(mut cursor) = parent_uuid {
        let mut seen = HashSet::new();
        while seen.insert(cursor) {
            if cursor == target_id {
                return Err("Cannot move a group inside itself".to_string());
            }
            let Some(next) = groups
                .iter()
                .find(|g| g.id == cursor)
                .and_then(|g| g.parent_id)
            else {
                break;
            };
            cursor = next;
        }
    }

    let group = groups
        .iter_mut()
        .find(|g| g.id == target_id)
        .ok_or_else(|| format!("Group not found: {group_id}"))?;
    group.name = clean_name;
    group.parent_id = parent_uuid;
    group.description = non_empty(edit.description);
    group.icon = non_empty(edit.icon);
    group.environment = environment_from(edit.environment.as_ref());
    group.theme_override = theme;
    if let Some(login) = login {
        login.apply(group)?;
    }
    Ok(group)
}

/// Removes what the refreshes of a dynamic folder have put in it, which means nothing without the
/// folder. What a dynamic folder inside it has stays.
pub(crate) fn remove_refreshed(
    folder: Uuid,
    groups: &mut Vec<ConnectionGroup>,
    connections: &mut Vec<Connection>,
) {
    use rustconn_core::dynamic_folder::{descendant_group_ids, empty_dynamic_subgroup_ids};
    let is_folder = |g: &&ConnectionGroup| g.dynamic_folder.is_some();
    if !groups.iter().filter(is_folder).any(|g| g.id == folder) {
        return;
    }
    let mut own = descendant_group_ids(folder, groups);
    for inner in groups.iter().filter(is_folder).filter(|g| g.id != folder) {
        if own.contains(&inner.id) {
            let others = descendant_group_ids(inner.id, groups);
            own.retain(|id| !others.contains(id));
        }
    }
    connections.retain(|c| !(c.is_dynamic && c.group_id.is_some_and(|g| own.contains(&g))));
    let empty = empty_dynamic_subgroup_ids(folder, groups, connections);
    groups.retain(|g| !empty.contains(&g.id));
}

/// Deletes a group while promoting any direct child groups and connections to its parent.
pub(crate) fn delete_group_with_cm(
    cm: &ConfigManager,
    group_id: &str,
) -> Result<InventorySnapshot, String> {
    let target_id = Uuid::parse_str(group_id).map_err(|e| format!("Invalid group ID: {e}"))?;
    let _lock = config_write_lock();
    let mut groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;

    let environment = effective_group_environment(target_id, &groups);
    let promoted_parent = groups
        .iter()
        .find(|g| g.id == target_id)
        .ok_or_else(|| format!("Group not found: {group_id}"))?
        .parent_id;

    remove_refreshed(target_id, &mut groups, &mut connections);

    groups.retain(|g| g.id != target_id);
    // What the group said stays, so that a protected system is still one, unless the group above says it.
    let above = promoted_parent.map_or_else(Environment::default, |id| {
        effective_group_environment(id, &groups)
    });
    let keep_environment = |own: &mut Environment| {
        if own.is_inherit() && environment != above {
            own.clone_from(&environment);
        }
    };
    for g in &mut groups {
        if g.parent_id == Some(target_id) {
            g.parent_id = promoted_parent;
            keep_environment(&mut g.environment);
        }
    }
    for c in &mut connections {
        if c.group_id == Some(target_id) {
            c.group_id = promoted_parent;
            keep_environment(&mut c.environment);
        }
    }

    cm.save_groups(&groups)
        .map_err(|e| format!("Failed to save groups: {e}"))?;
    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;

    load_inventory_with_cm(cm)
}

/// A refresh would list a moved connection of a dynamic folder a second time.
pub(crate) fn check_may_move(connection: &Connection, group: Option<Uuid>) -> Result<(), String> {
    if connection.is_dynamic && connection.group_id != group {
        return Err(format!(
            "\"{}\" stays in the folder that lists it. Duplicate it to have a copy elsewhere",
            connection.name
        ));
    }
    Ok(())
}

/// Moves connections to a target group (or root when `None`), in the order given and right
/// before `before_connection_id` if there is one. Writes `connections.toml` once.
pub(crate) fn move_connections_with_cm(
    cm: &ConfigManager,
    connection_ids: &[String],
    target_group_id: Option<String>,
    before_connection_id: Option<String>,
) -> Result<InventorySnapshot, String> {
    let ids = parse_connection_ids(connection_ids)?;
    let group_uuid = match non_empty(target_group_id) {
        Some(raw) => Some(Uuid::parse_str(&raw).map_err(|e| format!("Invalid group ID: {e}"))?),
        None => None,
    };
    let before_uuid = match non_empty(before_connection_id) {
        Some(raw) => {
            Some(Uuid::parse_str(&raw).map_err(|e| format!("Invalid target connection ID: {e}"))?)
        }
        None => None,
    };

    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;

    check_all_exist(&connections, &ids)?;
    let moving: HashSet<Uuid> = ids.iter().copied().collect();
    let now = Utc::now();
    for connection in connections.iter_mut().filter(|c| moving.contains(&c.id)) {
        check_may_move(connection, group_uuid)?;
        connection.group_id = group_uuid;
        connection.updated_at = now;
    }

    // The others in the target group (sorted by existing sort_order, then name), with the moved
    // ones in the requested slot, get clean sequential sort_order values.
    let mut siblings: Vec<&Connection> = connections
        .iter()
        .filter(|c| c.group_id == group_uuid && !moving.contains(&c.id))
        .collect();
    siblings.sort_by(|a, b| (a.sort_order, &a.name).cmp(&(b.sort_order, &b.name)));
    let mut order: Vec<Uuid> = siblings.iter().map(|c| c.id).collect();
    let slot = before_uuid
        .and_then(|before| order.iter().position(|id| *id == before))
        .unwrap_or(order.len());
    order.splice(slot..slot, ids);

    let places: HashMap<Uuid, usize> = order.into_iter().zip(0..).collect();
    for connection in &mut connections {
        if let Some(place) = places.get(&connection.id) {
            connection.sort_order = i32::try_from(*place).unwrap_or(i32::MAX);
        }
    }

    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;

    load_inventory_with_cm(cm)
}

/// Toggles the pinned/favorite flag on a saved connection.
pub(crate) fn toggle_connection_favorite(connection_id: &str) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    toggle_connection_favorite_with_cm(&cm, connection_id)
}

pub(crate) fn toggle_connection_favorite_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<InventorySnapshot, String> {
    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let conn = connections
        .iter_mut()
        .find(|c| c.id == target_id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
    conn.toggle_pin();
    conn.updated_at = Utc::now();
    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;
    load_inventory_with_cm(cm)
}

/// Makes favorites of several connections at once. Those that already are, or that no longer
/// exist, are left alone.
pub(crate) fn add_connections_to_favorites(
    connection_ids: &[String],
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    add_connections_to_favorites_with_cm(&cm, connection_ids)
}

pub(crate) fn add_connections_to_favorites_with_cm(
    cm: &ConfigManager,
    connection_ids: &[String],
) -> Result<InventorySnapshot, String> {
    let ids = connection_ids
        .iter()
        .map(|id| Uuid::parse_str(id).map_err(|e| format!("Invalid connection ID: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    for conn in &mut connections {
        if ids.contains(&conn.id) && !conn.is_pinned {
            conn.toggle_pin();
        }
    }
    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;
    load_inventory_with_cm(cm)
}

/// Renames a saved connection in place without altering any other fields.
pub(crate) fn rename_connection_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
    new_name: &str,
) -> Result<InventorySnapshot, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("Connection name cannot be empty".to_string());
    }
    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let conn = connections
        .iter_mut()
        .find(|c| c.id == target_id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
    conn.name = trimmed.to_string();
    conn.updated_at = Utc::now();
    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;
    load_inventory_with_cm(cm)
}

/// Duplicates a saved connection with a fresh UUID, as `name` or with a `" (Copy)"` suffix.
pub(crate) fn duplicate_connection(
    connection_id: &str,
    name: Option<&str>,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    duplicate_connection_with_cm(&cm, connection_id, name)
}

pub(crate) fn duplicate_connection_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
    name: Option<&str>,
) -> Result<InventorySnapshot, String> {
    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let source = connections
        .iter()
        .find(|c| c.id == target_id)
        .cloned()
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    let mut copy = copy_of_connection(&source, &connections);
    // In the language of the interface.
    if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
        copy.name = name.to_string();
        let mut number = 2;
        while connections.iter().any(|c| c.name == copy.name) {
            copy.name = format!("{name} {number}");
            number += 1;
        }
    }
    connections.push(copy);

    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save duplicated connection: {e}"))?;
    load_inventory_with_cm(cm)
}

/// A new connection with the settings of `source`.
pub(crate) fn copy_of_connection(source: &Connection, existing: &[Connection]) -> Connection {
    let mut copy = source.clone();
    copy.id = Uuid::new_v4();
    copy.name = format!("{} (Copy)", source.name);
    let mut number = 2;
    while existing.iter().any(|c| c.name == copy.name) {
        copy.name = format!("{} (Copy {number})", source.name);
        number += 1;
    }
    copy.is_dynamic = false;
    copy.created_at = Utc::now();
    copy.updated_at = Utc::now();
    copy.sort_order = copy.sort_order.saturating_add(1);
    copy
}

/// Duplicates a saved connection across a numeric range, replacing `{n}` in name & host.
pub(crate) fn duplicate_connection_range(
    connection_id: &str,
    name_template: &str,
    host_template: &str,
    start: u32,
    end: u32,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    duplicate_connection_range_with_cm(&cm, connection_id, name_template, host_template, start, end)
}

pub(crate) fn duplicate_connection_range_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
    name_template: &str,
    host_template: &str,
    start: u32,
    end: u32,
) -> Result<InventorySnapshot, String> {
    if start > end {
        return Err("Range start must be less than or equal to end".to_string());
    }
    let count = end.saturating_sub(start).saturating_add(1);
    if count > 100 {
        return Err("Range cannot exceed 100 connections at once".to_string());
    }
    let name_tpl = name_template.trim();
    let host_tpl = host_template.trim();
    if name_tpl.is_empty() || host_tpl.is_empty() {
        return Err("Name and host templates cannot be empty".to_string());
    }

    let target_id =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let source = connections
        .iter()
        .find(|c| c.id == target_id)
        .cloned()
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    let range_token = concat!("{", "n}");
    let now = Utc::now();
    for (offset, n) in (start..=end).enumerate() {
        let mut clone = source.clone();
        let num = n.to_string();
        clone.id = Uuid::new_v4();
        clone.name = if name_tpl.contains(range_token) {
            name_tpl.replace(range_token, &num)
        } else {
            format!("{name_tpl}-{num}")
        };
        let host = if host_tpl.contains(range_token) {
            host_tpl.replace(range_token, &num)
        } else {
            host_tpl.to_string()
        };
        refuse_option_as_destination(&host, None)?;
        // Also the machine or the device that is opened, which some protocols keep apart.
        crate::conn_detail::apply_host(&mut clone, &host)?;
        clone.host = host;
        crate::cloud::check(&clone)?;
        clone.is_dynamic = false;
        clone.created_at = now;
        clone.updated_at = now;
        clone.sort_order = source
            .sort_order
            .saturating_add(i32::try_from(offset + 1).unwrap_or(1));
        connections.push(clone);
    }

    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save range duplicates: {e}"))?;
    load_inventory_with_cm(cm)
}

/// Returns the formatted CLI command preview for a saved connection.
pub(crate) fn connection_command_preview(connection_id: &str) -> Result<String, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    connection_command_preview_with_cm(&cm, connection_id)
}

pub(crate) fn connection_command_preview_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<String, String> {
    let target_uuid =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm.load_connections().unwrap_or_default();
    let conn = connections
        .iter()
        .find(|c| c.id == target_uuid)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    if let Ok(launch) = resolve_connection_launch_with_cm(cm, connection_id) {
        let args = crate::cloud::readable_args(&launch.args.join(" "), &launch.env);
        return Ok(format!("{} {args}", launch.program));
    }

    let proto = conn.protocol.as_str();
    let user_prefix = conn
        .username
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .map_or_else(String::new, |u| format!("{u}@"));
    Ok(format!(
        "{proto}://{user_prefix}{}:{}",
        conn.host, conn.port
    ))
}

/// Copies `-J <jump>` / `-o ProxyJump=...` / `-o ProxyCommand=...` flags from an SSH
/// argument list into `target` (used to forward bastion settings to `ssh-copy-id`).
fn append_proxy_jump_args(ssh_args: &[String], target: &mut Vec<String>) {
    let mut idx = 0;
    while idx < ssh_args.len() {
        if ssh_args[idx] == "-J" && idx + 1 < ssh_args.len() {
            target.push("-o".to_string());
            target.push(format!("ProxyJump={}", ssh_args[idx + 1]));
            idx += 2;
            continue;
        }
        if ssh_args[idx] == "-o"
            && idx + 1 < ssh_args.len()
            && (ssh_args[idx + 1].starts_with("ProxyJump=")
                || ssh_args[idx + 1].starts_with("ProxyCommand="))
        {
            target.push("-o".to_string());
            target.push(ssh_args[idx + 1].clone());
            idx += 2;
            continue;
        }
        idx += 1;
    }
}

/// Resolves a connection only to check its host keys: jump hosts are left to the caller.
pub(crate) fn resolve_host_key_launch(connection_id: &str) -> Result<LaunchCommand, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let mut launch = resolve_connection_launch_internal(&cm, connection_id, false, false)?;
    if launch.jump_context.is_some() {
        crate::strip_proxy_jump_args(&mut launch.args);
    }
    Ok(launch)
}

/// Mosh talks to the host itself, over UDP. Going there directly would silently leave out a jump
/// host that the user counts on.
fn refuse_jump_host_for_mosh(
    connection: &Connection,
    groups: &[ConnectionGroup],
    network: &NetworkSettings,
) -> Result<(), String> {
    let jumps = resolve_ssh_jump_host_id(connection, groups, network).is_some()
        || resolve_ssh_proxy_jump(connection, groups, network).is_some();
    if jumps {
        return Err("Mosh cannot go through a jump host, and this connection inherits one. Use SSH, or set its Network Mode to Direct".to_string());
    }
    Ok(())
}

/// The saved connections that are jump hosts on the way to a connection, the first hop first.
pub(crate) fn jump_host_connection_ids(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<Vec<String>, String> {
    let launch = resolve_connection_launch_internal(cm, connection_id, false, false)?;
    let hops = launch.jump_context.map(|jump| jump.hop_connections);
    Ok(hops
        .into_iter()
        .flatten()
        .flatten()
        .map(|hop| hop.id.to_string())
        .collect())
}

/// Builds a specialized SSH tool launch command (edit remote file, ssh-copy-id, run script, tunnel).
pub(crate) fn resolve_connection_tool_launch(
    connection_id: &str,
    tool_kind: &str,
    arg: Option<&str>,
) -> Result<LaunchCommand, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    resolve_connection_tool_launch_with_cm(&cm, connection_id, tool_kind, arg)
}

/// The saved connection `connection_id`.
pub(crate) fn find_connection(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<Connection, String> {
    let id = Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    connections
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))
}

/// Installs the public key of the key file `path` on a server, with the login of `launch`.
fn key_install_launch(mut launch: LaunchCommand, path: &Path) -> Result<LaunchCommand, String> {
    let public = if path.extension().is_some_and(|ext| ext == "pub") {
        path.to_path_buf()
    } else {
        let mut name = path.as_os_str().to_owned();
        name.push(".pub");
        PathBuf::from(name)
    };
    let text = std::fs::read_to_string(&public)
        .map_err(|e| format!("Cannot read the public key '{}': {e}", public.display()))?;
    let command = rustconn_core::ssh_key_setup::install_command(&text)
        .ok_or_else(|| format!("'{}' is not a public SSH key", public.display()))?;
    launch.args.push(command);
    launch.title = format!("Key Setup: {}", launch.title);
    Ok(launch)
}

/// Shows the log of the Docker container that `conn` opens, with the login of `launch`.
fn docker_logs_launch(
    mut launch: LaunchCommand,
    conn: &Connection,
) -> Result<LaunchCommand, String> {
    let container = crate::ops::docker_container(conn)
        .ok_or("This connection does not open a Docker container")?;
    launch.args.insert(0, "-t".to_string());
    launch.args.push(container.logs_command());
    // Whoever writes in the log must not get an answer.
    if let Some((conn, _, _)) = &mut launch.vault_context {
        let rules = &mut conn.automation.expect_rules;
        rules.retain(rustconn_core::proxmox::is_sudo_rule);
    }
    launch.title = format!("Logs: {}", launch.title);
    Ok(launch)
}

pub(crate) fn resolve_connection_tool_launch_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
    tool_kind: &str,
    arg: Option<&str>,
) -> Result<LaunchCommand, String> {
    if tool_kind == "cloud_sign_in" {
        let conn = find_connection(cm, connection_id)?;
        return crate::cloud::sign_in_launch(&conn, arg.unwrap_or_default());
    }
    let mut launch = resolve_connection_launch_internal(cm, connection_id, false, false)?;
    if launch.program != "ssh" {
        return Err("This tool requires an SSH connection".to_string());
    }

    match tool_kind {
        "docker_logs" => docker_logs_launch(launch, &find_connection(cm, connection_id)?),
        "edit_remote_file" => {
            let path = arg
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Remote file path is required".to_string())?;
            let quoted = rustconn_core::shell_escape::escape_path(path);
            let remote_cmd = format!("${{EDITOR:-nano}} {quoted}");
            launch.args.insert(0, "-t".to_string());
            launch.args.push(remote_cmd);
            launch.title = format!("Edit: {} ({})", path, launch.title);
            Ok(launch)
        }
        "setup_key_auth" => {
            let key_path_raw = arg
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "SSH key path is required".to_string())?;
            let key_path = expand_leading_tilde(key_path_raw);
            // Windows does not have it.
            if rustconn_core::which::find_in_path("ssh-copy-id").is_none() {
                return key_install_launch(launch, &key_path);
            }
            let conn = find_connection(cm, connection_id)?;
            let groups = cm.load_groups().unwrap_or_default();
            let dest = resolve_username(&conn, &groups)
                .map_or_else(|| conn.host.clone(), |u| format!("{u}@{}", conn.host));
            let mut args = vec![
                "-i".to_string(),
                key_path.display().to_string(),
                "-p".to_string(),
                conn.port.to_string(),
            ];
            // Forward jump host / ProxyJump if the connection uses a bastion.
            append_proxy_jump_args(&launch.args, &mut args);
            args.push(dest);
            Ok(LaunchCommand {
                program: "ssh-copy-id".to_string(),
                args,
                title: format!("Key Setup: {}", conn.name),
                env: launch.env,
                history_entry: None,
                supports_ssh_askpass: true,
                vault_context: launch.vault_context,
                jump_context: launch.jump_context,
            })
        }
        "browser_tunnel" => {
            let local_port = arg
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("1080");
            // The forwards of the connection may already be in use by its open terminal, and would
            // then stop the proxy: a taken port must end the session, not leave it without proxy.
            while let Some(at) = launch
                .args
                .iter()
                .position(|a| matches!(a.as_str(), "-L" | "-R" | "-D"))
            {
                launch.args.drain(at..(at + 2).min(launch.args.len()));
            }
            let proxy_args = [
                "-v".to_string(),
                "-D".to_string(),
                format!("127.0.0.1:{local_port}"),
                "-o".to_string(),
                "ExitOnForwardFailure=yes".to_string(),
            ];
            launch.args.splice(0..0, proxy_args);
            launch.title = format!("Tunnel :{local_port} ({})", launch.title);
            Ok(launch)
        }
        "run_local_script" => {
            let script = arg
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Local script path is required".to_string())?;
            let script_path = expand_leading_tilde(script);
            let content = std::fs::read_to_string(&script_path).map_err(|e| {
                format!(
                    "Failed to read local script '{}': {e}",
                    script_path.display()
                )
            })?;
            let quoted = rustconn_core::shell_escape::escape_path(&content);
            launch.args.push(format!("sh -c {quoted}"));
            launch.title = format!("Script ({})", launch.title);
            Ok(launch)
        }
        _ => Err(format!("Unknown connection tool: {tool_kind}")),
    }
}

/// Refuses a host or username that `ssh` and the other clients would read as an option, such as
/// `-oProxyCommand=…`.
pub(crate) fn refuse_option_as_destination(
    host: &str,
    username: Option<&str>,
) -> Result<(), String> {
    if host.trim_start().starts_with('-') {
        return Err("Host cannot start with \"-\"".to_string());
    }
    if username.is_some_and(|u| u.trim_start().starts_with('-')) {
        return Err("Username cannot start with \"-\"".to_string());
    }
    Ok(())
}

/// The value of a connection, or the one it inherits from the nearest group that has it.
fn own_or_inherited(
    own: Option<&String>,
    connection: &Connection,
    groups: &[ConnectionGroup],
    of_group: impl Fn(&ConnectionGroup) -> Option<&String>,
) -> Option<String> {
    let given = |value: &&String| !value.trim().is_empty();
    if let Some(own) = own.filter(given) {
        return Some(own.clone());
    }
    let mut visited = HashSet::new();
    let mut current = connection.group_id;
    while let Some(id) = current {
        if !visited.insert(id) {
            return None;
        }
        let group = groups.iter().find(|g| g.id == id)?;
        if let Some(inherited) = of_group(group).filter(given) {
            return Some(inherited.clone());
        }
        current = group.parent_id;
    }
    None
}

pub(crate) fn resolve_username(
    connection: &Connection,
    groups: &[ConnectionGroup],
) -> Option<String> {
    own_or_inherited(connection.username.as_ref(), connection, groups, |g| {
        g.username.as_ref()
    })
}

pub(crate) fn resolve_domain(
    connection: &Connection,
    groups: &[ConnectionGroup],
) -> Option<String> {
    own_or_inherited(connection.domain.as_ref(), connection, groups, |g| {
        g.domain.as_ref()
    })
}

/// Held while `history.toml` is read, changed and written, because sessions end on their own
/// threads.
static HISTORY_LOCK: Mutex<()> = Mutex::new(());

/// Appends a connection event to `history.toml` (best effort, never fails the launch).
pub(crate) fn append_history_with_cm(cm: &ConfigManager, entry: ConnectionHistoryEntry) {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(mut entries) = cm.load_history() else {
        tracing::warn!("Refusing to append history: history.toml is unreadable");
        return;
    };
    entries.push(entry);
    if entries.len() > 250 {
        let excess = entries.len() - 250;
        entries.drain(0..excess);
    }
    let _ = cm.save_history(&entries);
}

/// Changes one entry of `history.toml`, unless the user has cleared it meanwhile.
pub(crate) fn update_history_with_cm(
    cm: &ConfigManager,
    id: Uuid,
    change: impl FnOnce(&mut ConnectionHistoryEntry),
) {
    let _lock = HISTORY_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(mut entries) = cm.load_history() else {
        return;
    };
    if let Some(entry) = entries.iter_mut().find(|e| e.id == id) {
        change(entry);
        let _ = cm.save_history(&entries);
    }
}

/// Resolves a saved connection into an executable terminal command.
///
/// `as_ssh` opens a shell on the server of an SFTP connection.
pub(crate) fn resolve_connection_launch(
    connection_id: &str,
    as_ssh: bool,
    container: Option<&str>,
    logs: bool,
) -> Result<LaunchCommand, String> {
    let config_manager = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    if let Some(container) = container {
        let view = if logs {
            PodView::Logs(container)
        } else {
            PodView::Shell(Some(container))
        };
        return resolve_pod_launch(&config_manager, connection_id, view);
    }
    resolve_connection_launch_internal(&config_manager, connection_id, true, as_ssh)
}

pub(crate) fn resolve_connection_launch_with_cm(
    config_manager: &ConfigManager,
    connection_id: &str,
) -> Result<LaunchCommand, String> {
    resolve_connection_launch_internal(config_manager, connection_id, true, false)
}

pub(crate) fn resolve_connection_launch_internal(
    config_manager: &ConfigManager,
    connection_id: &str,
    include_startup: bool,
    as_ssh: bool,
) -> Result<LaunchCommand, String> {
    let target_uuid =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;

    let connections = config_manager
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let groups = config_manager.load_groups().unwrap_or_default();
    let settings = config_manager
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());

    if let Some(pod) = connections.iter().find(|c| c.id == target_uuid)
        && let Some(PodSession::Local(program, args)) =
            pod_session(pod, &groups, PodView::Shell(None))
    {
        return Ok(local_pod_launch(pod, program, args, groups, settings));
    }
    let connection = &find_target(target_uuid, &connections, &groups)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    let effective_user = resolve_username(connection, &groups);
    refuse_option_as_destination(&connection.host, effective_user.as_deref())?;
    let history_entry = ConnectionHistoryEntry::new(
        connection.id,
        connection.name.clone(),
        connection.host.clone(),
        connection.port,
        crate::cloud::protocol_name(connection).to_string(),
        effective_user.clone(),
    );

    match connection.protocol {
        ProtocolType::Sftp if !as_ssh => build_sftp_launch(
            connection,
            &connections,
            &groups,
            &settings,
            effective_user,
            history_entry,
        ),
        ProtocolType::Ssh | ProtocolType::Sftp => {
            let mut launch = build_ssh_launch(
                connection,
                &connections,
                &groups,
                &settings,
                include_startup,
            )?;
            launch.history_entry = Some(history_entry);
            launch.supports_ssh_askpass = true;
            launch.vault_context = Some((connection.clone(), groups, settings));
            Ok(launch)
        }
        ProtocolType::Mosh => {
            refuse_jump_host_for_mosh(connection, &groups, &settings.network)?;
            let mut effective = connection.clone();
            effective.username = effective_user;
            if let ProtocolConfig::Mosh(ref mut cfg) = effective.protocol_config
                && cfg.ssh_port.is_none()
                && effective.port != 22
            {
                cfg.ssh_port = Some(effective.port);
            }
            let tokens = MoshProtocol::new()
                .build_command(&effective)
                .ok_or_else(|| "Failed to build MOSH command".to_string())?;
            let (program, args) = split_command_tokens(&tokens, "mosh")?;
            Ok(LaunchCommand {
                title: connection.name.clone(),
                program,
                args,
                env: HashMap::new(),
                history_entry: Some(history_entry),
                supports_ssh_askpass: true,
                vault_context: Some((connection.clone(), groups, settings)),
                jump_context: None,
            })
        }
        ProtocolType::Telnet
        | ProtocolType::Kubernetes
        | ProtocolType::Serial
        | ProtocolType::ZeroTrust
        | ProtocolType::WinRm => {
            let mut effective = connection.clone();
            effective.domain = resolve_domain(connection, &groups);
            let mut launch = build_cli_protocol_launch(&effective, effective_user, history_entry)?;
            launch.vault_context = Some((connection.clone(), groups, settings));
            Ok(launch)
        }
        other => Err(format!(
            "Protocol {other} does not launch in a terminal PTY"
        )),
    }
}

fn local_pod_launch(
    pod: &Connection,
    program: String,
    args: Vec<String>,
    groups: Vec<ConnectionGroup>,
    settings: AppSettings,
) -> LaunchCommand {
    let path = rustconn_core::cli_download::get_extended_path();
    LaunchCommand {
        title: pod.name.clone(),
        program,
        args,
        env: HashMap::from([("PATH".to_string(), path)]),
        history_entry: Some(pod_history(pod)),
        supports_ssh_askpass: false,
        vault_context: Some((pod.clone(), groups, settings)),
        jump_context: None,
    }
}

fn pod_history(pod: &Connection) -> ConnectionHistoryEntry {
    ConnectionHistoryEntry::new(
        pod.id,
        pod.name.clone(),
        pod.host.clone(),
        pod.port,
        pod.protocol.as_str().to_string(),
        None,
    )
}

/// Opens a shell in one container of a pod.
pub(crate) fn resolve_pod_launch(
    cm: &ConfigManager,
    connection_id: &str,
    view: PodView<'_>,
) -> Result<LaunchCommand, String> {
    let container = match view {
        PodView::Shell(container) => container.unwrap_or_default(),
        PodView::Logs(container) => container,
    };
    if !rustconn_core::kubernetes::is_resource_name(container) {
        return Err("Invalid container name".to_string());
    }
    let id = Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let (connections, groups, settings) = crate::vault::load_config(cm)?;
    let pod = connections
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| "This pod is no longer listed. Refresh the cluster".to_string())?;
    let mut launch = match pod_session(pod, &groups, view) {
        Some(PodSession::Local(program, args)) => {
            local_pod_launch(pod, program, args, groups, settings)
        }
        Some(PodSession::Remote(login)) => {
            let mut launch = build_ssh_launch(&login, &connections, &groups, &settings, true)?;
            launch.supports_ssh_askpass = true;
            launch.vault_context = Some((*login, groups, settings));
            launch.history_entry = Some(pod_history(pod));
            launch
        }
        None => return Err(format!("\"{}\" is not a pod of a cluster", pod.name)),
    };
    launch.title = format!("{} · {container}", pod.name);
    if matches!(view, PodView::Logs(_)) {
        launch.title = format!("Logs: {}", launch.title);
        launch.history_entry = None;
        // Whoever writes in the log must not get an answer.
        if let Some((conn, _, _)) = &mut launch.vault_context {
            conn.automation.expect_rules.clear();
        }
    }
    Ok(launch)
}

/// The `ssh` that logs in to `login`, to check the host keys on the way: jump hosts are left to
/// the caller.
pub(crate) fn resolve_ssh_target_launch(
    login: &Connection,
    connections: &[Connection],
    groups: Vec<ConnectionGroup>,
    settings: AppSettings,
) -> Result<LaunchCommand, String> {
    let mut launch = build_ssh_launch(login, connections, &groups, &settings, false)?;
    if launch.jump_context.is_some() {
        crate::strip_proxy_jump_args(&mut launch.args);
    }
    launch.supports_ssh_askpass = true;
    launch.vault_context = Some((login.clone(), groups, settings));
    Ok(launch)
}

/// The SSH settings with which every feature reaches a connection and logs in, with the key its
/// groups give it. The jump hosts are left to the caller.
pub(crate) fn effective_ssh_config(
    connection: &Connection,
    groups: &[ConnectionGroup],
) -> Option<SshConfig> {
    let (ProtocolConfig::Ssh(config) | ProtocolConfig::Sftp(config)) = &connection.protocol_config
    else {
        return None;
    };
    let mut config = config.clone();
    if config.key_path.is_none() {
        config.key_path = resolve_ssh_key_path(connection, groups);
    }
    config.proxy_command = config
        .proxy_command
        .map(|command| command.trim().to_string())
        .filter(|command| !command.is_empty());
    Some(config)
}

/// The arguments for `ssh` or `sftp` that log in to a connection like its terminal does, without
/// jump hosts.
pub(crate) fn ssh_login_args(connection: &Connection, groups: &[ConnectionGroup]) -> Vec<String> {
    effective_ssh_config(connection, groups).map_or_else(Vec::new, |mut config| {
        config.proxy_jump = None;
        config.login_args()
    })
}

/// How `sftp` has to be given a host: it takes what follows a `:` for a path.
pub(crate) fn sftp_host(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

fn build_sftp_launch(
    connection: &Connection,
    connections: &[Connection],
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    effective_user: Option<String>,
    history_entry: ConnectionHistoryEntry,
) -> Result<LaunchCommand, String> {
    let mut args = Vec::new();
    if connection.port != 22 {
        args.push("-P".to_string());
        args.push(connection.port.to_string());
    }
    args.extend(ssh_login_args(connection, groups));
    let jump_context =
        build_jump_launch_context(connection, connections, groups, &settings.network)?;
    if jump_context.is_some()
        && let Some(jump) =
            resolve_proxy_jump_value(connection, connections, groups, &settings.network)
    {
        args.push("-J".to_string());
        args.push(jump);
    }
    let host = sftp_host(&connection.host);
    let dest = match effective_user {
        Some(ref u) => format!("{u}@{host}"),
        None => host,
    };
    args.push(dest);
    Ok(LaunchCommand {
        title: format!("SFTP: {}", connection.name),
        program: "sftp".to_string(),
        args,
        env: HashMap::new(),
        history_entry: Some(history_entry),
        supports_ssh_askpass: true,
        vault_context: Some((connection.clone(), groups.to_vec(), settings.clone())),
        jump_context,
    })
}

fn build_cli_protocol_launch(
    connection: &Connection,
    effective_user: Option<String>,
    history_entry: ConnectionHistoryEntry,
) -> Result<LaunchCommand, String> {
    let (tokens, fallback) = match connection.protocol {
        ProtocolType::Telnet => {
            let mut cmd = TelnetProtocol::new()
                .build_command(connection)
                .unwrap_or_else(|| {
                    vec![
                        "telnet".to_string(),
                        connection.host.clone(),
                        connection.port.to_string(),
                    ]
                });
            if let Some(ref user) = effective_user
                && !user.trim().is_empty()
                && !cmd.iter().any(|a| a == "-l")
                && !cmd.is_empty()
            {
                cmd.insert(1, "-l".to_string());
                cmd.insert(2, user.trim().to_string());
            }
            (cmd, "telnet")
        }
        ProtocolType::Kubernetes => {
            let mut effective = connection.clone();
            if let ProtocolConfig::Kubernetes(ref mut cfg) = effective.protocol_config
                && cfg.pod.is_none()
                && !cfg.use_busybox
                && !effective.host.trim().is_empty()
            {
                cfg.pod = Some(effective.host.trim().to_string());
            }
            (
                KubernetesProtocol::new()
                    .build_command(&effective)
                    .ok_or_else(|| "Failed to build Kubernetes command".to_string())?,
                "kubectl",
            )
        }
        ProtocolType::Serial => {
            let mut effective = connection.clone();
            if let ProtocolConfig::Serial(ref mut cfg) = effective.protocol_config
                && cfg.device.trim().is_empty()
                && !effective.host.trim().is_empty()
            {
                cfg.device = effective.host.trim().to_string();
            }
            if cfg!(windows) {
                return Err("Serial connections do not work on Windows yet".to_string());
            }
            (
                SerialProtocol::new()
                    .build_command(&effective)
                    .ok_or_else(|| "Enter a serial device such as /dev/ttyUSB0".to_string())?,
                "picocom",
            )
        }
        ProtocolType::ZeroTrust => (crate::cloud::command(connection, effective_user)?, "sh"),
        ProtocolType::WinRm => {
            let mut effective = connection.clone();
            effective.username = effective_user;
            if let ProtocolConfig::WinRm(winrm) = &mut effective.protocol_config
                && !crate::policy::current().allows_ignoring_certificates()
            {
                winrm.accept_invalid_certs = false;
            }
            let command = if cfg!(windows) {
                rustconn_core::protocol::powershell_command(&effective)
            } else {
                WinRmProtocol::new().build_command(&effective)
            };
            (
                command.ok_or_else(|| "Failed to build WinRM command".to_string())?,
                "pwsh",
            )
        }
        other => {
            return Err(format!(
                "Protocol {other} does not launch in a terminal PTY"
            ));
        }
    };
    let (tokens, env) = if connection.protocol == ProtocolType::ZeroTrust {
        crate::cloud::for_this_system(connection, tokens)
    } else {
        (tokens, HashMap::new())
    };
    let (program, args) = split_command_tokens(&tokens, fallback)?;
    Ok(LaunchCommand {
        title: connection.name.clone(),
        program,
        args,
        env,
        history_entry: Some(history_entry),
        supports_ssh_askpass: false,
        vault_context: None,
        jump_context: None,
    })
}

pub(crate) fn expand_leading_tilde(raw: &str) -> PathBuf {
    rustconn_core::home_path::expand_tilde(raw)
}

fn split_command_tokens(
    tokens: &[String],
    fallback_prog: &str,
) -> Result<(String, Vec<String>), String> {
    let (program, args) = tokens
        .split_first()
        .ok_or_else(|| format!("Empty {fallback_prog} command"))?;
    Ok((program.clone(), args.to_vec()))
}

/// The jump hosts on the way to a connection. One with a `ProxyCommand` of its own has none, even
/// if its group or the settings name some: that command is its route.
///
/// Fails when one of them was deleted: without it the connection would go straight to its host,
/// which on this network may be another computer.
pub(crate) fn build_jump_launch_context(
    connection: &Connection,
    connections: &[Connection],
    groups: &[ConnectionGroup],
    network: &rustconn_core::config::NetworkSettings,
) -> Result<Option<JumpLaunchContext>, String> {
    if effective_ssh_config(connection, groups).is_some_and(|c| c.proxy_command.is_some()) {
        return Ok(None);
    }
    if let Some(gone) = find_dangling_bastions(connection, connections, groups, network)
        .iter()
        .find(|gone| gone.reason == DanglingReason::Missing)
    {
        let name = connections
            .iter()
            .find(|c| c.id == gone.source_id)
            .map_or(&connection.name, |c| &c.name);
        return Err(format!(
            "The jump host of \"{name}\" no longer exists. Choose another one in the connection, in \
             its group or in Settings"
        ));
    }
    let mut chain = resolve_jump_chain(connection, connections, groups, network);
    if chain.is_empty() {
        return Ok(None);
    }
    let mut hop_connections = Vec::new();
    let mut hops = Vec::new();
    for (spec, id) in chain.hops.iter().zip(&chain.hop_ids) {
        let saved = id.and_then(|id| connections.iter().find(|c| c.id == id));
        let hop = saved.map_or_else(JumpHop::default, |saved| jump_hop_of(saved, groups));
        let has_own_route = hop.proxy_command.is_some();
        hops.push(JumpHop {
            spec: spec.clone(),
            ..hop
        });
        hop_connections.push(saved.cloned());
        // As for a connection: its `ProxyCommand` is the route to it, whatever jump host it names.
        if has_own_route {
            break;
        }
    }
    chain.hops.truncate(hops.len());
    chain.hop_ids.truncate(hops.len());
    Ok(Some(JumpLaunchContext {
        chain,
        hop_connections,
        hops,
    }))
}

/// A saved connection as a jump host, with the key and the options it has when it is opened itself.
fn jump_hop_of(connection: &Connection, groups: &[ConnectionGroup]) -> JumpHop {
    let identity = resolve_ssh_key_path(connection, groups);
    let Some(mut config) = effective_ssh_config(connection, groups) else {
        return JumpHop {
            identity,
            ..JumpHop::default()
        };
    };
    let proxy_command = config.proxy_command.take();
    config.proxy_jump = None;
    config.key_path = None;
    config.key_source = rustconn_core::models::SshKeySource::Default;
    // What is left are pairs of `-o` and an option.
    let mut options: Vec<String> = config
        .login_args()
        .into_iter()
        .filter(|arg| arg != "-o")
        .collect();
    options.sort();
    if let Some(socket) = resolve_ssh_agent_socket(connection, groups)
        && !socket.trim().is_empty()
        && !socket.contains('"')
    {
        options.push(format!(
            "IdentityAgent=\"{}\"",
            socket.trim().replace('%', "%%")
        ));
    }
    JumpHop {
        identity,
        options,
        proxy_command,
        ..JumpHop::default()
    }
}

fn build_ssh_launch(
    connection: &Connection,
    connections: &[Connection],
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    include_startup: bool,
) -> Result<LaunchCommand, String> {
    let mut effective = connection.clone();
    effective.username = resolve_username(connection, groups);

    let proxy_jump = resolve_proxy_jump_value(connection, connections, groups, &settings.network);
    let agent_socket = resolve_ssh_agent_socket(connection, groups);

    if let Some(config) = effective_ssh_config(connection, groups) {
        effective.protocol_config = ProtocolConfig::Ssh(config);
    }
    let startup_cmd = if let ProtocolConfig::Ssh(ref mut ssh_cfg) = effective.protocol_config {
        // Windows OpenSSH does not support Unix-socket ControlMaster multiplexing.
        #[cfg(windows)]
        {
            ssh_cfg.use_control_master = false;
        }
        if ssh_cfg.proxy_jump.is_none() {
            ssh_cfg.proxy_jump = proxy_jump;
        }
        // Port 0 of a SOCKS proxy stands for any free one, which `ssh` does not know.
        ssh_cfg
            .assign_random_socks_ports(rustconn_core::ssh_tunnel::find_free_port)
            .map_err(|e| format!("No free port for the SOCKS proxy: {e}"))?;
        if include_startup {
            ssh_cfg
                .startup_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        } else {
            ssh_cfg.startup_command = None;
            // They belong to the terminal, which may already have the ports.
            ssh_cfg.port_forwards.clear();
            None
        }
    } else {
        None
    };

    let ssh = SshProtocol::new();
    let command_tokens = ssh
        .build_command(&effective)
        .ok_or_else(|| "Failed to build SSH command".to_string())?;

    let (program, raw_args) = command_tokens
        .split_first()
        .ok_or_else(|| "Empty SSH command".to_string())?;

    let mut args = raw_args.to_vec();

    // OpenSSH does not allocate a remote PTY when a remote command is given unless `-t` is passed.
    // Without `-t`, interactive consoles like Proxmox `exec pct enter <vmid>` or `exec qm terminal <vmid>`
    // have no TTY (no prompt, `top: failed tty get`, Ctrl+C kills SSH).
    if let Some(cmd) = startup_cmd {
        if !args.iter().any(|a| a == "-t" || a == "-tt") && args.len() >= 2 {
            let mut dest_idx = args.len() - 2;
            if dest_idx > 0 && args[dest_idx - 1] == "--" {
                dest_idx -= 1;
            }
            args.insert(dest_idx, "-t".to_string());
        }
        // For user-authored (non-dynamic) startup commands that do not already `exec`,
        // stay in an interactive login shell after the command runs (matching GTK RustConn).
        if !connection.is_dynamic
            && !cmd.contains("exec ")
            && let Some(last) = args.last_mut()
        {
            *last = format!("{cmd}; exec $SHELL -l");
        }
    }

    let mut env = HashMap::new();
    if let Some(sock) = agent_socket
        && !sock.trim().is_empty()
    {
        env.insert("SSH_AUTH_SOCK".to_string(), sock);
    }

    let jump_context =
        build_jump_launch_context(connection, connections, groups, &settings.network)?;
    Ok(LaunchCommand {
        title: connection.name.clone(),
        program: program.clone(),
        args,
        env,
        history_entry: None,
        supports_ssh_askpass: true,
        vault_context: None,
        jump_context,
    })
}

/// Parses a Quick Connect target for the protocol chosen next to it.
pub(crate) fn parse_quick_connect_as(
    target: &str,
    protocol: Option<&str>,
) -> Result<LaunchCommand, String> {
    let protocol = protocol.unwrap_or_default().trim().to_ascii_lowercase();
    if matches!(protocol.as_str(), "telnet" | "mosh") && !target.contains("://") {
        return parse_quick_connect(&format!("{protocol}://{}", target.trim()));
    }
    parse_quick_connect(target)
}

/// Parses a Quick Connect target string like `user@host`, `user@host:2222`,
/// `ops@[::1]:2222`, `ssh://...`, `telnet://...`, or `mosh://...`.
pub(crate) fn parse_quick_connect(target: &str) -> Result<LaunchCommand, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err("Enter a hostname (e.g. root@192.168.1.10 or host:2222)".to_string());
    }

    let (scheme, body) = if let Some(rest) = trimmed.strip_prefix("telnet://") {
        ("telnet", rest)
    } else if let Some(rest) = trimmed.strip_prefix("mosh://") {
        ("mosh", rest)
    } else if let Some(rest) = trimmed.strip_prefix("ssh://") {
        ("ssh", rest)
    } else {
        ("ssh", trimmed)
    };

    // At the last `@`, like `ssh`: a user may be `name@domain`.
    let (user, host_port) = match body.rsplit_once('@') {
        Some((u, rest)) if !u.is_empty() && !rest.is_empty() => (Some(u.to_string()), rest),
        _ => (None, body),
    };

    let (host, port) = if let Some(rest) = host_port.strip_prefix('[') {
        if let Some((addr, after)) = rest.split_once(']') {
            let parsed_port = after.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
            (addr.to_string(), parsed_port)
        } else {
            return Err("Invalid IPv6 host syntax".to_string());
        }
    } else if host_port.matches(':').count() > 1 {
        // An IPv6 address; with a port it needs brackets.
        (host_port.to_string(), None)
    } else if let Some((h, p)) = host_port.rsplit_once(':') {
        if let Ok(port_num) = p.parse::<u16>() {
            (h.to_string(), Some(port_num))
        } else {
            (host_port.to_string(), None)
        }
    } else {
        (host_port.to_string(), None)
    };

    if host.is_empty() {
        return Err("Host cannot be empty".to_string());
    }
    refuse_option_as_destination(&host, user.as_deref())?;

    let (program, args, effective_port, supports_ssh_askpass) = match scheme {
        "telnet" => {
            let p = port.unwrap_or(23);
            (
                "telnet".to_string(),
                vec![host.clone(), p.to_string()],
                p,
                false,
            )
        }
        "mosh" => {
            let p = port.unwrap_or(22);
            let mut mosh_args = Vec::new();
            if p != 22 {
                mosh_args.push("--ssh".to_string());
                mosh_args.push(format!("ssh -p {p}"));
            }
            let dest = match user {
                Some(ref u) => format!("{u}@{host}"),
                None => host.clone(),
            };
            mosh_args.push(dest);
            ("mosh".to_string(), mosh_args, p, true)
        }
        _ => {
            let p = port.unwrap_or(22);
            let mut ssh_args = Vec::new();
            if p != 22 {
                ssh_args.push("-p".to_string());
                ssh_args.push(p.to_string());
            }
            let dest = match user {
                Some(ref u) => format!("{u}@{host}"),
                None => host.clone(),
            };
            ssh_args.push(dest);
            ("ssh".to_string(), ssh_args, p, true)
        }
    };

    let history_entry = ConnectionHistoryEntry::new_quick_connect(
        host.clone(),
        effective_port,
        scheme.to_string(),
        user,
    );

    Ok(LaunchCommand {
        title: host,
        program,
        args,
        env: HashMap::new(),
        history_entry: Some(history_entry),
        supports_ssh_askpass,
        vault_context: None,
        jump_context: None,
    })
}

/// Resolved saved connection metadata for launching an embedded RDP or VNC session.
pub(crate) struct ResolvedDesktopConnection {
    pub(crate) connection: Connection,
    pub(crate) groups: Vec<ConnectionGroup>,
    pub(crate) settings: AppSettings,
    pub(crate) effective_username: Option<String>,
    pub(crate) effective_domain: Option<String>,
    pub(crate) history_entry: ConnectionHistoryEntry,
}

/// Loads a saved connection and resolves inherited fields for embedded RDP/VNC.
pub(crate) fn resolve_desktop_connection(
    connection_id: &str,
) -> Result<ResolvedDesktopConnection, String> {
    let target_uuid =
        Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;

    let config_manager = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let connections = config_manager
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let groups = config_manager.load_groups().unwrap_or_default();
    let settings = config_manager
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());

    let connection = connections
        .into_iter()
        .find(|c| c.id == target_uuid)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    let effective_username = resolve_username(&connection, &groups);
    let effective_domain = resolve_domain(&connection, &groups);
    let history_entry = ConnectionHistoryEntry::new(
        connection.id,
        connection.name.clone(),
        connection.host.clone(),
        connection.port,
        connection.protocol.as_str().to_string(),
        effective_username.clone(),
    );

    Ok(ResolvedDesktopConnection {
        connection,
        groups,
        settings,
        effective_username,
        effective_domain,
        history_entry,
    })
}
