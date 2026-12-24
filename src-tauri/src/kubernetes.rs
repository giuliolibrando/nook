//! Kubernetes clusters: a dynamic folder with the namespaces and pods that `kubectl` lists, on
//! this computer or on a server reached over SSH.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::kubernetes as kube;
use rustconn_core::models::{
    Connection, ConnectionGroup, Credentials, DynamicFolderConfig, DynamicFolderResult,
    KubernetesConfig, KubernetesSource, PasswordSource, ProtocolConfig, SshAuthMethod,
    SshKeySource,
};
use rustconn_core::monitoring::SshExecSession;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config_write::config_write_lock;
use crate::conn_detail::{
    ConnectionDetailDto, blank_session, connection_to_detail, session_settings,
};
use crate::inventory::{
    InventorySnapshot, LaunchCommand, load_inventory_with_cm, refuse_option_as_destination,
    resolve_ssh_target_launch,
};
use crate::vault::{VaultState, load_config};
use crate::vault_move::{self, Edited};

const DEFAULT_TIMEOUT_SECS: u64 = DynamicFolderConfig::default_timeout_secs();

/// A cluster as the wizard shows and saves it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ClusterDto {
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) icon: Option<String>,
    pub(crate) parent_id: Option<String>,
    /// Whether `kubectl` runs on `host` and not on this computer.
    pub(crate) remote: bool,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    /// `key`, `password` or `agent`
    pub(crate) auth: String,
    pub(crate) key_path: Option<String>,
    pub(crate) jump_host_id: Option<String>,
    pub(crate) kubectl: Option<String>,
    pub(crate) kubeconfig: Option<String>,
    pub(crate) context: Option<String>,
    pub(crate) run_as: Option<String>,
    /// All of them when empty.
    pub(crate) namespaces: Vec<String>,
    pub(crate) shell: Option<String>,
    pub(crate) show_finished: bool,
    pub(crate) environment: Option<String>,
    pub(crate) timeout_secs: u64,
    pub(crate) retry_interval_secs: Option<u64>,
    pub(crate) refresh_interval_secs: Option<u64>,
    /// Logging, automation, variables and the like of the sessions in the pods.
    pub(crate) session: ConnectionDetailDto,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SavedClusterDto {
    pub(crate) group_id: String,
    pub(crate) inventory: InventorySnapshot,
}

/// What a test of the cluster found.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct ClusterProbeDto {
    pub(crate) contexts: Vec<String>,
    pub(crate) current_context: Option<String>,
    pub(crate) namespaces: Vec<String>,
    /// Why the namespaces could not be listed.
    pub(crate) error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ContainerDto {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) running: bool,
    pub(crate) state: String,
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// The cluster that `group` is the folder of.
pub(crate) fn source_of(group: &ConnectionGroup) -> Option<&KubernetesSource> {
    group.dynamic_folder.as_ref()?.kubernetes.as_ref()
}

/// The cluster a pod in the inventory belongs to, with its folder.
pub(crate) fn cluster_of<'a>(
    pod: &Connection,
    groups: &'a [ConnectionGroup],
) -> Option<(&'a ConnectionGroup, &'a KubernetesSource)> {
    if !pod.is_dynamic || !matches!(pod.protocol_config, ProtocolConfig::Kubernetes(_)) {
        return None;
    }
    let mut next = pod.group_id;
    // A folder cannot be nested deeper than there are folders, unless they form a loop.
    for _ in 0..=groups.len() {
        let group = groups.iter().find(|g| Some(g.id) == next)?;
        if let Some(source) = source_of(group) {
            return Some((group, source));
        }
        next = group.parent_id;
    }
    None
}

