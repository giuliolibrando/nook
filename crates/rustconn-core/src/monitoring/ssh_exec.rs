//! SSH command execution for monitoring
//!
//! Runs monitoring commands on remote hosts via `ssh` with `SSH_ASKPASS`
//! for password-authenticated connections. This uses a separate SSH process
//! (not the VTE terminal session) to avoid interfering with the user's
//! interactive shell.
//!
//! Password authentication uses the `SSH_ASKPASS` mechanism instead of
//! `sshpass`: a temporary script reads the password from an owner-only file
//! whose path is passed in the environment, and `SSH_ASKPASS_REQUIRE=force`
//! tells OpenSSH to use it even without a TTY. The password value never enters
//! the SSH process environment. This eliminates the `sshpass` external
//! dependency.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream::StreamExt;
use secrecy::SecretString;
use tokio::process::Command;

use crate::ssh_askpass::AskpassSlot;

/// Default timeout for SSH monitoring commands (seconds)
const SSH_EXEC_TIMEOUT_SECS: u64 = 10;

/// Directory that holds RustConn's SSH ControlMaster sockets.
///
/// Prefers `XDG_RUNTIME_DIR` (tmpfs, user-private, short path). On macOS the
/// fallback is `/tmp` rather than `$TMPDIR`: the latter is ~52 chars under
/// `/var/folders/...`, which alone eats half of the 104-byte socket path limit.
fn control_socket_dir() -> String {
    std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| {
        if cfg!(target_os = "macos") {
            "/tmp".to_string()
        } else {
            std::env::temp_dir().to_string_lossy().to_string()
        }
    })
}

/// Usable length of `sockaddr_un.sun_path`: 104 bytes on macOS, 108 on Linux,
/// minus the NUL terminator. The smaller value keeps paths portable.
const SOCKET_PATH_MAX: usize = 103;

/// Extra bytes OpenSSH appends while the multiplex master is being created.
///
/// `muxserver_listen()` binds `"{ControlPath}.{16 random chars}"` first and
/// only then renames it into place, so the path that actually reaches
/// `bind()` is a dot plus 16 characters longer than what we pass in.
const MUX_TEMP_SUFFIX_LEN: usize = 17;

/// What stands for no shared connection: OpenSSH for Windows cannot share one, and a path makes it
/// fail with "getsockname failed: Not a socket".
const NO_SHARED_CONNECTION: &str = "none";

/// Budget reserved for the `%r` (remote username) expansion.
///
/// SSH expands `%r` itself, so the length of the real username is unknown here
/// and a fixed budget is the only defence. Linux caps local usernames at 32
/// chars, cloud/IdP setups hand out UUIDs (36) and Entra ID hands out UPNs, so
/// the budget covers 48.
///
/// Raising it further is not free: the whole path must fit
/// [`SOCKET_PATH_MAX`], so a larger reserve pushes more hosts from the readable
/// form onto the digest form and eventually out of `XDG_RUNTIME_DIR` into
/// `/tmp` — where the socket is no longer user-private and the cleanup helpers
/// (which scan [`control_socket_dir`]) would stop finding it. 48 keeps the
/// digest form comfortably inside a runtime directory of up to 21 chars.
const USERNAME_RESERVE: usize = 48;

/// Length of the digest used when the readable form does not fit.
///
/// 12 hex chars = 48 bits of SHA-256: collision-free in practice for the
/// handful of hosts a single user connects to.
const HOST_DIGEST_LEN: usize = 12;

/// Worst-case length of a `ControlPath` template once SSH is done with it.
///
/// `%r` (2 chars) becomes a username of up to [`USERNAME_RESERVE`] chars, and
/// the master adds [`MUX_TEMP_SUFFIX_LEN`] bytes before renaming.
fn expanded_path_len(template: &str) -> usize {
    template.len() - "%r".len() + USERNAME_RESERVE + MUX_TEMP_SUFFIX_LEN
}

/// Returns a short, stable digest of `host:port` for use in a socket name.
///
/// Hostnames are hashed rather than truncated: two hosts sharing a long
/// prefix (`<uuid>-a.example.com` / `<uuid>-b.example.com`) must never end up
/// multiplexing over the same master connection.
fn host_digest(host: &str, port: u16) -> String {
    let key = format!("{host}\u{0}{port}");
    let digest = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
    let mut hex = hex::encode(digest.as_ref());
    hex.truncate(HOST_DIGEST_LEN);
    hex
}

/// Returns the SSH `ControlPath` for a given host/port combination.
///
/// This path is shared between the main VTE terminal SSH connection and the
/// monitoring SSH process. By using the same `ControlPath`, monitoring can
/// multiplex over the already-authenticated master connection, avoiding a
/// second key/passphrase prompt.
///
/// The result is guaranteed to stay within the Unix domain socket path limit
/// even after SSH expands `%r` and appends its temporary master suffix. Hosts
/// whose readable form would overflow are identified by a digest instead
/// (issue #239).
#[must_use]
pub fn ssh_control_path(host: &str, port: u16) -> String {
    if cfg!(windows) {
        return NO_SHARED_CONNECTION.to_string();
    }
    control_path_in(&control_socket_dir(), host, port)
}

/// Builds the `ControlPath` template inside `dir` (see [`ssh_control_path`]).
fn control_path_in(dir: &str, host: &str, port: u16) -> String {
    // Preferred, human-readable form: {dir}/rc-{host}-{port}-%r
    let readable = format!("{dir}/rc-{host}-{port}-%r");
    if expanded_path_len(&readable) <= SOCKET_PATH_MAX {
        return readable;
    }

    // Too long — fall back to a digest of host+port (also covers the port,
    // so it can be dropped from the name).
    let digest = host_digest(host, port);
    let hashed = format!("{dir}/rc-{digest}-%r");
    if expanded_path_len(&hashed) <= SOCKET_PATH_MAX {
        return hashed;
    }

    // Even the digest form does not fit, so the directory itself is the
    // problem (an unusually long XDG_RUNTIME_DIR). /tmp is the last resort.
    let fallback = format!("/tmp/rc-{digest}-%r");
    tracing::warn!(
        %dir,
        %fallback,
        "Runtime directory too long for an SSH ControlMaster socket, using /tmp"
    );
    fallback
}

