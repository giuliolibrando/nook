//! Extended Settings backend commands: Clients & Tools detection, SSH Agent,
//! Keybindings, Cloud Sync inspection, Monitoring override reset, and ZIP Backup/Restore.

use crate::web_probe::describe_request_error;
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Local;
use rustconn_core::config::{AppSettings, BackupContents, ConfigManager, SecretSettings};
use rustconn_core::error::ConfigError;
use rustconn_core::models::{Connection, ConnectionGroup};
use rustconn_core::protocol::{
    ClientInfo, HostInfo, HostOs, PackageManager, detect_kubectl, detect_mosh, detect_rdp_client,
    detect_spice_client, detect_ssh_client, detect_telnet_client, detect_vnc_client,
    detect_waypipe, install_plan,
};
use rustconn_core::proxmox::without_sudo_word;
use rustconn_core::rdp_client::openh264_download;
use rustconn_core::ssh_agent::{AgentError, SshAgentManager};
use rustconn_core::terminal_themes::TerminalTheme;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::cloud_sync::{AutomaticCommand, commands_of, passwords_moved_by};
use crate::config_write::config_write_lock;
use crate::extras::{ImportedCommands, SettingsDto, load_settings_with_cm};
use crate::importers::pick_save_path;
use crate::{LOG_DATE, session_log_dir, session_log_path};

/// One detected external binary or CLI tool.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DetectedToolDto {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) installed: bool,
    pub(crate) path: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) source: String,
    /// What to do, or what to know before running `install_commands`.
    pub(crate) install_hint: Option<String>,
    /// Commands that install it on this system, ready to be copied.
    pub(crate) install_commands: Vec<String>,
    /// Where to download it when no command installs it.
    pub(crate) install_page: Option<String>,
}

/// Full detection snapshot for the Clients & Tools settings section.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ClientsToolsDto {
    pub(crate) core_clients: Vec<DetectedToolDto>,
    pub(crate) container_clients: Vec<DetectedToolDto>,
    pub(crate) openh264_available: bool,
}

/// Loaded SSH key inside the running agent.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct AgentKeyDto {
    pub(crate) fingerprint: String,
    pub(crate) bits: u32,
    pub(crate) key_type: String,
    pub(crate) comment: String,
}

/// Available SSH private key file found in `~/.ssh/`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct AvailableKeyFileDto {
    pub(crate) name: String,
    pub(crate) path: String,
}

/// Snapshot of SSH Agent runtime status and keys.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SshAgentInfoDto {
    pub(crate) running: bool,
    pub(crate) socket_path: Option<String>,
    pub(crate) loaded_keys: Vec<AgentKeyDto>,
    pub(crate) available_keys: Vec<AvailableKeyFileDto>,
    pub(crate) error: Option<String>,
}

/// One keybinding row with default and effective accelerator.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct KeybindingItemDto {
    pub(crate) action: String,
    pub(crate) label: String,
    pub(crate) default_accel: String,
    pub(crate) current_accel: String,
    pub(crate) is_overridden: bool,
}

/// Grouped keybinding category for the Shortcuts accordion.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct KeybindingGroupDto {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) subtitle: String,
    pub(crate) items: Vec<KeybindingItemDto>,
}

/// Outcome of creating a ZIP settings backup.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BackupArchiveResultDto {
    pub(crate) path: String,
    pub(crate) files_count: u32,
}

/// Result of restoring a backup archive.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct RestoreArchiveResultDto {
    pub(crate) files_count: u32,
    /// The archive with the files as they were before, unless there were none.
    pub(crate) previous_path: Option<String>,
    /// Commands that connections in the archive run by themselves and none here does. As long as
    /// there are some that the user has not allowed, nothing is restored.
    pub(crate) waiting: Vec<ImportedCommands>,
}

/// How to get a program that is missing.
#[derive(Default)]
struct HowToInstall {
    hint: Option<String>,
    commands: Vec<String>,
    page: Option<&'static str>,
}

/// On Windows, where the packages of the other systems do not exist.
fn install_on_windows(id: &str) -> HowToInstall {
    let (hint, command) = match id {
        "ssh" | "sftp" => (
            Some(
                "Run this in PowerShell as administrator, or add \"OpenSSH Client\" under \"Optional features\" in the Windows settings",
            ),
            "Add-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0",
        ),
        "telnet" => (
            Some(
                "Run this in PowerShell as administrator, or tick \"Telnet Client\" under \"Turn Windows features on or off\"",
            ),
            "dism /online /Enable-Feature /FeatureName:TelnetClient",
        ),
        "spice" => (None, "winget install -e --id RedHat.VirtViewer"),
        "kubectl" => (None, "winget install -e --id Kubernetes.kubectl"),
        _ => return HowToInstall::default(),
    };
    HowToInstall {
        hint: hint.map(str::to_string),
        commands: vec![command.to_string()],
        page: None,
    }
}

/// On Linux and macOS, with the package manager of `host`. `hint` is for what it does not have.
fn install_with_packages(id: &str, host: HostInfo, hint: Option<String>) -> HowToInstall {
    let on_mac = host.os == HostOs::MacOs;
    if on_mac && id == "spice" {
        return HowToInstall {
            hint: Some("Download RemoteViewer and put it in Applications".to_string()),
            commands: Vec::new(),
            page: Some("https://www.spice-space.org/osx-client.html"),
        };
    }
    // Without Homebrew the command is still the way, after installing that.
    let no_brew = on_mac && host.package_manager.is_none();
    let host = HostInfo {
        package_manager: if no_brew {
            Some(PackageManager::Brew)
        } else {
            host.package_manager
        },
        ..host
    };
    let commands: Vec<String> = if on_mac && id == "vnc" {
        vec!["brew install tiger-vnc".to_string()]
    } else {
        let component = match id {
            "rdp" => "freerdp",
            "vnc" => "vnc-viewer",
            "sftp" => "ssh",
            id => id,
        };
        install_plan(component, &host).map_or_else(Vec::new, |plan| {
            let commands = plan.commands.iter();
            commands.map(|c| c.command.to_string()).collect()
        })
    };
    if commands.is_empty() {
        return HowToInstall {
            hint,
            ..HowToInstall::default()
        };
    }
    HowToInstall {
        hint: no_brew.then(|| "Install Homebrew first, then run this in a terminal".to_string()),
        commands,
        page: no_brew.then_some("https://brew.sh"),
    }
}

