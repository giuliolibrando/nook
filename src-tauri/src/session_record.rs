//! What surrounds a session: the tasks before and after it, and its entry in the history.

use std::collections::HashMap;
use std::io::Read as _;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustconn_core::automation::{ConnectionTask, FolderConnectionTracker};
use rustconn_core::config::ConfigManager;
use rustconn_core::models::{Connection, ConnectionHistoryEntry};
use uuid::Uuid;

use crate::inventory::{append_history_with_cm, update_history_with_cm};

/// The limit for a task that sets none of its own.
const DEFAULT_TASK_TIMEOUT: Duration = Duration::from_secs(60);

/// How many sessions of each folder are open, for the tasks of its first and last one.
static OPEN_IN_FOLDER: LazyLock<Mutex<FolderConnectionTracker>> = LazyLock::new(Mutex::default);

/// Connections being opened that the user can still cancel, by the id the frontend gave them.
#[derive(Default)]
pub(crate) struct PendingLaunches(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl PendingLaunches {
    pub(crate) fn begin(&self, id: &str) -> Arc<AtomicBool> {
        let cancelled = Arc::new(AtomicBool::new(false));
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_string(), Arc::clone(&cancelled));
        cancelled
    }

    pub(crate) fn end(&self, id: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }

    pub(crate) fn cancel(&self, id: &str) {
        let launches = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cancelled) = launches.get(id) {
            cancelled.store(true, Ordering::SeqCst);
        }
    }
}

/// The variable that would change what `command` does when `cmd` puts its value in: that happens
/// before the command is read, so the value can be a command itself.
#[cfg(any(windows, test))]
fn unsafe_in_cmd<'a>(command: &str, env: &'a HashMap<String, String>) -> Option<&'a str> {
    let command = command.to_ascii_uppercase();
    env.iter()
        .filter(|(_, value)| value.contains(['&', '|', '<', '>', '^', '%', '"', '\n', '\r']))
        .map(|(name, _)| name.as_str())
        .find(|name| {
            let name = name.to_ascii_uppercase();
            // `%NAME%`, or a part of it as in `%NAME:~0,3%`.
            command.contains(&format!("%{name}%")) || command.contains(&format!("%{name}:"))
        })
}

fn spawn_shell(command: &str, env: &HashMap<String, String>) -> Result<Child, String> {
    #[cfg(windows)]
    if let Some(name) = unsafe_in_cmd(command, env) {
        return Err(format!(
            "The task was not run: the value of {name} has characters that Windows would take for commands"
        ));
    }
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt as _;
        let mut c = rustconn_core::proc::quiet(Command::new("cmd"));
        // As typed: `cmd` does not understand the escaped quotes that `args` would write.
        c.raw_arg(format!("/S /C \"{command}\""));
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        use std::os::unix::process::CommandExt as _;
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        // Its own group, so that a timeout also stops what the shell started.
        c.process_group(0);
        c
    };
    cmd.envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to run task '{command}': {e}"))
}