/// Reports whether a ControlMaster socket for `host:port` is already present.
///
/// Used as a connect-time fast path (P4): when the master socket is already
/// there, a new SSH session multiplexes over it, so the pre-connect port check
/// is redundant (the TCP connection is already up) and no target-password
/// askpass file need be written (the master is already authenticated).
///
/// `ControlPath` contains `%r` (the remote user), which OpenSSH expands at
/// runtime, so the exact file name is not known here — this matches any socket
/// file sharing the path's prefix. It additionally requires the match to be a
/// Unix **socket**, not a stale regular file, so a leftover non-socket does not
/// trigger the fast path. It does **not** run `ssh -O check`: that would spawn
/// the very process the fast path exists to avoid, and a socket that is present
/// but dead is simply re-established by OpenSSH's own `ControlMaster=auto`
/// fallback — the only cost of a false positive is a skipped port check, which
/// `bypasses_direct_probe` connections already skip safely.
#[must_use]
pub fn control_socket_present(host: &str, port: u16) -> bool {
    let control_path = ssh_control_path(host, port);
    let prefix = control_path.replace("-%r", "-");
    socket_with_prefix_exists(&prefix)
}

/// Whether `prefix` starts the path of an existing Unix socket.
fn socket_with_prefix_exists(prefix: &str) -> bool {
    let Some(dir) = std::path::Path::new(prefix).parent() else {
        return false;
    };
    let Some(file_prefix) = std::path::Path::new(prefix).file_name() else {
        return false;
    };
    let file_prefix_str = file_prefix.to_string_lossy();

    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };

    entries.filter_map(Result::ok).any(|entry| {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(file_prefix_str.as_ref())
        {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt as _;
            entry.file_type().map(|ft| ft.is_socket()).unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

/// Closes the SSH ControlMaster socket for a given host/port.
///
/// Sends `ssh -O exit` to gracefully terminate the master connection.
/// Called when the last session to a host is closed or on application exit.
/// Errors are logged but not propagated (best-effort cleanup).
pub async fn close_control_socket(host: &str, port: u16, username: Option<&str>) {
    let control_path = ssh_control_path(host, port);

    let mut cmd = crate::proc::quiet(Command::new("ssh"));
    cmd.arg("-O").arg("exit");
    cmd.arg("-o").arg(format!("ControlPath={control_path}"));

    if port != 22 {
        cmd.arg("-p").arg(port.to_string());
    }

    let destination = if let Some(user) = username {
        format!("{user}@{host}")
    } else {
        host.to_string()
    };
    cmd.arg(&destination);

    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());

    match tokio::time::timeout(Duration::from_secs(3), cmd.output()).await {
        Ok(Ok(output)) => {
            if output.status.success() {
                tracing::debug!(%host, port, "ControlMaster socket closed");
            } else {
                tracing::debug!(%host, port, "ControlMaster socket already closed or not found");
            }
        }
        Ok(Err(e)) => {
            tracing::debug!(%host, port, error = %e, "Failed to close ControlMaster socket");
        }
        Err(_) => {
            tracing::debug!(%host, port, "Timeout closing ControlMaster socket");
        }
    }
}

/// Finds and closes all RustConn SSH ControlMaster sockets.
///
/// Scans the runtime directory (`XDG_RUNTIME_DIR` or system temp) for socket
/// files matching the `rc-*` naming pattern and sends `ssh -O exit` to each.
/// This is called on application exit to ensure no stale sockets linger,
/// regardless of session state (which may already be `Terminated` by the time
/// the GTK shutdown handler runs).
///
/// Errors are logged but not propagated (best-effort cleanup).
pub async fn close_all_control_sockets() {
    let dir = control_socket_dir();

    let Ok(entries) = std::fs::read_dir(&dir) else {
        tracing::debug!(dir, "Cannot read runtime directory for socket cleanup");
        return;
    };

    let socket_files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            // Match RustConn SSH sockets: rc-{host}-{port}-{username}
            // Exclude askpass scripts: rc-askpass-*
            if !name_str.starts_with("rc-") || name_str.starts_with("rc-askpass-") {
                return false;
            }
            // Only include actual Unix sockets (skip regular files that happen
            // to match the naming pattern).
            #[cfg(unix)]
            {
                use std::os::unix::fs::FileTypeExt;
                entry.file_type().map(|ft| ft.is_socket()).unwrap_or(false)
            }
            #[cfg(not(unix))]
            {
                true
            }
        })
        .collect();

    if socket_files.is_empty() {
        return;
    }

    tracing::debug!(
        count = socket_files.len(),
        "Closing RustConn SSH ControlMaster sockets on exit"
    );

    futures::stream::iter(socket_files.iter().map(|entry| {
        let path = entry.path();
        let path_str = path.to_string_lossy().to_string();
        async move {
            let mut cmd = crate::proc::quiet(Command::new("ssh"));
            cmd.arg("-O").arg("exit");
            cmd.arg("-o").arg(format!("ControlPath={path_str}"));
            // Use a dummy destination — ssh -O exit only needs the socket path
            // to identify the master, but requires a destination argument.
            // We use "_" as a placeholder (less likely to collide with a real
            // Host entry in ~/.ssh/config than "none" or "localhost").
            cmd.arg("_");
            cmd.stdout(std::process::Stdio::null());
            cmd.stderr(std::process::Stdio::null());

            match tokio::time::timeout(Duration::from_secs(3), cmd.output()).await {
                Ok(Ok(output)) => {
                    if output.status.success() {
                        tracing::debug!(socket = %path_str, "ControlMaster socket closed");
                    } else {
                        // Socket may already be stale — remove the file directly
                        let _ = std::fs::remove_file(&path);
                        tracing::debug!(
                            socket = %path_str,
                            "ControlMaster socket not responding, removed file"
                        );
                    }
                }
                Ok(Err(e)) => {
                    tracing::debug!(
                        socket = %path_str, error = %e,
                        "Failed to close ControlMaster socket"
                    );
                }
                Err(_) => {
                    // Timeout — force remove the stale socket file
                    let _ = std::fs::remove_file(&path);
                    tracing::debug!(
                        socket = %path_str,
                        "Timeout closing ControlMaster socket, removed file"
                    );
                }
            }
        }
    }))
    // Limit concurrency to avoid spawning too many ssh processes at once
    .buffer_unordered(10)
    .collect::<Vec<()>>()
    .await;
}