/// Makes `connection` the SSH login on the server that has `kubectl`.
fn log_in_to_server(
    connection: &mut Connection,
    group: &ConnectionGroup,
    source: &KubernetesSource,
    startup_command: Option<String>,
) {
    let mut ssh = Connection::new_ssh(
        connection.name.clone(),
        source.host.clone().unwrap_or_default(),
        source.port.unwrap_or(22),
    );
    if let ProtocolConfig::Ssh(config) = &mut ssh.protocol_config {
        config.auth_method = group.ssh_auth_method.clone().unwrap_or_default();
        if let Some(path) = &group.ssh_key_path {
            let path = crate::expand_home(&path.display().to_string());
            config.key_path = Some(path.clone());
            config.key_source = SshKeySource::File { path };
        }
        config.jump_host_id = group.ssh_jump_host_id;
        config.startup_command = startup_command;
    }
    connection.protocol = ssh.protocol;
    connection.protocol_config = ssh.protocol_config;
    connection.host = ssh.host;
    connection.port = ssh.port;
    connection.username.clone_from(&source.username);
    // The password is the one of the folder; with a key there is none to look for.
    connection.password_source = if group.password_source == Some(PasswordSource::Vault) {
        PasswordSource::Inherit
    } else {
        PasswordSource::Prompt
    };
}

/// The login on the server of a cluster, or `None` when `kubectl` runs on this computer.
///
/// It has the id of the folder, so that whatever takes a connection takes a cluster as well.
fn server_login(group: &ConnectionGroup) -> Option<Connection> {
    let source = source_of(group)?;
    source.host.as_ref()?;
    let mut login = Connection::new_ssh(group.name.clone(), String::new(), 22);
    login.id = group.id;
    login.group_id = Some(group.id);
    log_in_to_server(&mut login, group, source, None);
    Some(login)
}

fn session_variables(connection: &Connection) -> impl Iterator<Item = (&str, &str)> {
    connection
        .local_variables
        .values()
        // Other users of the server can see the command line.
        .filter(|v| !v.is_secret)
        .map(|v| (v.name.trim(), v.value.as_str()))
}

/// What a session in `pod` runs, when the pod is one of a cluster.
pub(crate) enum PodSession {
    /// `ssh` to the server, with this connection.
    Remote(Box<Connection>),
    /// `kubectl` on this computer.
    Local(String, Vec<String>),
}

pub(crate) fn pod_session(
    pod: &Connection,
    groups: &[ConnectionGroup],
    container: Option<&str>,
) -> Option<PodSession> {
    let (group, source) = cluster_of(pod, groups)?;
    let ProtocolConfig::Kubernetes(config) = &pod.protocol_config else {
        return None;
    };
    let args = kube::exec_args(
        source,
        config.namespace.as_deref().unwrap_or("default"),
        config.pod.as_deref().unwrap_or(&pod.name),
        container,
    );
    if source.host.is_none() {
        let (program, args) = kube::local_command(source, &args);
        return Some(PodSession::Local(resolve_program(&program), args));
    }
    let command = kube::remote_command(source, &args, session_variables(pod));
    let mut login = pod.clone();
    log_in_to_server(&mut login, group, source, Some(format!("exec {command}")));
    Some(PodSession::Remote(Box::new(login)))
}

/// Finds a saved connection, or the login on the server of a cluster, by id.
pub(crate) fn find_target(
    id: Uuid,
    connections: &[Connection],
    groups: &[ConnectionGroup],
) -> Option<Connection> {
    if let Some(connection) = connections.iter().find(|c| c.id == id) {
        return Some(match pod_session(connection, groups, None) {
            Some(PodSession::Remote(login)) => *login,
            _ => connection.clone(),
        });
    }
    groups.iter().find(|g| g.id == id).and_then(server_login)
}

/// Finds a program where a terminal does: an app started from the desktop has a short `PATH`.
fn resolve_program(program: &str) -> String {
    let path = rustconn_core::cli_download::get_extended_path();
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| !cfg!(windows) && candidate.is_file())
        .map_or_else(|| program.to_string(), |found| found.display().to_string())
}

/// Gives every pod the session settings of its cluster.
pub(crate) fn apply_session_settings(pods: &mut [Connection], source: &KubernetesSource) {
    let Some(session) = &source.session else {
        return;
    };
    for pod in pods {
        *pod = Connection {
            id: pod.id,
            name: std::mem::take(&mut pod.name),
            description: pod.description.take(),
            protocol: pod.protocol,
            host: std::mem::take(&mut pod.host),
            port: pod.port,
            username: None,
            group_id: pod.group_id,
            tags: session.tags.clone(),
            protocol_config: pod.protocol_config.clone(),
            password_source: pod.password_source.clone(),
            offer_as_jump_host: false,
            icon: None,
            is_dynamic: true,
            ..(**session).clone()
        };
    }
}

