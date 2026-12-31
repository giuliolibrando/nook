//! Proxmox VE / Dynamic Folders refresh and SSH Remote Host Monitoring.
//!
//! Directly reuses `rustconn_core::monitoring` (agentless `/proc/*`, `df`,
//! RouterOS) and `rustconn_core::dynamic_folder` + `rustconn_core::proxmox`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::connection::ssh_inheritance::resolve_ssh_agent_socket;
use rustconn_core::docker::{ContainerAction, OpenedContainer, container_of, read_action};
use rustconn_core::dynamic_folder::{
    self, descendant_group_ids, empty_dynamic_subgroup_ids, keep_user_credentials,
    plan_dynamic_refresh, settle_standalone, stable_subgroup_id, subgroup_icon_update,
};
use rustconn_core::models::{
    AutomationConfig, Connection, ConnectionGroup, DynamicFolderConfig, PasswordSource,
    ProtocolConfig, ProtocolType,
};
use rustconn_core::monitoring::{
    CollectorHandle, ExecTarget, Guest, GuestKind, JumpProxy, MetricsEvent, MonitoringSettings,
    RemoteOsType, SshExecSession, TOO_MUCH_OUTPUT, background_sudo, login_refused, start_collector,
};
use rustconn_core::proxmox;
use serde::Serialize;
use tauri::ipc::Channel;
use uuid::Uuid;

use crate::JumpHops;
use crate::config_write::config_write_lock;
use crate::inventory::{
    InventorySnapshot, build_jump_launch_context, load_inventory_with_cm,
    refuse_option_as_destination, ssh_login_args,
};
use crate::jump_proxy::nested_proxy_command;
use crate::port_knock::Door;
use crate::vault::VaultState;

/// Structured monitoring updates streamed to the terminal's bottom bar.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum MonitoringEventDto {
    Update {
        cpu_percent: f32,
        mem_used_kib: u64,
        mem_total_kib: u64,
        mem_percent: f32,
        disk_used_kib: u64,
        disk_total_kib: u64,
        disk_percent: f32,
        disk_mount: String,
        net_rx_bps: f64,
        net_tx_bps: f64,
        load_1: f32,
        load_5: f32,
        load_15: f32,
        /// The load is not known in a container, nor on RouterOS.
        has_load: bool,
        os_type: String,
    },
    SystemInfo {
        hostname: String,
        distro: String,
        kernel: String,
        uptime_secs: u64,
        cpu_cores: u16,
        arch: String,
    },
    Error {
        message: String,
    },
    Stopped,
}

/// The collector of one terminal session and the `ssh` connection it polls through.
struct Monitor {
    collector: CollectorHandle,
    ssh: SshExecSession,
}

impl Monitor {
    async fn stop(&self) {
        // First, so that the end of the running command does not count as an error.
        self.collector.stop().await;
        self.ssh.close().await;
    }
}

/// The route through `jump`, or `None` without jump hosts.
///
/// The polls run in the background, so no hop may ask anything or accept a new key.
fn monitoring_proxy(jump: JumpHops) -> Option<JumpProxy> {
    let JumpHops { hops, passwords } = jump;
    (!hops.is_empty()).then(|| JumpProxy {
        command: nested_proxy_command(&hops, 0, hops.len(), true),
        passwords,
    })
}

/// What the terminal of a connection runs after the login.
fn startup_command(conn: &Connection) -> Option<&str> {
    match &conn.protocol_config {
        ProtocolConfig::Ssh(ssh) => ssh.startup_command.as_deref(),
        _ => None,
    }
}

/// The Docker container that a connection opens on its host.
pub(crate) fn docker_container(conn: &Connection) -> Option<OpenedContainer> {
    container_of(startup_command(conn)?.trim())
}

/// Runs a command of the monitor on the host, or in the guest that the connection opens there.
async fn run_for_monitor(
    ssh: &SshExecSession,
    guest: Option<&Guest>,
    command: &str,
) -> Result<String, String> {
    let Some(guest) = guest else {
        return ssh.exec(command.to_string()).await;
    };
    let inside = guest
        .command(command, ssh.has_password())
        .ok_or("The container does not tell how much it uses")?;
    let output = ssh
        .exec_for_guest(inside, GUEST_TIMEOUT, guest.sudo)
        .await
        .map_err(|e| {
            if e == TOO_MUCH_OUTPUT {
                "The container printed too much".to_string()
            } else {
                e
            }
        })?;
    guest.read(command, &output)
}

/// `sudo` wants a password that is not the one of the login, or there is none.
const SUDO_REFUSED: &str = "sudo on the host does not accept the saved password";

const LOGIN_REFUSED: &str =
    "The monitor logs in by itself, and the server refused it: it needs a saved password or a key";