/// Checks all RustConn SSH ControlMaster sockets and removes only dead ones.
///
/// Unlike [`close_all_control_sockets`] (which unconditionally kills every
/// master), this function first probes each socket with `ssh -O check`. If the
/// master is still alive and responsive, the socket is left untouched. Only
/// sockets where `check` fails (master exited, TCP connection dead) are cleaned
/// up by removing the stale socket file.
///
/// This is the appropriate function to call on network-change events where the
/// route to the SSH host may not have changed (e.g. VPN connect/disconnect that
/// only adds/removes specific routes without affecting the default gateway).
///
/// # Returns
/// The number of stale sockets that were removed.
pub async fn close_dead_control_sockets() -> u32 {
    let dir = control_socket_dir();

    let Ok(entries) = std::fs::read_dir(&dir) else {
        tracing::debug!(dir, "Cannot read runtime directory for socket health check");
        return 0;
    };

    let socket_files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if !name_str.starts_with("rc-") || name_str.starts_with("rc-askpass-") {
                return false;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::FileTypeExt;
                entry.file_type().map(|ft| ft.is_socket()).unwrap_or(false)
            }
            #[cfg(not(unix))]
            {
                true
            }
        })
        .collect();

    if socket_files.is_empty() {
        return 0;
    }

    tracing::debug!(
        count = socket_files.len(),
        "Checking health of RustConn SSH ControlMaster sockets"
    );

    let removed = std::sync::atomic::AtomicU32::new(0);

    futures::stream::iter(socket_files.iter().map(|entry| {
        let path = entry.path();
        let path_str = path.to_string_lossy().to_string();
        let removed_ref = &removed;
        async move {
            // Probe the socket with `ssh -O check` — if the master is alive
            // and the underlying TCP connection is healthy, this returns exit 0.
            let mut cmd = crate::proc::quiet(Command::new("ssh"));
            cmd.arg("-O").arg("check");
            cmd.arg("-o").arg(format!("ControlPath={path_str}"));
            cmd.arg("_");
            cmd.stdout(std::process::Stdio::null());
            cmd.stderr(std::process::Stdio::null());

            match tokio::time::timeout(Duration::from_secs(3), cmd.output()).await {
                Ok(Ok(output)) if output.status.success() => {
                    // Master is alive — do not touch this socket
                    tracing::debug!(
                        socket = %path_str,
                        "ControlMaster socket is healthy, keeping alive"
                    );
                }
                Ok(Ok(_output)) => {
                    // `ssh -O check` failed → master is dead, remove stale file
                    let _ = std::fs::remove_file(&path);
                    removed_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    tracing::debug!(
                        socket = %path_str,
                        "ControlMaster socket is dead, removed stale file"
                    );
                }
                Ok(Err(e)) => {
                    tracing::debug!(
                        socket = %path_str, error = %e,
                        "Failed to check ControlMaster socket health"
                    );
                }
                Err(_) => {
                    // Timeout on check — master is likely stuck, remove socket
                    let _ = std::fs::remove_file(&path);
                    removed_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    tracing::debug!(
                        socket = %path_str,
                        "Timeout checking ControlMaster socket, removed stale file"
                    );
                }
            }
        }
    }))
    .buffer_unordered(10)
    .collect::<Vec<()>>()
    .await;

    let count = removed.load(std::sync::atomic::Ordering::Relaxed);
    if count > 0 {
        tracing::info!(
            removed = count,
            total = socket_files.len(),
            "Removed dead ControlMaster sockets after network change"
        );
    } else {
        tracing::debug!(
            total = socket_files.len(),
            "All ControlMaster sockets are healthy — no cleanup needed"
        );
    }
    count
}

/// RAII wrapper for the temporary `SSH_ASKPASS` script.
///
/// Deletes the script and the owner-only secret file when the last
/// `Arc<AskpassScript>` reference is dropped (i.e. when the monitoring session
/// ends and the factory closure is freed).
///
/// `script` is the helper OpenSSH runs; `secret_file` holds the password bytes.
/// The password lives in `secret_file`, not in the SSH process environment —
/// the env carries only its path. Both are torn down together, zeroizing the
/// secret file first.
struct AskpassScript {
    script: std::path::PathBuf,
    secret_file: std::path::PathBuf,
}

impl Drop for AskpassScript {
    fn drop(&mut self) {
        // Zeroize-then-unlink the secret file (it held the plaintext); the
        // script carries no secret, so a plain remove is enough.
        crate::ssh_tunnel::cleanup_askpass_script(&self.secret_file);
        if let Err(e) = std::fs::remove_file(&self.script) {
            tracing::debug!(
                path = %self.script.display(),
                error = %e,
                "Failed to clean up askpass script"
            );
        }
    }
}

/// Builds jump host arguments for the SSH monitoring command.
///
/// `-J` (ProxyJump) spawns a nested SSH process per hop that does NOT inherit
/// `-o` flags from the outer command, so a hop would fall back to the user's
/// `StrictHostKeyChecking` (usually `ask`) and could put the host-key question
/// to a desktop askpass, or to the monitoring password helper. This replaces
/// `-J` with a nested `ProxyCommand` that gives every hop
/// `StrictHostKeyChecking=yes` ([`HopHostKeys::KnownOnly`]). In Flatpak each
/// hop also gets the identity and the writable known_hosts file, which `-J`
/// would drop as well (issue #191 follow-up); outside it, as with `-J`, the
/// user's ssh config supplies them.
///
/// [`HopHostKeys::KnownOnly`]: crate::ssh_tunnel::HopHostKeys::KnownOnly
fn build_jump_host_args(cmd: &mut Command, jump_host: &str, identity_file: Option<&str>) {
    let flatpak_kh = crate::flatpak::get_flatpak_known_hosts_path();
    // The chain may carry several hops (`a,b,c`), target-first (RustConn's
    // internal order), which is the order the nested command takes.
    let hops: Vec<&str> = jump_host
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if hops.is_empty() {
        return;
    }
    let proxy_cmd = crate::ssh_tunnel::build_nested_proxy_command(
        &hops,
        identity_file.filter(|_| flatpak_kh.is_some()),
        flatpak_kh.as_deref(),
        crate::ssh_tunnel::HopHostKeys::KnownOnly,
    );
    tracing::debug!(
        protocol = "ssh",
        proxy_command = %proxy_cmd,
        "Using a ProxyCommand that refuses unknown host keys on every hop"
    );
    cmd.arg("-o").arg(format!(
        "ProxyCommand={}",
        crate::ssh_helper::proxy_command(proxy_cmd)
    ));
}

/// Creates the `SSH_ASKPASS` helper and the owner-only secret file for a
/// password, or `None` without a password or when they cannot be created.
fn make_askpass(password: Option<&SecretString>) -> Option<Arc<AskpassScript>> {
    match password {
        Some(pw) => match (
            crate::ssh_tunnel::create_tunnel_askpass_script(),
            crate::ssh_tunnel::create_tunnel_secret_file(pw),
        ) {
            (Ok(script), Ok(secret_file)) => Some(Arc::new(AskpassScript {
                script,
                secret_file,
            })),
            (script_result, secret_result) => {
                if let Ok(ref path) = script_result {
                    crate::ssh_tunnel::cleanup_askpass_script(path);
                }
                if let Ok(ref path) = secret_result {
                    crate::ssh_tunnel::cleanup_askpass_script(path);
                }
                let error = script_result
                    .err()
                    .or_else(|| secret_result.err())
                    .unwrap_or_default();
                tracing::error!(
                    %error,
                    "Failed to create SSH_ASKPASS helper; \
                     password auth will not work for monitoring"
                );
                None
            }
        },
        None => None,
    }
}