/// Runs `kubectl` for one cluster.
enum Runner {
    Local(Vec<(String, String)>),
    Remote(SshExecSession),
}

struct Kubectl {
    source: KubernetesSource,
    runner: Runner,
    timeout: Duration,
}

impl Kubectl {
    async fn open(
        vault: &VaultState,
        group: &ConnectionGroup,
        (connections, groups, settings): (&[Connection], &[ConnectionGroup], &AppSettings),
        password: Option<SecretString>,
    ) -> Result<Self, String> {
        let folder = group.dynamic_folder.as_ref();
        let source = source_of(group)
            .cloned()
            .ok_or_else(|| format!("\"{}\" is not a Kubernetes cluster", group.name))?;
        let runner = if let Some(login) = server_login(group) {
            Runner::Remote(
                crate::ops::background_ssh(vault, &login, connections, groups, settings, password)
                    .await?,
            )
        } else {
            let variables = source
                .session
                .iter()
                .flat_map(|s| s.local_variables.values());
            Runner::Local(
                variables
                    .filter(|v| kube::is_variable_name(v.name.trim()))
                    .map(|v| (v.name.trim().to_string(), v.value.clone()))
                    .collect(),
            )
        };
        let timeout = folder.map_or(DEFAULT_TIMEOUT_SECS, |f| f.timeout_secs);
        Ok(Self {
            source,
            runner,
            timeout: Duration::from_secs(timeout.clamp(1, 600)),
        })
    }

    async fn run(&self, args: &[String]) -> Result<String, String> {
        let output = match &self.runner {
            Runner::Remote(ssh) => {
                let variables = self
                    .source
                    .session
                    .iter()
                    .flat_map(|s| session_variables(s));
                let command = kube::remote_command(&self.source, args, variables);
                ssh.exec_within(command, self.timeout).await
            }
            Runner::Local(env) => self.run_locally(args, env).await,
        };
        output.map_err(|e| kube::explain_failure(&self.source, &e))
    }

    async fn run_locally(
        &self,
        args: &[String],
        env: &[(String, String)],
    ) -> Result<String, String> {
        let (program, args) = kube::local_command(&self.source, args);
        let mut command = tokio::process::Command::new(resolve_program(&program));
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        command
            .args(args)
            // Also for the login helpers of cloud providers, which `kubectl` starts.
            .env("PATH", rustconn_core::cli_download::get_extended_path())
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        let output = tokio::time::timeout(self.timeout, command.output())
            .await
            .map_err(|_| format!("timed out after {}s", self.timeout.as_secs()))?
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    }

    async fn close(self) {
        if let Runner::Remote(ssh) = self.runner {
            ssh.close().await;
        }
    }

    async fn discover(&self) -> Result<DynamicFolderResult, String> {
        let start = Instant::now();
        let mut warnings = Vec::new();
        let chosen = &self.source.namespaces;
        let (folders, output) = if chosen.is_empty() {
            let folders = kube::parse_names(&self.run(&kube::namespaces_args()).await?);
            (folders, self.run(&kube::pods_args(None)).await?)
        } else {
            let mut output = String::new();
            let mut last_error = None;
            for namespace in chosen {
                match self.run(&kube::pods_args(Some(namespace))).await {
                    Ok(pods) => output.push_str(&pods),
                    Err(error) => {
                        warnings.push(format!("{namespace}: {error}"));
                        last_error = Some(error);
                    }
                }
            }
            if let Some(error) = last_error.filter(|_| warnings.len() == chosen.len()) {
                return Err(error);
            }
            (chosen.clone(), output)
        };
        Ok(DynamicFolderResult {
            entries: kube::pods_to_entries(&self.source, &kube::parse_pods(&output)),
            warnings,
            duration: start.elapsed(),
            keep_unlisted_standalone: false,
            folders,
        })
    }

