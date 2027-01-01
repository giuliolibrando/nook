//! Nook Tauri 2 application backend.
//!
//! Bridges `rustconn-core` (inventory, snippets, history, settings, importers)
//! and `portable-pty` (cross-platform terminals) to the Svelte 5 frontend.
// The futures of the desktop portal on Linux are nested deeper than the usual 128 levels.
#![recursion_limit = "256"]
#![allow(
    clippy::needless_pass_by_value,
    reason = "Tauri command handlers take State and AppHandle by value per the macro signature"
)]

mod ai_connections;
mod app_lock;
#[cfg(target_os = "macos")]
mod app_menu;
mod auto_reply;
mod clipboard;
mod cloud;
mod cloud_sync;
#[cfg(test)]
mod command_permissions;
mod config_migration;
mod config_write;
mod conn_detail;
mod connection_change;
mod desktop;
mod desktop_errors;
mod diagnosis;
mod dropped_files;
#[cfg(test)]
mod e2e_crud_tests;
#[cfg(test)]
mod e2e_extended_tests;
#[cfg(test)]
mod e2e_tests;
mod environments;
mod exporters;
mod extras;
mod folder_source;
#[cfg(test)]
mod folder_source_tests;
mod group_login;
#[cfg(target_os = "linux")]
mod gtk_desktop;
mod host_key;
mod importers;
mod inventory;
mod jump_proxy;
mod kubernetes;
#[cfg(all(test, unix))]
mod kubernetes_tests;
mod locale_env;
mod mcp;
mod ops;
mod output_flow;
mod policy;
mod port_check;
mod port_knock;
mod pty;
mod rdp_files;
mod recording;
#[cfg(target_os = "linux")]
mod remote_display;
mod screenshots;
mod server_browser;
mod session_record;
mod session_share;
mod settings_ext;
mod sftp_browser;
mod sftp_errors;
mod sftp_session;
mod sftp_transfer;
mod spice_viewer;
mod ssh_keygen;
mod tab_windows;
mod terminal_share_bridge;
mod vault;
mod vault_move;
mod vault_remember;
#[cfg(test)]
mod vault_tests;
mod web_probe;
mod window_place;
#[cfg(target_os = "windows")]
mod windows_dialogs;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use auto_reply::AutoReplies;
use config_migration::{LegacyDirs, migrate_legacy_rustconn_config};
use conn_detail::{
    ConnectionDetailDto, SaveConnectionDetailResult, get_connection_detail, test_host_port,
};
use desktop::{DesktopEvent, DesktopManager, DesktopStartInput, StartedDesktopSession};
use exporters::{ExportRequest, ExportedDto};
use extras::{
    HistoryDto, ImportAppliedDto, ImportPreviewDto, SaveScriptInput, SaveSnippetInput, ScriptDto,
    SettingsDto, SnippetDto, apply_ssh_config_import, clear_history, delete_script, delete_snippet,
    load_history, load_scripts, load_settings, load_snippets, preview_ssh_config_import,
    save_script, save_settings, save_snippet,
};
use group_login::GroupLoginDto;
use host_key::{PendingHostKeys, SshHostKeyCheckDto, asks_no_host_key_question, check_host_keys};
use importers::{
    ImportSourceDto, list_import_sources, pick_directory, pick_import_file, save_text_file,
};
use inventory::{
    InventorySnapshot, SaveConnectionInput, add_connections_to_favorites,
    connection_command_preview, duplicate_connection, duplicate_connection_range, load_inventory,
    parse_quick_connect, parse_quick_connect_as, resolve_connection_launch,
    resolve_connection_tool_launch, resolve_host_key_launch, save_connection, set_group_expanded,
    toggle_connection_favorite,
};
use jump_proxy::{JumpHop, nested_proxy_command};
use ops::{
    DynamicRefreshSummaryDto, MonitoringEventDto, MonitoringManager, refresh_dynamic_folder,
};
use pty::{
    LoginCheck, OwnLogFiles, PtyAttachSnapshot, PtyCommand, PtyLogConfig, PtyManager,
    SpawnedSession,
};
use rustconn_core::config::ConfigManager;
use rustconn_core::ssh_askpass::{self, AskpassSlot};
use secrecy::{ExposeSecret, SecretString};
use session_record::{PendingLaunches, SessionRecord};
use settings_ext::{
    BackupArchiveResultDto, ClientsToolsDto, HostOnlineCheckDto, KeybindingGroupDto,
    RestoreArchiveResultDto, SessionLogsDto, SshAgentInfoDto, TerminalThemePaletteDto,
    UpdateCheckDto, add_ssh_agent_key, backup_settings_archive, check_connection_online,
    check_for_updates, detect_clients_and_tools, get_ssh_agent_info, list_keybindings,
    list_terminal_themes, load_workspaces_json, read_connection_session_logs, remove_ssh_agent_key,
    reset_all_keybindings, reset_all_settings, reset_monitoring_overrides, resolve_terminal_theme,
    restore_settings_archive, save_workspaces_json, set_keybinding_override, start_ssh_agent,
};
use sftp_browser::{
    DirListingDto, chmod_local, chmod_remote, delete_local, linked_folders, list_local_dir,
    list_remote_dir, mkdir_local, mkdir_remote, open_external_url, open_local_path,
    open_remote_file, read_local_file, read_remote_file, rename_local, rename_remote,
    write_local_file, write_remote_file,
};
use sftp_errors::plain_error;
use sftp_session::SftpSessions;
use sftp_transfer::{
    Direction, TransferItem, TransferProgressDto, TransferResultDto, delete_remote, transfer,
};
use spice_viewer::{SpiceEvent, SpiceStartInput, SpiceViewers};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State};
use terminal_share_bridge::TerminalShareBridge;
use vault::{
    ConnectionSecretInfoDto, RevealedSecretDto, SaveVaultProfileInput, SaveVaultSettingsInput,
    VaultState, VaultStatusDto,
};
use vault_move::{Edited, GroupEdit};

#[derive(Debug, Clone, serde::Serialize)]
struct CopyPasswordResultDto {
    copied: bool,
    needs_unlock: bool,
    message: String,
}

pub(crate) fn build_connection_task_env(
    conn: &rustconn_core::models::Connection,
    groups: &[rustconn_core::models::ConnectionGroup],
) -> std::collections::HashMap<String, String> {
    let mut env = std::collections::HashMap::new();
    env.insert("NOOK_NAME".to_string(), conn.name.clone());
    env.insert("NOOK_HOST".to_string(), conn.host.clone());
    env.insert("NOOK_PORT".to_string(), conn.port.to_string());
    if let Some(user) = inventory::resolve_username(conn, groups) {
        env.insert("NOOK_USER".to_string(), user);
    }
    for var in conn.local_variables.values() {
        let key = var.name.trim();
        if !key.is_empty() {
            env.insert(key.to_string(), var.value.clone());
        }
    }
    env
}

/// Expands a leading `~` or `${HOME}` in a path typed by the user.
pub(crate) fn expand_home(raw: &str) -> std::path::PathBuf {
    let trimmed = raw.trim();
    for prefix in ["~", "${HOME}", "$HOME"] {
        if let Some(rest) = trimmed.strip_prefix(prefix)
            && (rest.is_empty() || rest.starts_with(['/', '\\']))
            && let Some(home) = dirs::home_dir()
        {
            return home.join(rest.trim_start_matches(['/', '\\']));
        }
    }
    std::path::PathBuf::from(trimmed)
}

/// A connection name as it appears in the names of its logs.
pub(crate) fn log_name(name: &str) -> String {
    name.to_lowercase()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "_")
}

/// Stands for the date in the path of a session log.
pub(crate) const LOG_DATE: &str = "${date}";

/// The directory for session logs that `settings` names.
pub(crate) fn session_log_dir(
    cm: &ConfigManager,
    settings: &rustconn_core::config::AppSettings,
) -> std::path::PathBuf {
    // `join` keeps an absolute path as it is.
    cm.config_dir().join(expand_home(
        &settings.logging.log_directory.to_string_lossy(),
    ))
}

/// What of `task_env` the program that opens the connection gets as well.
///
/// The variables of the connection can come from a file or another computer, and ones such as
/// `PATH`, `BASH_ENV` or `LD_PRELOAD` make `ssh` and others run any program. Only `kubectl` and
/// the command of a Custom Command get them: there the user is asked about them before.
fn client_env<'a>(
    conn: &rustconn_core::models::Connection,
    task_env: &'a std::collections::HashMap<String, String>,
) -> impl Iterator<Item = (&'a String, &'a String)> {
    let with_variables = matches!(
        conn.protocol_config,
        rustconn_core::models::ProtocolConfig::Kubernetes(_)
            | rustconn_core::models::ProtocolConfig::ZeroTrust(_)
    );
    task_env
        .iter()
        .filter(move |(name, _)| with_variables || name.starts_with("NOOK_"))
}

/// Whether a log at `template` can end up outside the folder of the logs.
pub(crate) fn leaves_log_folder(template: &str) -> bool {
    let template = template.trim();
    let is_default = template == rustconn_core::session::LogConfig::default().path_template
        || template == rustconn_core::session::LEGACY_LOG_TEMPLATE;
    let path = expand_home(template);
    !is_default
        && (path != std::path::Path::new(template)
            || template.starts_with(['/', '\\'])
            || template.as_bytes().get(1) == Some(&b':')
            || template.split(['/', '\\']).any(|part| part == ".."))
}

/// The log file of the session `name` started at `date`, in `log_dir` unless the connection's own
/// `template` says otherwise.
pub(crate) fn session_log_path(
    log_dir: &std::path::Path,
    template: Option<&str>,
    name: &str,
    date: &str,
) -> std::path::PathBuf {
    let safe_name = log_name(name);
    let template = template.map(str::trim).filter(|t| !t.is_empty());
    // What older versions wrote for every connection: the logs belong where Nook shows them.
    match template.filter(|t| *t != rustconn_core::session::LEGACY_LOG_TEMPLATE) {
        Some(template) => log_dir.join(expand_home(
            &template
                .replace("${connection_name}", &safe_name)
                .replace(LOG_DATE, date),
        )),
        None => log_dir.join(format!("{safe_name}_{date}.log")),
    }
}

pub(crate) fn build_session_log_config_for_connection(
    cm: &ConfigManager,
    conn: Option<&rustconn_core::models::Connection>,
    fallback_name: &str,
) -> Option<PtyLogConfig> {
    let mut settings = cm.load_settings().ok()?;
    let policy = policy::current();
    policy.apply(&mut settings);
    let log_dir = session_log_dir(cm, &settings);
    let date_stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();

    if let Some(c) = conn
        && let Some(ref lc) = c.log_config
        && lc.enabled
        && !policy.decides_logging()
    {
        if lc.omit_output {
            return None;
        }
        let safe_name = log_name(fallback_name);
        let max_files = lc.max_files.filter(|max| *max > 0);
        let own_files = max_files.and_then(|max| {
            let template = std::path::Path::new(lc.path_template.trim())
                .file_name()?
                .to_str()?;
            // The files of another connection do not count, so they must have other names.
            let is_shared = !template.contains("${connection_name}")
                || cm
                    .load_connections()
                    .ok()?
                    .iter()
                    .any(|other| other.id != c.id && log_name(&other.name) == safe_name);
            (!is_shared).then(|| {
                let template = template.replace("${connection_name}", &safe_name);
                OwnLogFiles::new(&template, max)
            })
        });
        return Some(PtyLogConfig {
            path: session_log_path(
                &log_dir,
                Some(&lc.path_template),
                fallback_name,
                &date_stamp,
            ),
            timestamps: lc.log_timestamps,
            timestamp_format: lc.timestamp_format.clone(),
            strip_ansi: true,
            retention_days: lc.retention_days,
            max_bytes: u64::from(lc.max_size_mb) * 1024 * 1024,
            own_files,
        });
    }

    if !settings.logging.enabled {
        return None;
    }
    Some(PtyLogConfig {
        path: session_log_path(&log_dir, None, fallback_name, &date_stamp),
        timestamps: settings.terminal.log_timestamps,
        timestamp_format: String::new(),
        strip_ansi: true,
        retention_days: settings.logging.retention_days,
        max_bytes: 0,
        own_files: None,
    })
}

fn build_session_log_config(connection_name: &str) -> Option<PtyLogConfig> {
    let cm = ConfigManager::new().ok()?;
    build_session_log_config_for_connection(&cm, None, connection_name)
}