/// Entering a container takes longer than a command on its host.
const GUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Docker waits ten seconds before it kills a container, or what the container says.
const ACTION_TIMEOUT: Duration = Duration::from_secs(120);

/// Starts, stops or restarts the Docker container that a connection opens.
pub(crate) async fn container_action(
    vault: &VaultState,
    connection_id: &str,
    action: ContainerAction,
) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let conn = crate::inventory::find_connection(&cm, connection_id)?;
    let container =
        docker_container(&conn).ok_or("This connection does not open a Docker container")?;
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let groups = cm.load_groups().unwrap_or_default();
    let settings = cm.load_settings().unwrap_or_default();
    let ssh = background_ssh(vault, &conn, &connections, &groups, &settings, None).await?;
    let sudo = background_sudo(container.sudo.is_some(), ssh.has_password());
    let command = container.action_command(action, sudo);
    let result = ssh
        .exec_for_guest(command, ACTION_TIMEOUT, container.sudo.is_some())
        .await;
    ssh.close().await;
    result.and_then(|output| read_action(&output)).map_err(|e| {
        let name = &container.name;
        match action {
            ContainerAction::Start => format!("{name} was not started: {e}"),
            ContainerAction::Stop => format!("{name} was not stopped: {e}"),
            ContainerAction::Restart => format!("{name} was not restarted: {e}"),
        }
    })
}

/// What the registry holds for a terminal session.
enum MonitorSlot {
    /// Its credentials are still being looked up, by the call that put this here.
    Starting(Arc<()>),
    Running(Arc<Monitor>),
}

/// Manages active SSH remote host metrics collectors keyed by terminal session ID.
pub(crate) struct MonitoringManager {
    monitors: Arc<Mutex<HashMap<String, MonitorSlot>>>,
}