fn info_to_dto(id: &str, label: &str, info: ClientInfo) -> DetectedToolDto {
    let how = if info.installed {
        HowToInstall::default()
    } else if cfg!(windows) {
        install_on_windows(id)
    } else {
        install_with_packages(id, HostInfo::detect(), info.install_hint)
    };
    DetectedToolDto {
        id: id.to_string(),
        label: label.to_string(),
        installed: info.installed,
        path: info.path.map(|p| p.display().to_string()),
        version: info.version,
        source: "System".to_string(),
        install_hint: how.hint,
        install_commands: how.commands,
        install_page: how.page.map(str::to_string),
    }
}

fn detect_sftp_binary() -> ClientInfo {
    rustconn_core::which::find_in_path("sftp").map_or_else(
        || ClientInfo::not_installed("SFTP Client", "Install OpenSSH client (`sftp`)"),
        |path| ClientInfo::installed("OpenSSH SFTP", path, Some("OpenSSH".to_string())),
    )
}

/// Detects installed protocol clients, `kubectl`, and OpenH264.
pub(crate) fn detect_clients_and_tools() -> ClientsToolsDto {
    let mut core_clients = vec![
        info_to_dto("ssh", "SSH Client", detect_ssh_client()),
        info_to_dto("rdp", "RDP Client", detect_rdp_client()),
        info_to_dto("vnc", "VNC Client", detect_vnc_client()),
        info_to_dto("spice", "SPICE Client", detect_spice_client()),
        info_to_dto("waypipe", "Waypipe", detect_waypipe()),
        info_to_dto("telnet", "Telnet Client", detect_telnet_client()),
        info_to_dto("sftp", "SFTP Client", detect_sftp_binary()),
        info_to_dto("mosh", "MOSH Client", detect_mosh()),
    ];

    if cfg!(windows) {
        // Nook opens these desktops itself, and the others have no program for Windows.
        core_clients.retain(|c| !["rdp", "vnc", "waypipe", "mosh"].contains(&c.id.as_str()));
    } else if cfg!(target_os = "macos") {
        // It is for Wayland, which macOS does not have.
        core_clients.retain(|c| c.id != "waypipe");
    }

    let container_clients = vec![info_to_dto("kubectl", "kubectl", detect_kubectl())];
    let openh264_available = openh264_download::cached_openh264_path().is_some()
        || Path::new("/opt/homebrew/lib/libopenh264.dylib").exists()
        || Path::new("/usr/local/lib/libopenh264.dylib").exists()
        || Path::new("/usr/lib/libopenh264.so").exists()
        || Path::new("/usr/lib64/libopenh264.so").exists();

    ClientsToolsDto {
        core_clients,
        container_clients,
        openh264_available,
    }
}

/// The agent of the settings, or the one of the environment.
pub(crate) fn ssh_agent() -> SshAgentManager {
    let custom_socket = ConfigManager::new()
        .ok()
        .and_then(|cm| cm.load_settings().ok())
        .and_then(|s| s.ssh_agent_socket)
        .filter(|s| !s.trim().is_empty());
    custom_socket.map_or_else(SshAgentManager::from_env, |sock| {
        SshAgentManager::new(Some(sock))
    })
}

/// Queries the active SSH agent status, loaded keys, and available `~/.ssh/` key files.
pub(crate) fn get_ssh_agent_info() -> SshAgentInfoDto {
    let manager = ssh_agent();

    let available_keys = SshAgentManager::list_key_files()
        .unwrap_or_default()
        .into_iter()
        .map(|p| AvailableKeyFileDto {
            name: p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().to_string(),
            ),
            path: p.display().to_string(),
        })
        .collect();

    match manager.get_status_timeout(Duration::from_secs(2)) {
        Ok(status) => SshAgentInfoDto {
            running: status.running,
            socket_path: status.socket_path,
            loaded_keys: status
                .keys
                .into_iter()
                .map(|k| AgentKeyDto {
                    fingerprint: k.fingerprint,
                    bits: k.bits,
                    key_type: k.key_type,
                    comment: k.comment,
                })
                .collect(),
            available_keys,
            error: None,
        },
        Err(err) => SshAgentInfoDto {
            running: false,
            socket_path: manager.socket_path().map(str::to_string),
            loaded_keys: Vec::new(),
            available_keys,
            error: Some(err.to_string()),
        },
    }
}

/// Starts `ssh-agent` and returns the refreshed agent status.
pub(crate) fn start_ssh_agent() -> Result<SshAgentInfoDto, String> {
    /// What an administrator runs in PowerShell.
    const TURN_ON: &str = "Set-Service ssh-agent -StartupType Automatic; Start-Service ssh-agent";
    let _socket = SshAgentManager::start_agent().map_err(|e| match e {
        AgentError::ServiceDisabled => format!("The ssh-agent service of Windows is turned off. Run this in PowerShell as administrator, then try again: {TURN_ON}"),
        e => format!("Failed to start SSH agent: {e}"),
    })?;
    Ok(get_ssh_agent_info())
}

/// Adds a key file to the running SSH agent (unencrypted keys or keys unlocked via agent).
pub(crate) fn add_ssh_agent_key(path: &str) -> Result<SshAgentInfoDto, String> {
    let key_path = Path::new(path.trim());
    if !key_path.exists() {
        return Err(format!("Key file not found: {}", key_path.display()));
    }
    let manager = ssh_agent();
    let added = if cfg!(windows) {
        // Its agent cannot be asked for the keys that it has, nor keep one for a limited time.
        manager.add_key(key_path, None)
    } else {
        manager.add_own_key(key_path)
    };
    added.map_err(|e| format!("Failed to load key into agent: {e}"))?;
    Ok(get_ssh_agent_info())
}

/// Removes a key file from the running SSH agent.
pub(crate) fn remove_ssh_agent_key(path: &str) -> Result<SshAgentInfoDto, String> {
    let manager = ssh_agent();
    manager
        .remove_key(Path::new(path.trim()))
        .map_err(|e| format!("Failed to remove key from agent: {e}"))?;
    Ok(get_ssh_agent_info())
}

/// The shortcuts of the app; the frontend reads the same file.
const KEYBINDINGS_JSON: &str = include_str!("../../src/lib/keybindings.json");

#[derive(Deserialize)]
struct KeybindingGroupDef {
    id: String,
    label: String,
    subtitle: String,
    items: Vec<KeybindingItemDef>,
}

#[derive(Deserialize)]
struct KeybindingItemDef {
    action: String,
    label: String,
    /// Accelerators separated by `|`; empty when the action has none by default.
    accels: String,
}

/// Returns all keybinding groups merged with persisted overrides from `config.toml`.
pub(crate) fn list_keybindings() -> Result<Vec<KeybindingGroupDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    Ok(list_keybindings_with_cm(&cm))
}