/// Loads the user's RustConn groups and connections.
#[tauri::command]
fn get_inventory() -> Result<InventorySnapshot, String> {
    load_inventory()
}

/// Creates or updates a saved connection.
#[tauri::command]
fn save_connection_cmd(input: SaveConnectionInput) -> Result<InventorySnapshot, String> {
    save_connection(input)
}

/// Deletes saved connections by ID.
#[tauri::command]
async fn delete_connections_cmd(
    vault: State<'_, VaultState>,
    connection_ids: Vec<String>,
) -> Result<Edited<InventorySnapshot>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Box::pin(vault_move::delete_connections(&vault, &cm, &connection_ids)).await
}

/// Creates a new connection group.
#[tauri::command]
async fn create_group_cmd(
    vault: State<'_, VaultState>,
    input: GroupEdit,
    login: GroupLoginDto,
    password: Option<SecretString>,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Box::pin(group_login::create_group(
        &vault, &cm, input, &login, password,
    ))
    .await
}

/// Persists a group's expanded/collapsed state in `groups.toml`.
#[tauri::command]
fn set_group_expanded_cmd(group_id: String, expanded: bool) -> Result<(), String> {
    set_group_expanded(&group_id, expanded)
}

/// Updates an existing group and the login its connections inherit.
#[tauri::command]
async fn update_group_cmd(
    vault: State<'_, VaultState>,
    group_id: String,
    input: GroupEdit,
    login: GroupLoginDto,
    password: Option<SecretString>,
    force: Option<bool>,
) -> Result<Edited<InventorySnapshot>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let force = force.unwrap_or(false);
    Box::pin(group_login::update_group(
        &vault, &cm, &group_id, input, &login, password, force,
    ))
    .await
}

/// Deletes a group while promoting its children and connections to its parent.
#[tauri::command]
async fn delete_group_cmd(
    vault: State<'_, VaultState>,
    group_id: String,
    force: Option<bool>,
) -> Result<Edited<InventorySnapshot>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let force = force.unwrap_or(false);
    Box::pin(vault_move::delete_group(&vault, &cm, &group_id, force)).await
}

/// Moves connections to a different group or reorders them before another connection.
#[tauri::command]
async fn move_connections_cmd(
    vault: State<'_, VaultState>,
    connection_ids: Vec<String>,
    target_group_id: Option<String>,
    before_connection_id: Option<String>,
    force: Option<bool>,
) -> Result<Edited<InventorySnapshot>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Box::pin(vault_move::move_connections(
        &vault,
        &cm,
        &connection_ids,
        target_group_id,
        before_connection_id,
        force.unwrap_or(false),
    ))
    .await
}

/// Makes the same change to several connections.
#[tauri::command]
async fn change_connections_cmd(
    connection_ids: Vec<String>,
    change: connection_change::ConnectionChange,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    connection_change::change_connections_with_cm(&cm, &connection_ids, &change)
}

/// Gives another environment, or none, to all that has `from`.
#[tauri::command]
async fn replace_environment_cmd(
    from: String,
    to: Option<String>,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    environments::replace_with_cm(&cm, &from, to.as_deref())
}

/// Loads saved snippets.
#[tauri::command]
fn get_snippets() -> Result<Vec<SnippetDto>, String> {
    load_snippets()
}

/// Creates or updates a snippet.
#[tauri::command]
fn save_snippet_cmd(input: SaveSnippetInput) -> Result<Vec<SnippetDto>, String> {
    save_snippet(input)
}

/// Deletes a snippet by ID.
#[tauri::command]
fn delete_snippet_cmd(snippet_id: String) -> Result<Vec<SnippetDto>, String> {
    delete_snippet(&snippet_id)
}

/// Lists saved user scripts (`.sh`, `.py`, `.yml`/`.yaml`, etc.).
#[tauri::command]
fn get_scripts() -> Result<Vec<ScriptDto>, String> {
    load_scripts()
}

/// Creates or updates a user script.
#[tauri::command]
fn save_script_cmd(input: SaveScriptInput) -> Result<Vec<ScriptDto>, String> {
    save_script(input)
}

/// Deletes a user script by filename.
#[tauri::command]
fn delete_script_cmd(script_id: String) -> Result<Vec<ScriptDto>, String> {
    delete_script(&script_id)
}

/// Loads recent connection history entries.
#[tauri::command]
fn get_history() -> Result<Vec<HistoryDto>, String> {
    load_history()
}

/// Clears saved connection history.
#[tauri::command]
fn clear_history_cmd() -> Result<(), String> {
    clear_history()
}

/// Loads application settings.
#[tauri::command]
fn get_settings() -> Result<SettingsDto, String> {
    load_settings()
}

/// Saves updated application settings.
#[tauri::command]
fn save_settings_cmd(app: AppHandle, input: SettingsDto) -> Result<SettingsDto, String> {
    let saved = save_settings(input)?;
    apply_sharing(&app, Some(&saved));
    Ok(saved)
}

/// Gives AI assistants access to all connections, once the user has read the warning, or ends it.
#[tauri::command]
fn set_ai_all_connections_cmd(app: AppHandle, on: bool) -> Result<SettingsDto, String> {
    let bridge = app.state::<TerminalShareBridge>();
    if !on {
        // Also when it cannot be saved: then the next save of the settings must not give it again.
        bridge.keep_ended(true);
        bridge.set_gives_all(false);
    }
    let saved = extras::set_ai_all_connections(on)?;
    bridge.keep_ended(false);
    apply_sharing(&app, Some(&saved));
    Ok(saved)
}

/// Whether an assistant still waits for a connection that the window is about to open.
#[tauri::command]
fn mcp_waits_cmd(bridge: State<'_, TerminalShareBridge>, request_id: String) -> bool {
    bridge.waits_for(&request_id)
}

/// Ends what the settings no longer let the user share. Settings that cannot be read
/// may have said no, so they count as no.
fn apply_sharing(app: &AppHandle, settings: Option<&SettingsDto>) {
    let bridge = app.state::<TerminalShareBridge>();
    bridge.set_gives_all(settings.is_some_and(|s| s.ai_all_connections));
    bridge.set_enabled(settings.is_some_and(SettingsDto::shares_with_ai));
    if !settings.is_some_and(SettingsDto::shares_with_people) {
        app.state::<session_share::Shares>().stop_all();
    }
    // The windows with moved tabs share, or show as shared, what is in them.
    let _ = tauri::Emitter::emit(app, "settings:changed", ());
}

/// Previews hosts available in `~/.ssh/config`.
#[tauri::command]
fn preview_ssh_config_import_cmd() -> Result<ImportPreviewDto, String> {
    preview_ssh_config_import()
}

/// Imports non-duplicate hosts from `~/.ssh/config`.
#[tauri::command]
fn apply_ssh_config_import_cmd() -> Result<ImportAppliedDto, String> {
    apply_ssh_config_import()
}

/// Spawns a local interactive shell inside a PTY.
#[tauri::command]
fn spawn_local_shell(
    app: AppHandle,
    pty: State<'_, PtyManager>,
    cols: u16,
    rows: u16,
) -> Result<SpawnedSession, String> {
    pty.spawn_local_shell(&app, cols, rows)
}

/// Strips `-J <jump>` / `-o ProxyJump=...` from OpenSSH argv when replacing with an isolated
/// nested `ProxyCommand`.
fn strip_proxy_jump_args(args: &mut Vec<String>) {
    let mut cleaned = Vec::with_capacity(args.len());
    let mut skip_next = false;
    for (idx, arg) in args.iter().enumerate() {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "-J" {
            skip_next = true;
            continue;
        }
        if arg == "-o"
            && args
                .get(idx + 1)
                .is_some_and(|next| next.starts_with("ProxyJump="))
        {
            skip_next = true;
            continue;
        }
        if arg.starts_with("ProxyJump=") {
            continue;
        }
        cleaned.push(arg.clone());
    }
    *args = cleaned;
}

type SecretEnv = Vec<zeroize::Zeroizing<String>>;

/// The jump hosts of a launch, each with its own key and password.
#[derive(Default)]
pub(crate) struct JumpHops {
    pub(crate) hops: Vec<JumpHop>,
    pub(crate) passwords: Vec<(AskpassSlot, SecretString)>,
}

pub(crate) async fn resolve_jump_hops(
    jump: Option<&inventory::JumpLaunchContext>,
    groups: &[rustconn_core::models::ConnectionGroup],
    settings: &rustconn_core::config::AppSettings,
    vault: &VaultState,
) -> Result<JumpHops, String> {
    let Some(jump) = jump else {
        return Ok(JumpHops::default());
    };
    let mut resolved = JumpHops::default();
    for (index, hop) in jump.hops.iter().enumerate() {
        let mut hop = hop.clone();
        let password = match jump.hop_connections.get(index).and_then(Option::as_ref) {
            Some(conn) => vault
                .resolve_for_connection(conn, groups, settings)
                .await?
                .and_then(|c| c.password),
            None => None,
        };
        if let Some(password) = password {
            let slot = AskpassSlot::JumpHost(index);
            match ssh_askpass::helper_script(slot) {
                Ok(script) => {
                    hop.askpass = Some(script);
                    resolved.passwords.push((slot, password));
                }
                Err(err) => {
                    tracing::warn!(%err, hop = index, "Failed to prepare jump-host SSH_ASKPASS script");
                }
            }
        }
        resolved.hops.push(hop);
    }
    Ok(resolved)
}

/// Resolves target and jump-host vault credentials and rewrites `-J` into an isolated nested
/// `ProxyCommand` whenever jump-host key/password isolation is required so target credentials can
/// never leak to a jump host and jump-host keys/passwords are honored.
pub(crate) async fn prepare_ssh_askpass_and_proxy(
    launch: &mut inventory::LaunchCommand,
    vault: &VaultState,
) -> Result<(SecretEnv, Vec<std::path::PathBuf>), String> {
    if !launch.supports_ssh_askpass {
        return Ok((Vec::new(), Vec::new()));
    }
    let Some((conn, groups, settings)) = launch.vault_context.clone() else {
        return Ok((Vec::new(), Vec::new()));
    };

    let target_password = vault
        .resolve_for_connection(&conn, &groups, &settings)
        .await?
        .and_then(|c| c.password);

    let JumpHops {
        hops,
        passwords: jump_passwords,
    } = resolve_jump_hops(launch.jump_context.as_ref(), &groups, &settings, vault).await?;
    let needs_proxy_isolation =
        target_password.is_some() || hops.iter().any(JumpHop::needs_proxy_command);
    if needs_proxy_isolation && !hops.is_empty() {
        strip_proxy_jump_args(&mut launch.args);
        let proxy = nested_proxy_command(&hops, 0, hops.len(), false);
        // Among the options of `ssh`, not those of `mptcpize run ssh`.
        let start = if launch.program == "mptcpize" { 2 } else { 0 };
        let option = ["-o".to_string(), format!("ProxyCommand={proxy}")];
        launch.args.splice(start..start, option);
    }

    if target_password.is_some() {
        keep_password_from_proxy(launch).await;
    }

    let target_script = if target_password.is_some() {
        match ssh_askpass::helper_script(AskpassSlot::Target) {
            Ok(script) => Some(script),
            Err(err) => {
                tracing::warn!(%err, "Failed to prepare target SSH_ASKPASS helper script");
                None
            }
        }
    } else {
        None
    };

    let target_pair = match (&target_password, &target_script) {
        (Some(pw), Some(script)) => Some((pw, script.as_path())),
        _ => None,
    };

    if jump_passwords.is_empty() && target_pair.is_none() {
        return Ok((Vec::new(), Vec::new()));
    }

    Ok(ssh_askpass::child_env(&jump_passwords, target_pair))
}

/// Makes the user's own proxy route start without access to the password of the target.
async fn keep_password_from_proxy(launch: &mut inventory::LaunchCommand) {
    let start = match launch.program.as_str() {
        "ssh" | "sftp" => 0,
        "mptcpize" => 2,
        _ => return,
    };
    if let Some(proxy) = host_key::proxy_without_password(&launch.ssh_args()).await {
        strip_proxy_jump_args(&mut launch.args);
        // First, because OpenSSH keeps the first value of an option.
        let option = ["-o".to_string(), format!("ProxyCommand={proxy}")];
        launch.args.splice(start..start, option);
    }
}