impl Default for MonitoringManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MonitoringManager {
    /// Creates an empty monitoring collector registry.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            monitors: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Starts an agentless SSH metrics collector for a live terminal session.
    pub(crate) async fn start(
        &self,
        vault: &VaultState,
        session_id: String,
        connection_id: String,
        on_event: Channel<MonitoringEventDto>,
    ) -> Result<(), String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.start_with_cm(&cm, vault, session_id, &connection_id, on_event)
            .await
    }

    /// Returns quietly, with nothing started, when the session is stopped in the meantime.
    async fn start_with_cm(
        &self,
        cm: &ConfigManager,
        vault: &VaultState,
        session_id: String,
        connection_id: &str,
        on_event: Channel<MonitoringEventDto>,
    ) -> Result<(), String> {
        let poisoned = |_| "Monitoring registry lock poisoned".to_string();
        let own = Arc::new(());
        let is_own =
            |slot: &MonitorSlot| matches!(slot, MonitorSlot::Starting(s) if Arc::ptr_eq(s, &own));

        // Stop any existing collector for the same session before starting a fresh one.
        let previous = self
            .monitors
            .lock()
            .map_err(poisoned)?
            .insert(session_id.clone(), MonitorSlot::Starting(Arc::clone(&own)));
        if let Some(MonitorSlot::Running(monitor)) = previous {
            monitor.stop().await;
        }

        let prepared = Self::prepare(cm, vault, connection_id).await;

        let mut guard = self.monitors.lock().map_err(poisoned)?;
        if !guard.get(&session_id).is_some_and(is_own) {
            return Ok(());
        }
        let (ssh, door, guest, mon_settings) = match prepared {
            Ok(prepared) => prepared,
            Err(err) => {
                guard.remove(&session_id);
                return Err(err);
            }
        };
        let exec = {
            let ssh = ssh.clone();
            let refused = Arc::new(AtomicBool::new(false));
            move |command: String| {
                let (ssh, door, guest) = (ssh.clone(), door.clone(), guest.clone());
                let refused = Arc::clone(&refused);
                async move {
                    let guest = guest.as_ref();
                    // Every try with a wrong password may bring a lock of the account closer.
                    if refused.load(Ordering::SeqCst) {
                        return Err(SUDO_REFUSED.to_string());
                    }
                    let result = run_for_monitor(&ssh, guest, &command).await;
                    if let (Some(guest), Err(err)) = (guest, &result)
                        && guest.is_refused_by_sudo(err)
                    {
                        refused.store(true, Ordering::SeqCst);
                        return Err(SUDO_REFUSED.to_string());
                    }
                    match &door {
                        // The server may have closed its port again since the last login.
                        Some(door) if result.is_err() => {
                            door.knock().await;
                            run_for_monitor(&ssh, guest, &command).await
                        }
                        _ => result,
                    }
                }
            }
        };
        let (collector, mut rx) = start_collector(mon_settings, exec);
        let monitor = Arc::new(Monitor { collector, ssh });
        guard.insert(
            session_id.clone(),
            MonitorSlot::Running(Arc::clone(&monitor)),
        );
        drop(guard);

        let monitors = Arc::clone(&self.monitors);
        tokio::spawn(async move {
            while let Some(ev) = rx.recv().await {
                if on_event.send(metrics_event_to_dto(ev)).is_err() {
                    break;
                }
            }
            if let Ok(mut guard) = monitors.lock()
                // Not the one that has replaced it since.
                && guard.get(&session_id).is_some_and(
                    |slot| matches!(slot, MonitorSlot::Running(m) if Arc::ptr_eq(m, &monitor)),
                )
            {
                guard.remove(&session_id);
            }
            monitor.stop().await;
        });

        Ok(())
    }

    /// Looks up how to reach the host of a connection. Connects to nothing yet.
    async fn prepare(
        cm: &ConfigManager,
        vault: &VaultState,
        connection_id: &str,
    ) -> Result<
        (
            SshExecSession,
            Option<Door>,
            Option<Guest>,
            MonitoringSettings,
        ),
        String,
    > {
        let target_id =
            Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let connections = cm
            .load_connections()
            .map_err(|e| format!("Failed to load connections: {e}"))?;
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm
            .load_settings()
            .unwrap_or_else(|_| AppSettings::default());

        let conn = connections
            .iter()
            .find(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?
            .clone();

        if !matches!(conn.protocol, ProtocolType::Ssh | ProtocolType::Sftp) {
            return Err("Host monitoring is only available for SSH sessions".to_string());
        }
        if conn.monitoring_config.as_ref().and_then(|mc| mc.enabled) == Some(false) {
            return Err("Host monitoring is disabled for this connection".to_string());
        }
        let guest = startup_command(&conn).and_then(Guest::of);
        if guest
            .as_ref()
            .is_some_and(|guest| guest.kind == GuestKind::SerialConsole)
        {
            return Err("A virtual machine cannot be monitored through its serial console".into());
        }

        let ssh = background_ssh(vault, &conn, &connections, &groups, &settings, None).await?;
        let jump = build_jump_launch_context(&conn, &connections, &groups, &settings.network)?;
        let door = Door::on_the_way(&conn, &groups, jump.as_ref()).await;

        let interval_secs = conn
            .monitoring_config
            .as_ref()
            .and_then(|mc| mc.interval_secs)
            .unwrap_or_else(|| settings.monitoring.effective_interval_secs());
        let mon_settings = MonitoringSettings {
            enabled: true,
            interval_secs,
            ..MonitoringSettings::default()
        };

        Ok((ssh, door, guest, mon_settings))
    }

    /// Stops an active host metrics collector for `session_id`.
    pub(crate) async fn stop(&self, session_id: &str) {
        let slot = self
            .monitors
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(session_id));
        if let Some(MonitorSlot::Running(monitor)) = slot {
            monitor.stop().await;
        }
    }

    /// Stops every active host metrics collector, with its `ssh` processes, on app exit.
    pub(crate) async fn stop_all(&self) {
        let monitors: Vec<Arc<Monitor>> = {
            let Ok(mut guard) = self.monitors.lock() else {
                return;
            };
            guard
                .drain()
                .filter_map(|(_, slot)| match slot {
                    MonitorSlot::Running(monitor) => Some(monitor),
                    MonitorSlot::Starting(_) => None,
                })
                .collect()
        };
        let mut stopping = tokio::task::JoinSet::new();
        for monitor in monitors {
            stopping.spawn(async move { monitor.stop().await });
        }
        while stopping.join_next().await.is_some() {}
    }
}

fn metrics_event_to_dto(ev: MetricsEvent) -> MonitoringEventDto {
    match ev {
        MetricsEvent::Update(m) => MonitoringEventDto::Update {
            cpu_percent: m.cpu_percent,
            mem_used_kib: m.memory.used_kib,
            mem_total_kib: m.memory.total_kib,
            mem_percent: m.memory.percent(),
            disk_used_kib: m.disk.used_kib,
            disk_total_kib: m.disk.total_kib,
            disk_percent: m.disk.percent(),
            disk_mount: m.disk.mount_point,
            net_rx_bps: m.network.rx_bytes_per_sec,
            net_tx_bps: m.network.tx_bytes_per_sec,
            load_1: m.load_average.one,
            load_5: m.load_average.five,
            load_15: m.load_average.fifteen,
            has_load: m.load_average.total_procs > 0,
            os_type: os_type_label(m.os_type).to_string(),
        },
        MetricsEvent::SystemInfoReady(info) => MonitoringEventDto::SystemInfo {
            hostname: info.hostname,
            distro: info.distro_name,
            kernel: info.kernel_version,
            uptime_secs: info.uptime_secs,
            cpu_cores: info.cpu_cores,
            arch: info.arch,
        },
        MetricsEvent::ParseError(msg) => MonitoringEventDto::Error {
            message: monitor_message(&msg),
        },
        MetricsEvent::Stopped => MonitoringEventDto::Stopped,
    }
}