/// Where and how to reach the host a command runs on.
///
/// Holds no secret: a password travels separately, through the askpass file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecTarget {
    /// Remote hostname or IP.
    pub host: String,
    /// SSH port.
    pub port: u16,
    /// SSH user; `None` leaves it to ssh's own configuration.
    pub username: Option<String>,
    /// Path to the private key, if any.
    pub identity_file: Option<String>,
    /// Jump host chain, comma-separated, the hop nearest to the target first. This is the
    /// reverse of the order `-J` takes. A [`JumpProxy`] replaces it.
    pub jump_host: Option<String>,
    /// The connection's own ssh-agent socket, if any; the Settings socket and
    /// the rest follow [`crate::sftp::resolve_ssh_agent_socket`].
    pub agent_socket: Option<String>,
}

/// How a command authenticates besides a key or the agent.
#[derive(Clone, Copy)]
struct Auth<'a> {
    /// The askpass helper that hands ssh the password, when there is one.
    askpass: Option<&'a AskpassScript>,
    /// A password was given, even if its askpass helper could not be made:
    /// then ssh must not run in batch mode, which would refuse to ask.
    has_password: bool,
    /// `NAME=value` entries that lead the askpass helpers of the jump hosts to their passwords.
    hop_env: &'a [zeroize::Zeroizing<String>],
}

/// Ends ssh's options with `--`, then adds the destination and the command.
///
/// After `--` a host or user that starts with "-", from a hand-edited or
/// imported config, can only be the destination, never an option.
fn push_destination(cmd: &mut Command, target: &ExecTarget, command: &str) {
    let destination = if let Some(ref user) = target.username {
        format!("{user}@{}", target.host)
    } else {
        target.host.clone()
    };
    cmd.arg("--");
    cmd.arg(destination);
    cmd.arg(command);
}

/// The route to a target through its jump hosts, each with its own credentials.
#[derive(Debug, Clone)]
pub struct JumpProxy {
    /// The complete `ProxyCommand`. It must not ask anything, and must refuse unknown host keys.
    pub command: String,
    /// The passwords its askpass helpers release.
    pub passwords: Vec<(AskpassSlot, SecretString)>,
}

/// Time to reach the target through jump hosts, logging in to each of them included.
const PROXY_CONNECT_TIMEOUT_SECS: u64 = 15;

/// The `ssh` commands of one owner that are running now, each in its own process group.
#[derive(Debug, Default)]
struct RunningCommands(Mutex<RunningState>);

#[derive(Debug, Default)]
struct RunningState {
    closed: bool,
    groups: Vec<u32>,
}

impl RunningCommands {
    fn state(&self) -> std::sync::MutexGuard<'_, RunningState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Starts `cmd`, unless [`Self::close`] was called.
    fn spawn(
        &self,
        cmd: &mut Command,
    ) -> std::io::Result<(tokio::process::Child, CommandGroup<'_>)> {
        #[cfg(unix)]
        cmd.process_group(0);
        cmd.kill_on_drop(true);
        // Held while spawning, so that `close` cannot miss a command that is just starting.
        let mut state = self.state();
        if state.closed {
            return Err(std::io::Error::other("the session is closed"));
        }
        let child = cmd.spawn()?;
        let pid = child.id();
        state.groups.extend(pid);
        drop(state);
        let group = CommandGroup {
            running: self,
            pid,
            finished: false,
        };
        Ok((child, group))
    }

    /// Ends the running commands and refuses new ones.
    fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        for pid in state.groups.drain(..) {
            kill_group(pid);
        }
    }
}

/// Ends a command with the `ssh` processes of its jump hosts, unless it finished well.
///
/// `ssh` signals only the proxy it started, and one that is still connecting dies without passing
/// that on to the next.
struct CommandGroup<'a> {
    running: &'a RunningCommands,
    pid: Option<u32>,
    /// Set when the command succeeded: what is left then serves the shared connection.
    finished: bool,
}

impl Drop for CommandGroup<'_> {
    fn drop(&mut self) {
        let Some(pid) = self.pid else { return };
        let mut state = self.running.state();
        // Not there after `close`, which has already ended the group.
        let Some(index) = state.groups.iter().position(|p| *p == pid) else {
            return;
        };
        state.groups.swap_remove(index);
        drop(state);
        if !self.finished {
            kill_group(pid);
        }
    }
}

#[cfg(unix)]
fn kill_group(pid: u32) {
    use nix::sys::signal::{Signal, killpg};
    let Ok(pid) = i32::try_from(pid) else { return };
    let group = nix::unistd::Pid::from_raw(pid);
    let _ = killpg(group, Signal::SIGTERM);
    // One stopped for reading the terminal from the background gets the signal only now.
    let _ = killpg(group, Signal::SIGCONT);
}

#[cfg(not(unix))]
const fn kill_group(_pid: u32) {}

/// How a command reaches the target, besides what [`ExecTarget`] says.
#[derive(Clone, Copy)]
struct Link<'a> {
    /// The socket of the shared connection.
    control_path: &'a str,
    proxy: Option<&'a JumpProxy>,
    /// More arguments for `ssh`. It keeps the first value of an option, so those that a command
    /// in the background depends on come before these.
    login_args: &'a [String],
    running: &'a RunningCommands,
    /// The most output that the command may have. More of it ends the command.
    max_output: usize,
}

/// The most output of a command that lists something.
const MAX_OUTPUT: usize = 256 * 1024 * 1024;

/// The most output of a command that runs in a container, which may print anything.
const MAX_GUEST_OUTPUT: usize = 1024 * 1024;

/// The error of a command that printed more than it may.
pub const TOO_MUCH_OUTPUT: &str = "The command printed too much";

/// How much of the output of a command that failed goes in the error.
const MAX_ERROR_OUTPUT: usize = 4096;

/// Reads `from` to its end, or to one byte over `max`.
async fn read_up_to(
    from: Option<impl tokio::io::AsyncRead + Unpin>,
    max: usize,
) -> std::io::Result<Vec<u8>> {
    use tokio::io::AsyncReadExt;
    let mut read = Vec::new();
    if let Some(from) = from {
        let max = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
        from.take(max).read_to_end(&mut read).await?;
    }
    if read.len() > max {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            TOO_MUCH_OUTPUT,
        ));
    }
    Ok(read)
}