/// Takes the target's password back when `ssh` is going to ask about the host key: the askpass
/// helper would answer with the password and the connection would fail. `ssh` then asks both in
/// the terminal.
async fn withhold_password_from_host_key_question(
    launch: &inventory::LaunchCommand,
    secret_env: &mut SecretEnv,
) {
    let file_entry = format!("{}=", ssh_askpass::TARGET_PASSWORD_ENV);
    let Some(file) = secret_env
        .iter()
        .find_map(|e| e.strip_prefix(&file_entry).map(std::path::PathBuf::from))
    else {
        return;
    };
    if asks_no_host_key_question(&launch.ssh_args()).await {
        return;
    }
    let _ = std::fs::remove_file(file);
    secret_env.retain(|e| !e.starts_with(&file_entry) && !e.starts_with("SSH_ASKPASS"));
}

/// Makes `ssh` give up after a stored password was refused: the askpass helper has only that one, and
/// sending it again fills the log of the server and may lock the account.
fn send_password_once(launch: &mut inventory::LaunchCommand, secret_env: &SecretEnv) {
    let start = match launch.program.as_str() {
        "ssh" | "sftp" => 0,
        "mptcpize" => 2,
        _ => return,
    };
    let file_entry = format!("{}=", ssh_askpass::TARGET_PASSWORD_ENV);
    let is_set = |arg: &String| arg.to_ascii_lowercase().contains("numberofpasswordprompts");
    if !secret_env.iter().any(|e| e.starts_with(&file_entry)) || launch.args.iter().any(is_set) {
        return;
    }
    let option = ["-o", "NumberOfPasswordPrompts=1"].map(String::from);
    launch.args.splice(start..start, option);
}

async fn knock_before_connecting(launch: &inventory::LaunchCommand) {
    if let Some((conn, groups, _)) = &launch.vault_context {
        Box::pin(port_knock::knock_on_the_way(
            conn,
            groups,
            launch.jump_context.as_ref(),
        ))
        .await;
    }
}

/// Spawns a saved connection (SSH / SFTP / Telnet / MOSH) inside a PTY using `rustconn-core`,
/// wiring vault credentials through `SSH_ASKPASS` when available.
///
/// `launch_id` names this launch for `cancel_launch_cmd`. `as_ssh` opens a shell on the server of
/// an SFTP connection. `container` is the one to enter in a pod of a cluster, or whose log to show
/// with `logs`.
#[expect(
    clippy::too_many_arguments,
    reason = "Tauri command handler receives AppHandle, three States, and seven RPC parameters"
)]
#[tauri::command]
async fn spawn_connection(
    app: AppHandle,
    pty: State<'_, PtyManager>,
    vault: State<'_, VaultState>,
    launches: State<'_, PendingLaunches>,
    connection_id: String,
    launch_id: String,
    as_ssh: Option<bool>,
    container: Option<String>,
    logs: Option<bool>,
    cols: u16,
    rows: u16,
) -> Result<SpawnedSession, String> {
    let cancelled = launches.begin(&launch_id);
    let launch = resolve_connection_launch(
        &connection_id,
        as_ssh.unwrap_or(false),
        container.as_deref(),
        logs.unwrap_or(false),
    );
    let spawned = async {
        Box::pin(launch_connection(
            &app, &pty, &vault, launch?, &cancelled, cols, rows,
        ))
        .await
    };
    let spawned = spawned.await;
    launches.end(&launch_id);
    if cancelled.load(std::sync::atomic::Ordering::SeqCst) {
        if let Ok(session) = spawned {
            pty.close(&session.session_id)?;
        }
        return Err("Cancelled".to_string());
    }
    spawned
}

async fn launch_connection(
    app: &AppHandle,
    pty: &PtyManager,
    vault: &VaultState,
    mut launch: inventory::LaunchCommand,
    cancelled: &Arc<AtomicBool>,
    cols: u16,
    rows: u16,
) -> Result<SpawnedSession, String> {
    let mut record = SessionRecord::default();
    let mut log = None;
    let mut record_in = None;
    if let Some((conn, groups, _)) = launch.vault_context.clone() {
        let task_env = build_connection_task_env(&conn, &groups);
        for (k, v) in client_env(&conn, &task_env) {
            launch.env.entry(k.clone()).or_insert_with(|| v.clone());
        }
        if let Ok(cm) = ConfigManager::new() {
            log = build_session_log_config_for_connection(&cm, Some(&conn), &launch.title);
            record_in = (conn.session_recording_enabled && policy::current().allows_recording())
                .then(|| recording::recordings_dir(&cm));
        }
        // The task may be what makes the server reachable, such as a VPN.
        let cancelled = Arc::clone(cancelled);
        record =
            tokio::task::spawn_blocking(move || SessionRecord::open(&conn, &task_env, &cancelled))
                .await
                .map_err(|e| format!("Pre-connect task panicked: {e}"))??;
    }
    let record = record.with_history(launch.history_entry.take());
    let prepared = async {
        knock_before_connecting(&launch).await;
        port_check::before_connecting(&launch).await?;
        let (mut secret_env, cleanup_paths) =
            prepare_ssh_askpass_and_proxy(&mut launch, vault).await?;
        withhold_password_from_host_key_question(&launch, &mut secret_env).await;
        send_password_once(&mut launch, &secret_env);
        Ok::<_, String>((secret_env, cleanup_paths))
    }
    .await;
    let (secret_env, cleanup_paths) =
        prepared.inspect_err(|err| record.finish(None, Some(err.clone())))?;

    let login = LoginCheck::for_program(&launch.program);
    let replies = Box::pin(auto_replies(&launch, vault, login)).await;
    let context = launch.vault_context.as_ref();
    let warning = context.and_then(|(conn, _, _)| AutoReplies::warning(conn));
    pty.spawn(
        app,
        PtyCommand {
            log,
            record_in,
            replies,
            title: launch.title,
            program: launch.program,
            args: launch.args,
            env: launch.env,
            secret_env,
            cleanup_paths,
            record: record.clone(),
            login,
        },
        cols,
        rows,
    )
    .map(|session| SpawnedSession {
        warning: warning.or(session.warning),
        ..session
    })
    .inspect_err(|err| record.finish(None, Some(err.clone())))
}

/// The automatic replies of a connection. The rules of one that `ssh` opens wait for the end of its
/// login: the password prompt of a jump host must not get the password of the server.
async fn auto_replies(
    launch: &inventory::LaunchCommand,
    vault: &VaultState,
    login: LoginCheck,
) -> Option<AutoReplies> {
    let (conn, groups, settings) = launch.vault_context.as_ref()?;
    let password = if AutoReplies::needs_password(conn) {
        vault
            .resolve_for_connection(conn, groups, settings)
            .await
            .ok()
            .flatten()
            .and_then(|c| c.password)
    } else {
        None
    };
    AutoReplies::new(
        conn,
        groups,
        settings,
        password.as_ref().map(ExposeSecret::expose_secret),
        login != LoginCheck::RawMode,
    )
    .map(|replies| {
        // Windows can only guess when the login of `ssh` is over.
        if matches!(login, LoginCheck::None | LoginCheck::Questions) && launch.supports_ssh_askpass
        {
            replies.skipping_ssh_prompts()
        } else {
            replies
        }
    })
}

/// The ready-made automatic replies for a protocol.
#[tauri::command]
fn list_reply_templates_cmd(protocol: &str) -> Vec<auto_reply::ReplyTemplateDto> {
    auto_reply::templates(protocol)
}

/// Stops a connection that is still being opened, with its pre-connect task.
#[tauri::command]
fn cancel_launch_cmd(launches: State<'_, PendingLaunches>, launch_id: String) {
    launches.cancel(&launch_id);
}

/// Spawns a Quick Connect session (`ssh`, `telnet`, `mosh`) from a target string (`user@host[:port]`),
/// optionally passing a transient password/passphrase through `SSH_ASKPASS` (never on argv).
#[tauri::command]
async fn spawn_quick_connect(
    app: AppHandle,
    pty: State<'_, PtyManager>,
    target: String,
    protocol: Option<String>,
    password: Option<String>,
    cols: u16,
    rows: u16,
) -> Result<SpawnedSession, String> {
    let mut launch = parse_quick_connect_as(&target, protocol.as_deref())?;

    let mut secret_env = Vec::new();
    let mut cleanup_paths = Vec::new();
    if launch.supports_ssh_askpass
        && let Some(raw_pw) = password.filter(|p| !p.is_empty())
    {
        let secret = SecretString::from(raw_pw);
        keep_password_from_proxy(&mut launch).await;
        if let Ok(script) = ssh_askpass::helper_script(AskpassSlot::Target) {
            let (env_entries, paths) = ssh_askpass::child_env(&[], Some((&secret, &script)));
            secret_env = env_entries;
            cleanup_paths = paths;
            withhold_password_from_host_key_question(&launch, &mut secret_env).await;
            send_password_once(&mut launch, &secret_env);
        }
    }

    let record = SessionRecord::default().with_history(launch.history_entry);
    let login = LoginCheck::for_program(&launch.program);
    pty.spawn(
        &app,
        PtyCommand {
            log: build_session_log_config(&launch.title),
            record_in: None,
            title: launch.title,
            program: launch.program,
            args: launch.args,
            env: launch.env,
            secret_env,
            cleanup_paths,
            record: record.clone(),
            login,
            replies: None,
        },
        cols,
        rows,
    )
    .inspect_err(|err| record.finish(None, Some(err.clone())))
}

/// Sends keyboard input bytes to an active PTY session.
#[tauri::command]
fn write_pty(pty: State<'_, PtyManager>, session_id: String, data: String) -> Result<(), String> {
    pty.write(&session_id, &data)
}

fn recordings_folder() -> Result<std::path::PathBuf, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Ok(recording::recordings_dir(&cm))
}

/// Records a terminal session from now on.
#[tauri::command]
async fn start_recording_cmd(
    pty: State<'_, PtyManager>,
    session_id: String,
    name: String,
) -> Result<(), String> {
    if !policy::current().allows_recording() {
        return Err("Your organization does not allow sessions to be recorded".to_string());
    }
    pty.start_recording(&session_id, &recordings_folder()?, &name)
}

/// Ends the recording of a session, and returns its name if there was one.
#[tauri::command]
async fn stop_recording_cmd(
    pty: State<'_, PtyManager>,
    session_id: String,
) -> Result<Option<String>, String> {
    pty.stop_recording(&session_id)
}

#[tauri::command]
async fn list_recordings_cmd() -> Result<Vec<recording::RecordingDto>, String> {
    Ok(recording::list(&recordings_folder()?))
}

#[tauri::command]
async fn read_recording_cmd(id: String) -> Result<String, String> {
    recording::read(&recordings_folder()?, &id)
}

#[tauri::command]
async fn delete_recording_cmd(id: String) -> Result<(), String> {
    recording::delete(&recordings_folder()?, &id)
}

/// Resizes an active PTY session when xterm.js dimensions change.
#[tauri::command]
fn resize_pty(
    pty: State<'_, PtyManager>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    pty.resize(&session_id, cols, rows)
}

/// Attaches the frontend terminal listener to a spawned PTY session and drains buffered output.
#[tauri::command]
fn attach_pty(pty: State<'_, PtyManager>, session_id: String) -> Result<PtyAttachSnapshot, String> {
    pty.attach(&session_id)
}

/// The terminal has shown the output before the piece `next`, and can take more.
#[tauri::command]
fn pty_shown(pty: State<'_, PtyManager>, session_id: String, next: u64) {
    pty.shown(&session_id, next);
}

/// Updates MCP terminal sharing mode (`none`, `read_only`, `read_write`) for a live PTY session.
/// `automatic` is for one shared only because every terminal is: a window that has not heard yet
/// that this was turned off must not share it.
#[tauri::command]
#[expect(
    clippy::too_many_arguments,
    reason = "the frontend names each of them in the call"
)]
fn set_session_share_cmd(
    pty: State<'_, PtyManager>,
    bridge: State<'_, TerminalShareBridge>,
    session_id: String,
    name: String,
    protocol: String,
    connection_id: Option<String>,
    mode: String,
    automatic: bool,
) -> Result<(), String> {
    if mode != "none" && (!bridge.is_enabled() || (automatic && !bridge.gives_all())) {
        return Err("Sharing with AI assistants is turned off in Settings".to_string());
    }
    if mode != "read_write" {
        bridge.revoke_allow_all(&session_id);
    }
    pty.set_session_share(
        &session_id,
        &name,
        &protocol,
        connection_id.as_deref(),
        &mode,
    )
}

/// Tells what became of a connection that an assistant asked to open: its session, or why not.
#[tauri::command]
fn mcp_opened_cmd(
    bridge: State<'_, TerminalShareBridge>,
    request_id: String,
    session_id: Option<String>,
    error: Option<String>,
) {
    let outcome = session_id
        .ok_or_else(|| error.unwrap_or_else(|| "The connection was not opened".to_string()));
    bridge.opened(&request_id, outcome);
}

