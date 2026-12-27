//! What a dynamic folder lists: a Proxmox VE or Docker host, a private network or a script, as their wizards show and save
//! it, and the parts that every kind of dynamic folder with a login shares.

use std::path::PathBuf;

use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::dynamic_folder::descendant_group_ids;
use rustconn_core::models::{
    AutomationConfig, Connection, ConnectionGroup, Credentials, DockerSource, DynamicFolderConfig,
    MeshNetwork, MeshSource, PasswordSource, ProxmoxSource, SshAuthMethod,
};
use rustconn_core::proxmox;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config_write::config_write_lock;
use crate::conn_detail::{ConnectionDetailDto, connection_to_detail, session_settings};
use crate::inventory::{
    InventorySnapshot, LaunchCommand, environment_from, load_inventory_with_cm,
    resolve_ssh_target_launch, stored_environment,
};
use crate::vault::{VaultState, load_config};
use crate::vault_move::{self, Edited};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourceKind {
    Proxmox,
    Docker,
    Mesh,
    Script,
}

/// A Proxmox VE, Docker, private network or script folder as its wizard shows and saves it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "IPC DTO mirrors independent options of the wizards"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FolderDto {
    pub(crate) id: Option<String>,
    pub(crate) kind: SourceKind,
    pub(crate) name: String,
    pub(crate) icon: Option<String>,
    pub(crate) parent_id: Option<String>,
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) environment: Option<String>,
    pub(crate) timeout_secs: u64,
    // Proxmox VE and Docker
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    /// `key`, `password` or `agent`
    pub(crate) auth: String,
    pub(crate) key_path: Option<String>,
    pub(crate) jump_host_id: Option<String>,
    pub(crate) ssh_through_host: bool,
    pub(crate) serial_fallback: bool,
    /// Whether a Docker folder lists the containers that are not running.
    #[serde(default = "yes")]
    pub(crate) include_stopped: bool,
    // Private network
    #[serde(default = "first_network")]
    pub(crate) network: MeshNetwork,
    #[serde(default)]
    pub(crate) rdp_username: Option<String>,
    #[serde(default = "yes")]
    pub(crate) show_offline: bool,
    /// Logging, automation, variables and the like of the sessions in the guests.
    #[serde(default)]
    pub(crate) session: Option<Box<ConnectionDetailDto>>,
    // Script
    pub(crate) script: String,
    pub(crate) working_directory: Option<String>,
}

const fn yes() -> bool {
    true
}

const fn first_network() -> MeshNetwork {
    MeshNetwork::Tailscale
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SavedFolderDto {
    pub(crate) group_id: String,
    /// Why the password was not stored, although the folder was.
    pub(crate) password_refused: Option<String>,
    pub(crate) inventory: InventorySnapshot,
}

/// What a test of the folder found.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct FolderProbeDto {
    pub(crate) names: Vec<String>,
    pub(crate) warnings: Vec<String>,
}

pub(crate) fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

pub(crate) fn parse_id(raw: Option<&str>, what: &str) -> Result<Option<Uuid>, String> {
    non_empty(raw)
        .map(|raw| Uuid::parse_str(&raw))
        .transpose()
        .map_err(|e| format!("Invalid {what} ID: {e}"))
}

pub(crate) fn is_given(password: Option<&SecretString>) -> bool {
    password.is_some_and(|p| !p.expose_secret().is_empty())
}

/// The login on the Proxmox VE or Docker host that `folder` lists, for the credentials of the
/// folder `id`.
pub(crate) fn server_probe(folder: &DynamicFolderConfig, id: Uuid) -> Option<Connection> {
    let (host, port, user) = match (&folder.proxmox, &folder.docker) {
        (Some(s), _) => (&s.host, s.port, &s.username),
        (None, Some(s)) => (&s.host, s.port, &s.username),
        (None, None) => return None,
    };
    Some(proxmox::folder_probe(host, port, user.as_deref(), id))
}

