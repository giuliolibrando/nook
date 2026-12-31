//! One authenticated SSH connection per open SFTP browser.
//!
//! `ssh -s <host> sftp` runs as an OpenSSH `ControlMaster` for as long as the browser is open, and
//! every operation is an `sftp` process that goes through its socket. Nook holds the standard
//! input of that `ssh`: when Nook ends, even killed, `ssh` reads the end of its input and exits.
//! (`sftp` cannot be the master itself, it always passes `ControlMaster=no` first.)
//!
//! Where a connection cannot be shared (Windows has no `ControlMaster`, and a server may allow
//! only one session per connection) each operation opens its own.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use portable_pty::{ChildKiller, MasterPty};
use rustconn_core::config::{AppSettings, ConfigManager};
use rustconn_core::connection::ssh_inheritance::resolve_ssh_agent_socket;
use rustconn_core::sftp::agent_env_vars;
use rustconn_core::ssh_askpass::{self, AskpassSlot};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, watch};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::JumpHops;
use crate::inventory::{build_jump_launch_context, sftp_host, ssh_login_args};
use crate::jump_proxy::nested_proxy_command;
use crate::sftp_browser::{SecretFileGuard, resolve_effective_username};
use crate::vault::VaultState;

/// How long closing a browser waits for its transfers to stop and remove their partial files.
const TRANSFER_STOP_TIMEOUT: Duration = Duration::from_secs(6);
/// How long `ssh` gets to log out before it is killed.
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(2);
/// The longest that closing a browser takes.
pub(crate) const CLOSE_TIMEOUT: Duration = TRANSFER_STOP_TIMEOUT.saturating_add(LOGOUT_TIMEOUT);
/// How long output may keep coming after an `sftp` process has ended.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
/// Longest path `ssh` can listen on: `sun_path` on macOS without its NUL, less the 17 characters
/// `ssh` appends while it creates the socket.
const MAX_CONTROL_PATH: usize = 103 - 17;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The connections of the open SFTP browsers, by browser. `None` marks a browser that was closed,
/// so that a request still on its way cannot connect again.
#[derive(Default)]
pub(crate) struct SftpSessions(Mutex<HashMap<String, Option<Arc<SftpSession>>>>);

impl SftpSessions {
    pub(crate) fn get(
        &self,
        browser_id: &str,
        connection_id: &str,
    ) -> Result<Arc<SftpSession>, String> {
        let mut open = lock(&self.0);
        match open.get(browser_id) {
            Some(Some(session)) => Ok(Arc::clone(session)),
            Some(None) => Err("This SFTP browser was closed".to_string()),
            None => {
                let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
                let session = Arc::new(SftpSession::new(cm, connection_id));
                open.insert(browser_id.to_string(), Some(Arc::clone(&session)));
                drop(open);
                Ok(session)
            }
        }
    }

    /// Stops the transfers of a browser and ends its connection.
    pub(crate) async fn close(&self, browser_id: &str) {
        let session = lock(&self.0).insert(browser_id.to_string(), None).flatten();
        if let Some(session) = session {
            session.close().await;
        }
    }

    pub(crate) fn any_open(&self) -> bool {
        lock(&self.0).values().any(Option::is_some)
    }

    pub(crate) async fn close_all(&self) {
        let sessions: Vec<_> = lock(&self.0)
            .values_mut()
            .filter_map(Option::take)
            .collect();
        for session in &sessions {
            session.stop();
        }
        for session in sessions {
            session.close().await;
        }
    }

    /// Cancels a running transfer, whichever browser it belongs to.
    pub(crate) fn cancel_transfer(&self, transfer_id: &str) -> bool {
        lock(&self.0)
            .values()
            .flatten()
            .any(|session| session.cancel_transfer(transfer_id))
    }
}

/// Set once when a transfer has to stop.
#[derive(Clone)]
pub(crate) struct Cancel(Arc<watch::Sender<bool>>);

impl Cancel {
    pub(crate) fn new() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }

    pub(crate) fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub(crate) async fn cancelled(&self) {
        // The sender lives in `self`, so this only returns once the value is true.
        let _ = self.0.subscribe().wait_for(|stop| *stop).await;
    }
}

/// Keeps a transfer known to its session while it runs.
pub(crate) struct TransferGuard<'a> {
    session: &'a SftpSession,
    id: String,
    pub(crate) cancel: Cancel,
}

impl Drop for TransferGuard<'_> {
    fn drop(&mut self) {
        lock(&self.session.transfers).remove(&self.id);
    }
}

/// Why a transfer script did not run to its end.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ScriptError {
    Cancelled,
    Failed(String),
}

/// One piece of what `sftp` prints during a transfer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ScriptLine {
    /// `sftp` starts a command of the script.
    Command(String),
    Progress {
        percent: u8,
        rate: String,
    },
}

enum Target {
    Connection {
        cm: Box<ConfigManager>,
        connection_id: String,
    },
    /// A local `sftp-server`, without `ssh`.
    #[cfg(all(test, unix))]
    LocalServer {
        program: PathBuf,
        /// Kilobits per second.
        speed_limit: Option<u32>,
    },
}