/// What the bar of the monitor says when a reading fails.
fn monitor_message(error: &str) -> String {
    if login_refused(error) {
        return LOGIN_REFUSED.to_string();
    }
    if error.contains("timed out") {
        return "The server does not answer the monitor".to_string();
    }
    let Some((status, said)) = error
        .strip_prefix("SSH command failed (")
        .and_then(|rest| rest.split_once("):"))
    else {
        return error.to_string();
    };
    match said.trim() {
        // `ssh` gives 255 when the connection itself fails.
        "" if status.ends_with("255") => {
            "The monitor has lost the connection to the server".to_string()
        }
        "" => error.trim_end_matches([':', ' ']).to_string(),
        said => said.to_string(),
    }
}

const fn os_type_label(os: RemoteOsType) -> &'static str {
    match os {
        RemoteOsType::Linux => "Linux",
        RemoteOsType::RouterOs => "RouterOS",
        RemoteOsType::Unknown => "Unknown",
    }
}

/// Result of refreshing a dynamic folder (Proxmox VE or custom script).
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DynamicRefreshSummaryDto {
    pub(crate) group_name: String,
    pub(crate) discovered_count: usize,
    pub(crate) removed_count: usize,
    pub(crate) duration_ms: u64,
    pub(crate) warnings: Vec<String>,
    /// Which connections lead to a device that is online now, where the source says it.
    pub(crate) online: BTreeMap<Uuid, Option<bool>>,
    pub(crate) inventory: InventorySnapshot,
}

/// An `ssh` for commands on the host of `conn`, logging in like its terminal does. `password`
/// goes before the saved one. Does not log in yet, but knocks if the server wants it.
pub(crate) async fn background_ssh(
    vault: &VaultState,
    conn: &Connection,
    connections: &[Connection],
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    password: Option<secrecy::SecretString>,
) -> Result<SshExecSession, String> {
    let vault_creds = vault
        .resolve_for_connection(conn, groups, settings)
        .await
        .ok()
        .flatten();

    let username = resolve_effective_username(conn, groups)
        .or_else(|| vault_creds.as_ref().and_then(|c| c.username.clone()));
    refuse_option_as_destination(&conn.host, username.as_deref())?;
    let jump = build_jump_launch_context(conn, connections, groups, &settings.network)?;
    Box::pin(crate::port_knock::knock_on_the_way(
        conn,
        groups,
        jump.as_ref(),
    ))
    .await;
    let jump = crate::resolve_jump_hops(jump.as_ref(), groups, settings, vault).await?;
    let agent_socket = resolve_ssh_agent_socket(conn, groups);
    let password = password.or_else(|| vault_creds.and_then(|c| c.password));

    let mut login_args = ssh_login_args(conn, groups);
    let proxy = monitoring_proxy(jump);
    if password.is_some() && proxy.is_none() {
        let mut args = login_args.clone();
        args.extend(["-p".to_string(), conn.port.to_string(), "--".to_string()]);
        args.push(conn.host.clone());
        if let Some(route) = crate::host_key::proxy_without_password(&args).await {
            login_args.splice(0..0, ["-o".to_string(), format!("ProxyCommand={route}")]);
        }
    }

    let target = ExecTarget {
        host: conn.host.clone(),
        port: conn.port,
        username,
        // Among the login arguments, like the other options of the connection.
        identity_file: None,
        jump_host: None,
        agent_socket,
    };
    Ok(SshExecSession::with_login_args(
        target, password, proxy, login_args,
    ))
}

/// Refreshes a Proxmox VE, Docker or script-backed dynamic folder and persists updated hosts/subgroups.
pub(crate) async fn refresh_dynamic_folder(
    vault: &VaultState,
    group_id: &str,
) -> Result<DynamicRefreshSummaryDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    refresh_dynamic_folder_with_cm(&cm, vault, group_id).await
}