/// The login on the server that a dynamic folder asks, or `None` when it asks none.
///
/// It has the id of the folder, so that whatever takes a connection takes a folder as well.
pub(crate) fn login(group: &ConnectionGroup) -> Option<Connection> {
    crate::kubernetes::server_login(group).or_else(|| {
        let mut login = server_probe(group.dynamic_folder.as_ref()?, group.id)?;
        login.id = group.id;
        login.name.clone_from(&group.name);
        Some(login)
    })
}

fn auth_of(group: &ConnectionGroup) -> &'static str {
    match group.ssh_auth_method {
        Some(SshAuthMethod::Password) => "password",
        Some(SshAuthMethod::Agent) => "agent",
        None if group.ssh_key_path.is_none()
            && group.password_source == Some(PasswordSource::Vault) =>
        {
            "password"
        }
        _ => "key",
    }
}

/// Changes how `group` logs in. What the wizard does not show, such as a password for `sudo`
/// next to a key, stays unless the user picks another way to log in.
fn apply_login(group: &mut ConnectionGroup, input: &FolderDto) -> Result<(), String> {
    if group.dynamic_folder.is_none() || input.auth != auth_of(group) {
        group.ssh_auth_method = Some(match input.auth.as_str() {
            "password" => SshAuthMethod::Password,
            "agent" => SshAuthMethod::Agent,
            _ => SshAuthMethod::PublicKey,
        });
        group.password_source = (input.auth == "password").then_some(PasswordSource::Vault);
    }
    group.ssh_key_path = non_empty(input.key_path.as_deref())
        .filter(|_| input.auth == "key")
        .map(PathBuf::from);
    group.ssh_jump_host_id = parse_id(input.jump_host_id.as_deref(), "jump host")?;
    Ok(())
}

/// The session settings of a Proxmox VE or Docker folder that has none yet.
fn blank_guest_session() -> Connection {
    Connection::new_ssh("session".to_string(), String::new(), 22)
}

/// Gives every guest the session settings of its folder. How a guest is reached and logged in
/// to stays, as do the variables of its own. `applied` are the variables that the folder gave
/// before.
pub(crate) fn apply_session_settings(
    connections: &mut [Connection],
    session: Option<&Connection>,
    applied: &[String],
) {
    for guest in connections.iter_mut().filter(|c| c.is_dynamic) {
        guest
            .local_variables
            .retain(|name, _| !applied.contains(name));
        let Some(session) = session else {
            continue;
        };
        let own = std::mem::replace(guest, session.clone());
        // The login on a serial console comes before the replies of the user.
        let mut automation = own.automation;
        let shared = std::mem::take(&mut guest.automation);
        automation.expect_rules.extend(shared.expect_rules);
        guest.automation = AutomationConfig {
            expect_rules: automation.expect_rules,
            username_prompt: automation.username_prompt.or(shared.username_prompt),
            password_prompt: automation.password_prompt.or(shared.password_prompt),
            login_timeout_secs: automation.login_timeout_secs.or(shared.login_timeout_secs),
            ..shared
        };
        let mut variables = own.local_variables;
        variables.extend(std::mem::take(&mut guest.local_variables));
        guest.local_variables = variables;

        guest.id = own.id;
        guest.name = own.name;
        guest.description = own.description;
        guest.protocol = own.protocol;
        guest.host = own.host;
        guest.port = own.port;
        guest.username = own.username;
        guest.domain = own.domain;
        guest.group_id = own.group_id;
        guest.tags = own.tags;
        guest.protocol_config = own.protocol_config;
        guest.password_source = own.password_source;
        guest.offer_as_jump_host = own.offer_as_jump_host;
        guest.icon = own.icon;
        guest.is_dynamic = true;
        guest.environment = own.environment;
        guest.is_pinned = own.is_pinned;
        guest.pin_order = own.pin_order;
        guest.sort_order = own.sort_order;
        guest.last_connected = own.last_connected;
        guest.created_at = own.created_at;
        guest.updated_at = own.updated_at;
    }
}