/// The arguments and secrets that let `ssh` or `sftp` reach a server.
struct Login {
    options: Vec<String>,
    port: u16,
    destination: String,
    /// The destination as the `sftp` program takes it.
    sftp_destination: String,
    env: Vec<(String, Zeroizing<String>)>,
    secrets: SecretFileGuard,
}

impl Login {
    fn command(&self, program: &str) -> Command {
        let mut cmd = rustconn_core::proc::quiet(Command::new(program));
        for (key, value) in &self.env {
            cmd.env(key, value.as_str());
        }
        cmd
    }
}

struct Master {
    child: Child,
    stdin: Option<ChildStdin>,
    socket: PathBuf,
}

impl Master {
    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    async fn close(mut self) {
        drop(self.stdin.take());
        let _ = tokio::time::timeout(LOGOUT_TIMEOUT, self.child.wait()).await;
    }
}

impl Drop for Master {
    fn drop(&mut self) {
        // `ssh` removes the socket when it exits, unless it is killed.
        let _ = std::fs::remove_file(&self.socket);
    }
}

#[derive(Default)]
struct Link {
    master: Option<Master>,
    /// The server refused to share the connection.
    separate: bool,
}

/// The connection of one SFTP browser.
pub(crate) struct SftpSession {
    target: Target,
    link: tokio::sync::Mutex<Link>,
    transfers: Mutex<HashMap<String, Cancel>>,
    closed: AtomicBool,
}

impl SftpSession {
    pub(crate) fn new(cm: ConfigManager, connection_id: &str) -> Self {
        Self::with_target(Target::Connection {
            cm: Box::new(cm),
            connection_id: connection_id.to_string(),
        })
    }

    #[cfg(all(test, unix))]
    pub(crate) fn local(program: PathBuf, speed_limit: Option<u32>) -> Self {
        Self::with_target(Target::LocalServer {
            program,
            speed_limit,
        })
    }

    fn with_target(target: Target) -> Self {
        Self {
            target,
            link: tokio::sync::Mutex::default(),
            transfers: Mutex::default(),
            closed: AtomicBool::new(false),
        }
    }

    /// The folder the connection is set to open in.
    pub(crate) fn initial_path(&self) -> Option<String> {
        match &self.target {
            Target::Connection { cm, connection_id } => {
                crate::sftp_browser::connection_initial_remote_path_with_cm(cm, connection_id)
            }
            #[cfg(all(test, unix))]
            Target::LocalServer { .. } => None,
        }
    }

