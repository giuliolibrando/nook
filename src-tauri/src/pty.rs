//! Cross-platform PTY session manager backed by `portable-pty`.
//!
//! Works uniformly on macOS, Linux (POSIX PTY), and Windows (ConPTY).

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::Local;
use data_encoding::BASE64;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Optional session log destination attached to a spawned PTY session.
#[derive(Debug, Clone)]
pub(crate) struct PtyLogConfig {
    pub(crate) path: PathBuf,
    pub(crate) timestamps: bool,
    pub(crate) strip_ansi: bool,
}

fn open_session_log(cfg: &PtyLogConfig) -> Option<BufWriter<File>> {
    if let Some(parent) = cfg.path.parent()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        tracing::warn!(%err, dir = %parent.display(), "Failed to create session log directory");
        return None;
    }
    match OpenOptions::new().create(true).append(true).open(&cfg.path) {
        Ok(file) => {
            let mut writer = BufWriter::new(file);
            let stamp = Local::now().format("%Y-%m-%d %H:%M:%S");
            let _ = writeln!(writer, "=== Session started at {stamp} ===");
            let _ = writer.flush();
            Some(writer)
        }
        Err(err) => {
            tracing::warn!(%err, path = %cfg.path.display(), "Failed to open session log file");
            None
        }
    }
}

fn strip_ansi_bytes(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == 0x1b && i + 1 < input.len() && input[i + 1] == b'[' {
            i += 2;
            while i < input.len() && !(0x40..=0x7e).contains(&input[i]) {
                i += 1;
            }
            if i < input.len() {
                i += 1;
            }
        } else if input[i] == 0x1b && i + 1 < input.len() && input[i + 1] == b']' {
            // Skip OSC sequence terminated by BEL (0x07) or ST (ESC \)
            i += 2;
            while i < input.len() {
                if input[i] == 0x07 {
                    i += 1;
                    break;
                }
                if input[i] == 0x1b && i + 1 < input.len() && input[i + 1] == b'\\' {
                    i += 2;
                    break;
                }
                i += 1;
            }
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    out
}

fn write_log_chunk(
    writer: &mut BufWriter<File>,
    chunk: &[u8],
    timestamps: bool,
    strip_ansi: bool,
    at_line_start: &mut bool,
) {
    let owned;
    let data: &[u8] = if strip_ansi {
        owned = strip_ansi_bytes(chunk);
        &owned
    } else {
        chunk
    };

    if timestamps {
        for &byte in data {
            if byte == b'\r' {
                continue;
            }
            if *at_line_start && byte != b'\n' {
                let ts = Local::now().format("[%Y-%m-%d %H:%M:%S] ");
                let _ = write!(writer, "{ts}");
                *at_line_start = false;
            }
            let _ = writer.write_all(&[byte]);
            if byte == b'\n' {
                *at_line_start = true;
            }
        }
    } else {
        let _ = writer.write_all(data);
    }
    let _ = writer.flush();
}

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

fn spawn_pty_reader_thread(
    app: AppHandle,
    session_id: String,
    mut reader: Box<dyn Read + Send>,
    thread_cleanup: Vec<PathBuf>,
    log_config: Option<PtyLogConfig>,
) -> Result<(), String> {
    let mut log_writer = log_config.as_ref().and_then(open_session_log);
    let log_timestamps = log_config.as_ref().is_some_and(|c| c.timestamps);
    let log_strip_ansi = log_config.as_ref().is_some_and(|c| c.strip_ansi);
    std::thread::Builder::new()
        .name(format!("nook-pty-{}", &session_id[..8]))
        .spawn(move || {
            let mut buf = [0u8; 4096];
            let mut at_line_start = true;
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Some(ref mut lw) = log_writer {
                            write_log_chunk(
                                lw,
                                &buf[..n],
                                log_timestamps,
                                log_strip_ansi,
                                &mut at_line_start,
                            );
                        }
                        let encoded = BASE64.encode(&buf[..n]);
                        let _ = app.emit(
                            "pty:data",
                            PtyDataEvent {
                                session_id: session_id.clone(),
                                data_b64: encoded,
                            },
                        );
                    }
                }
            }
            if let Some(ref mut lw) = log_writer {
                let stamp = Local::now().format("%Y-%m-%d %H:%M:%S");
                let _ = writeln!(lw, "\n=== Session ended at {stamp} ===");
                let _ = lw.flush();
            }
            cleanup_secret_files(&thread_cleanup);
            let _ = app.emit(
                "pty:exit",
                PtyExitEvent {
                    session_id,
                    exit_code: None,
                },
            );
        })
        .map_err(|e| format!("Failed to start PTY reader thread: {e}"))?;
    Ok(())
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
        self.spawn_command_with_log(
            app,
            title,
            &program,
            &args,
            &HashMap::new(),
            &[],
            Vec::new(),
            None,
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
        self.spawn_command_with_log(
            app,
            title,
            program,
            args,
            extra_env,
            secret_env,
            cleanup_paths,
            None,
            cols,
            rows,
        )
    }

    /// Spawns a PTY command with an optional session log file destination.
    #[allow(
        clippy::too_many_arguments,
        reason = "PTY spawn takes explicit command, args, env, askpass cleanup paths, log config, and geometry"
    )]
    pub(crate) fn spawn_command_with_log(
        &self,
        app: &AppHandle,
        title: String,
        program: &str,
        args: &[String],
        extra_env: &HashMap<String, String>,
        secret_env: &[Zeroizing<String>],
        cleanup_paths: Vec<PathBuf>,
        log_config: Option<PtyLogConfig>,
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

        let reader = pair.master.try_clone_reader().map_err(|e| {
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

        spawn_pty_reader_thread(
            app.clone(),
            session_id.clone(),
            reader,
            thread_cleanup,
            log_config,
        )?;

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