/// Changes `group` to what the wizard says.
fn apply_folder(group: &mut ConnectionGroup, input: &FolderDto) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("Name cannot be empty".to_string());
    }
    let parent_id = parse_id(input.parent_id.as_deref(), "group")?;
    let mut icon = non_empty(input.icon.as_deref());
    let (mut script, mut working_directory) = (String::new(), None);
    let (mut source, mut docker, mut mesh) = (None, None, None);
    let guest_session = |old: Option<Box<Connection>>| match &input.session {
        Some(input) => {
            let old = old.map_or_else(blank_guest_session, |s| *s);
            Ok::<_, String>(Some(Box::new(session_settings(old, input)?)))
        }
        None => Ok(old),
    };
    match input.kind {
        SourceKind::Proxmox => {
            let old = group
                .dynamic_folder
                .as_ref()
                .and_then(|f| f.proxmox.as_ref()?.session.clone());
            let session = guest_session(old)?;
            let proxmox = ProxmoxSource {
                host: input.host.trim().to_string(),
                port: input.port.max(1),
                username: non_empty(input.username.as_deref()).or_else(|| Some("root".to_string())),
                ssh_through_host: input.ssh_through_host,
                serial_fallback: input.serial_fallback,
                session,
            };
            proxmox.validate().map_err(|e| e.to_string())?;
            apply_login(group, input)?;
            icon = icon.or_else(|| Some("proxmox".to_string()));
            source = Some(proxmox);
        }
        SourceKind::Docker => {
            let old = group
                .dynamic_folder
                .as_ref()
                .and_then(|f| f.docker.as_ref()?.session.clone());
            let host = DockerSource {
                host: input.host.trim().to_string(),
                port: input.port.max(1),
                username: non_empty(input.username.as_deref()),
                include_stopped: input.include_stopped,
                session: guest_session(old)?,
            };
            host.validate().map_err(|e| e.to_string())?;
            apply_login(group, input)?;
            icon = icon.or_else(|| Some("fa-brands fa-docker".to_string()));
            docker = Some(host);
        }
        SourceKind::Mesh => {
            let old = group.dynamic_folder.as_mut().and_then(|f| f.mesh.take());
            let old = old.and_then(|m| m.session);
            let devices = MeshSource {
                network: input.network,
                username: non_empty(input.username.as_deref()),
                rdp_username: non_empty(input.rdp_username.as_deref()),
                show_offline: input.show_offline,
                session: guest_session(old)?,
            };
            devices.validate().map_err(|e| e.to_string())?;
            apply_login(group, input)?;
            icon = icon.or_else(|| Some("fa-solid fa-network-wired".to_string()));
            mesh = Some(devices);
        }
        SourceKind::Script => {
            script = non_empty(Some(&input.script))
                .ok_or_else(|| "The command cannot be empty".to_string())?;
            working_directory =
                non_empty(input.working_directory.as_deref()).map(|dir| crate::expand_home(&dir));
        }
    }

    group.name = name.to_string();
    group.icon = icon;
    group.parent_id = parent_id;
    group.description = non_empty(input.description.as_deref());
    group.environment = environment_from(input.environment.as_ref());
    let mut folder = group
        .dynamic_folder
        .take()
        .unwrap_or_else(|| DynamicFolderConfig::new(String::new()));
    folder.script = script;
    folder.working_directory = working_directory;
    folder.proxmox = source;
    folder.docker = docker;
    folder.mesh = mesh;
    folder.timeout_secs = input.timeout_secs.clamp(1, 600);
    folder.last_error = None;
    group.dynamic_folder = Some(folder);
    group.touch();
    Ok(())
}