    pub(crate) fn start_transfer(&self, id: &str) -> TransferGuard<'_> {
        let cancel = Cancel::new();
        lock(&self.transfers).insert(id.to_string(), cancel.clone());
        // Closing cancels the transfers it finds, so one that starts now has to look.
        if self.closed.load(Ordering::SeqCst) {
            cancel.cancel();
        }
        TransferGuard {
            session: self,
            id: id.to_string(),
            cancel,
        }
    }

    pub(crate) fn cancel_transfer(&self, id: &str) -> bool {
        let cancel = lock(&self.transfers).get(id).cloned();
        cancel.as_ref().inspect(|c| c.cancel()).is_some()
    }

    /// Refuses new connections and tells the transfers to stop.
    fn stop(&self) {
        self.closed.store(true, Ordering::SeqCst);
        for cancel in lock(&self.transfers).values() {
            cancel.cancel();
        }
    }

    pub(crate) async fn close(&self) {
        self.stop();
        let stopped = async {
            while !lock(&self.transfers).is_empty() {
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        };
        let _ = tokio::time::timeout(TRANSFER_STOP_TIMEOUT, stopped).await;
        let master = self.link.lock().await.master.take();
        if let Some(master) = master {
            master.close().await;
        }
    }

    /// Runs `sftp` commands and returns what they print. The first one that fails ends the batch,
    /// unless it starts with `-`. A folder that cannot be read is an error too.
    pub(crate) async fn run_batch(
        &self,
        vault: &VaultState,
        batch: &str,
    ) -> Result<String, String> {
        match self.run_listing(vault, batch).await? {
            (_, Some(error)) => Err(error),
            (output, None) => Ok(output),
        }
    }

    /// Like `run_batch`, but a folder that `ls` could not read is told next to the output: one
    /// where files can only be left is of use all the same.
    pub(crate) async fn run_listing(
        &self,
        vault: &VaultState,
        batch: &str,
    ) -> Result<(String, Option<String>), String> {
        let mut may_retry = true;
        loop {
            let (mut cmd, _secrets) = self.sftp_command(vault, "-").await?;
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let mut child = cmd
                .spawn()
                .map_err(|e| format!("Failed to start OpenSSH sftp client: {e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                let commands = batch.as_bytes().to_vec();
                // In a task of its own: a long batch fills the pipe while `sftp` waits for its
                // output to be read. An error here means that `sftp` ended, which is seen below.
                tokio::spawn(async move {
                    let _ = stdin.write_all(&commands).await;
                    let _ = stdin.shutdown().await;
                });
            }
            let output = child
                .wait_with_output()
                .await
                .map_err(|e| format!("SFTP execution failed: {e}"))?;
            if output.status.success() {
                let printed = String::from_utf8_lossy(&output.stdout).into_owned();
                return Ok((printed, unread_folder(&output.stderr)));
            }
            // `sftp` prints each command before it runs it: no output, nothing done.
            if may_retry && output.stdout.is_empty() && self.can_connect_again().await {
                may_retry = false;
                continue;
            }
            return Err(error_text(&output.stderr)
                .unwrap_or_else(|| format!("SFTP command exited with status {}", output.status)));
        }
    }

    /// Runs a transfer script, reporting each command and its progress until it ends or is
    /// cancelled.
    pub(crate) async fn run_script(
        &self,
        vault: &VaultState,
        script: &str,
        cancel: &Cancel,
        mut on_line: impl FnMut(ScriptLine) + Send,
    ) -> Result<(), ScriptError> {
        let failed = ScriptError::Failed;
        let file = script_file(script).map_err(failed)?;
        let path = file.0[0].display().to_string();
        let mut may_retry = true;
        loop {
            let access = self.sftp_command(vault, &path);
            let (cmd, _secrets) = tokio::select! {
                access = access => access.map_err(failed)?,
                () = cancel.cancelled() => return Err(ScriptError::Cancelled),
            };
            let mut running = spawn_with_meter(&cmd).map_err(failed)?;
            let mut output = ScriptOutput::default();
            let mut exit = None;
            let mut cancelled = false;
            loop {
                tokio::select! {
                    chunk = running.output.recv() => match chunk {
                        Some(chunk) => output.feed(&chunk, &mut on_line),
                        None => break,
                    },
                    status = &mut running.exit, if exit.is_none() => {
                        exit = Some(status.unwrap_or(false));
                        break;
                    }
                    () = cancel.cancelled() => {
                        running.kill().await;
                        exit = Some(false);
                        cancelled = true;
                        break;
                    }
                }
            }
            let success = match exit {
                Some(success) => success,
                None => (&mut running.exit).await.unwrap_or(false),
            };
            drop(running.pty.take());
            let _ = tokio::time::timeout(DRAIN_TIMEOUT, async {
                while let Some(chunk) = running.output.recv().await {
                    output.feed(&chunk, &mut on_line);
                }
            })
            .await;
            if cancelled {
                return Err(ScriptError::Cancelled);
            }
            if success {
                return Ok(());
            }
            if may_retry && !output.ran_command && self.can_connect_again().await {
                may_retry = false;
                continue;
            }
            return Err(ScriptError::Failed(output.error()));
        }
    }

    /// Called when `sftp` ended before its first command: whether another try can go better.
    async fn can_connect_again(&self) -> bool {
        let mut link = self.link.lock().await;
        let Some(master) = link.master.as_mut() else {
            return false;
        };
        if master.is_running() {
            // The connection is up, but the server takes no more sessions on it.
            let first = !link.separate;
            link.separate = true;
            first
        } else {
            link.master = None;
            true
        }
    }

    /// The `sftp` command that reads its commands from `batch`, with the secrets it needs.
    async fn sftp_command(
        &self,
        vault: &VaultState,
        batch: &str,
    ) -> Result<(Command, Option<SecretFileGuard>), String> {
        let (mut cmd, secrets) = match &self.target {
            Target::Connection { cm, connection_id } => {
                if let Some(socket) = self.shared_socket(cm, vault, connection_id).await? {
                    let mut cmd = rustconn_core::proc::quiet(Command::new("sftp"));
                    cmd.args(["-F", "none"])
                        .arg("-o")
                        .arg(format!("ControlPath={}", socket.display()))
                        // Without the socket `ssh` would connect by itself, by another route.
                        .args(["-o", "ProxyCommand=false", "-o", "BatchMode=yes"])
                        .args(["-b", batch, "nook"]);
                    (cmd, None)
                } else {
                    let login = login(cm, vault, connection_id).await?;
                    let mut cmd = login.command("sftp");
                    cmd.args(&login.options);
                    if login.port != 22 {
                        cmd.arg("-P").arg(login.port.to_string());
                    }
                    cmd.args(["-b", batch]).arg(&login.sftp_destination);
                    (cmd, Some(login.secrets))
                }
            }
            #[cfg(all(test, unix))]
            Target::LocalServer {
                program,
                speed_limit,
            } => {
                let mut cmd = rustconn_core::proc::quiet(Command::new("sftp"));
                if let Some(limit) = speed_limit {
                    cmd.arg("-l").arg(limit.to_string());
                }
                cmd.args(["-b", batch, "-D"]).arg(program);
                (cmd, None)
            }
        };
        // Without a UTF-8 locale, as from the Finder, `sftp` escapes non-ASCII file names.
        for (key, value) in crate::locale_env::utf8_locale_overrides() {
            cmd.env(key, value);
        }
        Ok((cmd, secrets))
    }

    /// The socket of the shared connection, which is opened if needed. `None` when every
    /// operation has to connect by itself.
    async fn shared_socket(
        &self,
        cm: &ConfigManager,
        vault: &VaultState,
        connection_id: &str,
    ) -> Result<Option<PathBuf>, String> {
        let mut link = self.link.lock().await;
        if cfg!(not(unix)) || link.separate {
            return Ok(None);
        }
        if let Some(master) = link.master.as_mut()
            && master.is_running()
        {
            return Ok(Some(master.socket.clone()));
        }
        link.master = None;
        let master = self
            .open_master(login(cm, vault, connection_id).await?)
            .await?;
        let socket = master.socket.clone();
        link.master = Some(master);
        drop(link);
        Ok(Some(socket))
    }

    async fn open_master(&self, login: Login) -> Result<Master, String> {
        let socket = control_path();
        let mut cmd = login.command("ssh");
        // First, because `ssh` keeps the first value it gets for an option.
        for option in [
            "ControlMaster=yes",
            "ControlPersist=no",
            "ForwardX11=no",
            "ForwardAgent=no",
            "PermitLocalCommand=no",
            "ClearAllForwardings=yes",
        ] {
            cmd.args(["-o", option]);
        }
        cmd.arg("-o")
            .arg(format!("ControlPath={}", socket.display()))
            .args(&login.options)
            .args(["-p", &login.port.to_string(), "-s", "--"])
            .arg(&login.destination)
            .arg("sftp")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start OpenSSH ssh client: {e}"))?;
        // Read for as long as `ssh` runs, or it would block on a full pipe.
        let mut stderr = child.stderr.take();
        let messages = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&messages);
        let reader = tokio::spawn(async move {
            let mut buffer = [0_u8; 1024];
            while let Some(stream) = stderr.as_mut()
                && let Ok(n @ 1..) = stream.read(&mut buffer).await
            {
                let mut kept = lock(&kept);
                if kept.len() < 16 * 1024 {
                    kept.extend_from_slice(&buffer[..n]);
                }
            }
        });
        let mut master = Master {
            stdin: child.stdin.take(),
            child,
            socket,
        };
        // `ssh` creates the socket once it is logged in.
        while !master.socket.exists() {
            if self.closed.load(Ordering::SeqCst) {
                return Err("This SFTP browser was closed".to_string());
            }
            if !master.is_running() {
                let _ = tokio::time::timeout(DRAIN_TIMEOUT, reader).await;
                let text = error_text(&lock(&messages));
                return Err(text.unwrap_or_else(|| "The SSH connection was closed".to_string()));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        // The password files go now: `login.secrets` is dropped here.
        drop(login.secrets);
        Ok(master)
    }
}

#[cfg(test)]
pub(crate) async fn login_options(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
) -> Result<Vec<String>, String> {
    Ok(login(cm, vault, connection_id).await?.options)
}

/// Collects what `ssh` needs to log in to a saved connection, through its jump hosts.
async fn login(
    cm: &ConfigManager,
    vault: &VaultState,
    connection_id: &str,
) -> Result<Login, String> {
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
        .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
    crate::port_check::just_found(target_id)?;

    let vault_creds = vault
        .resolve_for_connection(conn, &groups, &settings)
        .await
        .ok()
        .flatten();
    let username = resolve_effective_username(conn, &groups)
        .or_else(|| vault_creds.as_ref().and_then(|c| c.username.clone()));

    // The options of the connection come first: OpenSSH keeps the first value.
    let mut options = ssh_login_args(conn, &groups);
    let mut option = |value: String| options.extend(["-o".to_string(), value]);
    option("ConnectTimeout=12".to_string());
    option("ServerAliveInterval=5".to_string());
    option("ServerAliveCountMax=2".to_string());
    option("StrictHostKeyChecking=yes".to_string());

    let jump = build_jump_launch_context(conn, &connections, &groups, &settings.network)?;
    let JumpHops { hops, passwords } =
        crate::resolve_jump_hops(jump.as_ref(), &groups, &settings, vault).await?;
    if !hops.is_empty() {
        // Not `-J`: its `ssh` would inherit the askpass helper of the target.
        let proxy = nested_proxy_command(&hops, 0, hops.len(), false);
        option(format!("ProxyCommand={proxy}"));
    }

    Box::pin(crate::port_knock::knock_on_the_way(
        conn,
        &groups,
        jump.as_ref(),
    ))
    .await;

    let password = vault_creds.and_then(|c| c.password);
    // `BatchMode=yes`, which `sftp -b` turns on by itself, disables SSH_ASKPASS.
    option(format!(
        "BatchMode={}",
        if password.is_some() { "no" } else { "yes" }
    ));
    if password.is_some() {
        option("NumberOfPasswordPrompts=1".to_string());
    }

    if password.is_some() {
        let mut args = options.clone();
        args.extend(["-p".to_string(), conn.port.to_string(), "--".to_string()]);
        args.push(conn.host.clone());
        if let Some(proxy) = crate::host_key::proxy_without_password(&args).await {
            options.splice(0..0, ["-o".to_string(), format!("ProxyCommand={proxy}")]);
        }
    }

    let script = password
        .as_ref()
        .and_then(|_| ssh_askpass::helper_script(AskpassSlot::Target).ok());
    let target = password.as_ref().zip(script.as_deref());
    let (secret_env, cleanup_paths): (Vec<Zeroizing<String>>, _) =
        ssh_askpass::child_env(&passwords, target);
    let secrets = SecretFileGuard(cleanup_paths);
    let mut env: Vec<_> = secret_env
        .iter()
        .filter_map(|entry| entry.split_once('='))
        .map(|(key, value)| (key.to_string(), Zeroizing::new(value.to_string())))
        .collect();
    let agent_socket = resolve_ssh_agent_socket(conn, &groups);
    for (key, value) in agent_env_vars(agent_socket.as_deref()) {
        env.push((key.to_string(), Zeroizing::new(value)));
    }

    crate::inventory::refuse_option_as_destination(&conn.host, username.as_deref())?;
    let at = |host: String| match &username {
        Some(user) => format!("{user}@{host}"),
        None => host,
    };
    Ok(Login {
        options,
        port: conn.port,
        destination: at(conn.host.clone()),
        sftp_destination: at(sftp_host(&conn.host)),
        env,
        secrets,
    })
}

/// A new path for the socket of a shared connection, short enough to listen on.
fn control_path() -> PathBuf {
    let id = Uuid::new_v4().simple().to_string();
    let name = format!("nook-ssh-{}-{}", std::process::id(), &id[..8]);
    // `ssh` reads the path from an option: no blanks, quotes or `%`.
    let is_plain = |path: &Path| {
        path.to_str().is_some_and(|p| {
            p.len() <= MAX_CONTROL_PATH
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(&b))
        })
    };
    rustconn_core::secret_file_dir()
        .map(|dir| dir.join(&name))
        .filter(|path| is_plain(path))
        // `ssh` makes the socket accessible to its owner only.
        .unwrap_or_else(|| Path::new("/tmp").join(name))
}

/// Writes the script of a transfer where `sftp` reads it. Not on standard input: that is a
/// terminal here, which cuts long lines.
fn script_file(script: &str) -> Result<SecretFileGuard, String> {
    private_temp_file("script", script.as_bytes())
        .map_err(|e| format!("Failed to prepare the transfer: {e}"))
}

/// Creates a temporary file that no other local user can read. It goes with the guard.
pub(crate) fn private_temp_file(kind: &str, content: &[u8]) -> std::io::Result<SecretFileGuard> {
    use std::io::Write;

    let path = std::env::temp_dir().join(format!("nook-sftp-{kind}-{}", Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&path)?;
    let guard = SecretFileGuard(vec![path]);
    file.write_all(content)?;
    Ok(guard)
}

struct Running {
    output: mpsc::UnboundedReceiver<Vec<u8>>,
    /// Whether the process ended with success.
    exit: tokio::task::JoinHandle<bool>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pty: Option<Box<dyn MasterPty + Send>>,
}

impl Running {
    async fn kill(&mut self) {
        let _ = self.killer.kill();
        drop(self.pty.take());
        let _ = tokio::time::timeout(LOGOUT_TIMEOUT, &mut self.exit).await;
    }
}

/// Starts `sftp` in a terminal of its own: it draws its progress meter nowhere else.
#[cfg(unix)]
fn spawn_with_meter(cmd: &Command) -> Result<Running, String> {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};

    let cmd = cmd.as_std();
    let mut builder = CommandBuilder::new(cmd.get_program());
    builder.args(cmd.get_args());
    for (key, value) in cmd.get_envs() {
        match value {
            Some(value) => builder.env(key, value),
            None => builder.env_remove(key),
        }
    }
    let size = PtySize {
        rows: 24,
        cols: 200,
        pixel_width: 0,
        pixel_height: 0,
    };
    let pair = native_pty_system()
        .openpty(size)
        .map_err(|e| format!("Failed to open PTY: {e}"))?;
    let child = pair
        .slave
        .spawn_command(builder)
        .map_err(|e| format!("Failed to start OpenSSH sftp client: {e}"))?;
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| format!("Failed to read from sftp: {e}"))?;
    Ok(watch_process(child, vec![reader], Some(pair.master)))
}