/// How an AI assistant starts Nook's MCP server.
#[tauri::command]
fn mcp_command_cmd() -> Result<mcp::McpCommand, String> {
    mcp::command()
}

/// Resolves a pending MCP approval prompt (`allow_once`, `allow_all`, `deny`).
#[tauri::command]
fn resolve_mcp_approval_cmd(
    bridge: State<'_, TerminalShareBridge>,
    request_id: String,
    decision: String,
) -> Result<(), String> {
    bridge.resolve_approval(&request_id, &decision)
}

/// Closes and terminates an active PTY session.
#[tauri::command]
fn close_pty(pty: State<'_, PtyManager>, session_id: String) -> Result<(), String> {
    pty.close(&session_id)
}

/// Starts an embedded RDP (`IronRDP`) or VNC (`vnc-rs`) desktop session.
#[tauri::command]
async fn start_desktop_session(
    desktop: State<'_, DesktopManager>,
    vault: State<'_, VaultState>,
    input: DesktopStartInput,
    on_frame: Channel<Response>,
    on_event: Channel<DesktopEvent>,
) -> Result<StartedDesktopSession, String> {
    Box::pin(desktop.start_session(&vault, input, on_frame, on_event)).await
}

/// Opens a SPICE desktop in the viewer installed on this computer.
#[tauri::command]
async fn start_spice_session(
    viewers: State<'_, SpiceViewers>,
    vault: State<'_, VaultState>,
    input: SpiceStartInput,
    on_event: Channel<SpiceEvent>,
) -> Result<StartedDesktopSession, String> {
    let send = move |event| {
        let _ = on_event.send(event);
    };
    Box::pin(viewers.start(&vault, input, send)).await
}

/// Sends pointer motion to an active embedded desktop session.
#[tauri::command]
fn desktop_mouse_move(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    x: u16,
    y: u16,
    buttons: u8,
) -> Result<(), String> {
    desktop.mouse_move(&session_id, x, y, buttons)
}

/// Sends mouse button press/release events to an active embedded desktop session.
#[tauri::command]
fn desktop_mouse_button(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    x: u16,
    y: u16,
    button: u8,
    pressed: bool,
    vnc_buttons_mask: u8,
) -> Result<(), String> {
    desktop.mouse_button(&session_id, x, y, button, pressed, vnc_buttons_mask)
}

/// Sends scroll wheel events to an active embedded desktop session.
#[tauri::command]
fn desktop_wheel(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    x: u16,
    y: u16,
    horizontal: i16,
    vertical: i16,
    vnc_buttons_mask: u8,
) -> Result<(), String> {
    desktop.wheel(&session_id, x, y, horizontal, vertical, vnc_buttons_mask)
}

/// Sends a keyboard event to an active embedded desktop session.
#[tauri::command]
fn desktop_key(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    scancode: Option<u16>,
    extended: bool,
    unicode: Option<char>,
    keysym: Option<u32>,
    pressed: bool,
) -> Result<(), String> {
    desktop.key_event(&session_id, scancode, extended, unicode, keysym, pressed)
}

/// Sends Ctrl+Alt+Del to an active embedded desktop session.
#[tauri::command]
fn desktop_ctrl_alt_del(
    desktop: State<'_, DesktopManager>,
    session_id: String,
) -> Result<(), String> {
    desktop.send_ctrl_alt_del(&session_id)
}

/// Requests a dynamic desktop resize (`MS-RDPEDISP` / RFB `ExtendedDesktopSize`).
#[tauri::command]
fn desktop_resize(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    width: u16,
    height: u16,
    scale_percent: Option<u32>,
) -> Result<(), String> {
    desktop.resize(&session_id, width, height, scale_percent)
}

/// Requests a full framebuffer repaint from the remote desktop server.
#[tauri::command]
fn desktop_refresh(desktop: State<'_, DesktopManager>, session_id: String) -> Result<(), String> {
    desktop.refresh(&session_id)
}

/// Tells whether a desktop is on the screen or in a hidden tab.
#[tauri::command]
fn desktop_set_visible(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    visible: bool,
) -> Result<(), String> {
    desktop.set_visible(&session_id, visible)
}

/// The page has painted this many bytes of pixels of a desktop.
#[tauri::command]
fn desktop_frames_shown(desktop: State<'_, DesktopManager>, session_id: String, bytes: usize) {
    desktop.frames_shown(&session_id, bytes);
}

/// Pushes local clipboard text to the remote desktop session.
#[tauri::command]
fn desktop_clipboard_set(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    text: String,
) -> Result<(), String> {
    desktop.set_clipboard(&session_id, text)
}

/// Puts dropped files on the clipboard of the remote computer. `folder` is of `begin_drop_cmd`.
#[tauri::command]
async fn desktop_offer_files(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    folder: String,
) -> Result<usize, String> {
    desktop.offer_files(&session_id, folder)
}

/// Saves the files that were copied on the remote computer into `folder`.
#[tauri::command]
async fn desktop_save_files(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    folder: String,
    on_progress: Channel<rdp_files::SaveProgress>,
) -> Result<rdp_files::SavedFiles, String> {
    let report = |progress| {
        let _ = on_progress.send(progress);
    };
    desktop
        .save_files(&session_id, std::path::Path::new(&folder), report)
        .await
}

#[tauri::command]
fn desktop_cancel_save(
    desktop: State<'_, DesktopManager>,
    session_id: String,
) -> Result<(), String> {
    desktop.cancel_save(&session_id)
}

/// Types text into the remote desktop as synthetic keystrokes.
#[tauri::command]
fn desktop_type_text(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    text: String,
) -> Result<(), String> {
    desktop.type_text(&session_id, text)
}

/// Toggles view-only input gating for an active desktop session.
#[tauri::command]
fn desktop_set_view_only(
    desktop: State<'_, DesktopManager>,
    session_id: String,
    enabled: bool,
) -> Result<(), String> {
    desktop.set_view_only(&session_id, enabled)
}

/// Disconnects and cleans up an active desktop session, or closes its SPICE viewer.
#[tauri::command]
fn close_desktop_session(
    desktop: State<'_, DesktopManager>,
    viewers: State<'_, SpiceViewers>,
    session_id: String,
) -> Result<(), String> {
    viewers.close(&session_id);
    desktop.close(&session_id)
}

/// Returns the current vault backend configuration, unlock states, and detected password managers.
#[tauri::command]
async fn get_vault_status(vault: State<'_, VaultState>) -> Result<VaultStatusDto, String> {
    vault.get_status().await
}

/// Saves updated secret backend settings in `config.toml`.
#[tauri::command]
async fn save_vault_settings_cmd(
    vault: State<'_, VaultState>,
    input: SaveVaultSettingsInput,
) -> Result<VaultStatusDto, String> {
    Box::pin(vault.save_settings(input)).await
}

/// Unlocks a vault backend (Bitwarden, KeePass `.kdbx`, 1Password, Passbolt, Portable store).
#[tauri::command]
async fn unlock_vault_backend_cmd(
    vault: State<'_, VaultState>,
    backend: String,
    secret: SecretString,
    remember: Option<bool>,
) -> Result<VaultStatusDto, String> {
    vault
        .unlock_backend(&backend, secret, remember.unwrap_or(false))
        .await
}

/// Locks a vault backend and clears its runtime session secret.
#[tauri::command]
async fn lock_vault_backend_cmd(
    vault: State<'_, VaultState>,
    backend: String,
) -> Result<VaultStatusDto, String> {
    vault.lock_backend(&backend).await
}

/// Creates or updates a named secret backend profile (e.g. Bitwarden/Vaultwarden server or KDBX).
#[tauri::command]
async fn save_vault_profile_cmd(
    vault: State<'_, VaultState>,
    input: SaveVaultProfileInput,
) -> Result<VaultStatusDto, String> {
    Box::pin(vault.save_profile(input)).await
}

/// Deletes a named secret backend profile by ID.
#[tauri::command]
async fn delete_vault_profile_cmd(
    vault: State<'_, VaultState>,
    profile_id: String,
) -> Result<VaultStatusDto, String> {
    Box::pin(vault.delete_profile(&profile_id)).await
}

/// Unlocks a specific named secret backend profile for this session.
#[tauri::command]
async fn unlock_vault_profile_cmd(
    vault: State<'_, VaultState>,
    profile_id: String,
    secret: SecretString,
    remember: Option<bool>,
) -> Result<VaultStatusDto, String> {
    Box::pin(vault.unlock_profile(&profile_id, secret, remember.unwrap_or(false))).await
}

/// Locks a specific named secret backend profile and clears its session key.
#[tauri::command]
async fn lock_vault_profile_cmd(
    vault: State<'_, VaultState>,
    profile_id: String,
) -> Result<VaultStatusDto, String> {
    Box::pin(vault.lock_profile(&profile_id)).await
}

/// Checks whether a saved connection has a password available in the vault (never returns the secret).
#[tauri::command]
async fn check_connection_secret_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
) -> Result<ConnectionSecretInfoDto, String> {
    vault.check_connection_secret(&connection_id).await
}

/// Whether the vault that a new password of a group goes to is locked.
#[tauri::command]
async fn check_group_vault_cmd(
    vault: State<'_, VaultState>,
    group_id: Option<String>,
    parent_id: Option<String>,
) -> Result<ConnectionSecretInfoDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Box::pin(vault.check_group_vault(&cm, group_id.as_deref(), parent_id.as_deref())).await
}

/// Reveals a saved connection's password from the configured vault on explicit user request,
/// unlocking the vault backend (e.g. Bitwarden) first when `unlock_secret` is provided.
#[tauri::command]
async fn reveal_connection_secret_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
    unlock_secret: Option<SecretString>,
) -> Result<RevealedSecretDto, String> {
    Box::pin(vault.reveal_connection_secret(&connection_id, unlock_secret)).await
}

/// Copies arbitrary text to the native OS clipboard (fallback when WebView clipboard API blocks).
#[tauri::command]
async fn copy_text_cmd(text: String) -> Result<(), String> {
    copy_text(text.into()).await
}

/// Copies away from the main thread, which the clipboard of Linux needs for itself.
async fn copy_text(text: zeroize::Zeroizing<String>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || clipboard::write_text(&text))
        .await
        .map_err(|e| format!("Failed to write to the clipboard: {e}"))?
}

/// Reads plain text from the native OS clipboard (fallback for right-click paste).
#[tauri::command]
async fn read_text_cmd() -> Result<String, String> {
    tokio::task::spawn_blocking(clipboard::read_text)
        .await
        .map_err(|e| format!("Failed to read the clipboard: {e}"))?
}

/// Resolves a connection's password inside Rust and copies it straight to the OS clipboard
/// without sending the raw password across IPC to the WebView.
#[tauri::command]
async fn copy_connection_password_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
) -> Result<CopyPasswordResultDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let (conn_name, password_source) = {
        let target_id =
            uuid::Uuid::parse_str(&connection_id).map_err(|e| format!("Invalid ID: {e}"))?;
        let connections = cm
            .load_connections()
            .map_err(|e| format!("Failed to load connections: {e}"))?;
        let conn = connections
            .into_iter()
            .find(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
        let src = match conn.password_source {
            rustconn_core::models::PasswordSource::Prompt => "prompt",
            rustconn_core::models::PasswordSource::None => "none",
            rustconn_core::models::PasswordSource::Inherit => "inherit",
            rustconn_core::models::PasswordSource::Vault => "vault",
            rustconn_core::models::PasswordSource::Variable(_) => "variable",
            rustconn_core::models::PasswordSource::Script(_) => "script",
        };
        (conn.name, src)
    };

    let revealed =
        Box::pin(vault.reveal_connection_secret_with_cm(&cm, &connection_id, None)).await?;
    if revealed.needs_unlock {
        return Ok(CopyPasswordResultDto {
            copied: false,
            needs_unlock: true,
            message: format!(
                "Unlock {} first to copy password for \"{conn_name}\"",
                revealed.backend_label
            ),
        });
    }

    if let Some(password) = revealed.password {
        copy_text(password.as_str().to_string().into()).await?;
        return Ok(CopyPasswordResultDto {
            copied: true,
            needs_unlock: false,
            message: format!("Copied password ({})", revealed.backend_label),
        });
    }

    let message = match password_source {
        "prompt" => format!("Password source is set to Prompt for \"{conn_name}\""),
        "none" => {
            format!("Password source is None (SSH key / agent) for \"{conn_name}\"")
        }
        "inherit" => format!(
            "No inherited password found in {} for \"{conn_name}\"",
            revealed.backend_label
        ),
        _ => format!(
            "No password found in {} for \"{conn_name}\"",
            revealed.backend_label
        ),
    };
    Ok(CopyPasswordResultDto {
        copied: false,
        needs_unlock: false,
        message,
    })
}