pub(crate) fn get_folder(cm: &ConfigManager, group_id: &str) -> Result<FolderDto, String> {
    let groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let id = parse_id(Some(group_id), "group")?;
    let group = groups
        .iter()
        .find(|g| Some(g.id) == id)
        .ok_or_else(|| format!("Group not found: {group_id}"))?;
    let folder = group
        .dynamic_folder
        .as_ref()
        .filter(|f| f.kubernetes.is_none())
        .ok_or_else(|| {
            format!(
                "\"{}\" is not a Proxmox VE, Docker, private network or script folder",
                group.name
            )
        })?;
    let source = folder.proxmox.as_ref();
    let docker = folder.docker.as_ref();
    let mesh = folder.mesh.as_ref();
    let server = server_probe(folder, group.id);
    let session = source
        .map(|s| &s.session)
        .or_else(|| docker.map(|s| &s.session))
        .or_else(|| mesh.map(|s| &s.session));
    Ok(FolderDto {
        id: Some(group.id.to_string()),
        kind: if source.is_some() {
            SourceKind::Proxmox
        } else if docker.is_some() {
            SourceKind::Docker
        } else if mesh.is_some() {
            SourceKind::Mesh
        } else {
            SourceKind::Script
        },
        name: group.name.clone(),
        icon: group.icon.clone(),
        parent_id: group.parent_id.map(|id| id.to_string()),
        description: group.description.clone(),
        environment: stored_environment(&group.environment),
        timeout_secs: folder.timeout_secs,
        host: server.as_ref().map(|s| s.host.clone()).unwrap_or_default(),
        port: server
            .as_ref()
            .map_or_else(ProxmoxSource::default_port, |s| s.port),
        username: server
            .and_then(|s| s.username)
            .or_else(|| mesh?.username.clone()),
        auth: auth_of(group).to_string(),
        key_path: group.ssh_key_path.as_ref().map(|p| p.display().to_string()),
        jump_host_id: group.ssh_jump_host_id.map(|id| id.to_string()),
        ssh_through_host: source.is_none_or(|s| s.ssh_through_host),
        serial_fallback: source.is_none_or(|s| s.serial_fallback),
        include_stopped: docker.is_none_or(|s| s.include_stopped),
        network: mesh.map_or_else(first_network, |s| s.network),
        rdp_username: mesh.and_then(|s| s.rdp_username.clone()),
        show_offline: mesh.is_none_or(|s| s.show_offline),
        session: session.map(|s| {
            let blank = blank_guest_session();
            Box::new(connection_to_detail(s.as_deref().unwrap_or(&blank)))
        }),
        script: folder.script.clone(),
        working_directory: folder
            .working_directory
            .as_ref()
            .map(|p| p.display().to_string()),
    })
}

/// Changes the device `connection_id` of a private network. `edit` gets the source of its folder
/// and whether the device belongs to the user.
fn edit_device(
    cm: &ConfigManager,
    connection_id: &str,
    edit: impl FnOnce(&mut Connection, &MeshSource, bool),
) -> Result<InventorySnapshot, String> {
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let mut groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let device = parse_id(Some(connection_id), "connection")?
        .and_then(|id| connections.iter_mut().find(|c| c.id == id && c.is_dynamic))
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
    let folder = groups
        .iter_mut()
        .find(|g| Some(g.id) == device.group_id)
        .ok_or_else(|| "This folder was deleted meanwhile".to_string())?;
    let (source, applied) = folder
        .dynamic_folder
        .as_mut()
        .and_then(|f| Some((f.mesh.as_ref()?, &mut f.applied_devices)))
        .ok_or_else(|| "Only for the devices of a private network".to_string())?;
    let given = applied.get_mut(&device.id);
    let before = device.protocol;
    edit(device, source, given.as_ref().is_some_and(|g| g.own));
    if let Some(given) = given
        && device.protocol != before
    {
        given.protocol = device.protocol.as_str().to_string();
        given.port = device.port;
        given.username.clone_from(&device.username);
    }
    cm.save_groups(&groups)
        .map_err(|e| format!("Failed to save groups: {e}"))?;
    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;
    load_inventory_with_cm(cm)
}

/// Opens a device of a private network with another protocol from now on.
pub(crate) fn set_device_protocol(
    cm: &ConfigManager,
    connection_id: &str,
    protocol: &str,
) -> Result<InventorySnapshot, String> {
    if !rustconn_core::mesh::PROTOCOLS.contains(&protocol) {
        return Err(format!("Unknown protocol: {protocol}"));
    }
    edit_device(cm, connection_id, |device, source, own| {
        rustconn_core::mesh::open_with(device, source, protocol, own);
    })
}