pub(crate) fn list_keybindings_with_cm(cm: &ConfigManager) -> Vec<KeybindingGroupDto> {
    let settings = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());
    let defs: Vec<KeybindingGroupDef> = serde_json::from_str(KEYBINDINGS_JSON)
        .inspect_err(|err| tracing::error!(%err, "The built-in shortcuts are not valid"))
        .unwrap_or_default();

    defs.into_iter()
        .map(|group| KeybindingGroupDto {
            id: group.id,
            label: group.label,
            subtitle: group.subtitle,
            items: group
                .items
                .into_iter()
                .map(|item| {
                    let custom = settings.keybindings.overrides.get(&item.action);
                    KeybindingItemDto {
                        current_accel: custom.unwrap_or(&item.accels).clone(),
                        is_overridden: custom.is_some(),
                        action: item.action,
                        label: item.label,
                        default_accel: item.accels,
                    }
                })
                .collect(),
        })
        .collect()
}

/// Updates or resets one keybinding override in `config.toml`.
pub(crate) fn set_keybinding_override(
    action: &str,
    accel: Option<String>,
) -> Result<Vec<KeybindingGroupDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    set_keybinding_override_with_cm(&cm, action, accel)
}

pub(crate) fn set_keybinding_override_with_cm(
    cm: &ConfigManager,
    action: &str,
    accel: Option<String>,
) -> Result<Vec<KeybindingGroupDto>, String> {
    let _lock = config_write_lock();
    let mut settings = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?;

    if let Some(value) = accel
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        settings
            .keybindings
            .overrides
            .insert(action.to_string(), value);
    } else {
        settings.keybindings.reset(action);
    }

    cm.save_settings(&settings)
        .map_err(|e| format!("Failed to save keybindings: {e}"))?;
    Ok(list_keybindings_with_cm(cm))
}

/// Resets all keybinding overrides back to defaults.
pub(crate) fn reset_all_keybindings() -> Result<Vec<KeybindingGroupDto>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    reset_all_keybindings_with_cm(&cm)
}

pub(crate) fn reset_all_keybindings_with_cm(
    cm: &ConfigManager,
) -> Result<Vec<KeybindingGroupDto>, String> {
    let _lock = config_write_lock();
    let mut settings = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?;
    settings.keybindings.reset_all();
    cm.save_settings(&settings)
        .map_err(|e| format!("Failed to save keybindings: {e}"))?;
    Ok(list_keybindings_with_cm(cm))
}

/// Clears per-connection monitoring enabled overrides so every connection follows the global switch.
pub(crate) fn reset_monitoring_overrides() -> Result<usize, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    reset_monitoring_overrides_with_cm(&cm)
}

pub(crate) fn reset_monitoring_overrides_with_cm(cm: &ConfigManager) -> Result<usize, String> {
    let _lock = config_write_lock();
    let mut conns = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let mut count = 0usize;
    for conn in &mut conns {
        if conn.reset_monitoring_override() {
            count += 1;
        }
    }
    if count > 0 {
        cm.save_connections(&conns)
            .map_err(|e| format!("Failed to save connections: {e}"))?;
    }
    Ok(count)
}

/// Creates a ZIP archive of all RustConn/Nook configuration files.
pub(crate) fn backup_settings_archive(
    title: &str,
) -> Result<Option<BackupArchiveResultDto>, String> {
    let name = format!(
        "nook-settings-backup-{}.zip",
        Local::now().format("%Y%m%d-%H%M%S")
    );
    let Some(path) = pick_save_path(title, &name)? else {
        return Ok(None);
    };
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    backup_settings_archive_with_cm(&cm, Path::new(&path)).map(Some)
}

pub(crate) fn backup_settings_archive_with_cm(
    cm: &ConfigManager,
    dest: &Path,
) -> Result<BackupArchiveResultDto, String> {
    if let Some(parent) = dest.parent()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create destination directory: {e}"))?;
    }

    let files_count = cm
        .backup_to_archive(dest)
        .map_err(|e| format!("Backup failed: {e}"))?;

    Ok(BackupArchiveResultDto {
        path: dest.display().to_string(),
        files_count,
    })
}

/// Restores configuration files from a ZIP backup archive.
pub(crate) fn restore_settings_archive(
    src_path: &str,
    allowed: &[ImportedCommands],
) -> Result<RestoreArchiveResultDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    restore_settings_archive_with_cm(&cm, src_path, allowed)
}

const WORKSPACES_FILE: &str = "workspaces.json";

/// Loads persisted workspaces JSON from `workspaces.json` in the config directory.
/// Returns `None` if the file has not been created yet.
pub(crate) fn load_workspaces_json() -> Result<Option<String>, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    load_workspaces_json_with_cm(&cm)
}

pub(crate) fn load_workspaces_json_with_cm(cm: &ConfigManager) -> Result<Option<String>, String> {
    let path = cm.config_dir().join(WORKSPACES_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    serde_json::from_str::<Vec<serde_json::Value>>(&content).map_err(|e| {
        format!(
            "{} is damaged and was left unchanged. Repair or remove it, then restart ({e})",
            path.display()
        )
    })?;
    Ok(Some(content))
}

/// Atomically persists workspaces JSON to `workspaces.json` in the config directory
/// so it survives webview storage resets and is included in Backup & Restore archives.
pub(crate) fn save_workspaces_json(json: &str) -> Result<(), String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    save_workspaces_json_with_cm(&cm, json)
}

pub(crate) fn save_workspaces_json_with_cm(cm: &ConfigManager, json: &str) -> Result<(), String> {
    let dir = cm.config_dir();
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create config dir {}: {e}", dir.display()))?;
    let target = dir.join(WORKSPACES_FILE);
    // Fails on a damaged file: replacing it would lose every workspace it still holds.
    if load_workspaces_json_with_cm(cm)?.is_some() {
        let previous = dir.join(format!("{WORKSPACES_FILE}.prev"));
        std::fs::copy(&target, &previous)
            .map_err(|e| format!("Failed to write {}: {e}", previous.display()))?;
    }
    let tmp = dir.join(format!("{WORKSPACES_FILE}.tmp"));
    std::fs::write(&tmp, json.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &target)
        .map_err(|e| format!("Failed to commit {}: {e}", target.display()))?;
    Ok(())
}

/// What `groups` and `connections` run by themselves, by name.
pub(crate) fn commands_by_name(
    groups: &[ConnectionGroup],
    connections: &[Connection],
) -> Vec<ImportedCommands> {
    let groups = groups.iter().map(|g| (&g.name, commands_of(g)));
    let connections = connections.iter().map(|c| (&c.name, commands_of(c)));
    groups
        .chain(connections)
        .filter(|(_, commands)| !commands.is_empty())
        .map(|(name, commands)| ImportedCommands {
            name: name.clone(),
            commands,
        })
        .collect()
}