/// Stores or updates a connection's password in the configured secret backend.
#[tauri::command]
async fn store_connection_secret_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
    username: Option<String>,
    password: SecretString,
    domain: Option<String>,
) -> Result<String, String> {
    vault
        .store_for_connection(&connection_id, username, password, domain)
        .await
}

/// Removes a connection's stored password from the configured secret backend.
#[tauri::command]
async fn delete_connection_secret_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
) -> Result<Option<String>, String> {
    vault.delete_for_connection(&connection_id).await
}

/// Lists a local directory for the SFTP browser left pane.
///
/// Like the others that read or write many files, it runs off the main thread: a slow disk or a
/// network folder must not hold up the window.
#[tauri::command(async)]
fn sftp_list_local_cmd(path: Option<String>) -> Result<DirListingDto, String> {
    list_local_dir(path)
}

/// Creates a local directory.
#[tauri::command(async)]
fn sftp_mkdir_local_cmd(path: String) -> Result<(), String> {
    mkdir_local(&path)
}

/// Deletes a local file or directory.
#[tauri::command(async)]
fn sftp_delete_local_cmd(path: String) -> Result<(), String> {
    delete_local(&path)
}

/// Renames a local file or directory.
#[tauri::command(async)]
fn sftp_rename_local_cmd(
    old_path: String,
    new_path: String,
    overwrite: bool,
) -> Result<bool, String> {
    rename_local(&old_path, &new_path, overwrite)
}

/// Lists a remote directory over SFTP for the right pane.
#[tauri::command]
async fn sftp_list_remote_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    path: Option<String>,
) -> Result<DirListingDto, String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    list_remote_dir(&session, &vault, path).await
}

/// Tells which links on the server lead to a folder.
#[tauri::command]
async fn sftp_linked_folders_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    links: Vec<String>,
) -> Result<Vec<String>, String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    linked_folders(&session, &vault, links).await
}

/// Copies the selected files and folders to or from the server, reporting progress.
#[tauri::command]
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a field of the request the frontend sends"
)]
async fn sftp_transfer_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    transfer_id: String,
    direction: Direction,
    items: Vec<TransferItem>,
    dest_dir: String,
    overwrite: bool,
    on_progress: Channel<TransferProgressDto>,
) -> Result<TransferResultDto, String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    let report = |progress| {
        let _ = on_progress.send(progress);
    };
    transfer(
        &session,
        &vault,
        &transfer_id,
        direction,
        items,
        &dest_dir,
        overwrite,
        report,
    )
    .await
    .map_err(plain_error)
}

/// Stops a running transfer. Returns whether there was one.
#[tauri::command]
fn sftp_cancel_transfer_cmd(sessions: State<'_, SftpSessions>, transfer_id: String) -> bool {
    sessions.cancel_transfer(&transfer_id)
}

/// Ends the connection of an SFTP browser that was closed.
#[tauri::command]
async fn sftp_close_cmd(
    sessions: State<'_, SftpSessions>,
    browser_id: String,
) -> Result<(), String> {
    sessions.close(&browser_id).await;
    Ok(())
}

/// Creates a remote directory via SFTP.
#[tauri::command]
async fn sftp_mkdir_remote_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    remote_path: String,
) -> Result<(), String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    mkdir_remote(&session, &vault, &remote_path)
        .await
        .map_err(plain_error)
}

/// Deletes files and folders on the server.
#[tauri::command]
async fn sftp_delete_remote_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    items: Vec<TransferItem>,
) -> Result<(), String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    delete_remote(&session, &vault, &items)
        .await
        .map_err(plain_error)
}

/// Renames a remote file or directory via SFTP.
#[tauri::command]
async fn sftp_rename_remote_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    old_path: String,
    new_path: String,
    overwrite: bool,
) -> Result<bool, String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    rename_remote(&session, &vault, &old_path, &new_path, overwrite)
        .await
        .map_err(plain_error)
}

/// Reads a local UTF-8 text file for inline View / Edit.
#[tauri::command(async)]
fn sftp_read_local_file_cmd(path: String) -> Result<String, String> {
    read_local_file(&path)
}

/// Writes UTF-8 text content back to a local file.
#[tauri::command(async)]
fn sftp_write_local_file_cmd(path: String, content: String) -> Result<(), String> {
    write_local_file(&path, &content)
}

/// Opens a local file or folder in the OS default application.
#[tauri::command]
fn sftp_open_local_cmd(path: String) -> Result<(), String> {
    open_local_path(&path)
}

/// Updates permissions on a local file or directory (`644`, `0755`, etc.).
#[tauri::command(async)]
fn sftp_chmod_local_cmd(path: String, mode_octal: String) -> Result<(), String> {
    chmod_local(&path, &mode_octal)
}

/// Reads a remote UTF-8 text file via SFTP for inline View / Edit.
#[tauri::command]
async fn sftp_read_remote_file_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    remote_path: String,
) -> Result<String, String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    read_remote_file(&session, &vault, &remote_path)
        .await
        .map_err(plain_error)
}

/// Writes UTF-8 text content back to a remote file via SFTP.
#[tauri::command]
async fn sftp_write_remote_file_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    remote_path: String,
    content: String,
) -> Result<(), String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    write_remote_file(&session, &vault, &remote_path, &content)
        .await
        .map_err(plain_error)
}

/// Downloads a remote file to a temp folder and opens it with the OS default application.
#[tauri::command]
async fn sftp_open_remote_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    remote_path: String,
) -> Result<String, String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    open_remote_file(&session, &vault, &remote_path)
        .await
        .map_err(plain_error)
}

/// Updates POSIX permissions on a remote path via SFTP `chmod`.
#[tauri::command]
async fn sftp_chmod_remote_cmd(
    sessions: State<'_, SftpSessions>,
    vault: State<'_, VaultState>,
    browser_id: String,
    connection_id: String,
    remote_path: String,
    mode_octal: String,
) -> Result<(), String> {
    let session = sessions.get(&browser_id, &connection_id)?;
    chmod_remote(&session, &vault, &remote_path, &mode_octal)
        .await
        .map_err(plain_error)
}

/// Opens a validated `http://` or `https://` URL in the system default browser.
#[tauri::command]
fn open_external_url_cmd(url: String) -> Result<(), String> {
    open_external_url(&url)
}

/// Checks that a web page can be shown in an embedded frame.
#[tauri::command]
async fn probe_web_page_cmd(url: String) -> Result<(), String> {
    web_probe::probe_web_page(&url).await
}

#[tauri::command]
async fn check_app_update_cmd(include_prereleases: bool) -> Result<UpdateCheckDto, String> {
    check_for_updates(include_prereleases).await
}

#[tauri::command]
async fn pick_directory_cmd(title: String) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || pick_directory(&title))
        .await
        .map_err(|e| format!("Folder dialog task failed: {e}"))?
}

/// Each window has a monitor of its own: when a terminal moves to another one, the window it
/// leaves must not stop the monitor of the window it goes to.
fn monitor_id(window: &tauri::WebviewWindow, session_id: &str) -> String {
    format!("{}/{session_id}", window.label())
}

/// Starts agentless SSH remote host monitoring (CPU/RAM/Disk/Net/Load) for a terminal session.
#[tauri::command]
async fn start_monitoring_cmd(
    window: tauri::WebviewWindow,
    monitoring: State<'_, MonitoringManager>,
    vault: State<'_, VaultState>,
    session_id: String,
    connection_id: String,
    on_event: Channel<MonitoringEventDto>,
) -> Result<(), String> {
    monitoring
        .start(
            &vault,
            monitor_id(&window, &session_id),
            connection_id,
            on_event,
        )
        .await
}

/// Stops remote host monitoring for a terminal session.
#[tauri::command]
async fn stop_monitoring_cmd(
    window: tauri::WebviewWindow,
    monitoring: State<'_, MonitoringManager>,
    session_id: String,
) -> Result<(), String> {
    monitoring.stop(&monitor_id(&window, &session_id)).await;
    Ok(())
}

/// Refreshes a Proxmox VE or script dynamic folder and updates its discovered hosts.
#[tauri::command]
async fn refresh_dynamic_folder_cmd(
    vault: State<'_, VaultState>,
    group_id: String,
) -> Result<DynamicRefreshSummaryDto, String> {
    refresh_dynamic_folder(&vault, &group_id).await
}

/// Detects installed protocol clients, kubectl, and OpenH264.
#[tauri::command]
async fn detect_clients_tools_cmd() -> Result<ClientsToolsDto, String> {
    tokio::task::spawn_blocking(detect_clients_and_tools)
        .await
        .map_err(|e| format!("Detection task failed: {e}"))
}

/// Returns SSH agent status, loaded keys, and available key files in `~/.ssh/`.
#[tauri::command]
async fn get_ssh_agent_info_cmd() -> Result<SshAgentInfoDto, String> {
    tokio::task::spawn_blocking(get_ssh_agent_info)
        .await
        .map_err(|e| format!("SSH agent query failed: {e}"))
}

/// Starts `ssh-agent` and returns refreshed status.
#[tauri::command]
async fn start_ssh_agent_cmd() -> Result<SshAgentInfoDto, String> {
    tokio::task::spawn_blocking(start_ssh_agent)
        .await
        .map_err(|e| format!("SSH agent start failed: {e}"))?
}

/// Loads a private key file into `ssh-agent`.
#[tauri::command]
async fn add_ssh_agent_key_cmd(path: String) -> Result<SshAgentInfoDto, String> {
    tokio::task::spawn_blocking(move || add_ssh_agent_key(&path))
        .await
        .map_err(|e| format!("SSH agent add failed: {e}"))?
}

/// Makes a new SSH key in `~/.ssh`.
#[tauri::command]
async fn create_ssh_key_cmd(
    key: ssh_keygen::NewKey,
    passphrase: Option<SecretString>,
) -> Result<ssh_keygen::NewKeyDto, String> {
    tokio::task::spawn_blocking(move || ssh_keygen::create_key(&key, passphrase))
        .await
        .map_err(|e| e.to_string())?
}

/// Removes a private key file from `ssh-agent`.
#[tauri::command]
async fn remove_ssh_agent_key_cmd(path: String) -> Result<SshAgentInfoDto, String> {
    tokio::task::spawn_blocking(move || remove_ssh_agent_key(&path))
        .await
        .map_err(|e| format!("SSH agent remove failed: {e}"))?
}

/// Lists all keybinding categories with default and overridden accelerators.
#[tauri::command]
fn list_keybindings_cmd(app: tauri::AppHandle) -> Result<Vec<KeybindingGroupDto>, String> {
    let groups = list_keybindings()?;
    show_shortcuts_in_menu(&app, &groups);
    Ok(groups)
}

/// Sets or clears a keybinding override.
#[tauri::command]
fn set_keybinding_override_cmd(
    app: tauri::AppHandle,
    action: String,
    accel: Option<String>,
) -> Result<Vec<KeybindingGroupDto>, String> {
    let groups = set_keybinding_override(&action, accel)?;
    show_shortcuts_in_menu(&app, &groups);
    Ok(groups)
}

/// Resets all keybinding overrides to defaults.
#[tauri::command]
fn reset_all_keybindings_cmd(app: tauri::AppHandle) -> Result<Vec<KeybindingGroupDto>, String> {
    let groups = reset_all_keybindings()?;
    show_shortcuts_in_menu(&app, &groups);
    Ok(groups)
}

/// Shows the native menu in the language of the interface.
#[tauri::command]
fn translate_menu_cmd(
    app: tauri::AppHandle,
    texts: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    app_menu::translate(&app, &texts).map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "macos"))]
    let _ = (app, texts);
    Ok(())
}

/// Only macOS has a native menu.
fn show_shortcuts_in_menu(app: &tauri::AppHandle, groups: &[KeybindingGroupDto]) {
    #[cfg(target_os = "macos")]
    app_menu::update_shortcuts(app, groups);
    #[cfg(not(target_os = "macos"))]
    let _ = (app, groups);
}

/// Clears per-connection monitoring overrides across all saved connections.
#[tauri::command]
fn reset_monitoring_overrides_cmd() -> Result<usize, String> {
    reset_monitoring_overrides()
}