pub(crate) async fn refresh_dynamic_folder_with_cm(
    cm: &ConfigManager,
    vault: &VaultState,
    group_id: &str,
) -> Result<DynamicRefreshSummaryDto, String> {
    let base_id = Uuid::parse_str(group_id).map_err(|e| format!("Invalid group ID: {e}"))?;
    let groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let settings = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());

    let group = groups
        .iter()
        .find(|g| g.id == base_id)
        .ok_or_else(|| format!("Group not found: {group_id}"))?;

    let group_name = group.name.clone();
    let cfg = group
        .dynamic_folder
        .clone()
        .ok_or_else(|| format!("Group '{group_name}' is not a dynamic folder"))?;

    let exec_result = if cfg.kubernetes.is_some() {
        let config = (&connections[..], &groups[..], &settings);
        crate::kubernetes::discover(vault, group, config).await
    } else {
        discover_by_script_or_server(
            vault,
            &cfg,
            base_id,
            (&connections, &groups, &settings),
            None,
        )
        .await
    };

    let result = match exec_result {
        Ok(res) => res,
        Err(msg) => {
            record_refresh_error(cm, base_id, &msg);
            return Err(msg);
        }
    };

    let (discovered_count, removed_count) = save_refresh_result(cm, base_id, &group_name, &result)?;

    let inventory = load_inventory_with_cm(cm)?;
    let duration_ms = u64::try_from(result.duration.as_millis()).unwrap_or(u64::MAX);

    Ok(DynamicRefreshSummaryDto {
        group_name,
        discovered_count,
        removed_count,
        duration_ms,
        warnings: result.warnings,
        online: result
            .devices
            .iter()
            .map(|(id, device)| (*id, device.online))
            .collect(),
        inventory,
    })
}

pub(crate) async fn discover_by_script_or_server(
    vault: &VaultState,
    cfg: &DynamicFolderConfig,
    base_id: Uuid,
    (connections, groups, settings): (&[Connection], &[ConnectionGroup], &AppSettings),
    password: Option<secrecy::SecretString>,
) -> Result<rustconn_core::models::DynamicFolderResult, String> {
    if let Some(source) = &cfg.mesh {
        return rustconn_core::mesh::discover(source, base_id, cfg.timeout()).await;
    }
    let mut login = if let Some(probe) = crate::folder_source::server_probe(cfg, base_id) {
        let mut l = proxmox::folder_login(&probe, groups, connections, &settings.network);
        l.password = password;
        if l.password.is_none()
            && let Ok(Some(creds)) = vault.resolve_for_connection(&probe, groups, settings).await
        {
            l.password = creds.password;
        }
        l
    } else {
        proxmox::SshLogin::default()
    };

    // Execute discovery (Proxmox VE or Docker over SSH, or custom JSON script).
    let exec_result = dynamic_folder::execute(cfg, &login).await;
    // Drop any resolved password immediately after discovery completes.
    login.password = None;
    exec_result.map_err(|e| e.to_string())
}

fn record_refresh_error(cm: &ConfigManager, base_id: Uuid, message: &str) {
    let _lock = config_write_lock();
    let Ok(mut groups) = cm.load_groups() else {
        return;
    };
    if let Some(folder) = groups
        .iter_mut()
        .find(|g| g.id == base_id)
        .and_then(|g| g.dynamic_folder.as_mut())
    {
        folder.last_error = Some(message.to_string());
        let _ = cm.save_groups(&groups);
    }
}

/// Applies a finished discovery to the files as they are now: they can have changed while it ran.
fn save_refresh_result(
    cm: &ConfigManager,
    base_id: Uuid,
    group_name: &str,
    result: &rustconn_core::models::DynamicFolderResult,
) -> Result<(usize, usize), String> {
    let _lock = config_write_lock();
    let mut groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let cfg = groups
        .iter()
        .find(|g| g.id == base_id)
        .and_then(|g| g.dynamic_folder.clone())
        .ok_or_else(|| format!("Group '{group_name}' was removed while it was refreshing"))?;

    let counts = apply_dynamic_refresh_plan(base_id, &cfg, result, &mut groups, &mut connections);
    cm.save_groups(&groups)
        .map_err(|e| format!("Failed to save groups: {e}"))?;
    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;
    Ok(counts)
}