/// Windows: the terminal emulation there rewrites the output, so there is no meter, only the
/// commands as they run.
#[cfg(not(unix))]
fn spawn_with_meter(cmd: &Command) -> Result<Running, String> {
    let cmd = cmd.as_std();
    let mut copy = rustconn_core::proc::quiet(std::process::Command::new(cmd.get_program()));
    copy.args(cmd.get_args())
        .envs(cmd.get_envs().filter_map(|(k, v)| Some((k, v?))))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = copy
        .spawn()
        .map_err(|e| format!("Failed to start OpenSSH sftp client: {e}"))?;
    let mut readers: Vec<Box<dyn Read + Send>> = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        readers.push(Box::new(stdout));
    }
    if let Some(stderr) = child.stderr.take() {
        readers.push(Box::new(stderr));
    }
    Ok(watch_process(Box::new(child), readers, None))
}

fn watch_process(
    mut child: Box<dyn portable_pty::Child + Send + Sync>,
    readers: Vec<Box<dyn Read + Send>>,
    pty: Option<Box<dyn MasterPty + Send>>,
) -> Running {
    let (sender, output) = mpsc::unbounded_channel();
    for mut reader in readers {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut buffer = [0_u8; 4096];
            while let Ok(n @ 1..) = reader.read(&mut buffer) {
                if sender.send(buffer[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    let killer = child.clone_killer();
    let exit =
        tokio::task::spawn_blocking(move || child.wait().is_ok_and(|status| status.success()));
    Running {
        output,
        exit,
        killer,
        pty,
    }
}

/// Splits the output of a transfer into commands, progress and messages.
#[derive(Default)]
struct ScriptOutput {
    pending: Vec<u8>,
    /// The pending text follows a carriage return: only the meter rewrites its line.
    rewrites_line: bool,
    ran_command: bool,
    /// What was printed since the last command.
    messages: Vec<String>,
}

impl ScriptOutput {
    fn feed(&mut self, chunk: &[u8], on_line: &mut impl FnMut(ScriptLine)) {
        for &byte in chunk {
            if matches!(byte, b'\r' | b'\n') {
                let text = std::mem::take(&mut self.pending);
                self.finish(String::from_utf8_lossy(&text).trim(), on_line);
                self.rewrites_line = byte == b'\r';
            } else {
                self.pending.push(byte);
            }
        }
        // The meter ends its text only when it writes the next one, a second later.
        if self.rewrites_line
            && let Some(progress) = parse_progress(&String::from_utf8_lossy(&self.pending))
        {
            on_line(progress);
        }
    }

    fn finish(&mut self, text: &str, on_line: &mut impl FnMut(ScriptLine)) {
        if text.is_empty() {
            return;
        }
        if self.rewrites_line
            && let Some(progress) = parse_progress(text)
        {
            on_line(progress);
        } else if let Some(command) = text.strip_prefix("sftp> ").filter(|_| !self.rewrites_line) {
            self.ran_command = true;
            self.messages.clear();
            on_line(ScriptLine::Command(command.to_string()));
        } else {
            self.messages.push(text.to_string());
        }
    }

    fn error(&self) -> String {
        error_text(self.messages.join("\n").as_bytes())
            .unwrap_or_else(|| "The transfer stopped without an error message".to_string())
    }
}

/// Reads `name   58%  174MB 173.4MB/s   00:00 ETA`.
fn parse_progress(text: &str) -> Option<ScriptLine> {
    // From the end, because the name may hold anything.
    let mut fields = text.split_whitespace().rev();
    let mut rate = None;
    let percent = fields.by_ref().find_map(|field| {
        if field.ends_with("/s") {
            rate = Some(field.to_string());
        }
        rate.as_ref()?;
        field.strip_suffix('%')?.parse().ok()
    })?;
    (percent <= 100).then_some(ScriptLine::Progress {
        percent,
        rate: rate?,
    })
}

/// The folder that `ls` could not read: `sftp` says so, shows it as empty and ends well.
fn unread_folder(stderr: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().map(str::trim).find(|line| {
        // The second one is of OpenSSH before 9.
        line.starts_with("remote readdir(\"") || line.starts_with("Couldn't read directory: ")
    })?;
    let denied = line
        .strip_prefix("remote readdir(\"")
        .and_then(|rest| rest.strip_suffix("\"): Permission denied"));
    Some(denied.map_or_else(
        || line.to_string(),
        |folder| format!("The server does not let you read the folder \"{folder}\""),
    ))
}

fn error_text(output: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(output)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" — ");
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(chunks: &[&[u8]]) -> (Vec<ScriptLine>, ScriptOutput) {
        let mut lines = Vec::new();
        let mut output = ScriptOutput::default();
        for chunk in chunks {
            output.feed(chunk, &mut |line| lines.push(line));
        }
        (lines, output)
    }

    fn progress(percent: u8, rate: &str) -> ScriptLine {
        ScriptLine::Progress {
            percent,
            rate: rate.to_string(),
        }
    }

    #[test]
    fn progress_is_read_from_the_meter_as_it_is_drawn() {
        let (lines, _) = read(&[
            b"sftp> get \"/srv/a\" \"/tmp/a\"\r\n",
            b"\ra          0%    0     0.0KB/s   --:-- ETA",
            b"\ra         58%  174MB 173.",
            b"4MB/s   00:00 ETA",
            b"\ra        100%  300MB 175.8MB/s   00:01    \r\n",
        ]);
        assert_eq!(
            lines[0],
            ScriptLine::Command("get \"/srv/a\" \"/tmp/a\"".to_string())
        );
        assert!(lines.contains(&progress(58, "173.4MB/s")));
        assert_eq!(lines.last(), Some(&progress(100, "175.8MB/s")));
    }

    #[test]
    fn a_file_name_is_not_taken_for_the_meter_or_for_a_command() {
        let (lines, _) = read(&[
            b"\r50% of 9MB/s   7%  1MB   2.0MB/s 00:09 ETA",
            b"\rsftp> put x     8%  1MB   2.0MB/s 00:09 ETA\r\n",
        ]);
        assert!(lines.contains(&progress(7, "2.0MB/s")));
        assert!(!lines.iter().any(|l| matches!(l, ScriptLine::Command(_))));
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_an_error() {
        let read = |text: &str| unread_folder(text.as_bytes());
        assert_eq!(
            read("Warning: hello\r\nremote readdir(\"/root\"): Permission denied\r\n").as_deref(),
            Some("The server does not let you read the folder \"/root\"")
        );
        assert_eq!(
            read("Couldn't read directory: Failure\n").as_deref(),
            Some("Couldn't read directory: Failure")
        );
        assert_eq!(read("Welcome to the server\n"), None);
    }

    #[test]
    fn the_error_is_what_follows_the_last_command() {
        let (_, output) = read(&[
            b"sftp> progress\r\nProgress meter enabled\r\n",
            b"sftp> get \"/x\" \"/tmp/x\"\r\nFile \"/x\" not found.\r\r\n",
        ]);
        assert!(output.ran_command);
        assert_eq!(output.error(), "File \"/x\" not found.");
    }

    #[test]
    fn the_control_path_is_short_and_needs_no_quotes() {
        let path = control_path().display().to_string();
        assert!(
            path.len() <= MAX_CONTROL_PATH.max("/tmp/".len() + 30),
            "{path}"
        );
        assert!(!path.contains([' ', '%', '"']), "{path}");
    }

    #[test]
    fn a_closed_browser_cannot_connect_again() {
        let sessions = SftpSessions::default();
        lock(&sessions.0).insert("tab".to_string(), None);
        assert!(sessions.get("tab", "id").is_err());
    }

    /// An `sshd` that runs as the current user, on a port of its own.
    #[cfg(unix)]
    struct Sshd {
        process: std::process::Child,
        dir: PathBuf,
        port: u16,
    }

    #[cfg(unix)]
    impl Drop for Sshd {
        fn drop(&mut self) {
            let _ = self.process.kill();
            let _ = self.process.wait();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[cfg(unix)]
    impl Sshd {
        /// The free port may be taken by another test before sshd has it, so
        /// this tries a few.
        fn start(extra: &str) -> Option<Self> {
            (0..5).find_map(|_| Self::try_start(extra))
        }

        /// Whether the test server itself answers, and not just anything on its port.
        fn answers(&mut self) -> bool {
            let mut greeting = [0; 4];
            matches!(self.process.try_wait(), Ok(None))
                && std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok_and(|mut stream| {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .is_ok()
                        && stream.read_exact(&mut greeting).is_ok()
                })
                && &greeting == b"SSH-"
        }

        fn try_start(extra: &str) -> Option<Self> {
            use std::process::Command as Run;

            let sshd = Path::new("/usr/sbin/sshd");
            if !sshd.exists() {
                tracing::warn!("skipped: no sshd");
                return None;
            }
            let dir = std::env::temp_dir().join(format!("nook-sshd-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).expect("create");
            for key in ["host", "user"] {
                let made = Run::new("ssh-keygen")
                    .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                    .arg(dir.join(key))
                    .status()
                    .expect("ssh-keygen");
                assert!(made.success());
            }
            let port = std::net::TcpListener::bind("127.0.0.1:0")
                .and_then(|l| l.local_addr())
                .expect("free port")
                .port();
            let d = dir.display();
            let config = format!(
                "ListenAddress 127.0.0.1:{port}\nHostKey {d}/host\nPidFile none\n\
                 AuthorizedKeysFile {d}/user.pub\nStrictModes no\nUsePAM no\n\
                 Subsystem sftp internal-sftp\nLogLevel VERBOSE\n{extra}\n"
            );
            std::fs::write(dir.join("config"), config).expect("config");
            let host = std::fs::read_to_string(dir.join("host.pub")).expect("host key");
            std::fs::write(dir.join("known"), format!("[127.0.0.1]:{port} {host}"))
                .expect("known hosts");
            let process = Run::new(sshd)
                .args(["-D", "-f"])
                .arg(dir.join("config"))
                .arg("-E")
                .arg(dir.join("log"))
                .spawn()
                .expect("sshd");
            let mut server = Self { process, dir, port };
            for _ in 0..100 {
                if server.answers() {
                    return Some(server);
                }
                if !matches!(server.process.try_wait(), Ok(None)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            tracing::warn!("sshd does not start here");
            None
        }

        fn session(&self) -> SftpSession {
            use rustconn_core::models::{Connection, ProtocolConfig, SshConfig, SshKeySource};

            let key = self.dir.join("user");
            let mut ssh = SshConfig {
                key_path: Some(key.clone()),
                key_source: SshKeySource::File { path: key },
                identities_only: true,
                ..SshConfig::default()
            };
            ssh.custom_options.insert(
                "UserKnownHostsFile".to_string(),
                self.dir.join("known").display().to_string(),
            );
            let mut conn = Connection::new(
                "Test".to_string(),
                "127.0.0.1".to_string(),
                self.port,
                ProtocolConfig::Ssh(ssh),
            );
            conn.username = std::env::var("USER").ok();
            let id = conn.id.to_string();
            let cm = ConfigManager::with_config_dir(self.dir.join("config-dir"));
            cm.save_connections(&[conn]).expect("save");
            SftpSession::new(cm, &id)
        }

        fn logins(&self) -> usize {
            std::fs::read_to_string(self.dir.join("log"))
                .expect("log")
                .matches("Accepted publickey")
                .count()
        }
    }

    #[tokio::test]
    async fn sftp_takes_an_ipv6_address_in_brackets_and_ssh_does_not() {
        use rustconn_core::models::{Connection, ProtocolConfig, SshConfig};

        let dir = std::env::temp_dir().join(format!("nook-ipv6-{}", Uuid::new_v4()));
        let cm = ConfigManager::with_config_dir(dir.clone());
        let mut conn = Connection::new(
            "Six".to_string(),
            "2001:db8::1".to_string(),
            22,
            ProtocolConfig::Sftp(SshConfig::default()),
        );
        conn.username = Some("ops".to_string());
        let id = conn.id.to_string();
        cm.save_connections(&[conn]).expect("save");
        let login = login(&cm, &VaultState::new(), &id).await.expect("login");
        assert_eq!(login.destination, "ops@2001:db8::1");
        assert_eq!(login.sftp_destination, "ops@[2001:db8::1]");
        let launch = crate::inventory::resolve_connection_launch_with_cm(&cm, &id).expect("launch");
        assert_eq!(
            launch.args.last().map(String::as_str),
            Some("ops@[2001:db8::1]")
        );
        assert_eq!(
            launch.ssh_args().last().map(String::as_str),
            Some("ops@2001:db8::1")
        );
        // "SSH Terminal" in its browser opens a shell instead.
        let shell = crate::inventory::resolve_connection_launch_internal(&cm, &id, true, true)
            .expect("shell");
        assert_eq!(shell.program, "ssh");
        assert_eq!(
            shell.args.last().map(String::as_str),
            Some("ops@2001:db8::1")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn sftp_knocks_before_it_logs_in() {
        use rustconn_core::connection::knock::KnockSequence;
        use rustconn_core::models::{Connection, ProtocolConfig, SshConfig};

        let door = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("door");
        let port = door.local_addr().expect("address").port();
        let dir = std::env::temp_dir().join(format!("nook-knock-{}", Uuid::new_v4()));
        let cm = ConfigManager::with_config_dir(dir.clone());
        let mut conn = Connection::new(
            "Closed".to_string(),
            "127.0.0.1".to_string(),
            22,
            ProtocolConfig::Sftp(SshConfig::default()),
        );
        conn.knock_sequence = Some(KnockSequence::from_tcp_ports(&[port]));
        let id = conn.id.to_string();
        cm.save_connections(&[conn]).expect("save");
        login(&cm, &VaultState::new(), &id).await.expect("login");
        let knocked = tokio::time::timeout(Duration::from_secs(1), door.accept()).await;
        assert!(matches!(knocked, Ok(Ok(_))), "nobody knocked");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_browser_logs_in_once_and_logs_out_when_it_closes() {
        let Some(server) = Sshd::start("") else {
            return;
        };
        let session = server.session();
        let vault = VaultState::new();
        // Two at once, as when a listing starts while another request connects.
        let (a, b) = tokio::join!(
            session.run_batch(&vault, "pwd\n"),
            session.run_batch(&vault, "pwd\n")
        );
        assert!(a.expect("first").contains("Remote working directory"));
        b.expect("second");
        session
            .run_script(&vault, "pwd\n", &Cancel::new(), |_| {})
            .await
            .expect("script");
        assert_eq!(server.logins(), 1);

        let socket = session
            .link
            .lock()
            .await
            .master
            .as_ref()
            .expect("up")
            .socket
            .clone();
        assert!(socket.exists());
        session.close().await;
        assert!(!socket.exists());
        assert!(session.run_batch(&vault, "pwd\n").await.is_err());
        assert_eq!(server.logins(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_lost_connection_is_opened_again() {
        let Some(server) = Sshd::start("") else {
            return;
        };
        let session = server.session();
        let vault = VaultState::new();
        session.run_batch(&vault, "pwd\n").await.expect("first");
        if let Some(master) = session.link.lock().await.master.as_mut() {
            master.child.start_kill().expect("kill");
        }
        session.run_batch(&vault, "pwd\n").await.expect("again");
        assert_eq!(server.logins(), 2);
        session.close().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_server_that_does_not_share_connections_still_works() {
        let Some(server) = Sshd::start("MaxSessions 1") else {
            return;
        };
        let session = server.session();
        let vault = VaultState::new();
        session.run_batch(&vault, "pwd\n").await.expect("batch");
        session
            .run_script(&vault, "pwd\n", &Cancel::new(), |_| {})
            .await
            .expect("script");
        assert_eq!(server.logins(), 3);
        session.close().await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_unknown_host_key_is_refused() {
        let Some(server) = Sshd::start("") else {
            return;
        };
        std::fs::write(server.dir.join("known"), "").expect("forget the key");
        let session = server.session();
        let error = session
            .run_batch(&VaultState::new(), "pwd\n")
            .await
            .expect_err("refused");
        assert!(error.contains("Host key verification failed"), "{error}");
        assert_eq!(server.logins(), 0);
    }
}