/// Creates a ZIP backup archive of configuration files.
#[tauri::command]
async fn backup_settings_archive_cmd(
    title: String,
) -> Result<Option<BackupArchiveResultDto>, String> {
    tokio::task::spawn_blocking(move || backup_settings_archive(&title))
        .await
        .map_err(|e| e.to_string())?
}

/// Restores configuration files from a ZIP backup archive.
#[tauri::command]
fn restore_settings_archive_cmd(
    app: AppHandle,
    src_path: String,
    allowed: Vec<extras::ImportedCommands>,
) -> Result<RestoreArchiveResultDto, String> {
    let restored = restore_settings_archive(&src_path, &allowed)?;
    apply_sharing(&app, load_settings().ok().as_ref());
    Ok(restored)
}

/// Resets all application settings to factory defaults.
#[tauri::command]
fn reset_all_settings_cmd(app: AppHandle) -> Result<SettingsDto, String> {
    let settings = reset_all_settings()?;
    apply_sharing(&app, Some(&settings));
    Ok(settings)
}

/// Loads persisted workspaces JSON from `workspaces.json` in the config directory.
#[tauri::command]
fn get_workspaces_cmd() -> Result<Option<String>, String> {
    load_workspaces_json()
}

/// Persists workspaces JSON to `workspaces.json` in the config directory.
#[tauri::command]
fn save_workspaces_cmd(json: String) -> Result<(), String> {
    save_workspaces_json(&json)
}

/// Returns available terminal theme names (including `Follow System`).
#[tauri::command]
fn list_terminal_themes_cmd() -> Vec<String> {
    list_terminal_themes()
}

/// Resolves a terminal theme name (including `"Follow System"`) into an xterm.js color palette.
#[tauri::command]
fn resolve_terminal_theme_cmd(name: String, system_dark: bool) -> TerminalThemePaletteDto {
    resolve_terminal_theme(&name, system_dark)
}

/// Toggles the pinned/favorite status of a saved connection.
#[tauri::command]
fn toggle_connection_favorite_cmd(connection_id: String) -> Result<InventorySnapshot, String> {
    toggle_connection_favorite(&connection_id)
}

/// Makes favorites of several saved connections.
#[tauri::command]
fn add_connections_to_favorites_cmd(
    connection_ids: Vec<String>,
) -> Result<InventorySnapshot, String> {
    add_connections_to_favorites(&connection_ids)
}

/// Renames a saved connection in place.
#[tauri::command]
async fn rename_connection_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
    new_name: String,
    force: Option<bool>,
) -> Result<Edited<InventorySnapshot>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let force = force.unwrap_or(false);
    Box::pin(vault_move::rename_connection(
        &vault,
        &cm,
        &connection_id,
        &new_name,
        force,
    ))
    .await
}

/// Duplicates a saved connection.
#[tauri::command]
fn duplicate_connection_cmd(
    connection_id: String,
    name: Option<String>,
) -> Result<InventorySnapshot, String> {
    duplicate_connection(&connection_id, name.as_deref())
}

/// Duplicates a saved connection across a numeric range.
#[tauri::command]
fn duplicate_connection_range_cmd(
    connection_id: String,
    name_template: String,
    host_template: String,
    start: u32,
    end: u32,
) -> Result<InventorySnapshot, String> {
    duplicate_connection_range(&connection_id, &name_template, &host_template, start, end)
}

/// Returns the formatted CLI command preview for a saved connection.
#[tauri::command]
fn connection_command_preview_cmd(connection_id: String) -> Result<String, String> {
    connection_command_preview(&connection_id)
}

/// Starts, stops or restarts the Docker container that a connection opens.
#[tauri::command]
async fn container_action_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
    action: rustconn_core::docker::ContainerAction,
) -> Result<(), String> {
    Box::pin(ops::container_action(&vault, &connection_id, action)).await
}

/// Turns on the computer of a connection over the network.
#[tauri::command]
async fn wake_connection_cmd(connection_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        settings_ext::wake_connection(&cm, &connection_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Performs an async TCP reachability check ("Check if Online") for a saved connection.
#[tauri::command]
async fn check_connection_online_cmd(connection_id: String) -> Result<HostOnlineCheckDto, String> {
    check_connection_online(&connection_id).await
}

/// Reads recent session log files matching a saved connection.
#[tauri::command(async)]
fn read_connection_session_logs_cmd(connection_id: String) -> Result<SessionLogsDto, String> {
    read_connection_session_logs(&connection_id)
}

/// Launches an SSH tool command (edit remote file, ssh-copy-id, run local script, browser tunnel)
/// inside a new PTY terminal tab, using Vault `SSH_ASKPASS` when available.
#[expect(
    clippy::too_many_arguments,
    reason = "Tauri command handler receives AppHandle, two States, and five RPC parameters"
)]
#[tauri::command]
async fn spawn_connection_tool_cmd(
    app: AppHandle,
    pty: State<'_, PtyManager>,
    vault: State<'_, VaultState>,
    connection_id: String,
    tool_kind: String,
    arg: Option<String>,
    cols: u16,
    rows: u16,
) -> Result<SpawnedSession, String> {
    let mut launch = resolve_connection_tool_launch(&connection_id, &tool_kind, arg.as_deref())?;
    knock_before_connecting(&launch).await;

    let (mut secret_env, cleanup_paths) =
        prepare_ssh_askpass_and_proxy(&mut launch, &vault).await?;
    withhold_password_from_host_key_question(&launch, &mut secret_env).await;
    send_password_once(&mut launch, &secret_env);

    // The log of a container goes through the same `sudo` as its shell.
    let (login, replies, log) = if tool_kind == "docker_logs" {
        let login = LoginCheck::for_program(&launch.program);
        let replies = Box::pin(auto_replies(&launch, &vault, login)).await;
        let conn = launch.vault_context.as_ref().map(|(conn, _, _)| conn);
        let log = ConfigManager::new()
            .ok()
            .and_then(|cm| build_session_log_config_for_connection(&cm, conn, &launch.title));
        (login, replies, log)
    } else {
        let log = build_session_log_config(&launch.title);
        (LoginCheck::default(), None, log)
    };
    pty.spawn(
        &app,
        PtyCommand {
            title: launch.title,
            log,
            program: launch.program,
            args: launch.args,
            env: launch.env,
            secret_env,
            cleanup_paths,
            login,
            replies,
            ..PtyCommand::default()
        },
        cols,
        rows,
    )
}

/// The sign-in that a cloud connection asks for in the last lines of its terminal.
#[tauri::command]
fn cloud_sign_in_cmd(
    connection_id: &str,
    output: &str,
) -> Result<Option<cloud::CloudLoginDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let conn = inventory::find_connection(&cm, connection_id)?;
    Ok(cloud::sign_in_needed(&conn, output))
}

/// Opens the sign-in of the Bitwarden CLI in a terminal. It asks for the password and for the
/// code of the second factor by itself.
#[tauri::command]
async fn spawn_bitwarden_login_cmd(
    app: AppHandle,
    pty: State<'_, PtyManager>,
    profile_id: Option<String>,
    cols: u16,
    rows: u16,
) -> Result<SpawnedSession, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let login = vault::bitwarden_login(&cm, profile_id.as_deref()).await?;
    pty.spawn(&app, login, cols, rows)
}

/// Loads full 6-section details for an existing saved connection.
#[tauri::command]
fn get_connection_detail_cmd(connection_id: String) -> Result<ConnectionDetailDto, String> {
    get_connection_detail(&connection_id)
}

/// Saves full 6-section details for a new or existing connection.
#[tauri::command]
async fn save_connection_detail_cmd(
    vault: State<'_, VaultState>,
    input: ConnectionDetailDto,
    copy_of: Option<String>,
    force: Option<bool>,
) -> Result<Edited<SaveConnectionDetailResult>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let force = force.unwrap_or(false);
    Box::pin(vault_move::save_connection_detail(
        &vault,
        &cm,
        input,
        copy_of.as_deref(),
        force,
    ))
    .await
}

/// Tests raw TCP reachability for a host & port before saving a connection.
#[tauri::command]
async fn test_host_port_cmd(
    host: String,
    port: u16,
    knock: Option<port_knock::KnockDto>,
) -> Result<HostOnlineCheckDto, String> {
    if let Some(knock) = knock {
        let (address, _) = conn_detail::server_address(&host, port);
        port_knock::knock(address, knock.parse()?).await;
    }
    test_host_port(&host, port).await
}

/// Lists all supported connection import sources with live availability detection.
#[tauri::command]
async fn list_import_sources_cmd() -> Result<Vec<ImportSourceDto>, String> {
    tokio::task::spawn_blocking(list_import_sources)
        .await
        .map_err(|e| format!("Failed to probe import sources: {e}"))
}

/// Opens a native OS file picker and returns the chosen path (or `None` if cancelled).
#[tauri::command]
async fn pick_import_file_cmd(
    title: String,
    extensions: Vec<String>,
) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || pick_import_file(&title, &extensions))
        .await
        .map_err(|e| format!("File picker failed: {e}"))?
}

/// Opens a native OS Save dialog, writes UTF-8 text content to the chosen path, and returns it.
#[tauri::command]
async fn export_text_file_cmd(
    title: String,
    default_name: String,
    content: String,
) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || save_text_file(&title, &default_name, &content))
        .await
        .map_err(|e| format!("Save file dialog failed: {e}"))?
}

/// Checks the host keys on the way to a saved connection, jump hosts included.
#[tauri::command]
async fn check_connection_host_keys_cmd(
    vault: State<'_, VaultState>,
    pending: State<'_, PendingHostKeys>,
    connection_id: String,
) -> Result<SshHostKeyCheckDto, String> {
    let launch = resolve_host_key_launch(&connection_id)?;
    check_launch_host_keys(&launch, &vault, &pending).await
}

/// Checks the host keys on the way to the server of a cluster that may not be saved yet.
#[tauri::command]
async fn check_cluster_host_keys_cmd(
    vault: State<'_, VaultState>,
    pending: State<'_, PendingHostKeys>,
    input: kubernetes::ClusterDto,
) -> Result<Option<SshHostKeyCheckDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    match kubernetes::host_key_launch(&cm, &input)? {
        Some(launch) => check_launch_host_keys(&launch, &vault, &pending)
            .await
            .map(Some),
        None => Ok(None),
    }
}

/// Reads a cluster for the wizard.
#[tauri::command]
fn get_cluster_cmd(group_id: String) -> Result<kubernetes::ClusterDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    kubernetes::get_cluster(&cm, &group_id)
}

/// Creates or changes a cluster. `password` is the new SSH password, if any.
#[tauri::command]
async fn save_cluster_cmd(
    vault: State<'_, VaultState>,
    input: kubernetes::ClusterDto,
    password: Option<String>,
) -> Result<Edited<folder_source::SavedFolderDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let password = password.map(secrecy::SecretString::from);
    Box::pin(kubernetes::save_cluster(&vault, &cm, input, password)).await
}

/// Runs `kubectl` for a cluster that may not be saved yet, and tells what it found.
#[tauri::command]
async fn probe_cluster_cmd(
    vault: State<'_, VaultState>,
    input: kubernetes::ClusterDto,
    password: Option<String>,
    contexts_only: bool,
) -> Result<kubernetes::ClusterProbeDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let password = password.map(secrecy::SecretString::from);
    Box::pin(kubernetes::probe_cluster(
        &vault,
        &cm,
        &input,
        password,
        contexts_only,
    ))
    .await
}

/// Checks the host keys on the way to the server of a folder that may not be saved yet.
#[tauri::command]
async fn check_folder_host_keys_cmd(
    vault: State<'_, VaultState>,
    pending: State<'_, PendingHostKeys>,
    input: folder_source::FolderDto,
) -> Result<Option<SshHostKeyCheckDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    match folder_source::host_key_launch(&cm, &input)? {
        Some(launch) => check_launch_host_keys(&launch, &vault, &pending)
            .await
            .map(Some),
        None => Ok(None),
    }
}

/// Remembers whether a device of a private network is opened with SSH, RDP or VNC.
#[tauri::command]
fn set_device_protocol_cmd(
    connection_id: String,
    protocol: String,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    folder_source::set_device_protocol(&cm, &connection_id, &protocol)
}

/// Remembers whether a device of a private network uses the login of its folder.
#[tauri::command]
fn set_device_login_cmd(
    connection_id: String,
    of_folder: bool,
) -> Result<InventorySnapshot, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    folder_source::set_device_login(&cm, &connection_id, of_folder)
}