    async fn probe(&self, contexts_only: bool) -> Result<ClusterProbeDto, String> {
        let config = |what: &[&str]| -> Vec<String> {
            std::iter::once("config")
                .chain(what.iter().copied())
                .map(str::to_string)
                .collect()
        };
        // Without a kubeconfig there are no contexts, but `k3s kubectl` still works.
        let contexts = self.run(&config(&["get-contexts", "--output=name"])).await;
        let mut found = ClusterProbeDto::default();
        match contexts {
            Ok(contexts) => {
                found.contexts = contexts.lines().map(str::to_string).collect();
                found.current_context = self
                    .run(&config(&["current-context"]))
                    .await
                    .ok()
                    .map(|name| name.trim().to_string());
            }
            Err(error) if contexts_only => return Err(error),
            Err(_) => {}
        }
        if !contexts_only {
            match self.run(&kube::namespaces_args()).await {
                Ok(names) => found.namespaces = kube::parse_names(&names),
                Err(error) => found.error = Some(error),
            }
        }
        Ok(found)
    }
}

pub(crate) async fn discover(
    vault: &VaultState,
    group: &ConnectionGroup,
    config: (&[Connection], &[ConnectionGroup], &AppSettings),
) -> Result<DynamicFolderResult, String> {
    let kubectl = Box::pin(Kubectl::open(vault, group, config, None)).await?;
    let result = Box::pin(kubectl.discover()).await;
    kubectl.close().await;
    result
}

/// The containers of a pod in the inventory, as they are now.
pub(crate) async fn list_containers(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
) -> Result<Vec<ContainerDto>, String> {
    let id = Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
    let (connections, groups, settings) = load_config(cm)?;
    let pod = connections
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| "This pod is no longer listed. Refresh the cluster".to_string())?;
    let (group, _) = cluster_of(pod, &groups)
        .ok_or_else(|| format!("\"{}\" is not a pod of a cluster", pod.name))?;
    let ProtocolConfig::Kubernetes(KubernetesConfig {
        namespace: Some(namespace),
        pod: Some(name),
        ..
    }) = &pod.protocol_config
    else {
        return Err("This pod is no longer listed. Refresh the cluster".to_string());
    };
    let config = (&connections[..], &groups[..], &settings);
    let kubectl = Box::pin(Kubectl::open(vault, group, config, None)).await?;
    let output = Box::pin(kubectl.run(&kube::pod_args(namespace, name))).await;
    kubectl.close().await;
    let containers = kube::parse_containers(&output?)?;
    Ok(containers
        .into_iter()
        .map(|c| ContainerDto {
            name: c.name,
            image: c.image,
            running: c.running,
            state: c.state,
        })
        .collect())
}

fn parse_id(raw: Option<&str>, what: &str) -> Result<Option<Uuid>, String> {
    non_empty(raw)
        .map(|raw| Uuid::parse_str(&raw))
        .transpose()
        .map_err(|e| format!("Invalid {what} ID: {e}"))
}