fn apply_dynamic_refresh_plan(
    base_id: Uuid,
    cfg: &DynamicFolderConfig,
    result: &rustconn_core::models::DynamicFolderResult,
    groups: &mut Vec<ConnectionGroup>,
    connections: &mut Vec<Connection>,
) -> (usize, usize) {
    let subtree = descendant_group_ids(base_id, groups);
    let subtree_set: HashSet<Uuid> = subtree.iter().copied().collect();

    let mut plan = plan_dynamic_refresh(base_id, &result.entries);
    keep_user_credentials(&mut plan, &result.entries, connections);
    let applied_devices = cfg.mesh.as_ref().map_or_else(BTreeMap::new, |source| {
        let (planned, applied) = (&mut plan.connections, &cfg.applied_devices);
        rustconn_core::mesh::settle(planned, connections, source, &result.devices, applied)
    });

    let standalone = settle_standalone(
        &mut plan,
        &cfg.standalone_connections,
        connections,
        &subtree,
        result.keep_unlisted_standalone,
    );

    if let Some(source) = &cfg.kubernetes {
        crate::kubernetes::apply_session_settings(&mut plan.connections, source);
    }
    let mut applied_variables = Vec::new();
    if cfg.proxmox.is_some() || cfg.docker.is_some() || cfg.mesh.is_some() {
        let proxmox = cfg.proxmox.as_ref().and_then(|s| s.session.as_deref());
        let docker = cfg.docker.as_ref().and_then(|s| s.session.as_deref());
        let mesh = cfg.mesh.as_ref().and_then(|s| s.session.as_deref());
        let session = proxmox.or(docker).or(mesh);
        crate::folder_source::apply_session_settings(
            &mut plan.connections,
            session,
            &cfg.applied_variables,
        );
        let session = session.into_iter();
        applied_variables.extend(session.flat_map(|s| s.local_variables.keys().cloned()));
        applied_variables.sort();
        // The replies can type a password, so they go where the login of the folder goes.
        for device in plan.connections.iter_mut().filter(|_| cfg.mesh.is_some()) {
            if device.password_source != PasswordSource::Inherit {
                device.automation = AutomationConfig::default();
            }
        }
    }
    // Shown even without a connection in them.
    let kept_folders: HashSet<Uuid> = result
        .folders
        .iter()
        .map(|name| {
            let id = stable_subgroup_id(base_id, name);
            if !plan.subgroups.iter().any(|g| g.id == id) {
                let mut sub = ConnectionGroup::with_parent(name.clone(), base_id);
                sub.id = id;
                plan.subgroups.push(sub);
            }
            id
        })
        .collect();

    for mut sub in plan.subgroups {
        if let Some(existing_sub) = groups.iter_mut().find(|g| g.id == sub.id) {
            if let Some(updated) = subgroup_icon_update(existing_sub, &sub) {
                *existing_sub = updated;
            }
        } else {
            // A cluster has many pods: its namespaces start closed.
            sub.expanded = sub.expanded && cfg.kubernetes.is_none();
            groups.push(sub);
        }
    }

    let stale_standalone: HashSet<Uuid> = standalone.delete.into_iter().collect();
    let before_count = connections.len();
    connections.retain(|c| {
        if stale_standalone.contains(&c.id) {
            return false;
        }
        if c.is_dynamic && c.group_id.is_some_and(|gid| subtree_set.contains(&gid)) {
            return false;
        }
        true
    });
    let removed_count = before_count.saturating_sub(connections.len());

    let discovered_count = plan.connections.len();
    connections.extend(plan.connections);

    let empty_subs: HashSet<Uuid> = empty_dynamic_subgroup_ids(base_id, groups, connections)
        .into_iter()
        .filter(|id| !kept_folders.contains(id))
        .collect();
    if !empty_subs.is_empty() {
        groups.retain(|g| !empty_subs.contains(&g.id));
    }

    if let Some(group) = groups.iter_mut().find(|g| g.id == base_id)
        && let Some(ref mut df) = group.dynamic_folder
    {
        df.last_refreshed_at = Some(Utc::now());
        df.last_error = None;
        df.standalone_connections = standalone.ids;
        df.applied_variables = applied_variables;
        df.applied_devices = applied_devices;
    }

    (discovered_count, removed_count)
}

fn resolve_effective_username(
    connection: &Connection,
    groups: &[ConnectionGroup],
) -> Option<String> {
    if let Some(ref u) = connection.username
        && !u.trim().is_empty()
    {
        return Some(u.clone());
    }
    let mut visited = HashSet::new();
    let mut current = connection.group_id;
    while let Some(gid) = current {
        if !visited.insert(gid) {
            return None;
        }
        let group = groups.iter().find(|g| g.id == gid)?;
        if let Some(ref u) = group.username
            && !u.trim().is_empty()
        {
            return Some(u.clone());
        }
        current = group.parent_id;
    }
    None
}

#[cfg(test)]
mod monitoring_tests {
    use rustconn_core::config::AppSettings;
    use rustconn_core::models::{Connection, ProtocolConfig, SshConfig};

    use super::monitoring_proxy;
    use crate::inventory::build_jump_launch_context;
    use crate::vault::VaultState;

    fn server(host: &str, jump: Option<&Connection>) -> Connection {
        let ssh = SshConfig {
            key_path: Some(format!("/keys/{host}").into()),
            jump_host_id: jump.map(|j| j.id),
            ..SshConfig::default()
        };
        Connection::new(host.into(), host.into(), 22, ProtocolConfig::Ssh(ssh))
    }

    #[test]
    fn a_deleted_jump_host_is_not_left_out() {
        let bastion = server("bastion", None);
        let target = server("target", Some(&bastion));
        let network = AppSettings::default().network;
        let error =
            build_jump_launch_context(&target, std::slice::from_ref(&target), &[], &network)
                .err()
                .expect("refused");
        assert!(error.contains("jump host of \"target\""), "{error}");
    }