/// Waits for the end of `child`, which may print up to `max` bytes.
async fn output_of(
    child: &mut tokio::process::Child,
    max: usize,
) -> std::io::Result<std::process::Output> {
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let (stdout, stderr) = tokio::try_join!(read_up_to(stdout, max), read_up_to(stderr, max))?;
    Ok(std::process::Output {
        status: child.wait().await?,
        stdout,
        stderr,
    })
}

/// The start of what a command that failed printed.
fn start_of(output: &[u8]) -> String {
    let start = &output[..output.len().min(MAX_ERROR_OUTPUT)];
    String::from_utf8_lossy(start).trim().to_string()
}

/// Whether the arguments of a connection send it through a command of the user.
fn has_own_proxy(login_args: &[String]) -> bool {
    login_args.iter().any(|a| a.starts_with("ProxyCommand="))
}

/// Adds the arguments of a connection, after what they must not turn on for a command in the
/// background.
fn push_login_args(cmd: &mut Command, login_args: &[String]) {
    if login_args.is_empty() {
        return;
    }
    for option in [
        "RequestTTY=no",
        "ClearAllForwardings=yes",
        "ForwardAgent=no",
        "ForwardX11=no",
        "PermitLocalCommand=no",
    ] {
        cmd.arg("-o").arg(option);
    }
    cmd.args(login_args);
}