/// The name and the server of every vault that has one, by its kind and the id of its profile.
fn vault_servers(
    settings: &SecretSettings,
) -> BTreeMap<(Option<Uuid>, &'static str), (String, String)> {
    let main = (None, None, settings);
    let profiles = settings.backend_profiles.iter();
    let profiles = profiles.map(|p| (Some(p.id), Some(&p.name), &p.settings));
    let servers = std::iter::once(main)
        .chain(profiles)
        .flat_map(|(id, name, vault)| {
            [
                ("Bitwarden", &vault.bitwarden_server_url),
                ("Passbolt", &vault.passbolt_server_url),
            ]
            .into_iter()
            .filter_map(move |(kind, server)| {
                let server = server.as_deref()?.trim();
                let name = name.map_or(kind, String::as_str);
                (!server.is_empty()).then(|| ((id, kind), (name.to_string(), server.to_string())))
            })
        });
    servers.collect()
}

/// What restoring `backup` would let run, or where it would send a saved password, that is not so
/// on this computer now.
fn brought_by(cm: &ConfigManager, backup: &BackupContents) -> Vec<ImportedCommands> {
    // Unreadable files here are a reason to restore, and then nothing is known.
    let own_groups = cm.load_groups().unwrap_or_default();
    let own_connections = cm.load_connections().unwrap_or_default();
    let own_settings = cm.load_settings().unwrap_or_default();
    // A file that is not in the archive stays.
    let groups = backup.groups.as_ref().unwrap_or(&own_groups);
    let connections = backup.connections.as_ref().unwrap_or(&own_connections);

    let one = |name: &str, when: &str, command: &str| ImportedCommands {
        name: name.to_string(),
        commands: vec![AutomaticCommand {
            when: when.to_string(),
            command: command.to_string(),
        }],
    };
    let mut found = Vec::new();
    let shell = |settings: &AppSettings| settings.terminal.local_shell_command.trim().to_string();
    if let Some(shell) = backup
        .settings
        .as_ref()
        .map(shell)
        .filter(|command| !command.is_empty() && *command != shell(&own_settings))
    {
        found.push(one("config.toml", "terminal", &shell));
    }
    let own_vaults = vault_servers(&own_settings.secrets);
    let settings = backup.settings.as_ref();
    let mut vaults = settings.map_or_else(SecretSettings::default, |s| s.secrets.clone());
    if let Some(named) = &backup.vaults {
        vaults.backend_profiles.clone_from(named);
    }
    for (vault, (name, server)) in vault_servers(&vaults) {
        // It gets what unlocks the vault.
        match own_vaults.get(&vault) {
            Some((_, own)) if *own == server => {}
            Some((_, own)) => found.push(one(&name, "vault", &format!("{own}\n→ {server}"))),
            None => found.push(one(&name, "vault", &server)),
        }
    }
    // They are run by their name, so another content would go unnoticed.
    let dir = cm.config_dir().join("scripts");
    for (name, content) in &backup.scripts {
        if std::fs::read(dir.join(name)).ok().as_ref() != Some(content) {
            found.push(one(name, "script", &String::from_utf8_lossy(content)));
        }
    }
    // The folders make a new word for the prompt of `sudo` at each refresh.
    let comparable = |item: &ImportedCommands| {
        let mut item = item.clone();
        for command in &mut item.commands {
            command.command = without_sudo_word(&command.command).into_owned();
        }
        item
    };
    let known = commands_by_name(&own_groups, &own_connections);
    let known: Vec<_> = known.iter().map(comparable).collect();
    let mut commands = commands_by_name(groups, connections);
    commands.retain(|item| !known.contains(&comparable(item)));
    found.append(&mut commands);
    let passwords = passwords_moved_by(
        (connections, groups),
        (&own_connections, &own_groups),
        &own_settings,
    );
    for (name, asked) in passwords {
        found.push(ImportedCommands {
            name,
            commands: vec![asked],
        });
    }
    found
}

pub(crate) fn restore_settings_archive_with_cm(
    cm: &ConfigManager,
    src_path: &str,
    allowed: &[ImportedCommands],
) -> Result<RestoreArchiveResultDto, String> {
    let src = Path::new(src_path.trim());
    if !src.is_file() {
        return Err(format!("Backup archive not found: {}", src.display()));
    }
    let _lock = config_write_lock();
    let failed = |e: ConfigError| format!("Nothing was restored: {e}");
    let backup = ConfigManager::read_backup(src).map_err(failed)?;
    let mut waiting = brought_by(cm, &backup);
    waiting.retain(|item| !allowed.contains(item));
    if !waiting.is_empty() {
        return Ok(RestoreArchiveResultDto {
            files_count: 0,
            previous_path: None,
            waiting,
        });
    }
    let restored = cm.restore_from_archive(src).map_err(failed)?;
    Ok(RestoreArchiveResultDto {
        files_count: restored.files,
        previous_path: restored.previous.map(|p| p.display().to_string()),
        waiting: Vec::new(),
    })
}

/// Resets the preferences in `config.toml` to factory defaults.
///
/// Data that only happens to be stored with them is kept: the vault backends, without which saved
/// passwords are not found, global variables, smart folders and tunnels.
pub(crate) fn reset_all_settings() -> Result<SettingsDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    reset_all_settings_with_cm(&cm)
}

pub(crate) fn reset_all_settings_with_cm(cm: &ConfigManager) -> Result<SettingsDto, String> {
    let _lock = config_write_lock();
    let current = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?;
    let reset = AppSettings {
        secrets: current.secrets,
        global_variables: current.global_variables,
        smart_folders: current.smart_folders,
        standalone_tunnels: current.standalone_tunnels,
        ..AppSettings::default()
    };
    cm.save_settings(&reset)
        .map_err(|e| format!("Failed to reset settings: {e}"))?;
    Ok(load_settings_with_cm(cm))
}

/// Lists all terminal theme names from `rustconn-core` (including `"Follow System"`).
/// Lists built-in and custom terminal theme names.
pub(crate) fn list_terminal_themes() -> Vec<String> {
    TerminalTheme::theme_names()
}

/// Resolved xterm.js-compatible terminal color palette.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TerminalThemePaletteDto {
    pub(crate) name: String,
    pub(crate) background: String,
    pub(crate) foreground: String,
    pub(crate) cursor: String,
    pub(crate) black: String,
    pub(crate) red: String,
    pub(crate) green: String,
    pub(crate) yellow: String,
    pub(crate) blue: String,
    pub(crate) magenta: String,
    pub(crate) cyan: String,
    pub(crate) white: String,
    pub(crate) bright_black: String,
    pub(crate) bright_red: String,
    pub(crate) bright_green: String,
    pub(crate) bright_yellow: String,
    pub(crate) bright_blue: String,
    pub(crate) bright_magenta: String,
    pub(crate) bright_cyan: String,
    pub(crate) bright_white: String,
}