    #[tokio::test]
    async fn monitoring_goes_through_every_jump_host_with_its_own_key() {
        let first = server("first", None);
        let second = server("second", Some(&first));
        let target = server("target", Some(&second));
        let connections = [first, second, target.clone()];
        let settings = AppSettings::default();

        let jump = build_jump_launch_context(&target, &connections, &[], &settings.network)
            .expect("jump hosts");
        let hops = crate::resolve_jump_hops(jump.as_ref(), &[], &settings, &VaultState::new())
            .await
            .expect("hops");
        let command = monitoring_proxy(hops).expect("a proxy").command;
        let command = rustconn_core::ssh_helper::readable_proxy_command(&command);

        // The command that reaches the target runs on `second`, and is itself reached through
        // `first`. The `%` tokens of the inner one are for the next `ssh`.
        let (outer, inner) = command.split_once("ProxyCommand=").expect("nested");
        assert!(outer.contains("-W \"[%h]:%p\"") && outer.contains("-i /keys/second"));
        assert!(inner.contains("-W \"[%%h]:%%p\"") && inner.contains("-i /keys/first"));
        assert!(inner.ends_with("first' second"), "{inner}");
        // Nothing can be asked, or accepted, in the background.
        for part in [outer, inner] {
            assert!(part.contains("StrictHostKeyChecking=yes") && part.contains("BatchMode=yes"));
        }
    }