fn kill_with_children(child: &mut Child) {
    #[cfg(unix)]
    if let Ok(pid) = i32::try_from(child.id()) {
        use nix::sys::signal::{Signal, killpg};
        let _ = killpg(nix::unistd::Pid::from_raw(pid), Signal::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Waits for a task, stopping it at the time limit or when `cancelled` becomes true.
fn supervise(mut child: Child, timeout: Duration, cancelled: &AtomicBool) -> Result<(), String> {
    // Read on its own thread: a program the task leaves in the background keeps the pipe open,
    // and waiting for its end would block for as long as that program runs.
    let stderr = Arc::new(Mutex::new(Vec::new()));
    if let Some(mut pipe) = child.stderr.take() {
        let stderr = Arc::clone(&stderr);
        std::thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut collected = stderr.lock().unwrap_or_else(PoisonError::into_inner);
                if collected.len() < 8192 {
                    collected.extend_from_slice(&buf[..n]);
                }
            }
        });
    }

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("Failed to wait for the task: {e}"))?
        {
            break status;
        }
        if cancelled.load(Ordering::SeqCst) {
            kill_with_children(&mut child);
            return Err("Cancelled".to_string());
        }
        if started.elapsed() >= timeout {
            kill_with_children(&mut child);
            return Err(format!(
                "Task stopped after {} seconds",
                timeout.as_secs().max(1)
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if status.success() {
        return Ok(());
    }
    // Lets the reader take what was written just before the exit.
    std::thread::sleep(Duration::from_millis(50));
    let message = String::from_utf8_lossy(&stderr.lock().unwrap_or_else(PoisonError::into_inner))
        .trim()
        .to_string();
    let code = status
        .code()
        .map_or_else(|| "signal".to_string(), |c| c.to_string());
    Err(if message.is_empty() {
        format!("Task exited with status {code}")
    } else {
        format!("Task exited with status {code}: {message}")
    })
}

/// Runs a user-configured shell command and waits for it.
pub(crate) fn run_shell_task(
    command: &str,
    env: &HashMap<String, String>,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    let command = command.trim();
    if command.is_empty() {
        return Ok(());
    }
    supervise(spawn_shell(command, env)?, timeout, cancelled)
}

fn task_timeout(task: &ConnectionTask) -> Duration {
    task.timeout_ms.map_or(DEFAULT_TASK_TIMEOUT, |ms| {
        Duration::from_millis(u64::from(ms))
    })
}

struct PostTask {
    task: ConnectionTask,
    env: HashMap<String, String>,
}

impl PostTask {
    /// Starts the task and returns. The process outlives Nook when the app is quitting.
    fn start(&self) {
        match spawn_shell(self.task.command.trim(), &self.env) {
            Ok(child) => {
                let timeout = task_timeout(&self.task);
                std::thread::spawn(move || {
                    if let Err(err) = supervise(child, timeout, &AtomicBool::new(false)) {
                        tracing::warn!(%err, "Post-disconnect task failed");
                    }
                });
            }
            Err(err) => tracing::warn!(%err, "Post-disconnect task failed"),
        }
    }
}

struct FolderSlot(Option<Uuid>);

#[derive(Default)]
struct Inner {
    history: Option<(ConfigManager, Uuid)>,
    folder: Option<FolderSlot>,
    post_task: Option<PostTask>,
    warning: Option<String>,
    ready: AtomicBool,
    finished: AtomicBool,
}

/// One session from its first task to its end.
#[derive(Clone, Default)]
pub(crate) struct SessionRecord(Arc<Inner>);

impl SessionRecord {
    /// Counts the session in its folder and runs its pre-connect task. Blocks until the task ends.
    pub(crate) fn open(
        conn: &Connection,
        env: &HashMap<String, String>,
        cancelled: &AtomicBool,
    ) -> Result<Self, String> {
        let is_first = OPEN_IN_FOLDER
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .connection_opened(conn.group_id);
        let has_command = |task: &&ConnectionTask| !task.command.trim().is_empty();
        let mut inner = Inner::default();
        inner.folder = Some(FolderSlot(conn.group_id));
        if let Some(task) = conn.pre_connect_task.as_ref().filter(has_command)
            && (is_first || !task.condition.only_first_in_folder)
            && let Err(err) = run_shell_task(&task.command, env, task_timeout(task), cancelled)
        {
            let message = format!("Pre-connect task failed: {err}");
            if task.abort_on_failure || cancelled.load(Ordering::SeqCst) {
                // Dropping `inner` gives its place in the folder back.
                return Err(message);
            }
            inner.warning = Some(message);
        }
        inner.post_task = conn
            .post_disconnect_task
            .as_ref()
            .filter(has_command)
            .map(|task| PostTask {
                task: task.clone(),
                env: env.clone(),
            });
        Ok(Self(Arc::new(inner)))
    }

    /// Writes the history entry of a session that has just started.
    pub(crate) fn with_history(self, entry: Option<ConnectionHistoryEntry>) -> Self {
        let Some(mut entry) = entry else {
            return self;
        };
        let Ok(cm) = ConfigManager::new() else {
            return self;
        };
        // Until the login is over nobody knows.
        entry.successful = false;
        let id = entry.id;
        append_history_with_cm(&cm, entry);
        let Ok(mut inner) = Arc::try_unwrap(self.0) else {
            return Self::default();
        };
        inner.history = Some((cm, id));
        Self(Arc::new(inner))
    }

    /// What the user should know about a task that failed without stopping the connection.
    pub(crate) fn warning(&self) -> Option<String> {
        self.0.warning.clone()
    }

    pub(crate) fn is_ready(&self) -> bool {
        self.0.ready.load(Ordering::SeqCst)
    }

    /// Records that the login is over. Returns false when it already was, or the session ended.
    pub(crate) fn mark_ready(&self) -> bool {
        if self.0.finished.load(Ordering::SeqCst) || self.0.ready.swap(true, Ordering::SeqCst) {
            return false;
        }
        if let Some((cm, id)) = &self.0.history {
            update_history_with_cm(cm, *id, |entry| entry.successful = true);
        }
        true
    }

    /// Records the end of the session, once, and starts its post-disconnect task.
    pub(crate) fn finish(&self, exit_code: Option<u32>, reason: Option<String>) {
        self.0.finish(exit_code, reason);
    }
}

impl Inner {
    fn finish(&self, exit_code: Option<u32>, reason: Option<String>) {
        if self.finished.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some((cm, id)) = &self.history {
            let ready = self.ready.load(Ordering::SeqCst);
            update_history_with_cm(cm, *id, |entry| {
                entry.exit_code = exit_code;
                if ready {
                    entry.end();
                    entry.error_message = reason;
                } else {
                    entry.fail(reason.unwrap_or_else(|| "Closed before the login".to_string()));
                }
            });
        }
        let is_last = self.folder.as_ref().is_none_or(|folder| {
            OPEN_IN_FOLDER
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .connection_closed(folder.0)
        });
        if let Some(post) = &self.post_task
            && (is_last || !post.task.condition.only_last_in_folder)
        {
            post.start();
        }
    }
}

impl Drop for Inner {
    /// Covers a session whose program could not be started.
    fn drop(&mut self) {
        self.finish(None, Some("The session could not be started".to_string()));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use rustconn_core::automation::TaskCondition;
    use rustconn_core::models::ProtocolConfig;

    static NEVER: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_value_that_cmd_would_run_is_found_where_it_is_used() {
        let env = |value: &str| HashMap::from([("NOOK_NAME".to_string(), value.to_string())]);
        let bad = env("a & b");
        assert_eq!(unsafe_in_cmd("echo %nook_name%", &bad), Some("NOOK_NAME"));
        assert_eq!(
            unsafe_in_cmd("echo %NOOK_NAME:~0,3%", &bad),
            Some("NOOK_NAME")
        );
        assert_eq!(unsafe_in_cmd("echo %NOOK_HOST%", &bad), None);
        assert_eq!(
            unsafe_in_cmd("echo %NOOK_NAME%", &env("web 1 (test)")),
            None
        );
    }

    fn connection(folder: Option<Uuid>) -> Connection {
        let mut conn = Connection::new(
            "srv".to_string(),
            "srv.invalid".to_string(),
            22,
            ProtocolConfig::Ssh(rustconn_core::models::SshConfig::default()),
        );
        conn.group_id = folder;
        conn
    }

    fn scratch() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nook-task-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    fn lines(path: &std::path::Path) -> usize {
        std::fs::read_to_string(path).map_or(0, |s| s.lines().count())
    }

    fn wait_for(what: impl Fn() -> bool) -> bool {
        (0..150).any(|_| {
            std::thread::sleep(Duration::from_millis(20));
            what()
        })
    }

    #[test]
    fn a_stuck_task_ends_at_its_limit_or_when_cancelled() {
        let env = HashMap::new();
        let started = Instant::now();
        let limit = Duration::from_millis(200);
        let err = run_shell_task("sleep 30; true", &env, limit, &NEVER).expect_err("timeout");
        assert!(err.contains("stopped"), "{err}");

        let launches = Arc::new(PendingLaunches::default());
        let cancelled = launches.begin("tab");
        let other = Arc::clone(&launches);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            other.cancel("tab");
        });
        let minute = Duration::from_secs(60);
        let err = run_shell_task("sleep 30; true", &env, minute, &cancelled).expect_err("cancel");
        assert_eq!(err, "Cancelled");
        // A program left in the background does not hold the connection.
        run_shell_task("sleep 30 &", &env, minute, &NEVER).expect("background");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn folder_conditions_and_abort_on_failure_are_respected() {
        let dir = scratch();
        let (before, after) = (dir.join("before"), dir.join("after"));
        let mut conn = connection(Some(Uuid::new_v4()));
        conn.pre_connect_task = Some(
            ConnectionTask::new_pre_connect(format!("echo x >> '{}'", before.display()))
                .with_condition(TaskCondition::first_in_folder()),
        );
        conn.post_disconnect_task = Some(
            ConnectionTask::new_post_disconnect(format!("echo x >> '{}'", after.display()))
                .with_condition(TaskCondition::last_in_folder()),
        );
        let env = HashMap::new();
        let first = SessionRecord::open(&conn, &env, &NEVER).expect("first");
        let second = SessionRecord::open(&conn, &env, &NEVER).expect("second");
        assert_eq!(lines(&before), 1);
        first.finish(Some(0), None);
        first.finish(Some(0), None);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(lines(&after), 0);
        second.finish(Some(0), None);
        assert!(wait_for(|| lines(&after) == 1));

        conn.pre_connect_task = Some(ConnectionTask::new_pre_connect("exit 7"));
        assert!(SessionRecord::open(&conn, &env, &NEVER).is_err());
        conn.pre_connect_task =
            Some(ConnectionTask::new_pre_connect("exit 7").with_abort_on_failure(false));
        let kept = SessionRecord::open(&conn, &env, &NEVER).expect("goes on");
        assert!(kept.warning().is_some_and(|w| w.contains('7')));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_history_tells_a_refused_login_from_a_session() {
        let dir = scratch();
        let cm = ConfigManager::with_config_dir(dir.clone());
        let record = |cm: &ConfigManager| {
            let entry = ConnectionHistoryEntry::new_quick_connect(
                "srv.invalid".to_string(),
                22,
                "ssh".to_string(),
                None,
            );
            let id = entry.id;
            append_history_with_cm(cm, entry);
            let mut inner = Inner::default();
            inner.history = Some((cm.clone(), id));
            SessionRecord(Arc::new(inner))
        };
        let refused = record(&cm);
        refused.finish(Some(255), Some("Permission denied".to_string()));
        let session = record(&cm);
        assert!(session.mark_ready() && !session.mark_ready());
        session.finish(Some(4), None);

        let entries = cm.load_history().expect("history");
        assert!(!entries[0].successful && entries[1].successful);
        assert_eq!(entries[0].exit_code, Some(255));
        assert_eq!(
            entries[0].error_message.as_deref(),
            Some("Permission denied")
        );
        assert_eq!(entries[1].exit_code, Some(4));
        assert!(entries.iter().all(|e| e.ended_at.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