/// Resolves a terminal theme name (including `"Follow System"`) into hex colors.
pub(crate) fn resolve_terminal_theme(name: &str, system_dark: bool) -> TerminalThemePaletteDto {
    let theme = TerminalTheme::resolve(name, system_dark);
    TerminalThemePaletteDto {
        name: theme.name,
        background: theme.background.to_hex(),
        foreground: theme.foreground.to_hex(),
        cursor: theme.cursor.to_hex(),
        black: theme.palette[0].to_hex(),
        red: theme.palette[1].to_hex(),
        green: theme.palette[2].to_hex(),
        yellow: theme.palette[3].to_hex(),
        blue: theme.palette[4].to_hex(),
        magenta: theme.palette[5].to_hex(),
        cyan: theme.palette[6].to_hex(),
        white: theme.palette[7].to_hex(),
        bright_black: theme.palette[8].to_hex(),
        bright_red: theme.palette[9].to_hex(),
        bright_green: theme.palette[10].to_hex(),
        bright_yellow: theme.palette[11].to_hex(),
        bright_blue: theme.palette[12].to_hex(),
        bright_magenta: theme.palette[13].to_hex(),
        bright_cyan: theme.palette[14].to_hex(),
        bright_white: theme.palette[15].to_hex(),
    }
}

/// Result of a TCP reachability check ("Check if Online").
#[derive(Debug, Clone, Serialize)]
pub(crate) struct HostOnlineCheckDto {
    pub(crate) online: bool,
    pub(crate) latency_ms: u64,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) message: String,
}

/// Sends the Wake-on-LAN packet that turns on the computer of a connection.
pub(crate) fn wake_connection(cm: &ConfigManager, connection_id: &str) -> Result<(), String> {
    let id =
        uuid::Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let conn = connections
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
    let wol = conn
        .wol_config
        .as_ref()
        .ok_or("Enter the MAC address of the computer in the connection first")?;
    // Sent more than once: nothing says whether it arrived.
    rustconn_core::wol::send_wol_with_retry(wol, 3, 200)
        .map_err(|e| format!("Could not send the wake-up packet: {e}"))
}

/// Probes whether a saved connection's host:port accepts TCP connections.
pub(crate) async fn check_connection_online(
    connection_id: &str,
) -> Result<HostOnlineCheckDto, String> {
    let target_uuid =
        uuid::Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    let connections = cm.load_connections().unwrap_or_default();
    let settings = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());
    let conn = connections
        .iter()
        .find(|c| c.id == target_uuid)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    let groups = cm.load_groups().unwrap_or_default();
    crate::port_knock::knock_on_the_way(conn, &groups, None).await;

    let (host, port) = crate::conn_detail::server_address(&conn.host, conn.port);
    let timeout_secs = u64::from(settings.connection.port_check_timeout_secs.clamp(1, 30));

    let started = std::time::Instant::now();
    match rustconn_core::host_check::check_host_online(&host, port, timeout_secs).await {
        Ok(true) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            Ok(HostOnlineCheckDto {
                online: true,
                latency_ms,
                host: host.clone(),
                port,
                message: format!("{host}:{port} is online ({latency_ms} ms)"),
            })
        }
        Ok(false) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            Ok(HostOnlineCheckDto {
                online: false,
                latency_ms,
                host: host.clone(),
                port,
                message: format!("{host}:{port} is offline or unreachable"),
            })
        }
        Err(err) => {
            let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
            Ok(HostOnlineCheckDto {
                online: false,
                latency_ms,
                host,
                port,
                message: err.to_string(),
            })
        }
    }
}

/// One log file found for a connection.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionLogFileDto {
    pub(crate) filename: String,
    pub(crate) path: String,
    pub(crate) size_bytes: u64,
    pub(crate) tail: String,
}

/// Snapshot of session logs for a saved connection.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionLogsDto {
    pub(crate) logging_enabled: bool,
    pub(crate) log_dir: String,
    pub(crate) files: Vec<SessionLogFileDto>,
}

/// The files that `pattern` names, with a date in place of [`LOG_DATE`] in the file name, and
/// their further parts.
fn session_logs_of(pattern: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (pattern.parent(), pattern.file_name()) else {
        return Vec::new();
    };
    let name = name.to_string_lossy();
    let is_match = |file: &Path| {
        let first_part = crate::pty::first_log_part(file);
        let Some(file) = first_part.file_name().and_then(|f| f.to_str()) else {
            return false;
        };
        let Some((prefix, suffix)) = name.split_once(LOG_DATE) else {
            return file == name;
        };
        file.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .and_then(|date| date.get(..10))
            .is_some_and(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok())
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_match(path) && path.is_file())
        .collect()
}

/// Reads recent session log files matching a connection from RustConn's log directory.
pub(crate) fn read_connection_session_logs(connection_id: &str) -> Result<SessionLogsDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    read_connection_session_logs_with_cm(&cm, connection_id)
}

/// The size of a log and its last lines. A log can be huge: only its end is read.
fn last_lines(path: &Path) -> std::io::Result<(u64, String)> {
    const LINES: usize = 120;
    const MOST: u64 = 256 * 1024;

    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let skipped = size.saturating_sub(MOST);
    file.seek(SeekFrom::Start(skipped))?;
    let mut bytes = Vec::new();
    file.take(MOST).read_to_end(&mut bytes)?;
    // What a terminal shows is not always valid text.
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    // Of the first line, the beginning may be missing.
    if skipped > 0 && lines.len() > 1 {
        lines.remove(0);
    }
    Ok((size, lines[lines.len().saturating_sub(LINES)..].join("\n")))
}

pub(crate) fn read_connection_session_logs_with_cm(
    cm: &ConfigManager,
    connection_id: &str,
) -> Result<SessionLogsDto, String> {
    let target_uuid =
        uuid::Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let connections = cm.load_connections().unwrap_or_default();
    let mut settings = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());
    crate::policy::current().apply(&mut settings);
    let conn = connections
        .iter()
        .find(|c| c.id == target_uuid)
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

    let log_dir = session_log_dir(cm, &settings);
    let mut matched = session_logs_of(&session_log_path(&log_dir, None, &conn.name, LOG_DATE));
    if let Some(log) = &conn.log_config {
        let own = Some(log.path_template.as_str());
        matched.extend(session_logs_of(&session_log_path(
            &log_dir, own, &conn.name, LOG_DATE,
        )));
    }
    // The logs of older versions.
    if let Some(home) = dirs::home_dir() {
        let earlier = home.join(".local/share/rustconn/logs");
        matched.extend(session_logs_of(&session_log_path(
            &earlier, None, &conn.name, LOG_DATE,
        )));
    }
    matched.sort_by(|a, b| a.file_name().cmp(&b.file_name()).then_with(|| a.cmp(b)));
    matched.dedup();
    matched.reverse();
    matched.truncate(15);

    let mut files = Vec::new();
    for path in matched {
        let (size_bytes, tail) = last_lines(&path).unwrap_or_default();
        let filename = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().to_string(),
        );
        files.push(SessionLogFileDto {
            filename,
            path: path.display().to_string(),
            size_bytes,
            tail,
        });
    }

    Ok(SessionLogsDto {
        logging_enabled: settings.logging.enabled,
        log_dir: log_dir.display().to_string(),
        files,
    })
}