/// Reads a Proxmox VE or script folder for its wizard.
#[tauri::command]
fn get_folder_cmd(group_id: String) -> Result<folder_source::FolderDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    folder_source::get_folder(&cm, &group_id)
}

/// Creates or changes a Proxmox VE or script folder. `password` is the new SSH password, if any.
#[tauri::command]
async fn save_folder_cmd(
    vault: State<'_, VaultState>,
    input: folder_source::FolderDto,
    password: Option<String>,
) -> Result<Edited<folder_source::SavedFolderDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let password = password.map(secrecy::SecretString::from);
    Box::pin(folder_source::save_folder(&vault, &cm, input, password)).await
}

/// Lists what a folder that may not be saved yet would hold.
#[tauri::command]
async fn probe_folder_cmd(
    vault: State<'_, VaultState>,
    input: folder_source::FolderDto,
    password: Option<String>,
) -> Result<folder_source::FolderProbeDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let password = password.map(secrecy::SecretString::from);
    Box::pin(folder_source::probe_folder(&vault, &cm, &input, password)).await
}

/// Lists the containers of a pod.
#[tauri::command]
async fn list_pod_containers_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
) -> Result<Vec<kubernetes::ContainerDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Box::pin(kubernetes::list_containers(&cm, &vault, &connection_id)).await
}

async fn check_launch_host_keys(
    launch: &inventory::LaunchCommand,
    vault: &VaultState,
    pending: &PendingHostKeys,
) -> Result<SshHostKeyCheckDto, String> {
    let JumpHops { hops, passwords } = match &launch.vault_context {
        Some((_, groups, settings)) => {
            resolve_jump_hops(launch.jump_context.as_ref(), groups, settings, vault).await?
        }
        None => JumpHops::default(),
    };
    let (secret_env, files) = ssh_askpass::child_env(&passwords, None);
    let mut env: Vec<(String, String)> = launch.env.clone().into_iter().collect();
    env.extend(
        secret_env
            .iter()
            .filter_map(|e| e.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string())),
    );
    knock_before_connecting(launch).await;
    let answer = if hops.is_empty() {
        port_check::before_host_key(launch).await
    } else {
        Ok(())
    };
    let result = match answer {
        Ok(()) => check_host_keys(&launch.ssh_args(), &hops, &env, pending).await,
        Err(silence) => host_key::unreachable(&launch.ssh_args(), silence).await,
    };
    for file in files {
        let _ = std::fs::remove_file(file);
    }
    result
}

/// The jump hosts on the way to a connection, whose vaults must be unlocked to go through them.
#[tauri::command]
fn jump_host_connection_ids_cmd(connection_id: String) -> Result<Vec<String>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    inventory::jump_host_connection_ids(&cm, &connection_id)
}

/// Checks the host key of a Quick Connect target.
#[tauri::command]
async fn check_quick_connect_host_key_cmd(
    pending: State<'_, PendingHostKeys>,
    target: String,
) -> Result<SshHostKeyCheckDto, String> {
    let launch = parse_quick_connect(&target)?;
    check_host_keys(&launch.ssh_args(), &[], &[], &pending).await
}

/// Looks at what a connection needs, and reports each thing it finds.
#[tauri::command]
async fn diagnose_connection_cmd(
    vault: State<'_, VaultState>,
    connection_id: String,
    on_finding: tauri::ipc::Channel<diagnosis::Finding>,
) -> Result<(), String> {
    Box::pin(diagnosis::diagnose(&vault, &connection_id, &on_finding)).await
}

/// Adds a host key the user approved to `known_hosts`.
#[tauri::command]
fn accept_ssh_host_key_cmd(
    pending: State<'_, PendingHostKeys>,
    known_hosts_name: String,
    fingerprint: String,
) -> Result<(), String> {
    pending.accept(&known_hosts_name, &fingerprint)
}

/// Imports the `chosen` connections of a source. Without them, only tells what the source has.
#[tauri::command]
async fn run_import_source_cmd(
    vault: State<'_, VaultState>,
    source_id: String,
    file_path: Option<String>,
    passphrase: Option<SecretString>,
    chosen: Option<Vec<extras::ImportKey>>,
    allowed: Vec<extras::ImportedCommands>,
) -> Result<ImportAppliedDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let wanted = chosen.map_or(importers::Wanted::Preview, importers::Wanted::Only);
    Box::pin(importers::import_source(
        &vault, cm, source_id, file_path, passphrase, wanted, allowed,
    ))
    .await
}

/// Asks where to save connections and writes them there, for another computer or program.
#[tauri::command]
async fn export_connections_cmd(
    vault: State<'_, VaultState>,
    title: String,
    request: ExportRequest,
    passphrase: Option<SecretString>,
) -> Result<Option<ExportedDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Box::pin(exporters::export(&vault, &cm, request, passphrase, title)).await
}

/// Makes a temporary folder for files dragged into the window.
#[tauri::command]
async fn begin_drop_cmd() -> Result<String, String> {
    dropped_files::begin()
}

#[tauri::command]
async fn add_dropped_folder_cmd(folder: String, path: String) -> Result<(), String> {
    dropped_files::add_folder(&folder, &path)
}

/// Adds the bytes in the body of the request to a dropped file.
#[tauri::command(async)]
fn add_dropped_part_cmd(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    dropped_files::add_part(&request)
}

#[tauri::command]
async fn end_drop_cmd(folder: String) -> Result<(), String> {
    dropped_files::end(&folder)
}

/// Removes any askpass or tunnel secret files owned by the current process PID.
pub(crate) fn remove_own_secret_files_in(dir: &std::path::Path, pid: u32) {
    let prefixes = [
        format!("rustconn-askpass-secret-{pid}-"),
        format!("rc-tun-secret-{pid}-"),
    ];
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if prefixes.iter().any(|p| name_str.starts_with(p)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Set once the frontend listens for quit requests, so that a page that failed to load can never
/// keep the app from quitting.
#[derive(Default)]
pub(crate) struct FrontendReady(std::sync::atomic::AtomicBool);

impl FrontendReady {
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "only the macOS menu asks the frontend to quit")
    )]
    pub(crate) fn get(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Marks the frontend as able to confirm quit requests.
#[tauri::command]
fn frontend_ready_cmd(ready: State<'_, FrontendReady>) {
    ready.0.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Opens a window for a tab. On Windows a command that is not `async` would hang here.
#[tauri::command]
async fn open_tab_window_cmd(app: AppHandle, title: String, tab: String) -> Result<String, String> {
    tab_windows::open(&app, title, tab)
}

/// The tab that the calling window was opened for.
#[tauri::command]
fn take_moved_tab_cmd(window: tauri::WebviewWindow) -> Option<String> {
    tab_windows::take(&window)
}

#[tauri::command]
fn focus_window_cmd(app: AppHandle, label: String) -> Result<(), String> {
    tab_windows::focus(&app, &label)
}

/// Quits the app after the frontend has asked the user.
#[tauri::command]
fn quit_app_cmd(app: AppHandle) {
    app.exit(0);
}

/// Puts the exit off until the SFTP browsers are closed. Their transfers hand results to the page
/// through the main thread, so it cannot wait for them itself.
fn close_sftp_sessions_then_exit(
    app_handle: &AppHandle,
    api: &tauri::ExitRequestApi,
    code: Option<i32>,
) -> bool {
    // An exit that restarts Nook cannot be put off.
    if code == Some(tauri::RESTART_EXIT_CODE) || !app_handle.state::<SftpSessions>().any_open() {
        return false;
    }
    api.prevent_exit();
    let app = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        app.state::<SftpSessions>().close_all().await;
        app.exit(code.unwrap_or(0));
    });
    true
}

/// Closes the SFTP browsers that are still open when the exit cannot be put off.
fn close_sftp_sessions_blocking(app_handle: &AppHandle) {
    if !app_handle.state::<SftpSessions>().any_open() {
        return;
    }
    let (done, closed) = std::sync::mpsc::channel();
    let app = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        app.state::<SftpSessions>().close_all().await;
        let _ = done.send(());
    });
    // Not `block_on` with a timeout: a task that waits for the main thread can hold up the timers.
    let _ = closed.recv_timeout(sftp_session::CLOSE_TIMEOUT);
}

fn cleanup_all_runtime_resources(app_handle: &AppHandle) {
    window_place::save(app_handle);
    cloud_sync::commands::finish_on_exit(app_handle);
    if let Some(pty) = app_handle.try_state::<PtyManager>() {
        pty.close_all();
    }
    if let Some(desktop) = app_handle.try_state::<DesktopManager>() {
        desktop.close_all();
    }
    if let Some(viewers) = app_handle.try_state::<SpiceViewers>() {
        viewers.close_all();
    }
    close_sftp_sessions_blocking(app_handle);
    if let Some(monitoring) = app_handle.try_state::<MonitoringManager>() {
        tauri::async_runtime::block_on(monitoring.stop_all());
    }
    if let Some(dir) = rustconn_core::secret_file_dir() {
        remove_own_secret_files_in(&dir, std::process::id());
    }
    remove_own_secret_files_in(&std::env::temp_dir(), std::process::id());
    sftp_browser::cleanup_sftp_preview_dirs();
}

/// The configuration directory that the environment names instead of the usual one.
pub(crate) fn chosen_config_dir() -> Option<std::path::PathBuf> {
    ["NOOK_CONFIG_DIR", "RUSTCONN_CONFIG_DIR"]
        .into_iter()
        .find_map(|name| std::env::var_os(name).filter(|dir| !dir.is_empty()))
        .map(std::path::PathBuf::from)
}

/// Initializes Nook's dedicated configuration directory (`<config_dir>/nook`), respecting
/// `NOOK_CONFIG_DIR` and `RUSTCONN_CONFIG_DIR` overrides and performing a one-time import
/// from `<config_dir>/rustconn` when starting fresh. Returns what went wrong with the import.
fn init_nook_config_dir() -> Option<String> {
    if let Some(dir) = chosen_config_dir() {
        rustconn_core::config::set_config_dir_override(dir);
        return None;
    }
    let base = dirs::config_dir()?;
    let nook_dir = base.join("nook");
    let legacy = LegacyDirs {
        data: dirs::data_dir()
            .unwrap_or_else(|| base.clone())
            .join("rustconn"),
        config: base.join("rustconn"),
    };
    let problem = migrate_legacy_rustconn_config(&legacy, &nook_dir)
        .err()
        .map(|e| {
            format!("The RustConn configuration was not imported: {e}. Nook will try again at the next start.")
        });
    rustconn_core::config::set_config_dir_override(nook_dir);
    problem
}

/// A problem found before the window existed, shown by the frontend once it is up.
struct StartupProblem(Option<String>);

/// Returns the problem found while starting, if any.
#[tauri::command]
fn startup_problem_cmd(problem: State<'_, StartupProblem>) -> Option<String> {
    problem.0.clone()
}

