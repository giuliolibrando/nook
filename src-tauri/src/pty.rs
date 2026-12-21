//! Cross-platform PTY session manager backed by `portable-pty`.
//!
//! Works uniformly on macOS, Linux (POSIX PTY), and Windows (ConPTY).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use data_encoding::BASE64;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Payload emitted on the `pty:data` event whenever the PTY produces output.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PtyDataEvent {
    pub(crate) session_id: String,
    pub(crate) data_b64: String,
}

/// Payload emitted on the `pty:exit` event when a PTY process terminates.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PtyExitEvent {
    pub(crate) session_id: String,
    pub(crate) exit_code: Option<u32>,
}

/// Metadata returned to the frontend when a new PTY session starts.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SpawnedSession {
    pub(crate) session_id: String,
    pub(crate) title: String,
    pub(crate) command_preview: String,
}

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    cleanup_paths: Vec<PathBuf>,
}

fn cleanup_secret_files(paths: &[PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

/// Thread-safe registry of active PTY sessions owned by Tauri state.
pub(crate) struct PtyManager {
    sessions: Mutex<HashMap<String, PtySession>>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    /// Creates an empty PTY session registry.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Spawns the user's default local interactive shell.
    pub(crate) fn spawn_local_shell(
        &self,
        app: &AppHandle,
        cols: u16,
        rows: u16,
    ) -> Result<SpawnedSession, String> {
        let (program, args, title) = default_shell_command();
        self.spawn_command(
            app,
            title,
            &program,
            &args,
            &HashMap::new(),
            &[],
            Vec::new(),
            cols,
            rows,
        )
    }

    /// Spawns an arbitrary command (such as `ssh` or a shell) inside a new PTY.
    ///
    /// `secret_env` carries `NAME=value` pairs (such as `SSH_ASKPASS` / `_RC_TGT_PW_FILE`),
    /// and `cleanup_paths` lists temporary secret files removed when the PTY exits or closes.
    #[allow(
        clippy::too_many_arguments,
        reason = "PTY spawn takes explicit command, args, env, askpass cleanup paths, and geometry"
    )]
    pub(crate) fn spawn_command(
        &self,
        app: &AppHandle,
        title: String,
        program: &str,
        args: &[String],
        extra_env: &HashMap<String, String>,
        secret_env: &[Zeroizing<String>],
        cleanup_paths: Vec<PathBuf>,
        cols: u16,
        rows: u16,
    ) -> Result<SpawnedSession, String> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(4),
                cols: cols.max(10),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| {
                cleanup_secret_files(&cleanup_paths);
                format!("Failed to open PTY: {e}")
            })?;

        let mut cmd = CommandBuilder::new(program);
        for arg in args {
            cmd.arg(arg);
        }

        // Standard terminal environment for proper colors and line editing.
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        for entry in secret_env {
            if let Some((k, v)) = entry.split_once('=') {
                cmd.env(k, v);
            }
        }

        let child = pair.slave.spawn_command(cmd).map_err(|e| {
            cleanup_secret_files(&cleanup_paths);
            format!("Failed to spawn '{program}': {e}")
        })?;

        // Close our handle to the slave side so EOF propagates when the child exits.
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().map_err(|e| {
            cleanup_secret_files(&cleanup_paths);
            format!("Failed to clone PTY reader: {e}")
        })?;
        let writer = pair.master.take_writer().map_err(|e| {
            cleanup_secret_files(&cleanup_paths);
            format!("Failed to open PTY writer: {e}")
        })?;

        let session_id = Uuid::new_v4().to_string();
        let command_preview = if args.is_empty() {
            program.to_string()
        } else {
            format!("{program} {}", args.join(" "))
        };

        let thread_cleanup = cleanup_paths.clone();

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "PTY session lock poisoned".to_string())?;
            guard.insert(
                session_id.clone(),
                PtySession {
                    master: pair.master,
                    writer,
                    child,
                    cleanup_paths,
                },
            );
        }

        // Background thread streaming PTY output to the frontend.
        let emit_app = app.clone();
        let emit_session_id = session_id.clone();
        std::thread::Builder::new()
            .name(format!("nook-pty-{}", &session_id[..8]))
            .spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let encoded = BASE64.encode(&buf[..n]);
                            let _ = emit_app.emit(
                                "pty:data",
                                PtyDataEvent {
                                    session_id: emit_session_id.clone(),
                                    data_b64: encoded,
                                },
                            );
                        }
                        Err(_) => break,
                    }
                }
                cleanup_secret_files(&thread_cleanup);
                let _ = emit_app.emit(
                    "pty:exit",
                    PtyExitEvent {
                        session_id: emit_session_id,
                        exit_code: None,
                    },
                );
            })
            .map_err(|e| format!("Failed to start PTY reader thread: {e}"))?;

        Ok(SpawnedSession {
            session_id,
            title,
            command_preview,
        })
    }

    /// Sends raw UTF-8 terminal input bytes to the PTY.
    #[expect(
        clippy::significant_drop_tightening,
        reason = "mutex guard must remain held while writing to the borrowed PtySession writer"
    )]
    pub(crate) fn write(&self, session_id: &str, data: &str) -> Result<(), String> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?;
        let session = guard
            .get_mut(session_id)
            .ok_or_else(|| format!("PTY session not found: {session_id}"))?;
        session
            .writer
            .write_all(data.as_bytes())
            .and_then(|()| session.writer.flush())
            .map_err(|e| format!("PTY write failed: {e}"))
    }

    /// Updates the PTY window size (rows & columns).
    #[expect(
        clippy::significant_drop_tightening,
        reason = "mutex guard must remain held while resizing the borrowed PtySession master"
    )]
    pub(crate) fn resize(&self, session_id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?;
        let session = guard
            .get(session_id)
            .ok_or_else(|| format!("PTY session not found: {session_id}"))?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(2),
                cols: cols.max(4),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("PTY resize failed: {e}"))
    }

    /// Terminates and removes an active PTY session.
    pub(crate) fn close(&self, session_id: &str) -> Result<(), String> {
        let removed = {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "PTY session lock poisoned".to_string())?;
            guard.remove(session_id)
        };
        if let Some(mut session) = removed {
            let _ = session.child.kill();
            cleanup_secret_files(&session.cleanup_paths);
        }
        Ok(())
    }
}

/// Resolves the default interactive shell for the current operating system,
/// respecting the user's `terminal.local_shell_command` override in `config.toml` when set.
fn default_shell_command() -> (String, Vec<String>, String) {
    if let Ok(cm) = rustconn_core::config::ConfigManager::new()
        && let Ok(settings) = cm.load_settings()
    {
        let trimmed = settings.terminal.local_shell_command.trim();
        if !trimmed.is_empty() {
            let parts: Vec<String> = trimmed.split_whitespace().map(str::to_string).collect();
            if let Some((prog, rest)) = parts.split_first() {
                let label = std::path::Path::new(prog)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map_or_else(|| "Local Shell".to_string(), str::to_string);
                return (prog.clone(), rest.to_vec(), label);
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if std::env::var_os("ComSpec").is_some() {
            let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".to_string());
            return (shell, Vec::new(), "Local Shell".to_string());
        }
        (
            "powershell.exe".to_string(),
            Vec::new(),
            "PowerShell".to_string(),
        )
    }

    #[cfg(not(target_os = "windows"))]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "/bin/zsh".to_string());
        let label = std::path::Path::new(&shell)
            .file_name()
            .and_then(|n| n.to_str())
            .map_or_else(|| "Local Shell".to_string(), str::to_string);
        (shell, vec!["-l".to_string()], label)
    }
}