// ---------------------------------------------------------------------------
// GitHub Release Update Checker
// ---------------------------------------------------------------------------

const GITHUB_RELEASES_API_URL: &str =
    "https://api.github.com/repos/giuliolibrando/nook/releases?per_page=10";
const GITHUB_RELEASES_FALLBACK_URL: &str = "https://github.com/giuliolibrando/nook/releases";

/// Result of checking GitHub Releases for a newer version of Nook.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct UpdateCheckDto {
    pub(crate) current_version: String,
    pub(crate) latest_version: String,
    pub(crate) update_available: bool,
    pub(crate) release_url: String,
    pub(crate) release_name: Option<String>,
    /// What the release page says about the version in use, once it is published.
    pub(crate) current_notes: Option<String>,
}

#[derive(Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    html_url: Option<String>,
    name: Option<String>,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Picks the highest published version of a channel. Only the beta channel has pre-releases.
fn latest_release(
    releases: &[GithubReleaseResponse],
    include_prereleases: bool,
) -> Option<&GithubReleaseResponse> {
    releases
        .iter()
        .filter(|r| !r.draft && !r.tag_name.trim().is_empty())
        .filter(|r| include_prereleases || !(r.prerelease || parse_version_parts(&r.tag_name).1))
        .reduce(|best, r| {
            if is_newer_version(&best.tag_name, &r.tag_name) {
                r
            } else {
                best
            }
        })
}

fn parse_version_parts(raw: &str) -> (Vec<u64>, bool) {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let (core, has_prerelease) = match trimmed.split_once(['-', '+']) {
        Some((base, suffix)) => (base, trimmed.contains('-') && !suffix.is_empty()),
        None => (trimmed, false),
    };
    let nums = core
        .split('.')
        .map(|seg| seg.trim().parse::<u64>().unwrap_or(0))
        .collect();
    (nums, has_prerelease)
}

/// Returns `true` when `candidate` represents a strictly newer version than `current`.
#[must_use]
pub(crate) fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (cur_nums, cur_pre) = parse_version_parts(current);
    let (cand_nums, cand_pre) = parse_version_parts(candidate);
    let max_len = cur_nums.len().max(cand_nums.len());
    for idx in 0..max_len {
        let a = cur_nums.get(idx).copied().unwrap_or(0);
        let b = cand_nums.get(idx).copied().unwrap_or(0);
        if b > a {
            return true;
        }
        if b < a {
            return false;
        }
    }
    // Same numeric tuple: stable release is newer than a pre-release.
    cur_pre && !cand_pre
}

/// Queries GitHub Releases for the highest published version of Nook.
pub(crate) async fn check_for_updates(include_prereleases: bool) -> Result<UpdateCheckDto, String> {
    if !crate::policy::current().allows_update_check() {
        return Err("Your organization does not allow Nook to look for updates".to_string());
    }
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent(format!("nook/{current}"))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

    let resp = client
        .get(GITHUB_RELEASES_API_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| {
            format!(
                "Could not reach GitHub Releases: {}",
                describe_request_error(&e)
            )
        })?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API returned HTTP {}", resp.status()));
    }

    let body = resp.text().await.map_err(|e| {
        format!(
            "Failed to read GitHub response: {}",
            describe_request_error(&e)
        )
    })?;
    let releases: Vec<GithubReleaseResponse> =
        serde_json::from_str(&body).map_err(|e| format!("Invalid GitHub releases payload: {e}"))?;

    let current_notes = releases
        .iter()
        .find(|r| r.tag_name.trim().trim_start_matches(['v', 'V']) == current)
        .and_then(|r| r.body.clone())
        .filter(|notes| !notes.trim().is_empty());

    let Some(parsed) = latest_release(&releases, include_prereleases) else {
        return Ok(UpdateCheckDto {
            current_version: current.clone(),
            latest_version: current,
            update_available: false,
            release_url: GITHUB_RELEASES_FALLBACK_URL.to_string(),
            release_name: None,
            current_notes,
        });
    };

    let latest = parsed
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let update_available = is_newer_version(&current, &parsed.tag_name);
    let release_url = parsed
        .html_url
        .clone()
        .filter(|u| u.starts_with("https://github.com/"))
        .unwrap_or_else(|| GITHUB_RELEASES_FALLBACK_URL.to_string());

    Ok(UpdateCheckDto {
        current_version: current,
        latest_version: latest,
        update_available,
        release_url,
        release_name: parsed.name.clone().filter(|s| !s.trim().is_empty()),
        current_notes,
    })
}

#[cfg(test)]
mod update_version_tests {
    use super::{GithubReleaseResponse, is_newer_version, latest_release};

    #[test]
    fn a_missing_program_comes_with_the_command_of_this_system() {
        use super::{HostInfo, HostOs, PackageManager, install_on_windows, install_with_packages};
        use rustconn_core::protocol::{HostArch, SandboxKind};

        let host = |os, package_manager| HostInfo {
            os,
            package_manager,
            sandbox: SandboxKind::None,
            rhel_family: false,
            arch: HostArch::X86_64,
        };
        let ubuntu = host(HostOs::Linux, Some(PackageManager::Apt));
        for (id, command) in [
            ("sftp", "sudo apt install openssh-client"),
            ("vnc", "sudo apt install tigervnc-viewer"),
            ("spice", "sudo apt install virt-viewer"),
        ] {
            let how = install_with_packages(id, ubuntu, Some("Install it".into()));
            assert_eq!(how.commands, [command]);
            assert_eq!(how.hint, None);
        }

        let mac = host(HostOs::MacOs, Some(PackageManager::Brew));
        let how = install_with_packages("mosh", mac, None);
        assert_eq!(how.commands, ["brew install mosh"]);
        assert!(how.page.is_none());
        let bare_mac = host(HostOs::MacOs, None);
        let how = install_with_packages("mosh", bare_mac, None);
        assert_eq!(how.commands, ["brew install mosh"]);
        assert_eq!(how.page, Some("https://brew.sh"));
        let how = install_with_packages("spice", mac, None);
        assert!(how.commands.is_empty() && how.page.is_some());

        // An unknown distribution still has the advice in words.
        let how = install_with_packages("mosh", host(HostOs::Linux, None), Some("Words".into()));
        assert!(how.commands.is_empty());
        assert_eq!(how.hint.as_deref(), Some("Words"));
        for id in ["ssh", "sftp", "telnet", "spice", "kubectl"] {
            assert_eq!(install_on_windows(id).commands.len(), 1, "{id}");
        }
    }