/// Runs one command on the target over `ssh` and returns its stdout.
///
/// A master that is already up is reused; otherwise the command authenticates
/// on its own and leaves a short-lived one behind (`ControlMaster=auto`).
async fn run_ssh_command(
    target: &ExecTarget,
    auth: Auth<'_>,
    link: Link<'_>,
    command: &str,
    timeout: Duration,
    input: Option<&SecretString>,
) -> Result<String, String> {
    let mut cmd = crate::proc::quiet(Command::new("ssh"));
    // The master authenticates, so it needs the session's agent.
    crate::sftp::apply_agent_env_async(&mut cmd, target.agent_socket.as_deref());

    // OpenSSH for Windows cannot share a connection.
    if !cfg!(windows) {
        cmd.arg("-o").arg("ControlMaster=auto");
        cmd.arg("-o").arg("ControlPersist=30");
        cmd.arg("-o")
            .arg(format!("ControlPath={}", link.control_path));
    }

    for entry in auth.hop_env {
        if let Some((name, value)) = entry.split_once('=') {
            cmd.env(name, value);
        }
    }
    if let Some(script) = auth.askpass {
        // SSH_ASKPASS mechanism: OpenSSH calls the script, which reads
        // the password from the owner-only secret file. The env carries
        // only that file's path, never the password. DISPLAY must be set
        // (even empty) and SSH_ASKPASS_REQUIRE=force skips the TTY check.
        cmd.env("SSH_ASKPASS", &script.script);
        cmd.env("SSH_ASKPASS_REQUIRE", "force");
        cmd.env(
            crate::ssh_helper::ASKPASS_KIND_ENV,
            crate::ssh_helper::KIND_TUNNEL,
        );
        cmd.env(
            crate::ssh_tunnel::TUNNEL_ASKPASS_ENV_VAR,
            &script.secret_file,
        );
        // Ensure DISPLAY is set so SSH considers ASKPASS
        if std::env::var("DISPLAY").is_err() {
            cmd.env("DISPLAY", "");
        }
        // A wrong password sent again and again can lock the account.
        cmd.arg("-o").arg("NumberOfPasswordPrompts=1");
    } else if !auth.has_password {
        // Batch mode only when NOT using password auth
        cmd.arg("-o").arg("BatchMode=yes");
    }

    // Only a host key already in known_hosts: the probe runs in the
    // background, so it must never accept a key the user has not
    // accepted in the session's terminal, nor ask about one. A probe
    // that meets an unknown key fails like any other probe (logged at
    // debug by the collector).
    cmd.arg("-o").arg("StrictHostKeyChecking=yes");

    // In Flatpak, ~/.ssh is read-only — use writable known_hosts path
    if let Some(kh_opt) = crate::flatpak::get_flatpak_known_hosts_path()
        .and_then(|kh_path| crate::ssh_tunnel::user_known_hosts_option(&kh_path))
    {
        cmd.arg("-o").arg(kh_opt);
    }

    if let Some(proxy) = link.proxy {
        cmd.arg("-o")
            .arg(format!("ConnectTimeout={PROXY_CONNECT_TIMEOUT_SECS}"));
        cmd.arg("-o").arg(format!("ProxyCommand={}", proxy.command));
    } else if has_own_proxy(link.login_args) {
        cmd.arg("-o")
            .arg(format!("ConnectTimeout={PROXY_CONNECT_TIMEOUT_SECS}"));
    } else {
        // Short connection timeout
        cmd.arg("-o").arg("ConnectTimeout=5");
        // Jump host chain for tunneled connections
        if let Some(ref jh) = target.jump_host {
            build_jump_host_args(&mut cmd, jh, target.identity_file.as_deref());
        }
    }

    if target.port != 22 {
        cmd.arg("-p").arg(target.port.to_string());
    }

    if let Some(ref key) = target.identity_file {
        cmd.arg("-i").arg(key);
    }

    push_login_args(&mut cmd, link.login_args);

    push_destination(&mut cmd, target, command);

    // Suppress stderr to avoid noise
    cmd.stderr(std::process::Stdio::piped());
    cmd.stdout(std::process::Stdio::piped());

    // The command's standard input: nothing, as `output()` gives, or one
    // secret line for a remote program that reads it (`sudo -S`). The secret
    // goes through the encrypted channel only, never the command line.
    cmd.stdin(if input.is_some() {
        std::process::Stdio::piped()
    } else {
        std::process::Stdio::null()
    });
    let run = async {
        let (mut child, mut group) = link.running.spawn(&mut cmd)?;
        if let (Some(secret), Some(mut stdin)) = (input, child.stdin.take()) {
            use secrecy::ExposeSecret;
            use tokio::io::AsyncWriteExt;
            // A remote side that does not read it may close early; the
            // command's own result says what happened then.
            let _ = stdin.write_all(secret.expose_secret().as_bytes()).await;
            let _ = stdin.write_all(b"\n").await;
        }
        let output = output_of(&mut child, link.max_output).await?;
        group.finished = output.status.success();
        Ok::<_, std::io::Error>(output)
    };

    match tokio::time::timeout(timeout, run).await {
        Ok(Ok(output)) => {
            if output.status.success() {
                String::from_utf8(output.stdout)
                    .map_err(|e| format!("Invalid UTF-8 in SSH output: {e}"))
            } else {
                // A non-zero exit still carries diagnostic output, and for
                // RouterOS the signal the collector keys on ("bad command
                // name") is printed to STDOUT, not stderr — its console
                // exits non-zero for every Linux command. Include both so
                // the collector can detect RouterOS from the error, and a
                // real Linux failure is easier to read. (See
                // `looks_like_routeros` and the collector's OS detection.)
                Err(format!(
                    "SSH command failed ({}): {} {}",
                    output.status,
                    start_of(&output.stderr),
                    start_of(&output.stdout)
                ))
            }
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::InvalidData => Err(e.to_string()),
        Ok(Err(e)) => Err(format!("Failed to spawn SSH process: {e}")),
        Err(_) => Err(format!(
            "SSH command timed out after {}s",
            timeout.as_secs()
        )),
    }
}

/// Runs a single command on a host over `ssh` and returns its stdout.
///
/// Authentication is the same as [`SshExecSession`]'s: key, agent, or a
/// password handed over through `SSH_ASKPASS` and an owner-only file, never
/// the command line or the environment. Only a host key already in
/// `known_hosts` is accepted. An interactive session's ControlMaster to the
/// same host is reused when one is up; the command does not wait for one.
/// `input`, when given, is written to the command's standard input as one
/// line, for a program that reads a secret there (`sudo -S`).
///
/// # Errors
///
/// Returns the exit status with ssh's stderr and stdout when the command
/// fails, or a message when ssh cannot be started or `timeout` passes.
pub async fn ssh_exec_once(
    target: &ExecTarget,
    password: Option<&SecretString>,
    command: &str,
    timeout: Duration,
    input: Option<&SecretString>,
) -> Result<String, String> {
    let askpass = make_askpass(password);
    let auth = Auth {
        askpass: askpass.as_deref(),
        has_password: password.is_some(),
        hop_env: &[],
    };
    let link = Link {
        control_path: &ssh_control_path(&target.host, target.port),
        proxy: None,
        login_args: &[],
        running: &RunningCommands::default(),
        max_output: MAX_OUTPUT,
    };
    run_ssh_command(target, auth, link, command, timeout, input).await
}

/// Runs the commands of one monitoring session over a connection of its own.
///
/// The connection is not shared with another session or program, so [`Self::close`] can end it.
/// Clones share it.
#[derive(Clone)]
pub struct SshExecSession(Arc<SessionInner>);

struct SessionInner {
    target: ExecTarget,
    password: Option<SecretString>,
    proxy: Option<JumpProxy>,
    login_args: Vec<String>,
    control_path: String,
    running: RunningCommands,
}

impl SshExecSession {
    /// Prepares a session. Nothing runs until [`Self::exec`].
    ///
    /// `password` is the target's. It and those of `proxy` reach OpenSSH through `SSH_ASKPASS`
    /// and owner-only files, never the command line or the environment.
    #[must_use]
    pub fn new(
        target: ExecTarget,
        password: Option<SecretString>,
        proxy: Option<JumpProxy>,
    ) -> Self {
        Self::with_login_args(target, password, proxy, Vec::new())
    }

    /// Like [`Self::new`], with the arguments `ssh` needs to log in as the connection says, from
    /// [`crate::models::SshConfig::login_args`]. A `proxy` wins over a `ProxyCommand` in there.
    #[must_use]
    pub fn with_login_args(
        target: ExecTarget,
        password: Option<SecretString>,
        proxy: Option<JumpProxy>,
        login_args: Vec<String>,
    ) -> Self {
        Self(Arc::new(SessionInner {
            target,
            password,
            proxy,
            login_args,
            control_path: if cfg!(windows) {
                NO_SHARED_CONNECTION.to_string()
            } else {
                private_control_path(&control_socket_dir())
            },
            running: RunningCommands::default(),
        }))
    }

    /// The arguments given to [`Self::with_login_args`].
    #[must_use]
    pub fn login_args(&self) -> &[String] {
        &self.0.login_args
    }

    /// Runs `command` on the target and returns its stdout.
    ///
    /// # Errors
    ///
    /// Returns the exit status with ssh's stderr and stdout when the command fails, or a message
    /// when ssh cannot be started, takes too long or the session is closed.
    pub async fn exec(&self, command: String) -> Result<String, String> {
        self.exec_within(command, Duration::from_secs(SSH_EXEC_TIMEOUT_SECS))
            .await
    }

    /// Like [`Self::exec`], for a command that may run for `limit`.
    ///
    /// # Errors
    ///
    /// As [`Self::exec`].
    pub async fn exec_within(&self, command: String, limit: Duration) -> Result<String, String> {
        self.run(command, limit, None, MAX_OUTPUT).await
    }

    /// Like [`Self::exec_within`], for a command about a container, which may print anything. One
    /// with a `sudo -S` gets the password of the login on its input.
    ///
    /// # Errors
    ///
    /// As [`Self::exec`].
    pub async fn exec_for_guest(
        &self,
        command: String,
        limit: Duration,
        sudo: bool,
    ) -> Result<String, String> {
        let input = self.0.password.as_ref().filter(|_| sudo);
        self.run(command, limit, input, MAX_GUEST_OUTPUT).await
    }

    /// Whether there is a password for [`Self::exec_for_guest`].
    #[must_use]
    pub fn has_password(&self) -> bool {
        self.0.password.is_some()
    }

    async fn run(
        &self,
        command: String,
        limit: Duration,
        input: Option<&SecretString>,
        max_output: usize,
    ) -> Result<String, String> {
        let inner = &*self.0;
        let link = Link {
            control_path: &inner.control_path,
            proxy: inner.proxy.as_ref(),
            login_args: &inner.login_args,
            running: &inner.running,
            max_output,
        };
        let connect = if inner.proxy.is_some() || has_own_proxy(&inner.login_args) {
            PROXY_CONNECT_TIMEOUT_SECS
        } else {
            0
        };
        let timeout = limit + Duration::from_secs(connect);
        let hop_passwords = inner.proxy.as_ref().map_or(&[][..], |p| &p.passwords);
        // While the shared connection is up nothing has to authenticate, so the passwords stay
        // off the disk.
        if (inner.password.is_some() || !hop_passwords.is_empty())
            && std::path::Path::new(&inner.control_path).exists()
        {
            let auth = Auth {
                askpass: None,
                has_password: false,
                hop_env: &[],
            };
            match run_ssh_command(&inner.target, auth, link, &command, timeout, input).await {
                // 255 is ssh's own failure, such as a socket whose master is gone.
                Err(err) if err.contains("status: 255") => {}
                result => return result,
            }
        }
        // The askpass script and the owner-only secret files exist for this command only.
        let askpass = make_askpass(inner.password.as_ref());
        let (hop_env, hop_files) = crate::ssh_askpass::child_env(hop_passwords, None);
        let _hop_files = SecretFiles(hop_files);
        let auth = Auth {
            askpass: askpass.as_deref(),
            has_password: inner.password.is_some(),
            hop_env: &hop_env,
        };
        run_ssh_command(&inner.target, auth, link, &command, timeout, input).await
    }

    /// Ends the running command and the shared connection, with the `ssh` processes of the jump
    /// hosts. Every later command fails.
    pub async fn close(&self) {
        self.0.running.close();
        let socket = std::path::Path::new(&self.0.control_path);
        if !socket.exists() {
            return;
        }
        let mut cmd = crate::proc::quiet(Command::new("ssh"));
        cmd.args(["-O", "exit", "-o"])
            .arg(format!("ControlPath={}", self.0.control_path))
            // Only the socket matters, but ssh wants a destination.
            .arg("_")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        if let Err(error) = tokio::time::timeout(Duration::from_secs(3), cmd.status()).await {
            tracing::debug!(%error, "The monitoring connection did not close in time");
        }
        // Left behind when the master was already gone.
        let _ = std::fs::remove_file(socket);
    }
}

/// Removes secret files on drop.
struct SecretFiles(Vec<std::path::PathBuf>);

impl Drop for SecretFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            crate::ssh_tunnel::cleanup_askpass_script(path);
        }
    }
}