/// Changes `group` to what the wizard says.
fn apply_cluster(group: &mut ConnectionGroup, input: &ClusterDto) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("Name cannot be empty".to_string());
    }
    let host = non_empty(Some(&input.host)).filter(|_| input.remote);
    if input.remote && host.is_none() {
        return Err("Host cannot be empty".to_string());
    }
    let username = non_empty(input.username.as_deref());
    if let Some(host) = &host {
        refuse_option_as_destination(host, username.as_deref())?;
        if host.contains(char::is_whitespace) {
            return Err("Host cannot contain spaces".to_string());
        }
    }
    if let Some(bad) = input.namespaces.iter().find(|n| !kube::is_resource_name(n)) {
        return Err(format!("\"{bad}\" is not a valid namespace name"));
    }
    if let Some(bad) = input
        .session
        .local_variables
        .iter()
        .find(|v| !kube::is_variable_name(v.name.trim()))
    {
        return Err(format!("\"{}\" is not a valid variable name", bad.name));
    }
    let parent = parse_id(input.parent_id.as_deref(), "group")?;
    if parent == Some(group.id) {
        return Err("A cluster cannot be its own parent".to_string());
    }

    group.name = name.to_string();
    group.icon = non_empty(input.icon.as_deref());
    group.parent_id = parent;
    group.touch();
    let is_remote = host.is_some();
    let key = non_empty(input.key_path.as_deref()).filter(|_| is_remote && input.auth == "key");
    group.ssh_auth_method = is_remote.then_some(match input.auth.as_str() {
        "password" => SshAuthMethod::Password,
        "agent" => SshAuthMethod::Agent,
        _ => SshAuthMethod::PublicKey,
    });
    group.ssh_key_path = key.map(PathBuf::from);
    group.ssh_jump_host_id =
        parse_id(input.jump_host_id.as_deref(), "jump host")?.filter(|_| is_remote);
    group.password_source =
        (is_remote && input.auth == "password").then_some(PasswordSource::Vault);

    let mut folder = group
        .dynamic_folder
        .take()
        .unwrap_or_else(|| DynamicFolderConfig::new(String::new()));
    let old = folder.kubernetes.take().unwrap_or_default();
    folder.timeout_secs = input.timeout_secs.clamp(1, 600);
    folder.refresh_interval_secs = input.refresh_interval_secs.map(|s| s.max(10));
    folder.last_error = None;
    folder.kubernetes = Some(KubernetesSource {
        port: is_remote.then_some(input.port).filter(|p| *p != 0),
        username: username.filter(|_| is_remote),
        host,
        kubectl: non_empty(input.kubectl.as_deref()),
        kubeconfig: non_empty(input.kubeconfig.as_deref()),
        context: non_empty(input.context.as_deref()),
        run_as: non_empty(input.run_as.as_deref()),
        namespaces: input.namespaces.clone(),
        shell: non_empty(input.shell.as_deref()),
        show_finished: input.show_finished,
        environment: non_empty(input.environment.as_deref()),
        retry_interval_secs: input.retry_interval_secs.map(|s| s.max(5)),
        session: Some(Box::new(session_settings(
            old.session.map(|s| *s),
            &input.session,
        )?)),
    });
    group.dynamic_folder = Some(folder);
    Ok(())
}

pub(crate) fn get_cluster(cm: &ConfigManager, group_id: &str) -> Result<ClusterDto, String> {
    let groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let id = parse_id(Some(group_id), "group")?;
    let not_found = || format!("Cluster not found: {group_id}");
    let group = groups
        .iter()
        .find(|g| Some(g.id) == id)
        .ok_or_else(not_found)?;
    let folder = group.dynamic_folder.as_ref().ok_or_else(not_found)?;
    let source = folder.kubernetes.clone().ok_or_else(not_found)?;
    let session = source.session.map_or_else(blank_session, |s| *s);
    Ok(ClusterDto {
        id: Some(group.id.to_string()),
        name: group.name.clone(),
        icon: group.icon.clone(),
        parent_id: group.parent_id.map(|id| id.to_string()),
        remote: source.host.is_some(),
        host: source.host.unwrap_or_default(),
        port: source.port.unwrap_or(22),
        username: source.username,
        auth: match group.ssh_auth_method {
            Some(SshAuthMethod::Password) => "password",
            Some(SshAuthMethod::Agent) => "agent",
            _ => "key",
        }
        .to_string(),
        key_path: group.ssh_key_path.as_ref().map(|p| p.display().to_string()),
        jump_host_id: group.ssh_jump_host_id.map(|id| id.to_string()),
        kubectl: source.kubectl,
        kubeconfig: source.kubeconfig,
        context: source.context,
        run_as: source.run_as,
        namespaces: source.namespaces,
        shell: source.shell,
        show_finished: source.show_finished,
        environment: source.environment,
        timeout_secs: folder.timeout_secs,
        retry_interval_secs: source.retry_interval_secs,
        refresh_interval_secs: folder.refresh_interval_secs,
        session: connection_to_detail(&session),
    })
}

fn is_given(password: Option<&SecretString>) -> bool {
    password.is_some_and(|p| !p.expose_secret().is_empty())
}