/// Boots the Nook Tauri application.
///
/// # Panics
/// Panics if Tauri fails to initialize the desktop runtime or main window.
#[expect(
    clippy::too_many_lines,
    reason = "Tauri Builder::invoke_handler! registers all IPC commands in one flat macro table"
)]
#[allow(
    clippy::large_stack_frames,
    reason = "generate_context! runs its closure on a thread with a stack of its own"
)]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Some(code) = rustconn_core::ssh_helper::run() {
        std::process::exit(code);
    }
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "mcp") {
        mcp::serve_stdio(std::env::args_os().skip(2));
        return;
    }
    #[cfg(target_os = "linux")]
    remote_display::prepare();
    let startup_problem = init_nook_config_dir();
    let started_at = std::time::SystemTime::now();
    rustconn_core::stale_secrets::sweep_dead_owner_files();
    rustconn_core::stale_secrets::sweep_gui_owned_files(started_at);
    sftp_browser::sweep_dead_sftp_previews();

    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let pty = PtyManager::new();
    let pty_for_share = pty.clone();

    let commands: Box<dyn Fn(tauri::ipc::Invoke) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            get_inventory,
            save_connection_cmd,
            delete_connections_cmd,
            create_group_cmd,
            set_group_expanded_cmd,
            update_group_cmd,
            delete_group_cmd,
            move_connections_cmd,
            change_connections_cmd,
            replace_environment_cmd,
            get_snippets,
            save_snippet_cmd,
            delete_snippet_cmd,
            get_scripts,
            save_script_cmd,
            delete_script_cmd,
            get_history,
            clear_history_cmd,
            get_settings,
            save_settings_cmd,
            preview_ssh_config_import_cmd,
            apply_ssh_config_import_cmd,
            spawn_local_shell,
            spawn_connection,
            cancel_launch_cmd,
            spawn_quick_connect,
            write_pty,
            resize_pty,
            start_recording_cmd,
            stop_recording_cmd,
            list_recordings_cmd,
            read_recording_cmd,
            delete_recording_cmd,
            session_share::share_addresses_cmd,
            session_share::start_session_share_cmd,
            session_share::stop_session_share_cmd,
            session_share::list_session_shares_cmd,
            session_share::set_viewer_access_cmd,
            attach_pty,
            pty_shown,
            set_session_share_cmd,
            resolve_mcp_approval_cmd,
            mcp_opened_cmd,
            mcp_waits_cmd,
            set_ai_all_connections_cmd,
            mcp_command_cmd,
            close_pty,
            start_desktop_session,
            start_spice_session,
            desktop_mouse_move,
            desktop_mouse_button,
            desktop_wheel,
            desktop_key,
            desktop_ctrl_alt_del,
            desktop_resize,
            desktop_refresh,
            desktop_frames_shown,
            desktop_set_visible,
            desktop_clipboard_set,
            desktop_offer_files,
            desktop_save_files,
            desktop_cancel_save,
            desktop_type_text,
            desktop_set_view_only,
            close_desktop_session,
            get_vault_status,
            save_vault_settings_cmd,
            unlock_vault_backend_cmd,
            lock_vault_backend_cmd,
            save_vault_profile_cmd,
            delete_vault_profile_cmd,
            unlock_vault_profile_cmd,
            lock_vault_profile_cmd,
            check_connection_secret_cmd,
            check_group_vault_cmd,
            reveal_connection_secret_cmd,
            copy_text_cmd,
            read_text_cmd,
            copy_connection_password_cmd,
            store_connection_secret_cmd,
            delete_connection_secret_cmd,
            sftp_list_local_cmd,
            sftp_mkdir_local_cmd,
            sftp_delete_local_cmd,
            sftp_rename_local_cmd,
            sftp_linked_folders_cmd,
            sftp_list_remote_cmd,
            sftp_transfer_cmd,
            begin_drop_cmd,
            add_dropped_folder_cmd,
            add_dropped_part_cmd,
            end_drop_cmd,
            sftp_cancel_transfer_cmd,
            sftp_close_cmd,
            sftp_mkdir_remote_cmd,
            sftp_delete_remote_cmd,
            sftp_rename_remote_cmd,
            sftp_read_local_file_cmd,
            sftp_write_local_file_cmd,
            sftp_open_local_cmd,
            sftp_chmod_local_cmd,
            sftp_read_remote_file_cmd,
            sftp_write_remote_file_cmd,
            sftp_open_remote_cmd,
            sftp_chmod_remote_cmd,
            open_external_url_cmd,
            probe_web_page_cmd,
            check_app_update_cmd,
            screenshots::save_terminal_screenshot_cmd,
            screenshots::copy_screenshot_cmd,
            screenshots::delete_screenshot_cmd,
            pick_directory_cmd,
            start_monitoring_cmd,
            stop_monitoring_cmd,
            get_folder_cmd,
            save_folder_cmd,
            set_device_login_cmd,
            set_device_protocol_cmd,
            probe_folder_cmd,
            check_folder_host_keys_cmd,
            refresh_dynamic_folder_cmd,
            get_cluster_cmd,
            save_cluster_cmd,
            probe_cluster_cmd,
            check_cluster_host_keys_cmd,
            list_pod_containers_cmd,
            detect_clients_tools_cmd,
            get_ssh_agent_info_cmd,
            start_ssh_agent_cmd,
            add_ssh_agent_key_cmd,
            create_ssh_key_cmd,
            remove_ssh_agent_key_cmd,
            list_keybindings_cmd,
            set_keybinding_override_cmd,
            translate_menu_cmd,
            list_reply_templates_cmd,
            reset_all_keybindings_cmd,
            reset_monitoring_overrides_cmd,
            cloud_sync::commands::cloud_sync_status_cmd,
            cloud_sync::commands::cloud_sync_look_cmd,
            cloud_sync::commands::cloud_sync_start_cmd,
            cloud_sync::commands::cloud_sync_run_cmd,
            cloud_sync::commands::cloud_sync_configure_cmd,
            cloud_sync::commands::cloud_sync_stop_cmd,
            cloud_sync::commands::cloud_sync_allow_cmd,
            cloud_sync::commands::cloud_sync_add_vault_cmd,
            cloud_sync::commands::cloud_sync_passwords_on_cmd,
            cloud_sync::commands::cloud_sync_passwords_off_cmd,
            backup_settings_archive_cmd,
            restore_settings_archive_cmd,
            reset_all_settings_cmd,
            get_workspaces_cmd,
            save_workspaces_cmd,
            list_terminal_themes_cmd,
            resolve_terminal_theme_cmd,
            toggle_connection_favorite_cmd,
            add_connections_to_favorites_cmd,
            rename_connection_cmd,
            duplicate_connection_cmd,
            duplicate_connection_range_cmd,
            connection_command_preview_cmd,
            check_connection_online_cmd,
            diagnose_connection_cmd,
            wake_connection_cmd,
            container_action_cmd,
            read_connection_session_logs_cmd,
            spawn_connection_tool_cmd,
            cloud_sign_in_cmd,
            spawn_bitwarden_login_cmd,
            get_connection_detail_cmd,
            save_connection_detail_cmd,
            test_host_port_cmd,
            list_import_sources_cmd,
            pick_import_file_cmd,
            export_text_file_cmd,
            jump_host_connection_ids_cmd,
            check_connection_host_keys_cmd,
            check_quick_connect_host_key_cmd,
            accept_ssh_host_key_cmd,
            run_import_source_cmd,
            export_connections_cmd,
            frontend_ready_cmd,
            startup_problem_cmd,
            quit_app_cmd,
            open_tab_window_cmd,
            take_moved_tab_cmd,
            focus_window_cmd,
            server_browser::open_server_browser_cmd,
            server_browser::server_browser_state_cmd,
            server_browser::server_browser_go_cmd,
            server_browser::server_browser_step_cmd,
            server_browser::server_browser_trust_cmd,
            server_browser::server_browser_login_cmd,
            server_browser::server_browser_bar_height_cmd,
            server_browser::server_browser_tunnel_cmd,
            server_browser::focus_server_browser_cmd,
            server_browser::close_server_browser_cmd,
            app_lock::app_lock_state_cmd,
            app_lock::note_activity_cmd,
            app_lock::lock_app_cmd,
            app_lock::unlock_app_cmd,
            app_lock::set_app_lock_cmd,
            app_lock::set_app_lock_idle_cmd,
            app_lock::remove_app_lock_cmd,
        ]);

    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .on_web_content_process_terminate(reload_dead_page)
        .menu(app_menu::build)
        .on_menu_event(|app, event| app_menu::handle_event(app, &event));

    builder
        .manage(server_browser::ServerBrowsers::default())
        .manage(pty)
        .manage(FrontendReady::default())
        .manage(screenshots::Screenshots::default())
        .manage(tab_windows::TabWindows::default())
        .manage(window_place::WindowPlace::default())
        .manage(PendingHostKeys::default())
        .manage(PendingLaunches::default())
        .manage(StartupProblem(startup_problem))
        .manage(app_lock::AppLockState::at_startup())
        .setup(move |app| {
            #[cfg(target_os = "linux")]
            remote_display::calm();
            app.manage(TerminalShareBridge::new(
                app.handle().clone(),
                pty_for_share,
            ));
            // Not here: it first looks for another window that listens, and on Windows a closed
            // port takes two seconds to say so, with the window still empty.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let settings = load_settings().ok();
                let bridge = handle.state::<TerminalShareBridge>();
                bridge.set_gives_all(settings.as_ref().is_some_and(|s| s.ai_all_connections));
                bridge.set_enabled(settings.is_some_and(|s| s.shares_with_ai()));
            });
            if let Some(window) = app.get_webview_window("main") {
                window_place::restore(&window);
                tab_windows::fit(&window);
            }
            cloud_sync::commands::watch(app.handle());
            app_lock::watch(app.handle());
            Ok(())
        })
        .manage(DesktopManager::new())
        .manage(SpiceViewers::default())
        .manage(VaultState::new())
        .manage(cloud_sync::CloudSync::default())
        .manage(session_share::Shares::default())
        .manage(SftpSessions::default())
        .manage(MonitoringManager::new())
        .invoke_handler(move |invoke| {
            let message = &invoke.message;
            let lock = message.webview_ref().state::<app_lock::AppLockState>();
            if lock.allows(message.command()) {
                return commands(invoke);
            }
            invoke.resolver.reject(app_lock::LOCKED);
            true
        })
        .build(tauri::generate_context!())
        .expect("error while building Nook")
        .run(|app_handle, event| match event {
            tauri::RunEvent::ExitRequested { api, code, .. } => {
                if !close_sftp_sessions_then_exit(app_handle, &api, code) {
                    cleanup_all_runtime_resources(app_handle);
                }
            }
            tauri::RunEvent::Exit => cleanup_all_runtime_resources(app_handle),
            _ => {}
        });
}

/// macOS can end the process that draws a page, as when memory is short, and the window would stay
/// empty until Nook is started again.
#[cfg(target_os = "macos")]
fn reload_dead_page(webview: &tauri::Webview) {
    static LAST: std::sync::Mutex<Vec<(String, std::time::Instant)>> =
        std::sync::Mutex::new(Vec::new());
    tracing::error!(label = webview.label(), "The process of the page ended");
    let Ok(mut last) = LAST.lock() else { return };
    // A page that ends it each time is not loaded forever.
    last.retain(|(_, at)| at.elapsed() < std::time::Duration::from_secs(5));
    if last.iter().any(|(label, _)| label == webview.label()) {
        return;
    }
    last.push((webview.label().to_string(), std::time::Instant::now()));
    drop(last);
    if let Err(err) = webview.reload() {
        tracing::error!(%err, "The page could not be loaded again");
    }
}

#[cfg(test)]
mod capability_tests {
    /// The frontend falls back to `destroy()` when closing the window.
    #[test]
    fn main_window_may_destroy_itself() {
        let caps: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).expect("valid JSON");
        let permissions = caps["permissions"].as_array().expect("permissions");
        for needed in ["core:window:allow-close", "core:window:allow-destroy"] {
            assert!(permissions.iter().any(|p| p == needed), "missing {needed}");
        }
    }
}

#[cfg(test)]
mod password_tests {
    use super::{SecretEnv, inventory, send_password_once, ssh_askpass};

    #[test]
    fn a_stored_password_is_sent_once() {
        let env: SecretEnv = vec![format!("{}=/x", ssh_askpass::TARGET_PASSWORD_ENV).into()];
        let launch = |program: &str, args: &[&str]| {
            let mut launch = inventory::parse_quick_connect("ada@web.lan").expect("valid");
            launch.program = program.to_string();
            launch.args = args.iter().map(ToString::to_string).collect();
            launch
        };
        let sent = |program: &str, args: &[&str], env: &SecretEnv| {
            let mut launch = launch(program, args);
            send_password_once(&mut launch, env);
            launch.args.join(" ")
        };
        assert_eq!(sent("ssh", &["h"], &env), "-o NumberOfPasswordPrompts=1 h");
        assert_eq!(
            sent("mptcpize", &["run", "ssh", "h"], &env),
            "run ssh -o NumberOfPasswordPrompts=1 h"
        );
        // The user types the password, or has decided how many times.
        assert_eq!(sent("ssh", &["h"], &SecretEnv::new()), "h");
        let own = ["-o", "numberofpasswordprompts=2", "h"];
        assert_eq!(sent("ssh", &own, &env), own.join(" "));
        assert_eq!(sent("mosh", &["h"], &env), "h");
    }
}

#[cfg(test)]
mod path_tests {
    use super::expand_home;
    use std::path::PathBuf;

    #[test]
    fn home_is_expanded_only_as_the_first_path_component() {
        let home = dirs::home_dir().expect("home");
        assert_eq!(expand_home("~/logs/a.log"), home.join("logs/a.log"));
        assert_eq!(expand_home("${HOME}/logs"), home.join("logs"));
        assert_eq!(expand_home("~"), home);
        assert_eq!(expand_home("~other/x"), PathBuf::from("~other/x"));
        assert_eq!(expand_home("/var/~/x"), PathBuf::from("/var/~/x"));
    }
}