    #[tokio::test]
    async fn every_feature_logs_in_like_the_terminal() {
        use rustconn_core::config::ConfigManager;
        use rustconn_core::models::{ConnectionGroup, SshKeySource};

        let dir = std::env::temp_dir().join(format!("nook-login-{}", uuid::Uuid::new_v4()));
        let cm = ConfigManager::with_config_dir(dir.clone());
        let mut group = ConnectionGroup::new("Group".to_string());
        group.ssh_key_path = Some("/keys/group".into());
        group.ssh_proxy_jump = Some("jump.example.com".to_string());
        let mut own_key = server("own-key", None);
        let mut own_proxy = server("2001:db8::1", None);
        own_proxy.group_id = Some(group.id);
        if let ProtocolConfig::Ssh(cfg) = &mut own_key.protocol_config {
            cfg.key_source = SshKeySource::File {
                path: "/keys/own".into(),
            };
            cfg.mptcp = true;
        }
        if let ProtocolConfig::Ssh(cfg) = &mut own_proxy.protocol_config {
            cfg.key_path = None;
            cfg.key_source = SshKeySource::Inherit;
            cfg.proxy_command = Some("nc %h %p".to_string());
            cfg.pkcs11_provider = Some("/lib/token.so".to_string());
        }
        cm.save_groups(&[group]).expect("save");
        cm.save_connections(&[own_key.clone(), own_proxy.clone()])
            .expect("save");

        let expected = [
            (&own_key, vec!["-i /keys/own", "-o IdentitiesOnly=yes"]),
            (
                &own_proxy,
                vec![
                    "-i /keys/group",
                    "-o ProxyCommand=nc %h %p",
                    "-o PKCS11Provider=/lib/token.so",
                ],
            ),
        ];
        let vault = VaultState::new();
        for (conn, expected) in expected {
            let id = conn.id.to_string();
            let terminal = crate::inventory::resolve_connection_launch_with_cm(&cm, &id)
                .expect("terminal")
                .args
                .join(" ");
            let sftp = crate::sftp_session::login_options(&cm, &vault, &id)
                .await
                .expect("sftp")
                .join(" ");
            let (monitor, _, guest, _) = super::MonitoringManager::prepare(&cm, &vault, &id)
                .await
                .expect("monitor");
            assert_eq!(guest, None);
            let monitor = monitor.login_args().join(" ");
            for option in expected {
                for (name, args) in [("T", &terminal), ("S", &sftp), ("M", &monitor)] {
                    assert!(args.contains(option), "{name}: {option} not in {args}");
                }
            }
            // The user's own ProxyCommand is the route, whatever the group says.
            assert!(!sftp.contains("jump.example.com") && !terminal.contains("-J"));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_container_is_not_taken_for_its_host() {
        let opens = |command: Option<String>| {
            let mut conn = Connection::new_ssh("c".into(), "host.example.com".into(), 22);
            if let ProtocolConfig::Ssh(ssh) = &mut conn.protocol_config {
                ssh.startup_command = command;
            }
            let guest = super::startup_command(&conn).and_then(super::Guest::of);
            (guest.is_some(), super::docker_container(&conn).is_some())
        };
        assert_eq!(opens(None), (false, false));
        assert_eq!(opens(Some("exec pct enter 101".into())), (true, false));
        let docker = rustconn_core::docker::shell_command("web", None);
        assert_eq!(opens(Some(docker)), (true, true));
    }

    #[tokio::test]
    async fn monitoring_without_jump_hosts_has_no_proxy() {
        let settings = AppSettings::default();
        let hops = crate::resolve_jump_hops(None, &[], &settings, &VaultState::new())
            .await
            .expect("no hops");
        assert!(monitoring_proxy(hops).is_none());
    }
}

#[cfg(all(test, unix))]
mod monitoring_start_tests {
    use super::*;

    #[tokio::test]
    async fn a_monitor_stopped_while_it_starts_does_not_start() {
        let dir = std::env::temp_dir().join(format!("nook-monitor-{}", Uuid::new_v4()));
        let cm = ConfigManager::with_config_dir(dir.clone());
        let mut conn = Connection::new_ssh("slow".to_string(), "192.0.2.1".to_string(), 22);
        // The password takes long enough for the tab to be closed first.
        conn.password_source = PasswordSource::Script("sleep 1".to_string());
        let id = conn.id.to_string();
        cm.save_connections(&[conn]).expect("save");

        let manager = MonitoringManager::new();
        let vault = VaultState::default();
        let session = "session".to_string();
        let slots = || manager.monitors.lock().expect("lock").len();

        let start = async |id: &str| {
            let events = Channel::new(|_| Ok(()));
            manager
                .start_with_cm(&cm, &vault, session.clone(), id, events)
                .await
        };
        let stop = async {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            assert_eq!(slots(), 1);
            manager.stop(&session).await;
        };
        let (started, ()) = tokio::join!(start(&id), stop);
        assert_eq!(started, Ok(()));
        assert_eq!(slots(), 0);

        // One that cannot start leaves nothing behind either.
        assert!(start(&Uuid::new_v4().to_string()).await.is_err());
        assert_eq!(slots(), 0);

        assert_eq!(start(&id).await, Ok(()));
        assert_eq!(slots(), 1);
        manager.stop_all().await;
        assert_eq!(slots(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod device_tests {
    use rustconn_core::mesh::Device;
    use rustconn_core::models::{DeviceState, DynamicFolderResult, MeshNetwork, MeshSource};

    use super::*;

    #[test]
    fn a_failed_reading_is_told_in_plain_words() {
        for (error, told) in [
            (
                "SSH command failed (exit status: 255):  ",
                "The monitor has lost the connection to the server",
            ),
            (
                "SSH command timed out after 10s",
                "The server does not answer the monitor",
            ),
            (
                "SSH command failed (exit status: 1): cat: no such file ",
                "cat: no such file",
            ),
            (
                "SSH command failed (exit status: 1):  ",
                "SSH command failed (exit status: 1)",
            ),
            (
                "SSH command failed (exit status: 255): a@b: Permission denied (password).",
                super::LOGIN_REFUSED,
            ),
            ("something else", "something else"),
        ] {
            assert_eq!(super::monitor_message(error), told);
        }
    }

    #[test]
    fn a_device_of_somebody_else_does_not_get_the_replies_of_the_folder() {
        let mut session = Connection::new_ssh(String::new(), String::new(), 22);
        session.automation.password_prompt = Some("PIN:".to_string());
        let mut source = MeshSource::new(MeshNetwork::Tailscale);
        source.session = Some(Box::new(session));
        let mut group = ConnectionGroup::new("Devices".to_string());
        let base = group.id;
        let mut result = DynamicFolderResult {
            entries: Vec::new(),
            warnings: Vec::new(),
            duration: Duration::ZERO,
            keep_unlisted_standalone: false,
            folders: Vec::new(),
            devices: BTreeMap::new(),
        };
        for own in [true, false] {
            let device = Device {
                id: own.to_string(),
                name: own.to_string(),
                host: format!("{own}.example"),
                system: None,
                online: Some(true),
                own,
            };
            let entry = device.entry(&source);
            let id = dynamic_folder::stable_connection_id(base, &entry);
            let online = device.online;
            result.devices.insert(id, DeviceState { online, own });
            result.entries.push(entry);
        }
        let mut config = DynamicFolderConfig::new(String::new());
        config.mesh = Some(source);
        group.dynamic_folder = Some(config.clone());
        let (mut groups, mut found) = (vec![group], Vec::new());
        apply_dynamic_refresh_plan(base, &config, &result, &mut groups, &mut found);
        let logins = found.iter().map(|c| {
            (
                c.password_source == PasswordSource::Inherit,
                c.automation.password_prompt.is_some(),
            )
        });
        assert_eq!(logins.collect::<Vec<_>>(), [(true, true), (false, false)]);
        let folder = groups[0].dynamic_folder.as_ref().expect("folder");
        assert_eq!(folder.applied_devices.len(), 2);
    }
}