/// Logs in to a device of a private network with the key or password of its folder from now on,
/// or not any more.
pub(crate) fn set_device_login(
    cm: &ConfigManager,
    connection_id: &str,
    of_folder: bool,
) -> Result<InventorySnapshot, String> {
    let mut is_ssh = false;
    let edited = edit_device(cm, connection_id, |device, _, _| {
        is_ssh = device.protocol == rustconn_core::models::ProtocolType::Ssh;
        if is_ssh {
            rustconn_core::mesh::use_folder_login(device, of_folder);
        }
    })?;
    if is_ssh {
        Ok(edited)
    } else {
        Err("Only a device opened with SSH can use the login of its folder".to_string())
    }
}

pub(crate) async fn save_folder(
    vault: &VaultState,
    cm: &ConfigManager,
    input: FolderDto,
    password: Option<SecretString>,
) -> Result<Edited<SavedFolderDto>, String> {
    let id = parse_id(input.id.as_deref(), "group")?;
    Box::pin(save_source(vault, cm, id, password, |group| {
        apply_folder(group, &input)
    }))
    .await
}

/// Creates or changes the dynamic folder `id` with `apply`. A password it needs goes to the
/// vault as well: without it the folder could not be read.
pub(crate) async fn save_source(
    vault: &VaultState,
    cm: &ConfigManager,
    id: Option<Uuid>,
    password: Option<SecretString>,
    apply: impl Fn(&mut ConnectionGroup) -> Result<(), String> + Send + Sync,
) -> Result<Edited<SavedFolderDto>, String> {
    let deleted = || "This folder was deleted meanwhile".to_string();
    let (_, mut groups, settings) = load_config(cm)?;
    let mut group = match id {
        Some(id) => groups
            .iter()
            .find(|g| g.id == id)
            .cloned()
            .ok_or_else(deleted)?,
        None => ConnectionGroup::new(String::new()),
    };
    let had_password = group.password_source == Some(PasswordSource::Vault);
    apply(&mut group)?;
    let needs_password = group.password_source == Some(PasswordSource::Vault);
    if needs_password && !had_password && !is_given(password.as_ref()) {
        return Err("Enter the SSH password".to_string());
    }
    let group_id = group.id;
    if group
        .parent_id
        .is_some_and(|p| p == group_id || descendant_group_ids(group_id, &groups).contains(&p))
    {
        return Err("A folder cannot be inside itself".to_string());
    }

    let (name, parent) = (group.name.clone(), group.parent_id);
    let saved = vault_move::edit(
        vault,
        cm,
        false,
        |_, groups| {
            if let Some(g) = groups.iter_mut().find(|g| g.id == group_id) {
                g.name = name;
                g.parent_id = parent;
            }
            Ok(())
        },
        || {
            let _lock = config_write_lock();
            let mut groups = cm
                .load_groups()
                .map_err(|e| format!("Failed to load groups: {e}"))?;
            match groups.iter_mut().find(|g| g.id == group_id) {
                // What changed meanwhile, such as the time of a refresh, stays.
                Some(current) => apply(current)?,
                None if id.is_some() => return Err(deleted()),
                None => {
                    let mut new = group.clone();
                    new.expanded = true;
                    groups.push(new);
                }
            }
            cm.save_groups(&groups)
                .map_err(|e| format!("Failed to save groups: {e}"))?;
            Ok(())
        },
    )
    .await?;
    let mut password_refused = None;

    if needs_password && is_given(password.as_ref()) {
        match groups.iter_mut().find(|g| g.id == group_id) {
            Some(old) => *old = group.clone(),
            None => groups.push(group.clone()),
        }
        if let Err(error) = store_password(vault, &group, &groups, &settings, password).await {
            password_refused = Some(error);
        }
    }
    Ok(Edited {
        result: SavedFolderDto {
            group_id: group_id.to_string(),
            password_refused,
            inventory: load_inventory_with_cm(cm)?,
        },
        vault_warning: saved.vault_warning,
    })
}