/// A new `ControlPath` in `dir` that no other connection uses.
fn private_control_path(dir: &str) -> String {
    let mut id = uuid::Uuid::new_v4().simple().to_string();
    id.truncate(HOST_DIGEST_LEN);
    let path = format!("{dir}/rc-mon-{id}");
    if path.len() + MUX_TEMP_SUFFIX_LEN <= SOCKET_PATH_MAX {
        path
    } else {
        format!("/tmp/rc-mon-{id}")
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt;

    use super::{
        AskpassSlot, ExecTarget, JumpProxy, MUX_TEMP_SUFFIX_LEN, SOCKET_PATH_MAX, SshExecSession,
        USERNAME_RESERVE, control_path_in, private_control_path, push_destination,
        socket_with_prefix_exists, ssh_control_path,
    };

    /// Secret files of this process that hold `password`.
    fn files_with(password: &str) -> usize {
        let dir = crate::secret_file_dir().unwrap_or_else(std::env::temp_dir);
        [dir, std::env::temp_dir()]
            .iter()
            .filter_map(|dir| std::fs::read_dir(dir).ok())
            .flat_map(std::iter::Iterator::flatten)
            .filter(|e| {
                let name = e.file_name();
                let name = name.to_string_lossy();
                (name.starts_with("rc-tun-secret-") || name.starts_with("rustconn-askpass-secret-"))
                    && std::fs::read_to_string(e.path()).is_ok_and(|s| s.contains(password))
            })
            .count()
    }

    #[tokio::test]
    async fn output_without_an_end_is_not_kept() {
        let read = |max| super::read_up_to(Some(tokio::io::repeat(b'x').take(100)), max);
        assert_eq!(read(100).await.unwrap().len(), 100);
        assert!(read(99).await.is_err());
        let endless = super::read_up_to(Some(tokio::io::repeat(b'x')), 5000).await;
        assert!(endless.unwrap_err().to_string().contains("too much"));
        assert_eq!(super::start_of(&[b'x'; 5000]).len(), 4096);
    }

    #[tokio::test]
    async fn the_password_is_on_disk_only_while_a_command_runs() {
        let password = format!("test-{}", uuid::Uuid::new_v4());
        let hop_password = format!("hop-{}", uuid::Uuid::new_v4());
        let proxy = JumpProxy {
            command: "sleep 30".to_string(),
            passwords: vec![(AskpassSlot::JumpHost(0), hop_password.clone().into())],
        };
        let session =
            SshExecSession::new(local_target(), Some(password.clone().into()), Some(proxy));
        assert_eq!(files_with(&password), 0);
        let running = tokio::spawn({
            let session = session.clone();
            async move { session.exec("true".to_string()).await }
        });
        let on_disk = async {
            while files_with(&password) == 0 || files_with(&hop_password) == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), on_disk)
            .await
            .expect("both passwords reach ssh");
        session.close().await;
        assert!(running.await.expect("no panic").is_err());
        assert_eq!(files_with(&password), 0);
        assert_eq!(files_with(&hop_password), 0);
    }

    fn local_target() -> ExecTarget {
        ExecTarget {
            host: "127.0.0.1".to_string(),
            port: 1,
            username: None,
            identity_file: None,
            jump_host: None,
            agent_socket: None,
        }
    }

    #[cfg(unix)]
    fn is_alive(pid: i32) -> bool {
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()
    }

    /// A proxy whose own child is not signalled by `ssh`, like the `ssh` of a second jump host.
    /// Returns the pid of that child once it runs.
    #[cfg(unix)]
    async fn start_nested_proxy(
        dir: &std::path::Path,
    ) -> (
        SshExecSession,
        tokio::task::JoinHandle<Result<String, String>>,
        i32,
    ) {
        let pid_file = dir.join("pid");
        let proxy = JumpProxy {
            command: format!("sh -c 'sleep 300 & echo $! > {}; wait'", pid_file.display()),
            passwords: Vec::new(),
        };
        let session = SshExecSession::new(local_target(), None, Some(proxy));
        let running = tokio::spawn({
            let session = session.clone();
            async move { session.exec("true".to_string()).await }
        });
        for _ in 0..500 {
            if let Ok(pid) = std::fs::read_to_string(&pid_file)
                && let Ok(pid) = pid.trim().parse()
            {
                return (session, running, pid);
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the proxy did not start");
    }

    #[cfg(unix)]
    async fn assert_ends(pid: i32) {
        for _ in 0..250 {
            if !is_alive(pid) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("process {pid} is still running");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn closing_a_session_ends_the_processes_of_every_jump_host() {
        let dir = tempfile::tempdir().expect("dir");
        let (session, running, pid) = start_nested_proxy(dir.path()).await;
        assert!(is_alive(pid));
        session.close().await;
        assert_ends(pid).await;
        assert!(running.await.expect("no panic").is_err());
        assert!(session.exec("true".to_string()).await.is_err());
    }

    /// What a timeout does: the future of the command is dropped.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_dropped_command_ends_the_processes_of_every_jump_host() {
        let dir = tempfile::tempdir().expect("dir");
        let (_session, running, pid) = start_nested_proxy(dir.path()).await;
        running.abort();
        assert_ends(pid).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_session_goes_through_the_proxy_of_the_connection() {
        let dir = tempfile::tempdir().expect("dir");
        let seen = dir.path().join("seen");
        let session = SshExecSession::with_login_args(
            local_target(),
            None,
            None,
            vec![
                "-o".to_string(),
                // The outer shell keeps the pipe to `ssh` open until the file is written:
                // `ssh` stops the command as soon as the pipe closes.
                format!("ProxyCommand=sh -c 'echo %h:%p > \"{}\"'", seen.display()),
            ],
        );
        assert!(session.exec("true".to_string()).await.is_err());
        let target = local_target();
        assert_eq!(
            std::fs::read_to_string(seen).expect("the proxy ran").trim(),
            format!("{}:{}", target.host, target.port)
        );
    }

    #[test]
    fn a_private_control_path_is_unique_and_short() {
        assert_ne!(private_control_path("/tmp"), private_control_path("/tmp"));
        let long = format!("/run/{}", "d".repeat(120));
        for dir in ["/tmp", "/run/user/1000", &long] {
            let path = private_control_path(dir);
            assert!(
                path.len() + MUX_TEMP_SUFFIX_LEN <= SOCKET_PATH_MAX,
                "{path}"
            );
        }
    }

    /// A host or user that looks like an option still lands after `--`, where
    /// ssh reads it only as the destination.
    #[test]
    fn the_destination_comes_after_the_end_of_options() {
        let target = ExecTarget {
            host: "-oProxyCommand=x".to_string(),
            port: 22,
            username: Some("-l".to_string()),
            identity_file: None,
            jump_host: None,
            agent_socket: None,
        };
        let mut cmd = crate::proc::quiet(tokio::process::Command::new("ssh"));
        cmd.arg("-o").arg("ConnectTimeout=5");
        push_destination(&mut cmd, &target, "uptime");
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "-o",
                "ConnectTimeout=5",
                "--",
                "-l@-oProxyCommand=x",
                "uptime"
            ]
        );
    }

    /// Simulates what OpenSSH actually binds: `%r` expanded to a username of
    /// `username_len` chars plus the temporary master suffix.
    fn bound_socket_len(template: &str, username_len: usize) -> usize {
        template.len() - "%r".len() + username_len + MUX_TEMP_SUFFIX_LEN
    }

    #[test]
    fn short_host_keeps_readable_form() {
        let path = control_path_in("/run/user/1000", "192.168.1.10", 22);
        assert_eq!(path, "/run/user/1000/rc-192.168.1.10-22-%r");
    }

    #[test]
    fn long_host_with_uuid_username_fits_socket_limit() {
        // Reproduces issue #239: UUID subdomain + UUID remote username.
        let host = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0-server.example.com";
        let path = control_path_in("/run/user/1000", host, 5902);
        let uuid_username_len = 36;

        assert!(
            bound_socket_len(&path, uuid_username_len) <= SOCKET_PATH_MAX,
            "path {path} would overflow sun_path once expanded"
        );
        assert!(
            bound_socket_len(&path, USERNAME_RESERVE) <= SOCKET_PATH_MAX,
            "path {path} must also fit the reserved username budget"
        );
        assert!(path.ends_with("-%r"), "path must keep the %r token: {path}");
    }

    #[test]
    fn hosts_sharing_a_long_prefix_get_distinct_paths() {
        let prefix = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0-server";
        let a = control_path_in("/run/user/1000", &format!("{prefix}-a.example.com"), 22);
        let b = control_path_in("/run/user/1000", &format!("{prefix}-b.example.com"), 22);
        assert_ne!(a, b, "truncation must not merge two different hosts");
    }

    #[test]
    fn digest_form_is_stable_and_port_specific() {
        let host = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0-server.example.com";
        let first = control_path_in("/run/user/1000", host, 22);
        let second = control_path_in("/run/user/1000", host, 22);
        assert_eq!(first, second, "same host/port must map to the same socket");
        assert_ne!(
            first,
            control_path_in("/run/user/1000", host, 2222),
            "different ports must not share a master socket"
        );
    }

    /// The digest form must still fit inside `XDG_RUNTIME_DIR`: `/tmp` is not
    /// user-private and the cleanup helpers only scan the runtime directory, so
    /// a larger `USERNAME_RESERVE` must not silently push sockets out of it.
    #[test]
    fn digest_form_stays_in_runtime_dir() {
        let host = "x".repeat(200);
        for dir in ["/run/user/1000", "/run/user/1000000"] {
            let path = control_path_in(dir, &host, 22);
            assert!(
                path.starts_with(dir),
                "socket left the runtime directory {dir}: {path}"
            );
            assert!(bound_socket_len(&path, USERNAME_RESERVE) <= SOCKET_PATH_MAX);
        }
    }

    #[test]
    fn overlong_directory_falls_back_to_tmp() {
        let dir = format!("/run/user/1000/{}", "d".repeat(80));
        let path = control_path_in(&dir, "example.com", 22);
        assert!(path.starts_with("/tmp/rc-"), "unexpected fallback: {path}");
        assert!(bound_socket_len(&path, USERNAME_RESERVE) <= SOCKET_PATH_MAX);
    }

    #[test]
    fn public_path_fits_for_pathological_host() {
        let host = "x".repeat(255);
        let path = ssh_control_path(&host, 65535);
        assert!(
            bound_socket_len(&path, USERNAME_RESERVE) <= SOCKET_PATH_MAX,
            "ssh_control_path returned an unusable path: {path}"
        );
    }

    // ── P4: ControlMaster socket detection ────────────────────────────────

    #[cfg(unix)]
    #[test]
    fn a_real_socket_sharing_the_prefix_is_detected() {
        use std::os::unix::net::UnixListener;

        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("rc-host-22-");
        // OpenSSH binds `<prefix><user>`; emulate it with a real socket.
        let socket_path = dir.path().join("rc-host-22-alice");
        let _listener = UnixListener::bind(&socket_path).unwrap();

        assert!(socket_with_prefix_exists(prefix.to_str().unwrap()));
    }

    #[cfg(unix)]
    #[test]
    fn a_regular_file_sharing_the_prefix_is_not_a_socket() {
        // A stale non-socket left with the prefix must NOT trigger the fast
        // path — only a live socket does.
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("rc-host-22-");
        std::fs::write(dir.path().join("rc-host-22-alice"), b"stale").unwrap();

        assert!(!socket_with_prefix_exists(prefix.to_str().unwrap()));
    }

    #[test]
    fn an_empty_directory_has_no_socket() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path().join("rc-host-22-");
        assert!(!socket_with_prefix_exists(prefix.to_str().unwrap()));
    }
}