    #[test]
    fn only_the_beta_channel_offers_pre_releases() {
        let releases: Vec<GithubReleaseResponse> = serde_json::from_str(
            r#"[{"tag_name":"v0.5.0","prerelease":true},{"tag_name":"v0.4.1-rc.1"},
                {"tag_name":"v0.4.0"},{"tag_name":"v0.9.0","draft":true}]"#,
        )
        .expect("releases");
        let latest = |beta| latest_release(&releases, beta).map(|r| r.tag_name.as_str());
        assert_eq!(latest(false), Some("v0.4.0"));
        assert_eq!(latest(true), Some("v0.5.0"));
    }

    #[test]
    fn compares_semver_and_leading_zero_tags() {
        assert!(is_newer_version("0.1.3", "v0.1.4"));
        assert!(is_newer_version("0.1.3", "0.2.0"));
        assert!(is_newer_version("0.1.02", "v0.1.3"));
        assert!(!is_newer_version("0.1.3", "v0.1.3"));
        assert!(!is_newer_version("0.1.4", "v0.1.3"));
        assert!(is_newer_version("0.2.0-rc.1", "v0.2.0"));
        assert!(!is_newer_version("0.2.0", "v0.2.0-rc.1"));
    }

    #[test]
    fn workspaces_json_persists_and_survives_backup_restore() {
        use super::{
            backup_settings_archive_with_cm, load_workspaces_json_with_cm,
            restore_settings_archive_with_cm, save_workspaces_json_with_cm,
        };
        use rustconn_core::config::ConfigManager;
        use uuid::Uuid;

        let dir_a = std::env::temp_dir().join(format!("nook-ws-src-{}", Uuid::new_v4()));
        let dir_b = std::env::temp_dir().join(format!("nook-ws-dst-{}", Uuid::new_v4()));
        let archive = std::env::temp_dir().join(format!("nook-ws-bak-{}.zip", Uuid::new_v4()));
        std::fs::create_dir_all(&dir_a).expect("dir_a");
        std::fs::create_dir_all(&dir_b).expect("dir_b");

        let cm_a = ConfigManager::with_config_dir(dir_a.clone());
        let cm_b = ConfigManager::with_config_dir(dir_b.clone());

        assert_eq!(load_workspaces_json_with_cm(&cm_a).expect("empty"), None);
        let sample = r#"[{"id":"w1","name":"Cluster","layout":"dual_horizontal","connectionIds":["c1","c2"]}]"#;
        save_workspaces_json_with_cm(&cm_a, sample).expect("save");
        assert_eq!(
            load_workspaces_json_with_cm(&cm_a)
                .expect("load")
                .as_deref(),
            Some(sample)
        );

        let bak = backup_settings_archive_with_cm(&cm_a, &archive).expect("backup");
        assert!(bak.files_count >= 1);

        let restored = restore_settings_archive_with_cm(&cm_b, &archive.display().to_string(), &[])
            .expect("restore");
        assert!(restored.files_count >= 1);
        assert_eq!(
            load_workspaces_json_with_cm(&cm_b)
                .expect("restored")
                .as_deref(),
            Some(sample)
        );

        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
        let _ = std::fs::remove_file(&archive);
    }

    #[test]
    fn a_backup_does_not_decide_what_assistants_reach_here() {
        use super::{backup_settings_archive_with_cm, restore_settings_archive_with_cm};
        let set = |tmp: &crate::e2e_crud_tests::TempConfigDir, on: bool| {
            let mut settings = tmp.cm.load_settings().expect("load");
            settings.ui.ai_all_connections = on;
            settings.ui.compact_ui = on;
            tmp.cm.save_settings(&settings).expect("save");
        };
        for on in [true, false] {
            let from = crate::e2e_crud_tests::TempConfigDir::new("all-from");
            let to = crate::e2e_crud_tests::TempConfigDir::new("all-to");
            let archive = from.cm.config_dir().with_extension("zip");
            let path = archive.display().to_string();
            set(&from, on);
            set(&to, !on);
            backup_settings_archive_with_cm(&from.cm, std::path::Path::new(&path)).expect("backup");
            restore_settings_archive_with_cm(&to.cm, &path, &[]).expect("restore");
            let restored = to.cm.load_settings().expect("load").ui;
            assert_eq!(restored.compact_ui, on);
            assert_eq!(restored.ai_all_connections, !on);
            // It can be ended, or given, also before the restart.
            for wanted in [on, false] {
                to.cm.set_access_for_assistants(wanted).expect("set");
                let after = to.cm.load_settings().expect("load").ui;
                assert_eq!((after.ai_all_connections, after.compact_ui), (wanted, on));
            }
            let _ = std::fs::remove_file(&archive);
        }
    }

    #[test]
    fn only_the_end_of_a_long_log_is_read() {
        let tmp = crate::e2e_crud_tests::TempConfigDir::new("long-log");
        let path = tmp.cm.config_dir().join("long.log");
        let lines: Vec<String> = (0..60_000).map(|n| format!("line {n}")).collect();
        let text = lines.join("\n");
        std::fs::write(&path, &text).expect("write");
        let (size, tail) = super::last_lines(&path).expect("read");
        assert_eq!(size, text.len() as u64);
        assert_eq!(tail.lines().count(), 120);
        assert!(tail.starts_with("line 59880\n") && tail.ends_with("line 59999"));

        std::fs::write(&path, "one\ntwo").expect("write");
        assert_eq!(
            super::last_lines(&path).expect("read"),
            (7, "one\ntwo".into())
        );
        std::fs::write(&path, vec![b'x'; 300 * 1024]).expect("write");
        assert_eq!(super::last_lines(&path).expect("read").1.len(), 256 * 1024);
    }

    #[test]
    fn a_connection_shows_only_its_own_logs() {
        use rustconn_core::models::{Connection, ProtocolConfig, SshConfig};
        use rustconn_core::session::LogConfig;

        let tmp = crate::e2e_crud_tests::TempConfigDir::new("logs");
        let ssh = |name: &str, host: &str| {
            Connection::new(
                name.to_string(),
                host.to_string(),
                22,
                ProtocolConfig::Ssh(SshConfig::default()),
            )
        };
        let web = ssh("web", "192.0.2.1");
        let mut fixed = ssh("fixed", "192.0.2.3");
        fixed.log_config = Some(LogConfig::new("own/session.log"));
        let mut own = ssh("own", "192.0.2.2");
        own.log_config = Some(LogConfig::new("own/${connection_name}-${date}-log.txt"));
        tmp.cm
            .save_connections(&[web.clone(), own.clone(), fixed.clone()])
            .expect("save");

        let logs = crate::session_log_dir(&tmp.cm, &tmp.cm.load_settings().expect("settings"));
        std::fs::create_dir_all(logs.join("own")).expect("logs");
        for name in [
            "web_2026-01-02_10-00-00.log",
            "web_prod_2026-01-02_10-00-00.log",
            "web_2_2026-01-02_10-00-00.log",
            "my_web_2026-01-02_10-00-00.log",
            "192.0.2.10_2026-01-02_10-00-00.log",
            "own/own-2026-01-02_10-00-00-log.txt",
            "own/own-2026-01-02_10-00-00-log_part002.txt",
            "own/session.log",
            "own/session_part002.log",
        ] {
            std::fs::write(logs.join(name), "line").expect("log");
        }

        let shown = |id: uuid::Uuid| {
            super::read_connection_session_logs_with_cm(&tmp.cm, &id.to_string())
                .expect("read")
                .files
                .into_iter()
                .map(|f| f.filename)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(web.id), ["web_2026-01-02_10-00-00.log"]);
        assert_eq!(
            shown(own.id),
            [
                "own-2026-01-02_10-00-00-log_part002.txt",
                "own-2026-01-02_10-00-00-log.txt"
            ]
        );
        assert_eq!(shown(fixed.id), ["session_part002.log", "session.log"]);

        // A part of a log can begin in the middle of a character.
        std::fs::write(
            logs.join("web_2026-01-02_10-00-00.log"),
            b"\xa8 first\nsecond",
        )
        .expect("log");
        let read = super::read_connection_session_logs_with_cm(&tmp.cm, &web.id.to_string());
        assert!(
            read.expect("read").files[0]
                .tail
                .ends_with(" first\nsecond")
        );
    }

    #[test]
    fn a_home_relative_log_directory_is_expanded() {
        use rustconn_core::config::AppSettings;

        let tmp = crate::e2e_crud_tests::TempConfigDir::new("logs-home");
        let mut settings = AppSettings::default();
        settings.logging.log_directory = "~/example-logs".into();
        let home = dirs::home_dir().expect("home");
        assert_eq!(
            crate::session_log_dir(&tmp.cm, &settings),
            home.join("example-logs")
        );
    }

    #[test]
    fn a_reset_keeps_vaults_and_global_variables() {
        use rustconn_core::config::{AppSettings, SecretBackendProfile, SecretBackendType};
        use rustconn_core::variables::Variable;

        let tmp = crate::e2e_crud_tests::TempConfigDir::new("reset");
        let mut settings = AppSettings::default();
        settings.terminal.font_size += 5;
        settings.secrets.preferred_backend = SecretBackendType::KdbxFile;
        settings.secrets.kdbx_path = Some("/vaults/example.kdbx".into());
        settings.secrets.backend_profiles = vec![SecretBackendProfile::new(
            "Example".to_string(),
            SecretBackendType::KdbxFile,
            tmp.cm.config_dir(),
        )];
        settings.global_variables = vec![Variable::new("ENV", "test")];
        tmp.cm.save_settings(&settings).expect("save");

        super::reset_all_settings_with_cm(&tmp.cm).expect("reset");

        let after = tmp.cm.load_settings().expect("load");
        let default = AppSettings::default();
        assert_eq!(after.terminal.font_size, default.terminal.font_size);
        assert_eq!(after.secrets.preferred_backend, SecretBackendType::KdbxFile);
        assert_eq!(after.secrets.kdbx_path, settings.secrets.kdbx_path);
        assert_eq!(after.secrets.backend_profiles.len(), 1);
        assert_eq!(after.global_variables.len(), 1);
    }

    /// Runs every action that saves settings or workspaces and ignores what they return.
    async fn save_everything(cm: &rustconn_core::config::ConfigManager) {
        use crate::extras::{load_settings_with_cm, save_settings_with_cm};
        use crate::vault::{SaveVaultProfileInput, SaveVaultSettingsInput, VaultState};

        let vault = VaultState::new();
        let _ = save_settings_with_cm(cm, load_settings_with_cm(cm));
        let _ = super::reset_all_settings_with_cm(cm);
        let _ = super::set_keybinding_override_with_cm(cm, "win.x", Some("<Ctrl>x".to_string()));
        let _ = super::reset_all_keybindings_with_cm(cm);
        let _ = Box::pin(vault.save_settings_with_cm(
            cm,
            SaveVaultSettingsInput {
                preferred_backend: "bitwarden".to_string(),
                enable_fallback: true,
                kdbx_enabled: false,
                kdbx_path: None,
                bitwarden_server_url: None,
                pass_store_dir: None,
            },
        ))
        .await;
        let _ = Box::pin(vault.save_profile_with_cm(
            cm,
            SaveVaultProfileInput {
                id: None,
                name: "New".to_string(),
                backend_type: "portable_encrypted_file".to_string(),
                kdbx_path: None,
                bitwarden_server_url: None,
                pass_store_dir: None,
                portable_file_path: None,
            },
        ))
        .await;
        let _ = super::save_workspaces_json_with_cm(cm, "[]");
    }

    #[tokio::test]
    async fn a_damaged_settings_or_workspaces_file_is_never_overwritten() {
        use rustconn_core::config::{AppSettings, ConfigManager};

        for damaged in ["config.toml", "secret_backends.toml", "workspaces.json"] {
            let dir = std::env::temp_dir().join(format!("nook-damaged-{}", uuid::Uuid::new_v4()));
            let cm = ConfigManager::with_config_dir(dir.clone());
            cm.save_settings(&AppSettings::default()).expect("seed");
            // Twice: the first round creates the files, the second replaces them.
            save_everything(&cm).await;
            save_everything(&cm).await;
            for name in ["config.toml", "secret_backends.toml", "workspaces.json"] {
                assert!(dir.join(name).is_file(), "{name} not seeded");
                assert!(
                    dir.join(format!("{name}.prev")).is_file(),
                    "{name}: no copy kept"
                );
            }

            let path = dir.join(damaged);
            let mut broken = std::fs::read(&path).expect("read");
            broken.extend_from_slice(b"\nbroken = [\n");
            std::fs::write(&path, &broken).expect("damage");

            save_everything(&cm).await;
            assert_eq!(
                std::fs::read(&path).expect("read again"),
                broken,
                "{damaged} was rewritten"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