/// Creates or changes a cluster. Its password goes to the vault first: without it the cluster
/// could not be opened.
pub(crate) async fn save_cluster(
    vault: &VaultState,
    cm: &ConfigManager,
    input: ClusterDto,
    password: Option<SecretString>,
) -> Result<Edited<SavedClusterDto>, String> {
    let (_, mut groups, settings) = load_config(cm)?;
    let id = parse_id(input.id.as_deref(), "group")?;
    let mut group = match id {
        Some(id) => groups
            .iter()
            .find(|g| g.id == id)
            .cloned()
            .ok_or_else(|| "This cluster was deleted meanwhile".to_string())?,
        None => ConnectionGroup::new(String::new()),
    };
    let had_password = group.password_source == Some(PasswordSource::Vault);
    apply_cluster(&mut group, &input)?;
    let needs_password = group.password_source == Some(PasswordSource::Vault);
    if needs_password && !had_password && !is_given(password.as_ref()) {
        return Err("Enter the SSH password".to_string());
    }

    let group_id = group.id;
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
                Some(current) => apply_cluster(current, &input)?,
                None if id.is_some() => {
                    return Err("This cluster was deleted meanwhile".to_string());
                }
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
    let mut warning = saved.vault_warning;

    if needs_password && is_given(password.as_ref()) {
        match groups.iter_mut().find(|g| g.id == group_id) {
            Some(old) => *old = group.clone(),
            None => groups.push(group.clone()),
        }
        if let Err(error) = store_password(vault, &group, &groups, &settings, password).await {
            warning = Some(format!("The password could not be saved: {error}"));
        }
    }
    Ok(Edited {
        result: SavedClusterDto {
            group_id: group_id.to_string(),
            inventory: load_inventory_with_cm(cm)?,
        },
        vault_warning: warning,
    })
}

async fn store_password(
    vault: &VaultState,
    group: &ConnectionGroup,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
    password: Option<SecretString>,
) -> Result<(), String> {
    use rustconn_core::secret as s;
    let (store, _) = vault
        .open_store(
            s::resolve_group_secret_backend(Some(group.id), groups),
            s::resolve_group_kdbx_path_override(Some(group.id), groups),
            settings,
        )
        .await?;
    let credentials = Credentials {
        username: source_of(group).and_then(|s| s.username.clone()),
        password,
        domain: None,
    };
    store
        .save_group(group, groups, &credentials)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Removes the password of a cluster that is being deleted. Returns why it is still there.
pub(crate) async fn forget_password(
    vault: &VaultState,
    group: &ConnectionGroup,
    groups: &[ConnectionGroup],
    settings: &AppSettings,
) -> Option<String> {
    use rustconn_core::secret as s;
    if source_of(group).is_none() || group.password_source != Some(PasswordSource::Vault) {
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
            "The SSH password of \"{}\" is still in the vault: {e}",
            group.name
        )
    })
}

/// The configuration as it would be with `input` saved, and its folder.
fn preview(
    cm: &ConfigManager,
    input: &ClusterDto,
) -> Result<
    (
        Vec<Connection>,
        Vec<ConnectionGroup>,
        AppSettings,
        ConnectionGroup,
    ),
    String,
> {
    let (connections, mut groups, settings) = load_config(cm)?;
    let id = parse_id(input.id.as_deref(), "group")?;
    let mut input = input.clone();
    if input.name.trim().is_empty() {
        input.name = "New cluster".to_string();
    }
    let position = groups.iter().position(|g| Some(g.id) == id);
    let mut group = position.map_or_else(
        || ConnectionGroup::new(String::new()),
        |index| groups.remove(index),
    );
    apply_cluster(&mut group, &input)?;
    groups.push(group.clone());
    Ok((connections, groups, settings, group))
}

/// Tries a cluster that may not be saved yet.
pub(crate) async fn probe_cluster(
    vault: &VaultState,
    cm: &ConfigManager,
    input: &ClusterDto,
    password: Option<SecretString>,
    contexts_only: bool,
) -> Result<ClusterProbeDto, String> {
    let (connections, groups, settings, group) = preview(cm, input)?;
    let password = password.filter(|p| is_given(Some(p)));
    let config = (&connections[..], &groups[..], &settings);
    let kubectl = Box::pin(Kubectl::open(vault, &group, config, password)).await?;
    let result = Box::pin(kubectl.probe(contexts_only)).await;
    kubectl.close().await;
    result
}

/// The `ssh` launch to check the host keys on the way to the server of a cluster that may not be
/// saved yet, or `None` without a server.
pub(crate) fn host_key_launch(
    cm: &ConfigManager,
    input: &ClusterDto,
) -> Result<Option<LaunchCommand>, String> {
    let (connections, groups, settings, group) = preview(cm, input)?;
    server_login(&group)
        .map(|login| resolve_ssh_target_launch(&login, &connections, groups, settings))
        .transpose()
}