/// Saves the password that the connections of `group` inherit.
pub(crate) async fn store_password(
    vault: &VaultState,
    group: &ConnectionGroup,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    password: Option<SecretString>,
) -> Result<(), String> {
    use rustconn_core::secret as s;
    let (store, _) = vault
        .open_store_to_save(
            s::resolve_group_secret_backend(Some(group.id), groups),
            s::resolve_group_kdbx_path_override(Some(group.id), groups),
            settings,
        )
        .await?;
    let credentials = Credentials {
        username: login(group)
            .and_then(|l| l.username)
            .or_else(|| {
                group
                    .dynamic_folder
                    .as_ref()?
                    .mesh
                    .as_ref()?
                    .username
                    .clone()
            })
            .or_else(|| group.username.clone()),
        password,
        domain: group.domain.clone(),
    };
    store
        .save_group(group, groups, &credentials)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Removes the password of a group that is being deleted or has none any more. Returns why it is
/// still there.
pub(crate) async fn forget_password(
    vault: &VaultState,
    group: &ConnectionGroup,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
) -> Option<String> {
    use rustconn_core::secret as s;
    if group.password_source != Some(PasswordSource::Vault) {
        return None;
    }
    let store = vault
        .open_store(
            s::resolve_group_secret_backend(Some(group.id), groups),
            s::resolve_group_kdbx_path_override(Some(group.id), groups),
            settings,
        )
        .await;
    let removed = match store {
        Ok((store, _)) => store
            .remove_group(group, groups)
            .await
            .map_err(|e| e.to_string()),
        Err(error) => Err(error),
    };
    removed.err().map(|e| {
        format!(
            "The password of \"{}\" is still in the vault: {e}",
            group.name
        )
    })
}

/// The configuration as it would be with a folder saved, and that folder.
pub(crate) struct Preview {
    pub(crate) connections: Vec<Connection>,
    pub(crate) groups: Vec<ConnectionGroup>,
    pub(crate) settings: AppSettings,
    pub(crate) group: ConnectionGroup,
}

impl Preview {
    pub(crate) fn new(
        cm: &ConfigManager,
        id: Option<Uuid>,
        apply: impl FnOnce(&mut ConnectionGroup) -> Result<(), String>,
    ) -> Result<Self, String> {
        let (connections, mut groups, settings) = load_config(cm)?;
        let position = groups.iter().position(|g| Some(g.id) == id);
        let mut group = position.map_or_else(
            || ConnectionGroup::new(String::new()),
            |index| groups.remove(index),
        );
        apply(&mut group)?;
        groups.push(group.clone());
        Ok(Self {
            connections,
            groups,
            settings,
            group,
        })
    }

    /// The `ssh` launch to check the host keys on the way to the server, if there is one.
    pub(crate) fn host_key_launch(self) -> Result<Option<LaunchCommand>, String> {
        login(&self.group)
            .map(|login| {
                resolve_ssh_target_launch(&login, &self.connections, self.groups, self.settings)
            })
            .transpose()
    }
}

fn preview(cm: &ConfigManager, input: &FolderDto) -> Result<Preview, String> {
    let mut input = input.clone();
    if input.name.trim().is_empty() {
        input.name = "New folder".to_string();
    }
    let id = parse_id(input.id.as_deref(), "group")?;
    Preview::new(cm, id, |group| apply_folder(group, &input))
}

pub(crate) fn host_key_launch(
    cm: &ConfigManager,
    input: &FolderDto,
) -> Result<Option<LaunchCommand>, String> {
    preview(cm, input)?.host_key_launch()
}

/// Lists what a folder that may not be saved yet would hold.
pub(crate) async fn probe_folder(
    vault: &VaultState,
    cm: &ConfigManager,
    input: &FolderDto,
    password: Option<SecretString>,
) -> Result<FolderProbeDto, String> {
    let p = preview(cm, input)?;
    let folder = p.group.dynamic_folder.as_ref().ok_or("Nothing to test")?;
    if let Some(dir) = folder.working_directory.as_ref().filter(|d| !d.is_dir()) {
        return Err(format!("There is no directory {}", dir.display()));
    }
    let config = (&p.connections[..], &p.groups[..], &p.settings);
    let password = password.filter(|p| is_given(Some(p)));
    let found = Box::pin(crate::ops::discover_by_script_or_server(
        vault, folder, p.group.id, config, password,
    ))
    .await?;
    Ok(FolderProbeDto {
        names: found.entries.into_iter().map(|e| e.name).collect(),
        warnings: found.warnings,
    })
}
