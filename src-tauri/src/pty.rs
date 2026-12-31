//! Cross-platform PTY session manager backed by `portable-pty`.
//!
//! Works uniformly on macOS, Linux (POSIX PTY), and Windows (ConPTY).

use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime};

use chrono::Local;
use chrono::format::StrftimeItems;
use data_encoding::BASE64;
use portable_pty::{
    Child, ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::auto_reply::{AutoReplies, Reply};
use crate::output_flow::{OutputFlow, Pieces};
use crate::recording::RecordingSlot;
use crate::session_record::SessionRecord;
use rustconn_core::terminal_share::SharedTerminal;

/// Optional session log destination attached to a spawned PTY session.
#[derive(Debug, Clone)]
pub(crate) struct PtyLogConfig {
    pub(crate) path: PathBuf,
    pub(crate) timestamps: bool,
    /// Format of the timestamps; the default one when it is empty or not valid.
    pub(crate) timestamp_format: String,
    pub(crate) strip_ansi: bool,
    pub(crate) retention_days: u32,
    /// Size at which the log goes on in another file; 0 for no limit.
    pub(crate) max_bytes: u64,
    pub(crate) own_files: Option<OwnLogFiles>,
}

const LOG_TIMESTAMP: &str = "%Y-%m-%d %H:%M:%S";

/// How the logs of one connection are named, and how many of them are kept.
#[derive(Debug, Clone)]
pub(crate) struct OwnLogFiles {
    before_date: String,
    /// What follows the date, without the extension. `None` when the name has no date.
    after_date: Option<String>,
    max_files: usize,
}

impl OwnLogFiles {
    /// `file_name` still has its `${date}`.
    pub(crate) fn new(file_name: &str, max_files: u32) -> Self {
        let stem = Path::new(file_name)
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let (before, after) = match stem.split_once("${date}") {
            Some((before, after)) => (before.to_string(), Some(after.to_string())),
            None => (stem, None),
        };
        Self {
            before_date: before,
            after_date: after,
            max_files: usize::try_from(max_files).unwrap_or(usize::MAX),
        }
    }

    fn includes(&self, path: &Path) -> bool {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            return false;
        };
        let stem = split_log_part(stem).0;
        let Some(rest) = stem.strip_prefix(&self.before_date) else {
            return false;
        };
        match &self.after_date {
            None => rest.is_empty(),
            Some(after) => rest.strip_suffix(after.as_str()).is_some_and(|date| {
                chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%d_%H-%M-%S").is_ok()
            }),
        }
    }

    /// Deletes the oldest logs beyond the limit. `current` counts, and stays.
    fn prune(&self, current: &Path) {
        let Some(entries) = current.parent().and_then(|dir| std::fs::read_dir(dir).ok()) else {
            return;
        };
        let mut older: Vec<(SystemTime, PathBuf)> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path != current && self.includes(path) && is_nook_log(path))
            .filter_map(|path| Some((path.metadata().ok()?.modified().ok()?, path)))
            .collect();
        older.sort();
        let excess = (older.len() + 1).saturating_sub(self.max_files);
        for (_, path) in older.into_iter().take(excess) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Splits the number of a further part off the name of a log.
fn split_log_part(stem: &str) -> (&str, u32) {
    stem.rsplit_once("_part")
        .and_then(|(base, number)| Some((base, number.parse().ok()?)))
        .unwrap_or((stem, 1))
}

/// The file with the first part of the log that `path` is a part of.
pub(crate) fn first_log_part(path: &Path) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let (base, part) = split_log_part(stem);
    if part <= 1 {
        return path.to_path_buf();
    }
    let extension = path.extension().and_then(|e| e.to_str());
    path.with_file_name(extension.map_or_else(|| base.to_string(), |e| format!("{base}.{e}")))
}

/// The file with a further part of the log at `path`.
fn log_part_path(path: &Path, part: u32) -> PathBuf {
    if part <= 1 {
        return path.to_path_buf();
    }
    let mut name = path.file_stem().unwrap_or_default().to_os_string();
    name.push(format!("_part{part:03}"));
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    path.with_file_name(name)
}

/// First line of every session log, by which Nook recognises its own files.
const LOG_HEADER_PREFIX: &str = "=== Session started at ";

fn is_nook_log(path: &Path) -> bool {
    let mut start = [0u8; LOG_HEADER_PREFIX.len()];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == *LOG_HEADER_PREFIX.as_bytes())
}

/// Deletes expired session logs. A log may be in any folder the user chose, so files that Nook
/// did not write are left alone.
fn prune_expired_logs(dir: &Path, retention_days: u32) {
    if retention_days == 0 {
        return;
    }
    let max_age = Duration::from_secs(u64::from(retention_days) * 86_400);
    let now = SystemTime::now();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("log") || !path.is_file() {
            continue;
        }
        if let Ok(meta) = entry.metadata()
            && let Ok(modified) = meta.modified()
            && let Ok(age) = now.duration_since(modified)
            && age > max_age
            && is_nook_log(&path)
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The log of a running session.
struct SessionLog {
    config: PtyLogConfig,
    timestamp_format: String,
    writer: BufWriter<File>,
    part: u32,
    written: u64,
    at_line_start: bool,
}

impl SessionLog {
    fn open(config: &PtyLogConfig) -> Option<Self> {
        if let Some(parent) = config.path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                tracing::warn!(%err, dir = %parent.display(), "Failed to create session log directory");
                return None;
            }
            prune_expired_logs(parent, config.retention_days);
        }
        let part = Self::free_part(config, 1);
        let (writer, written) = Self::open_part(config, part)?;
        let format = config.timestamp_format.trim();
        let is_valid = !format.is_empty()
            && StrftimeItems::new(format).all(|item| !matches!(item, chrono::format::Item::Error));
        Some(Self {
            config: config.clone(),
            timestamp_format: if is_valid { format } else { LOG_TIMESTAMP }.to_string(),
            writer,
            part,
            written,
            at_line_start: true,
        })
    }

    /// The first part from `part` on that can be written to. Without a date in its name, a log
    /// goes on where the previous session left it.
    fn free_part(config: &PtyLogConfig, mut part: u32) -> u32 {
        let is_free = |path: &Path| match path.symlink_metadata() {
            Ok(m) if m.is_file() => {
                let is_full = config.max_bytes > 0 && m.len() >= config.max_bytes;
                // The path is anything the user, or an imported file, says: only a log goes on.
                !is_full && (m.len() == 0 || is_nook_log(path))
            }
            Ok(_) => false,
            Err(_) => true,
        };
        while !is_free(&log_part_path(&config.path, part)) {
            part += 1;
        }
        part
    }

    fn open_part(config: &PtyLogConfig, part: u32) -> Option<(BufWriter<File>, u64)> {
        let path = log_part_path(&config.path, part);
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        // It holds all that the terminal shows, and its folder may be open to others.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(file) => {
                // Also one that an earlier version has left.
                #[cfg(unix)]
                let _ = file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600));
                let mut writer = BufWriter::new(file);
                let stamp = Local::now().format(LOG_TIMESTAMP);
                // Each part starts like a log of its own, by which Nook recognises it.
                let _ = writeln!(writer, "{LOG_HEADER_PREFIX}{stamp} ===");
                let _ = writer.flush();
                let size = writer.get_ref().metadata().map_or(0, |m| m.len());
                if let Some(own) = &config.own_files {
                    own.prune(&path);
                }
                Some((writer, size))
            }
            Err(err) => {
                tracing::warn!(%err, path = %path.display(), "Failed to open session log file");
                None
            }
        }
    }

    fn write(&mut self, mut data: &[u8]) {
        // The next part starts with a new line, unless none comes for a long time.
        const LONGEST_LINE: u64 = 64 * 1024;
        let max = self.config.max_bytes;
        if max > 0 && self.written >= max {
            let line_end = if self.at_line_start {
                Some(0)
            } else {
                data.iter().position(|b| *b == b'\n').map(|end| end + 1)
            };
            if line_end.is_some() || self.written >= max.saturating_add(LONGEST_LINE) {
                let (rest_of_line, next) = data.split_at(line_end.unwrap_or(0));
                self.write_text(rest_of_line);
                data = next;
                let part = Self::free_part(&self.config, self.part + 1);
                if let Some((writer, written)) = Self::open_part(&self.config, part) {
                    self.writer = writer;
                    self.written = written;
                    self.part = part;
                }
            }
        }
        self.write_text(data);
        let _ = self.writer.flush();
    }

    fn write_text(&mut self, data: &[u8]) {
        if !self.config.timestamps {
            let _ = self.writer.write_all(data);
            self.written += data.len() as u64;
            if let Some(last) = data.last() {
                self.at_line_start = *last == b'\n';
            }
            return;
        }
        for &byte in data {
            if byte == b'\r' {
                continue;
            }
            if self.at_line_start && byte != b'\n' {
                let stamp = log_timestamp(&self.timestamp_format);
                let _ = write!(self.writer, "[{stamp}] ");
                self.written += stamp.len() as u64 + 3;
            }
            self.at_line_start = byte == b'\n';
            let _ = self.writer.write_all(&[byte]);
            self.written += 1;
        }
    }
}

/// The current time in a valid format. A plain `Z` at its end says that the time is in UTC.
fn log_timestamp(format: &str) -> String {
    if format.ends_with('Z') && !format.ends_with("%Z") {
        chrono::Utc::now().format(format).to_string()
    } else {
        Local::now().format(format).to_string()
    }
}

/// Removes terminal escape sequences from a stream, however its chunks split them.
#[derive(Default)]
struct AnsiStripper {
    state: AnsiState,
}

#[derive(Default, Clone, Copy)]
enum AnsiState {
    #[default]
    Text,
    Escape,
    /// `ESC (` and the like: one more byte follows.
    Designation,
    Csi,
    /// OSC, DCS, APC and PM, which end with BEL or `ESC \`.
    ControlString,
    ControlStringEscape,
}

impl AnsiStripper {
    fn strip(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len());
        for &byte in input {
            self.state = match (self.state, byte) {
                (AnsiState::Text | AnsiState::Escape | AnsiState::Csi, 0x1b) => AnsiState::Escape,
                (AnsiState::Text, _) => {
                    out.push(byte);
                    AnsiState::Text
                }
                (AnsiState::Escape, b'[') => AnsiState::Csi,
                (AnsiState::Escape, b']' | b'P' | b'_' | b'^') => AnsiState::ControlString,
                (AnsiState::Escape, 0x20..=0x2f) => AnsiState::Designation,
                (AnsiState::Csi, 0x20..=0x3f) => AnsiState::Csi,
                (AnsiState::ControlString | AnsiState::ControlStringEscape, 0x1b) => {
                    AnsiState::ControlStringEscape
                }
                (AnsiState::ControlString, 0x07)
                | (AnsiState::ControlStringEscape, b'\\')
                | (AnsiState::Escape | AnsiState::Designation | AnsiState::Csi, _) => {
                    AnsiState::Text
                }
                (AnsiState::ControlString | AnsiState::ControlStringEscape, _) => {
                    AnsiState::ControlString
                }
            };
        }
        out
    }
}

/// Payload emitted on the `pty:data` event whenever the PTY produces output.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PtyDataEvent {
    pub(crate) session_id: String,
    pub(crate) data_b64: String,
    /// The place of this output in the session, counted in events.
    pub(crate) seq: u64,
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
    /// The login is not over yet; `pty:ready` follows.
    pub(crate) connecting: bool,
    pub(crate) warning: Option<String>,
    pub(crate) recording: bool,
}

/// Initial buffered output and exit status returned atomically by `attach_pty`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PtyAttachSnapshot {
    pub(crate) chunks_b64: Vec<String>,
    /// The `seq` of the first output that is not in `chunks_b64`.
    pub(crate) next_seq: u64,
    /// The output has been shown before, in another window.
    pub(crate) replay: bool,
    pub(crate) ready: bool,
    pub(crate) exited: bool,
    pub(crate) exit_code: Option<u32>,
}

/// How much of the output of a session is kept to show it in another window.
const MAX_HISTORY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct PtyStreamState {
    /// How far the terminal is with it.
    pub(crate) flow: Arc<OutputFlow>,
    attached: bool,
    /// The latest output, as it was sent.
    history: VecDeque<String>,
    history_bytes: usize,
    next_seq: u64,
    exited: bool,
    exit_code: Option<u32>,
    /// Columns and rows.
    size: (u16, u16),
    /// Gets the output while the session is shared with other people.
    share: Option<ShareTap>,
}

/// What a session does while other people watch it.
#[derive(Debug, Clone)]
pub(crate) enum SharedEvent {
    /// Output, in base64.
    Output(String),
    Resize(u16, u16),
}

#[derive(Debug)]
struct ShareTap {
    events: broadcast::Sender<SharedEvent>,
    ended: watch::Sender<bool>,
}

impl Drop for ShareTap {
    fn drop(&mut self) {
        self.ended.send_replace(true);
    }
}

/// The output of a session from the moment it was shared.
#[derive(Clone)]
pub(crate) struct ShareFeed {
    state: Arc<Mutex<PtyStreamState>>,
    first_seq: u64,
    /// What was on the screen at that moment.
    screen: String,
}

/// What a person who begins to watch needs.
pub(crate) struct ShareStart {
    pub(crate) size: (u16, u16),
    /// In base64.
    pub(crate) chunks: Vec<String>,
    pub(crate) events: broadcast::Receiver<SharedEvent>,
}

impl ShareFeed {
    /// Shares a session. `ended` turns true when it ends or is no longer shared.
    /// `screen` stands for all the output before now; `None` gives that output too.
    pub(crate) fn open(
        state: Arc<Mutex<PtyStreamState>>,
        screen: Option<&str>,
    ) -> Result<(Self, watch::Receiver<bool>), String> {
        let mut guard = state
            .lock()
            .map_err(|_| "PTY stream state lock poisoned".to_string())?;
        if guard.exited {
            return Err("The session has ended".to_string());
        }
        let (events, _) = broadcast::channel(SHARED_EVENTS);
        let (ended, on_end) = watch::channel(false);
        guard.share = Some(ShareTap { events, ended });
        let first_seq = screen.map_or(0, |_| guard.next_seq);
        drop(guard);
        let feed = Self {
            state,
            first_seq,
            screen: BASE64.encode(screen.unwrap_or_default().as_bytes()),
        };
        Ok((feed, on_end))
    }

    /// All there is to show, and what comes next with nothing lost or repeated between them.
    pub(crate) fn join(&self) -> Option<ShareStart> {
        let guard = self.state.lock().ok()?;
        let events = guard.share.as_ref()?.events.subscribe();
        let oldest = guard.next_seq - guard.history.len() as u64;
        let skip = usize::try_from(self.first_seq.saturating_sub(oldest)).unwrap_or(usize::MAX);
        let mut chunks: Vec<String> = guard.history.iter().skip(skip).cloned().collect();
        // Older than all of the output, unless some of that is gone.
        if oldest <= self.first_seq && !self.screen.is_empty() {
            chunks.insert(0, self.screen.clone());
        }
        let size = guard.size;
        drop(guard);
        Some(ShareStart {
            size,
            chunks,
            events,
        })
    }

    pub(crate) fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.share = None;
        }
    }
}

impl PtyStreamState {
    fn resize(&mut self, size: (u16, u16)) {
        if self.size != size {
            self.size = size;
            if let Some(share) = &self.share {
                let _ = share.events.send(SharedEvent::Resize(size.0, size.1));
            }
        }
    }

    /// Keeps a piece of output, and returns its place when a page is there to show it.
    pub(crate) fn on_chunk(&mut self, encoded_b64: String) -> Option<u64> {
        let seq = self.next_seq;
        self.next_seq += 1;
        if let Some(share) = &self.share {
            let _ = share.events.send(SharedEvent::Output(encoded_b64.clone()));
        }
        self.history_bytes += encoded_b64.len();
        self.history.push_back(encoded_b64);
        while self.history_bytes > MAX_HISTORY_BYTES {
            let Some(oldest) = self.history.pop_front() else {
                break;
            };
            self.history_bytes -= oldest.len();
        }
        self.attached.then_some(seq)
    }

    pub(crate) fn on_exit(&mut self, exit_code: Option<u32>) -> bool {
        self.exited = true;
        self.exit_code = exit_code;
        self.share = None;
        self.attached
    }

    pub(crate) fn attach(&mut self) -> PtyAttachSnapshot {
        let replay = std::mem::replace(&mut self.attached, true);
        self.flow.shown(self.next_seq);
        PtyAttachSnapshot {
            chunks_b64: self.history.iter().cloned().collect(),
            next_seq: self.next_seq,
            replay,
            ready: false,
            exited: self.exited,
            exit_code: self.exit_code,
        }
    }
}

/// How many pieces of output a slow viewer may lag behind before it starts over.
const SHARED_EVENTS: usize = 1024;
const MAX_SHARED_BUFFER_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone)]
struct SharedSessionMeta {
    name: String,
    protocol: String,
    writable: bool,
    /// The saved connection it is of, if it is of one.
    connection_id: Option<String>,
}

/// How to tell that a session has got past its login.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum LoginCheck {
    /// There is none, or no way to know.
    #[default]
    None,
    /// The program puts the terminal in raw mode once the remote session is open. While `ssh` asks
    /// for a password or about a host key, the terminal is still in line mode.
    RawMode,
    /// As above, but the login itself runs on the other side, as with telnet.
    RemoteLogin,
    /// Windows does not tell the mode: a question of `ssh` on the last line says it is not over.
    Questions,
}

impl LoginCheck {
    pub(crate) fn for_program(program: &str) -> Self {
        if cfg!(not(unix)) {
            return if program == "ssh" {
                Self::Questions
            } else {
                Self::None
            };
        }
        match program {
            "ssh" | "mptcpize" | "mosh" => Self::RawMode,
            "telnet" => Self::RemoteLogin,
            _ => Self::None,
        }
    }
}

/// The end of what a session has shown.
fn last_shown(output: &Mutex<String>) -> Option<String> {
    let output = output.lock().ok()?;
    let start = output.char_indices().rev().nth(299).map_or(0, |(at, _)| at);
    Some(output[start..].to_string())
}

/// Whether the last line of a telnet session belongs to a login still going on.
fn awaits_remote_login(output: &str) -> bool {
    let line = output.rsplit('\n').next().unwrap_or_default().trim();
    let lower = line.to_lowercase();
    line.is_empty()
        || ["login:", "username:", "password:"]
            .iter()
            .any(|p| lower.contains(p))
}

/// Whether `ssh` is still at the login, from what it last showed. `calm` is for how many looks in
/// a row it has been the same.
fn awaits_ssh_login(output: &str, calm: u32) -> bool {
    // Five seconds: longer than most servers take to look at a password.
    const LONG: u32 = 20;
    let line = output.rsplit('\n').next().unwrap_or_default().trim();
    if line.is_empty() {
        // After a notice, or a password that has just been typed.
        return calm < LONG || output.trim().is_empty();
    }
    let lower = line.to_lowercase();
    let asks = [
        "password",
        "passphrase",
        "passcode",
        "verification code",
        "one-time",
        "yes/no",
        "pin for",
    ];
    calm == 0 || line.ends_with([':', '?', ')']) && asks.iter().any(|a| lower.contains(a))
}

/// A program to run in a terminal, and what belongs to its session.
#[derive(Default)]
pub(crate) struct PtyCommand {
    pub(crate) title: String,
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
    pub(crate) env: HashMap<String, String>,
    /// `NAME=value` pairs such as `SSH_ASKPASS` and `_RC_TGT_PW_FILE`.
    pub(crate) secret_env: Vec<Zeroizing<String>>,
    /// Temporary secret files, removed as soon as they are no longer needed.
    pub(crate) cleanup_paths: Vec<PathBuf>,
    /// Answers the prompts of the session.
    pub(crate) replies: Option<AutoReplies>,
    pub(crate) log: Option<PtyLogConfig>,
    pub(crate) record: SessionRecord,
    pub(crate) login: LoginCheck,
    /// The folder for a recording of the whole session, when it is to be recorded.
    pub(crate) record_in: Option<PathBuf>,
}

/// The terminal of a session, or `None` once it was closed.
pub(crate) type SharedMaster = Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>;
pub(crate) type SharedChild = Arc<Mutex<Box<dyn Child + Send + Sync>>>;

/// Shares `child`, which from then on remembers the exit code it was first seen with.
///
/// On Windows a program that is still shutting down when its console closes ends with another
/// code, the one for a program that was stopped.
pub(crate) fn share_child(child: Box<dyn Child + Send + Sync>) -> SharedChild {
    Arc::new(Mutex::new(Box::new(EndedOnce { child, ended: None })))
}

#[derive(Debug)]
struct EndedOnce {
    child: Box<dyn Child + Send + Sync>,
    ended: Option<ExitStatus>,
}

impl ChildKiller for EndedOnce {
    fn kill(&mut self) -> std::io::Result<()> {
        self.child.kill()
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        self.child.clone_killer()
    }
}

impl Child for EndedOnce {
    fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        if self.ended.is_none() {
            self.ended = self.child.try_wait()?;
        }
        Ok(self.ended.clone())
    }

    fn wait(&mut self) -> std::io::Result<ExitStatus> {
        if let Some(status) = self.try_wait()? {
            return Ok(status);
        }
        let status = self.child.wait()?;
        self.ended = Some(status.clone());
        Ok(status)
    }

    fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        self.child.as_raw_handle()
    }
}

/// Keeps the row of a cursor position report (`ESC [ row ; column R`) inside the `rows` that the
/// terminal was opened with.
///
/// A new Windows console asks where the cursor is, and never starts when the answer is below its
/// last row. That happens when a session starts again in a terminal that already has text.
fn cursor_report_within(data: &str, rows: u16) -> Option<String> {
    let (row, column) = data
        .strip_prefix("\u{1b}[")?
        .strip_suffix('R')?
        .split_once(';')?;
    let row: u16 = row.parse().ok()?;
    let column: u16 = column.parse().ok()?;
    (row > rows).then(|| format!("\u{1b}[{rows};{column}R"))
}

/// Closes the terminal when its program ends.
///
/// The output of a Windows pseudoconsole has no end of its own: without this, the reader waits
/// forever and the session looks open after its program is gone.
pub(crate) fn close_terminal_with_child(master: &SharedMaster, child: SharedChild) {
    // Weak, so that closing the session still closes its terminal at once.
    let master = Arc::downgrade(master);
    let watcher = std::thread::Builder::new().name("nook-pty-exit".to_string());
    let started = watcher.spawn(move || {
        while child
            .lock()
            .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        let terminal = master
            .upgrade()
            .and_then(|master| master.lock().ok()?.take());
        // Outside the lock: Windows may wait here until the last output was read.
        drop(terminal);
    });
    if let Err(err) = started {
        tracing::warn!(%err, "The session will look open after its program ends");
    }
}

/// Waits until a program ends and returns its exit code.
///
/// The program may have let go of its terminal long before: it is not kept locked meanwhile, as
/// closing the session has to stop it.
pub(crate) fn wait_for_exit(child: &SharedChild) -> Option<u32> {
    loop {
        let state = child.lock().ok()?.try_wait();
        match state {
            Ok(Some(status)) => return Some(status.exit_code()),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return None,
        }
    }
}

/// The most input a session keeps for a program that is not reading it.
const MAX_QUEUED_INPUT: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct InputState {
    queued: AtomicUsize,
    /// The session is over, or its terminal no longer takes input.
    closed: AtomicBool,
}

/// The input of a session, written in order by a thread of its own: writing waits for as long as
/// the program does not read. Dropping it discards what was not written yet.
struct PtyInput {
    queue: mpsc::Sender<Vec<u8>>,
    state: Arc<InputState>,
}

impl PtyInput {
    fn start(mut writer: Box<dyn Write + Send>) -> Result<Self, String> {
        let (queue, pending) = mpsc::channel::<Vec<u8>>();
        let state = Arc::new(InputState::default());
        let shared = Arc::clone(&state);
        std::thread::Builder::new()
            .name("nook-pty-input".to_string())
            .spawn(move || {
                // Until the session drops its end, even after the last write: dropping the
                // writer sends a line break, which would run what is on the command line of a
                // program that is still there.
                for data in pending {
                    for piece in data.chunks(4096) {
                        if shared.closed.load(Ordering::SeqCst) {
                            break;
                        }
                        if let Err(err) = writer.write_all(piece).and_then(|()| writer.flush()) {
                            tracing::debug!(%err, "The terminal takes no more input");
                            shared.closed.store(true, Ordering::SeqCst);
                            break;
                        }
                        shared.queued.fetch_sub(piece.len(), Ordering::SeqCst);
                    }
                }
            })
            .map_err(|e| format!("Failed to start PTY input thread: {e}"))?;
        Ok(Self { queue, state })
    }

    /// Queues all of `data`, or nothing. Never waits.
    fn send(&self, data: &str) -> Result<(), String> {
        let ended = || "PTY write failed: the session has ended".to_string();
        if self.state.closed.load(Ordering::SeqCst) {
            return Err(ended());
        }
        let queued = self.state.queued.fetch_add(data.len(), Ordering::SeqCst);
        if queued.saturating_add(data.len()) > MAX_QUEUED_INPUT {
            self.state.queued.fetch_sub(data.len(), Ordering::SeqCst);
            return Err(
                "Input not sent: the program in this terminal is not reading what was already sent"
                    .to_string(),
            );
        }
        self.queue
            .send(data.as_bytes().to_vec())
            .map_err(|_| ended())
    }

    /// Discards what was not written yet. Called before the program is told to end.
    fn stop(&self) {
        self.state.closed.store(true, Ordering::SeqCst);
    }
}

impl Drop for PtyInput {
    fn drop(&mut self) {
        self.stop();
    }
}

struct PtySession {
    master: SharedMaster,
    input: PtyInput,
    child: SharedChild,
    cleanup_paths: Vec<PathBuf>,
    record: SessionRecord,
    output_buffer: Arc<Mutex<String>>,
    stream_state: Arc<Mutex<PtyStreamState>>,
    share: Option<SharedSessionMeta>,
    replies: Option<SharedReplies>,
    recording: RecordingSlot,
    /// The rows that the terminal had when it was opened.
    opened_rows: u16,
}

type SharedReplies = Arc<Mutex<AutoReplies>>;

/// Incrementally decodes UTF-8 bytes across arbitrary chunk boundaries, holding back any
/// trailing incomplete multi-byte UTF-8 sequence in `carry` until the next chunk arrives.
pub(crate) fn decode_utf8_streaming(carry: &mut Vec<u8>, chunk: &[u8]) -> String {
    carry.extend_from_slice(chunk);
    let mut out = String::new();
    let mut offset = 0;
    while offset < carry.len() {
        match std::str::from_utf8(&carry[offset..]) {
            Ok(valid) => {
                out.push_str(valid);
                offset = carry.len();
            }
            Err(err) => {
                let valid_len = err.valid_up_to();
                if valid_len > 0
                    && let Ok(valid) = std::str::from_utf8(&carry[offset..offset + valid_len])
                {
                    out.push_str(valid);
                    offset += valid_len;
                }
                if let Some(bad_len) = err.error_len() {
                    out.push('\u{FFFD}');
                    offset += bad_len;
                } else {
                    // Incomplete trailing UTF-8 sequence — keep in `carry` for next chunk.
                    break;
                }
            }
        }
    }
    carry.drain(..offset);
    out
}

fn append_shared_text(output_buffer: &Arc<Mutex<String>>, text: &str) {
    let clean = text.replace('\r', "");
    if clean.is_empty() {
        return;
    }
    if let Ok(mut guard) = output_buffer.lock() {
        guard.push_str(&clean);
        if guard.len() > MAX_SHARED_BUFFER_BYTES {
            let excess = guard.len() - MAX_SHARED_BUFFER_BYTES;
            let mut cut = excess;
            while cut < guard.len() && !guard.is_char_boundary(cut) {
                cut += 1;
            }
            guard.drain(..cut);
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "reader thread receives session handles, cleanup paths, log config, shared buffer, child handle, and attach stream state"
)]
fn spawn_pty_reader_thread(
    app: AppHandle,
    session_id: String,
    reader: Box<dyn Read + Send>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    thread_cleanup: Vec<PathBuf>,
    record: SessionRecord,
    log_config: Option<PtyLogConfig>,
    output_buffer: Arc<Mutex<String>>,
    stream_state: Arc<Mutex<PtyStreamState>>,
    replies: Option<(PtyManager, SharedReplies)>,
    recording: RecordingSlot,
) -> Result<(), String> {
    let mut log_writer = log_config.as_ref().and_then(SessionLog::open);
    let log_strip_ansi = log_config.as_ref().is_some_and(|c| c.strip_ansi);
    let flow = stream_state
        .lock()
        .map(|state| Arc::clone(&state.flow))
        .unwrap_or_default();
    let pieces = Pieces::of(format!("nook-out-{}", &session_id[..8]), reader)
        .map_err(|e| format!("Failed to start PTY reader thread: {e}"))?;
    std::thread::Builder::new()
        .name(format!("nook-pty-{}", &session_id[..8]))
        .spawn(move || {
            let mut utf8_carry = Vec::new();
            let mut ansi = AnsiStripper::default();
            for piece in pieces {
                recording.output(&piece);
                let stripped = ansi.strip(&piece);
                if let Some(ref mut log) = log_writer {
                    let data = if log_strip_ansi { &stripped } else { &piece };
                    log.write(data);
                }
                let decoded = decode_utf8_streaming(&mut utf8_carry, &stripped);
                append_shared_text(&output_buffer, &decoded);
                if let Some((manager, replies)) = &replies {
                    let found = replies.lock().map(|mut r| r.feed(&decoded));
                    for reply in found.unwrap_or_default() {
                        manager.type_reply(&session_id, reply);
                    }
                }
                let encoded = BASE64.encode(&piece);
                let shown_at = stream_state
                    .lock()
                    .ok()
                    .and_then(|mut st| st.on_chunk(encoded.clone()));
                if let Some(seq) = shown_at {
                    let _ = app.emit(
                        "pty:data",
                        PtyDataEvent {
                            session_id: session_id.clone(),
                            data_b64: encoded,
                            seq,
                        },
                    );
                    flow.wait(seq);
                }
            }
            if let Some(lw) = log_writer.as_mut().map(|log| &mut log.writer) {
                let stamp = Local::now().format("%Y-%m-%d %H:%M:%S");
                let _ = writeln!(lw, "\n=== Session ended at {stamp} ===");
                let _ = lw.flush();
            }
            recording.stop();
            cleanup_secret_files(&thread_cleanup);
            let exit_code = wait_for_exit(&child);
            // Before the login, the last line says why it failed.
            let reason = (!record.is_ready())
                .then(|| last_line(&output_buffer))
                .flatten();
            record.finish(exit_code, reason);
            let should_emit = stream_state
                .lock()
                .ok()
                .is_none_or(|mut st| st.on_exit(exit_code));
            if should_emit {
                let _ = app.emit(
                    "pty:exit",
                    PtyExitEvent {
                        session_id,
                        exit_code,
                    },
                );
            }
        })
        .map_err(|e| format!("Failed to start PTY reader thread: {e}"))?;
    Ok(())
}

fn last_line(output: &Mutex<String>) -> Option<String> {
    let text = output.lock().ok()?.clone();
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty())?;
    Some(line.chars().take(200).collect())
}

/// How long a secret file stays after `ssh` last read it. A server that offers both
/// `keyboard-interactive` and `password` asks twice, so it cannot go at the first read.
const SECRET_KEEP_AFTER_READ: Duration = Duration::from_secs(30);
/// How long a secret file stays when nothing reads it, as when a key was accepted instead.
/// Long enough for a slow server and for the user to answer a prompt.
const SECRET_KEEP_UNREAD: Duration = Duration::from_secs(600);

/// Removes the secret files of a session as soon as `ssh` no longer needs them.
///
/// What the terminal shows says nothing about authentication: a server banner is printed before
/// it and can look like a shell prompt. The askpass helper updates the modification time of the
/// file it reads instead.
fn spawn_secret_reaper(paths: &[PathBuf], after_read: Duration, unread: Duration, poll: Duration) {
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let mut pending: Vec<(PathBuf, SystemTime)> = paths
        .iter()
        .filter_map(|path| modified(path).map(|created| (path.clone(), created)))
        .collect();
    if pending.is_empty() {
        return;
    }
    let started = std::time::Instant::now();
    let spawned = std::thread::Builder::new()
        .name("nook-secret-reaper".to_string())
        .spawn(move || {
            while !pending.is_empty() {
                std::thread::sleep(poll);
                pending.retain(|(path, created)| {
                    // Gone when the session ended first.
                    let Some(last) = modified(path) else {
                        return false;
                    };
                    let expired = if last == *created {
                        started.elapsed() >= unread
                    } else {
                        last.elapsed().is_ok_and(|age| age >= after_read)
                    };
                    if expired {
                        let _ = std::fs::remove_file(path);
                    }
                    !expired
                });
            }
        });
    if let Err(err) = spawned {
        tracing::warn!(%err, "Secret files stay on disk until the session ends");
    }
}

fn cleanup_secret_files(paths: &[PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

/// Thread-safe registry of active PTY sessions owned by Tauri state.
#[derive(Clone)]
pub(crate) struct PtyManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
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
            sessions: Arc::new(Mutex::new(HashMap::new())),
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
        self.spawn(
            app,
            PtyCommand {
                title,
                program,
                args,
                ..PtyCommand::default()
            },
            cols,
            rows,
        )
    }

    /// Runs a program such as `ssh` or a shell inside a new PTY.
    #[expect(
        clippy::too_many_lines,
        reason = "PTY spawn wires environment, reader and writer handles, and the session threads"
    )]
    pub(crate) fn spawn(
        &self,
        app: &AppHandle,
        command: PtyCommand,
        cols: u16,
        rows: u16,
    ) -> Result<SpawnedSession, String> {
        let PtyCommand {
            title,
            program,
            args,
            env: extra_env,
            secret_env,
            cleanup_paths,
            replies,
            log: log_config,
            record,
            login,
            record_in,
        } = command;
        let replies = replies.map(|r| Arc::new(Mutex::new(r)));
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

        let mut cmd = CommandBuilder::new(&program);
        for arg in &args {
            cmd.arg(arg);
        }

        // Standard terminal environment for proper colors, UTF-8 locale, and line editing.
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (k, v) in crate::locale_env::utf8_locale_overrides() {
            cmd.env(k, v);
        }
        for (k, v) in &extra_env {
            cmd.env(k, v);
        }
        for entry in &secret_env {
            if let Some((k, v)) = entry.split_once('=') {
                cmd.env(k, v);
            }
        }

        let child = pair.slave.spawn_command(cmd).map_err(|e| {
            cleanup_secret_files(&cleanup_paths);
            format_spawn_error(&program, &e.to_string())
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
        let input =
            PtyInput::start(writer).inspect_err(|_| cleanup_secret_files(&cleanup_paths))?;

        let session_id = Uuid::new_v4().to_string();
        let command_preview = if args.is_empty() {
            program
        } else {
            format!("{program} {}", args.join(" "))
        };

        let thread_cleanup = cleanup_paths.clone();
        let output_buffer = Arc::new(Mutex::new(String::new()));
        let stream_state = Arc::new(Mutex::new(PtyStreamState {
            size: (cols.max(10), rows.max(4)),
            ..PtyStreamState::default()
        }));
        let child_arc = share_child(child);
        let master = Arc::new(Mutex::new(Some(pair.master)));
        let recording = RecordingSlot::default();
        let not_recording = record_in.and_then(|dir| {
            let size = (cols.max(10), rows.max(4));
            recording.start(&dir, &title, size).err()
        });
        let is_recording = recording.is_on();
        if cfg!(windows) {
            close_terminal_with_child(&master, Arc::clone(&child_arc));
        }

        {
            let mut guard = self
                .sessions
                .lock()
                .map_err(|_| "PTY session lock poisoned".to_string())?;
            guard.insert(
                session_id.clone(),
                PtySession {
                    master,
                    input,
                    child: Arc::clone(&child_arc),
                    cleanup_paths,
                    record: record.clone(),
                    output_buffer: Arc::clone(&output_buffer),
                    stream_state: Arc::clone(&stream_state),
                    share: None,
                    replies: replies.clone(),
                    recording: recording.clone(),
                    opened_rows: rows.max(4),
                },
            );
        }

        spawn_secret_reaper(
            &thread_cleanup,
            SECRET_KEEP_AFTER_READ,
            SECRET_KEEP_UNREAD,
            Duration::from_secs(1),
        );
        spawn_pty_reader_thread(
            app.clone(),
            session_id.clone(),
            reader,
            child_arc,
            thread_cleanup,
            record.clone(),
            log_config,
            output_buffer,
            stream_state,
            replies.map(|replies| (self.clone(), replies)),
            recording,
        )?;
        if login == LoginCheck::None {
            record.mark_ready();
        } else {
            self.watch_login(app.clone(), session_id.clone(), login);
        }

        Ok(SpawnedSession {
            session_id,
            title,
            command_preview,
            connecting: login != LoginCheck::None,
            warning: not_recording.or_else(|| record.warning()),
            recording: is_recording,
        })
    }

    /// Emits `pty:ready` when the login of a session is over.
    fn watch_login(&self, app: AppHandle, session_id: String, login: LoginCheck) {
        let manager = self.clone();
        let watcher = std::thread::Builder::new().name("nook-login-watch".to_string());
        let started = watcher.spawn(move || {
            let mut previous = String::new();
            let mut calm = 0;
            while let Some((raw_mode, output)) = manager.login_state(&session_id) {
                calm = if output == previous { calm + 1 } else { 0 };
                let over = match login {
                    LoginCheck::None => true,
                    LoginCheck::RawMode => raw_mode,
                    LoginCheck::RemoteLogin => {
                        raw_mode && calm > 0 && !awaits_remote_login(&output)
                    }
                    LoginCheck::Questions => !awaits_ssh_login(&output, calm),
                };
                if over {
                    // Where this is a guess, the automatic replies did not wait for it.
                    let replies_waited = login != LoginCheck::Questions;
                    if manager.mark_ready(&session_id, replies_waited) {
                        let _ = app.emit("pty:ready", session_id);
                    }
                    return;
                }
                previous = output;
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        if let Err(err) = started {
            tracing::warn!(%err, "The session will keep looking as if it were connecting");
        }
    }

    fn mark_ready(&self, session_id: &str, replies_waited: bool) -> bool {
        let session = self.sessions.lock().ok().and_then(|guard| {
            guard
                .get(session_id)
                .map(|s| (s.record.clone(), s.replies.clone()))
        });
        let Some((record, replies)) = session else {
            return false;
        };
        let ready = record.mark_ready();
        if ready
            && replies_waited
            && let Some(reply) = replies.and_then(|r| r.lock().ok()?.arm())
        {
            self.type_reply(session_id, reply);
        }
        ready
    }

    /// Types an automatic reply, after its delay.
    fn type_reply(&self, session_id: &str, reply: Reply) {
        if reply.delay.is_zero() {
            if let Err(err) = self.write(session_id, &reply.text) {
                tracing::debug!(%err, "An automatic reply was not sent");
            }
            return;
        }
        let manager = self.clone();
        let session_id = session_id.to_string();
        let started = std::thread::Builder::new()
            .name("nook-auto-reply".to_string())
            .spawn(move || {
                std::thread::sleep(reply.delay);
                if let Err(err) = manager.write(&session_id, &reply.text) {
                    tracing::debug!(%err, "An automatic reply was not sent");
                }
            });
        if let Err(err) = started {
            tracing::warn!(%err, "An automatic reply was not sent");
        }
    }

    /// Whether the terminal is in raw mode and what it last showed, or `None` once the session is
    /// over.
    #[cfg(unix)]
    fn login_state(&self, session_id: &str) -> Option<(bool, String)> {
        use nix::sys::termios::LocalFlags;
        let (raw_mode, output, exited) = {
            let guard = self.sessions.lock().ok()?;
            let session = guard.get(session_id)?;
            let raw_mode = session
                .master
                .lock()
                .ok()?
                .as_ref()
                .and_then(|master| master.get_termios())
                .is_some_and(|t| !t.local_flags.contains(LocalFlags::ICANON));
            let state = (
                raw_mode,
                Arc::clone(&session.output_buffer),
                Arc::clone(&session.stream_state),
            );
            drop(guard);
            state
        };
        if exited.lock().is_ok_and(|state| state.exited) {
            return None;
        }
        Some((raw_mode, last_shown(&output)?))
    }

    #[cfg(not(unix))]
    fn login_state(&self, session_id: &str) -> Option<(bool, String)> {
        let (output, stream) = {
            let guard = self.sessions.lock().ok()?;
            let session = guard.get(session_id)?;
            let state = (
                Arc::clone(&session.output_buffer),
                Arc::clone(&session.stream_state),
            );
            drop(guard);
            state
        };
        if stream.lock().is_ok_and(|state| state.exited) {
            return None;
        }
        Some((false, last_shown(&output)?))
    }

    /// Sends raw UTF-8 terminal input bytes to the PTY, without waiting for the program to read.
    pub(crate) fn write(&self, session_id: &str, data: &str) -> Result<(), String> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?;
        let session = guard
            .get(session_id)
            .ok_or_else(|| format!("PTY session not found: {session_id}"))?;
        let within = cfg!(windows)
            .then(|| cursor_report_within(data, session.opened_rows))
            .flatten();
        let data = within.as_deref().unwrap_or(data);
        // First, so that it comes before the answer of the program.
        session.recording.input(data);
        let sent = session.input.send(data);
        drop(guard);
        sent
    }

    /// Records a session from now on into a file in `dir`.
    pub(crate) fn start_recording(
        &self,
        session_id: &str,
        dir: &Path,
        name: &str,
    ) -> Result<(), String> {
        let (recording, size) = self.recording_of(session_id)?;
        recording.start(dir, name, size)
    }

    /// Ends the recording of a session, and returns its name if there was one.
    pub(crate) fn stop_recording(&self, session_id: &str) -> Result<Option<String>, String> {
        Ok(self.recording_of(session_id)?.0.stop())
    }

    /// The output of a session, to share it.
    pub(crate) fn stream_of(&self, session_id: &str) -> Result<Arc<Mutex<PtyStreamState>>, String> {
        self.sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?
            .get(session_id)
            .map(|s| Arc::clone(&s.stream_state))
            .ok_or_else(|| format!("PTY session not found: {session_id}"))
    }

    fn recording_of(&self, session_id: &str) -> Result<(RecordingSlot, (u16, u16)), String> {
        self.sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?
            .get(session_id)
            .map(|s| {
                let size = s.stream_state.lock().map_or((80, 24), |state| state.size);
                (s.recording.clone(), size)
            })
            .ok_or_else(|| format!("PTY session not found: {session_id}"))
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
        if let Ok(mut state) = session.stream_state.lock() {
            state.resize((cols.max(4), rows.max(2)));
        }
        session.recording.resize(cols.max(4), rows.max(2));
        let master = session
            .master
            .lock()
            .map_err(|_| "PTY lock poisoned".to_string())?;
        // The program has ended, and its terminal with it.
        let Some(master) = master.as_ref() else {
            return Ok(());
        };
        master
            .resize(PtySize {
                rows: rows.max(2),
                cols: cols.max(4),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("PTY resize failed: {e}"))
    }

    /// Atomically attaches a frontend listener to `session_id`, draining any buffered initial
    /// output and returning any already-completed exit status so early output/exits are never lost.
    pub(crate) fn attach(&self, session_id: &str) -> Result<PtyAttachSnapshot, String> {
        let (stream_state, record) = {
            let guard = self
                .sessions
                .lock()
                .map_err(|_| "PTY session lock poisoned".to_string())?;
            let found = guard
                .get(session_id)
                .map(|s| (Arc::clone(&s.stream_state), s.record.clone()))
                .ok_or_else(|| format!("PTY session not found: {session_id}"))?;
            drop(guard);
            found
        };
        let mut snapshot = stream_state
            .lock()
            .map_err(|_| "PTY stream state lock poisoned".to_string())?
            .attach();
        snapshot.ready = record.is_ready();
        Ok(snapshot)
    }

    /// The terminal has shown all the output before the piece `next`.
    pub(crate) fn shown(&self, session_id: &str, next: u64) {
        if let Ok(state) = self.stream_of(session_id)
            && let Ok(state) = state.lock()
        {
            state.flow.shown(next);
        }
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
        if let Some(session) = removed {
            // First, so that the signal does not count as the session's own exit.
            session.record.finish(None, None);
            session.input.stop();
            session.recording.stop();
            if let Ok(mut state) = session.stream_state.lock() {
                state.share = None;
            }
            if let Ok(mut child) = session.child.lock() {
                let _ = child.kill();
            }
            cleanup_secret_files(&session.cleanup_paths);
        }
        Ok(())
    }

    /// Terminates all active PTY sessions and deletes every tracked askpass/tunnel secret file.
    pub(crate) fn close_all(&self) {
        let drained: Vec<PtySession> = {
            let Ok(mut guard) = self.sessions.lock() else {
                return;
            };
            guard.drain().map(|(_, s)| s).collect()
        };
        for session in drained {
            session.record.finish(None, None);
            session.input.stop();
            session.recording.stop();
            if let Ok(mut state) = session.stream_state.lock() {
                state.share = None;
            }
            if let Ok(mut child) = session.child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
            cleanup_secret_files(&session.cleanup_paths);
        }
    }

    /// Updates MCP sharing state (`none`, `read_only`, `read_write`) for a live PTY session.
    #[expect(
        clippy::significant_drop_tightening,
        reason = "mutex guard protects lookup and mutation of the session share metadata"
    )]
    pub(crate) fn set_session_share(
        &self,
        session_id: &str,
        name: &str,
        protocol: &str,
        connection_id: Option<&str>,
        mode: &str,
    ) -> Result<(), String> {
        let mut guard = self
            .sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?;
        let session = guard
            .get_mut(session_id)
            .ok_or_else(|| format!("PTY session not found: {session_id}"))?;
        session.share = match mode {
            "read_only" | "read_write" => Some(SharedSessionMeta {
                name: name.to_string(),
                protocol: protocol.to_string(),
                writable: mode == "read_write",
                connection_id: connection_id.map(str::to_string),
            }),
            _ => None,
        };
        Ok(())
    }

    /// Stops sharing every session.
    pub(crate) fn unshare_all(&self) {
        if let Ok(mut guard) = self.sessions.lock() {
            for session in guard.values_mut() {
                session.share = None;
            }
        }
    }

    /// The saved connection that a shared session is of.
    pub(crate) fn connection_of_shared(&self, session_id: &str) -> Option<String> {
        let guard = self.sessions.lock().ok()?;
        guard.get(session_id)?.share.as_ref()?.connection_id.clone()
    }

    /// Lists all PTY sessions currently shared with MCP clients.
    pub(crate) fn list_shared_sessions(&self) -> Vec<SharedTerminal> {
        let Ok(guard) = self.sessions.lock() else {
            return Vec::new();
        };
        guard
            .iter()
            .filter_map(|(id, sess)| sess.shared(id))
            .collect()
    }

    /// Reads the buffered terminal output of a shared PTY session (by session ID or tab name).
    pub(crate) fn read_shared_session(
        &self,
        session_or_name: &str,
    ) -> Result<(SharedTerminal, String), String> {
        let (terminal, buf_lock) = {
            let guard = self
                .sessions
                .lock()
                .map_err(|_| "PTY session lock poisoned".to_string())?;
            let (sess, terminal) = find_shared(&guard, session_or_name)?;
            (terminal, Arc::clone(&sess.output_buffer))
        };
        let text = buf_lock.lock().map(|g| g.clone()).unwrap_or_default();
        Ok((terminal, text))
    }

    /// Checks whether a shared PTY session exists and is shared with Read & Write permissions.
    pub(crate) fn check_shared_writable(
        &self,
        session_or_name: &str,
    ) -> Result<SharedTerminal, String> {
        let guard = self
            .sessions
            .lock()
            .map_err(|_| "PTY session lock poisoned".to_string())?;
        let (_, terminal) = find_shared(&guard, session_or_name)?;
        writable(terminal)
    }

    /// Types text into a shared PTY session if it is shared with Read & Write permissions.
    pub(crate) fn send_to_shared_session(
        &self,
        session_or_name: &str,
        text: &str,
    ) -> Result<SharedTerminal, String> {
        let terminal = {
            let guard = self
                .sessions
                .lock()
                .map_err(|_| "PTY session lock poisoned".to_string())?;
            let (sess, terminal) = find_shared(&guard, session_or_name)?;
            let terminal = writable(terminal)?;
            sess.recording.input(text);
            sess.input.send(text)?;
            drop(guard);
            terminal
        };
        Ok(terminal)
    }
}

impl PtySession {
    /// What assistants know of the session with this ID, when it is shared with them.
    fn shared(&self, id: &str) -> Option<SharedTerminal> {
        self.share.as_ref().map(|meta| SharedTerminal {
            id: id.to_string(),
            name: meta.name.clone(),
            protocol: meta.protocol.clone(),
            writable: meta.writable,
            ended: self.stream_state.lock().is_ok_and(|state| state.exited),
        })
    }
}

fn writable(terminal: SharedTerminal) -> Result<SharedTerminal, String> {
    if terminal.ended {
        return Err(format!("Terminal '{}' has ended", terminal.name));
    }
    if !terminal.writable {
        return Err(format!(
            "Terminal '{}' is shared Read-Only; enable Read & Write to send input",
            terminal.name
        ));
    }
    Ok(terminal)
}

/// The shared session the assistant means.
fn find_shared<'a>(
    sessions: &'a HashMap<String, PtySession>,
    session_or_name: &str,
) -> Result<(&'a PtySession, SharedTerminal), String> {
    let mut shared: Vec<_> = sessions
        .iter()
        .filter_map(|(id, sess)| Some((sess, sess.shared(id)?)))
        .collect();
    let at = pick_shared(shared.iter().map(|(_, t)| t), session_or_name)?;
    Ok(shared.swap_remove(at))
}

/// The place in `shared` of the one with this ID or name. Of several with the name, one that has
/// not ended is meant.
fn pick_shared<'a>(
    shared: impl Iterator<Item = &'a SharedTerminal>,
    session_or_name: &str,
) -> Result<usize, String> {
    let mut named = Vec::new();
    for (at, terminal) in shared.enumerate() {
        if terminal.id == session_or_name {
            return Ok(at);
        }
        if terminal.name.eq_ignore_ascii_case(session_or_name) {
            named.push((at, terminal.ended));
        }
    }
    if named.iter().any(|(_, ended)| !ended) {
        named.retain(|(_, ended)| !ended);
    }
    match named.as_slice() {
        [(at, _)] => Ok(*at),
        [] => Err(format!("No shared terminal matching '{session_or_name}'")),
        _ => Err(format!(
            "More than one shared terminal is named '{session_or_name}'; use its session ID"
        )),
    }
}

/// Formats a concise, user-friendly spawn error instead of dumping the full `PATH`.
fn format_spawn_error(program: &str, raw: &str) -> String {
    format_spawn_error_for(program, raw, cfg!(windows))
}

fn format_spawn_error_for(program: &str, raw: &str, windows: bool) -> String {
    let lower = raw.to_ascii_lowercase();
    let missing = lower.contains("not found")
        || lower.contains("no such file")
        || lower.contains("unable to spawn")
        || lower.contains("cannot find")
        // Windows writes the reason in its own language, but not the number.
        || (windows && lower.contains("(os error 2)"));
    if missing && windows {
        match program {
            "telnet" => {
                return "The Telnet client of Windows is turned off. Open \"Turn Windows features on or off\", tick \"Telnet Client\" and try again".to_string();
            }
            "mosh" => {
                return "Mosh has no client for Windows. Use an SSH connection instead".to_string();
            }
            _ => {}
        }
    }
    if missing && !windows && ["picocom", "mosh", "telnet"].contains(&program) {
        let installer = if cfg!(target_os = "macos") {
            "brew install"
        } else {
            "sudo apt install"
        };
        return format!("{program} is not installed. Install it with: {installer} {program}");
    }
    if missing {
        return format!("'{program}' is not installed or not found on PATH.");
    }
    format!("Failed to spawn '{program}': {raw}")
}

/// Splits a command string into argv tokens respecting single quotes, double quotes,
/// and backslash escapes so paths with spaces work reliably.
///
/// On Windows a backslash is part of a path, except before a `"` inside double quotes.
pub(crate) fn split_shell_words(input: &str) -> Vec<String> {
    split_shell_words_for(input, cfg!(windows))
}

pub(crate) fn split_shell_words_for(input: &str, windows: bool) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;
    let mut has_token = false;

    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if escape {
            current.push(ch);
            escape = false;
            has_token = true;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' if !windows || chars.peek() == Some(&'"') => escape = true,
                _ => current.push(ch),
            }
            continue;
        }
        match ch {
            '\\' if !windows => {
                escape = true;
                has_token = true;
            }
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    words.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            _ => {
                current.push(ch);
                has_token = true;
            }
        }
    }
    if has_token {
        words.push(current);
    }
    words
}

/// Resolves the default interactive shell for the current operating system,
/// respecting the user's `terminal.local_shell_command` override in `config.toml` when set.
fn default_shell_command() -> (String, Vec<String>, String) {
    if let Ok(cm) = rustconn_core::config::ConfigManager::new()
        && let Ok(settings) = cm.load_settings()
    {
        let trimmed = settings.terminal.local_shell_command.trim();
        if !trimmed.is_empty() {
            let parts = split_shell_words(trimmed);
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
        let installed = ["pwsh.exe", "powershell.exe"]
            .into_iter()
            .find_map(rustconn_core::which::find_in_path)
            .map(|path| path.display().to_string());
        if let Some(shell) = installed.or_else(|| std::env::var("COMSPEC").ok()) {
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
            .unwrap_or_else(|| fallback_shell().to_string());
        let label = std::path::Path::new(&shell)
            .file_name()
            .and_then(|n| n.to_str())
            .map_or_else(|| "Local Shell".to_string(), str::to_string);
        (shell, vec!["-l".to_string()], label)
    }
}

/// The shell when the environment names none, as in some sessions of a desktop.
#[cfg(not(target_os = "windows"))]
fn fallback_shell() -> &'static str {
    if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else if std::path::Path::new("/bin/bash").is_file() {
        "/bin/bash"
    } else {
        "/bin/sh"
    }
}

#[cfg(all(test, unix))]
mod secret_reaper_tests {
    #[test]
    fn the_shell_without_one_in_the_environment_is_there() {
        assert!(std::path::Path::new(super::fallback_shell()).is_file());
    }

    use super::spawn_secret_reaper;
    use rustconn_core::ssh_askpass::{AskpassSlot, child_env, script_contents};
    use secrecy::SecretString;
    use std::time::Duration;

    fn ask(script: &std::path::Path, env: &[zeroize::Zeroizing<String>]) -> String {
        let out = std::process::Command::new("sh")
            .arg(script)
            .arg("user@host's password: ")
            .envs(env.iter().filter_map(|e| e.split_once('=')))
            .output()
            .expect("run askpass");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn a_secret_survives_until_it_was_read_and_then_goes_away() {
        let script = std::env::temp_dir().join(format!("nook-askpass-{}", uuid::Uuid::new_v4()));
        std::fs::write(&script, script_contents(AskpassSlot::Target)).expect("script");
        let password = SecretString::from("test-only");
        let (env, files) = child_env(&[], Some((&password, &script)));

        let ms = Duration::from_millis;
        spawn_secret_reaper(&files, ms(600), Duration::from_secs(60), ms(20));
        // Nothing has read it yet, however long the server takes.
        std::thread::sleep(ms(900));
        assert_eq!(ask(&script, &env), "test-only");
        // The second authentication method asks again.
        assert_eq!(ask(&script, &env), "test-only");
        std::thread::sleep(ms(1500));
        assert!(!files[0].exists(), "still on disk after it was used");

        let (_, unread) = child_env(&[], Some((&password, &script)));
        spawn_secret_reaper(&unread, ms(50), ms(200), ms(20));
        std::thread::sleep(ms(900));
        assert!(!unread[0].exists(), "never removed when nothing reads it");
        let _ = std::fs::remove_file(&script);
    }
}

#[cfg(all(test, unix))]
mod share_tests {
    use super::{SharedTerminal, pick_shared, writable};

    #[test]
    fn a_name_two_terminals_have_never_picks_one_of_them() {
        let terminal = |id: &str, name: &str| SharedTerminal {
            id: id.into(),
            name: name.into(),
            protocol: "ssh".into(),
            writable: true,
            ended: false,
        };
        let mut shared = [
            terminal("1", "web"),
            terminal("2", "web"),
            terminal("3", "db"),
            terminal("web", "other"),
        ];
        assert_eq!(pick_shared(shared[..3].iter(), "2"), Ok(1));
        assert_eq!(pick_shared(shared[..3].iter(), "DB"), Ok(2));
        let twice = pick_shared(shared[..3].iter(), "web").expect_err("ambiguous");
        assert!(twice.contains("session ID"), "{twice}");
        assert!(pick_shared(shared[..3].iter(), "mail").is_err());
        // An ID wins over the names, and a terminal that goes on over one that has ended.
        assert_eq!(pick_shared(shared.iter(), "web"), Ok(3));
        shared[0].ended = true;
        assert_eq!(pick_shared(shared[..3].iter(), "web"), Ok(1));
        shared[1].ended = true;
        assert!(pick_shared(shared[..3].iter(), "web").is_err());
        assert!(writable(shared[1].clone()).is_err_and(|e| e.contains("ended")));
    }
}

#[cfg(test)]
mod windows_console_tests {
    use super::*;

    #[test]
    fn a_cursor_report_stays_inside_the_terminal() {
        assert_eq!(
            cursor_report_within("\u{1b}[40;7R", 30).as_deref(),
            Some("\u{1b}[30;7R")
        );
        for data in ["\u{1b}[30;7R", "\u{1b}[A", "R", "ls -R\r", "\u{1b}[40R"] {
            assert_eq!(cursor_report_within(data, 30), None, "{data:?}");
        }
    }

    #[test]
    fn the_first_exit_code_stays() {
        #[derive(Debug)]
        struct Stopped(u32);
        impl ChildKiller for Stopped {
            fn kill(&mut self) -> std::io::Result<()> {
                Ok(())
            }
            fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
                Box::new(Self(self.0))
            }
        }
        impl Child for Stopped {
            fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
                self.0 += 1;
                Ok(Some(ExitStatus::with_exit_code(self.0)))
            }
            fn wait(&mut self) -> std::io::Result<ExitStatus> {
                unreachable!("it has ended")
            }
            fn process_id(&self) -> Option<u32> {
                None
            }
            #[cfg(windows)]
            fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
                None
            }
        }
        let child = share_child(Box::new(Stopped(2)));
        assert_eq!(wait_for_exit(&child), Some(3));
        assert_eq!(wait_for_exit(&child), Some(3));
    }
}

#[cfg(all(test, unix))]
mod input_tests {
    use super::*;

    fn run(program: &str, args: &[&str]) -> (Box<dyn MasterPty + Send>, Box<dyn Child + Send>) {
        let pair = native_pty_system()
            .openpty(PtySize::default())
            .expect("pty");
        let mut command = CommandBuilder::new(program);
        command.args(args);
        let child = pair.slave.spawn_command(command).expect("spawn");
        (pair.master, child)
    }

    #[test]
    fn a_program_that_does_not_read_does_not_block_the_sender() {
        let (master, mut child) = run("sleep", &["30"]);
        let input = PtyInput::start(master.take_writer().expect("writer")).expect("start");
        let started = std::time::Instant::now();
        let line = format!("{}\n", "x".repeat(99));
        let paste = line.repeat(MAX_QUEUED_INPUT / 200);
        input.send(&paste).expect("queued");
        input.send("y").expect("queued");
        let refused = input.send(&paste.repeat(2)).expect_err("too much");
        assert!(refused.contains("not reading"), "{refused}");
        // Closing the tab.
        input.stop();
        assert!(input.send("z").is_err());
        child.kill().expect("kill");
        drop(input);
        drop(master);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn input_arrives_whole_and_in_order() {
        let (master, mut child) = run("sh", &["-c", "stty raw -echo; echo ready; cat"]);
        let mut reader = master.try_clone_reader().expect("reader");
        let mut seen = Vec::new();
        let mut buffer = [0u8; 4096];
        while !seen.ends_with(b"ready\n") && !seen.ends_with(b"ready\r\n") {
            let n = reader.read(&mut buffer).expect("read");
            seen.extend_from_slice(&buffer[..n]);
        }
        let input = PtyInput::start(master.take_writer().expect("writer")).expect("start");
        let sent = (0..20_000)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(";");
        let (first, rest) = sent.split_at(50_001);
        input.send(first).expect("send");
        for key in rest.as_bytes().chunks(7) {
            input
                .send(std::str::from_utf8(key).expect("ascii"))
                .expect("send");
        }
        let mut echoed = Vec::new();
        while echoed.len() < sent.len() {
            let n = reader.read(&mut buffer).expect("read");
            echoed.extend_from_slice(&buffer[..n]);
        }
        assert_eq!(echoed, sent.as_bytes());
        drop(input);
        child.kill().expect("kill");
    }
}

#[cfg(test)]
mod stream_tests {
    use super::{AnsiStripper, awaits_remote_login};

    #[test]
    fn escape_sequences_are_removed_wherever_the_stream_is_cut() {
        let input = "a\x1b[1;32mgreen\x1b[0m \x1b]0;title\x07b\x1b]8;;http://x\x1b\\link \x1b(Bè\n";
        for size in 1..input.len() {
            let mut ansi = AnsiStripper::default();
            let out: Vec<u8> = input
                .as_bytes()
                .chunks(size)
                .flat_map(|chunk| ansi.strip(chunk))
                .collect();
            assert_eq!(String::from_utf8_lossy(&out), "agreen blink è\n", "{size}");
        }
    }

    #[test]
    fn a_telnet_login_is_over_only_past_its_prompts() {
        for waiting in [
            "",
            "host login: ",
            "host login: bob",
            "Password: ",
            "Password: \n",
        ] {
            assert!(awaits_remote_login(waiting), "{waiting:?}");
        }
        assert!(!awaits_remote_login("Last login: today\nbob@host:~$ "));
    }
}

#[cfg(test)]
mod log_retention_tests {
    use super::{
        LOG_HEADER_PREFIX, OwnLogFiles, PtyLogConfig, SessionLog, log_timestamp, prune_expired_logs,
    };
    use std::time::{Duration, SystemTime};

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_a_log() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("nook-logs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("folder");
        let old = dir.join("old.log");
        std::fs::write(&old, "").expect("old");
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o644)).expect("mode");
        for path in [old, dir.join("new.log")] {
            let config = PtyLogConfig {
                path: path.clone(),
                timestamps: false,
                timestamp_format: String::new(),
                strip_ansi: true,
                retention_days: 0,
                max_bytes: 0,
                own_files: None,
            };
            drop(SessionLog::open(&config).expect("open"));
            let mode = std::fs::metadata(&path).expect("log").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).expect("remove");
    }

    #[test]
    fn a_file_that_is_not_a_log_is_never_written_to() {
        let dir = std::env::temp_dir().join(format!("nook-logs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let own = dir.join("authorized_keys");
        std::fs::write(&own, "mine\n").expect("write");
        let link = dir.join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("new"), &link).expect("link");
        let paths = if cfg!(unix) {
            vec![own.clone(), link]
        } else {
            vec![own.clone()]
        };
        for path in paths {
            let config = PtyLogConfig {
                path: path.clone(),
                timestamps: false,
                timestamp_format: String::new(),
                strip_ansi: true,
                retention_days: 0,
                max_bytes: 0,
                own_files: None,
            };
            let mut log = SessionLog::open(&config).expect("open");
            log.write(b"theirs\n");
            let part = std::fs::read_to_string(super::log_part_path(&path, 2)).expect("part");
            assert!(part.ends_with("theirs\n"));
        }
        assert_eq!(std::fs::read_to_string(&own).expect("read"), "mine\n");
        assert!(!dir.join("new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_goes_on_in_another_file_and_only_the_newest_are_kept() {
        let dir = std::env::temp_dir().join(format!("nook-logs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let header = format!("{LOG_HEADER_PREFIX}2020-01-01 00:00:00 ===\n");
        let aged = |name: &str| {
            std::fs::write(dir.join(name), &header).expect("write");
            std::fs::File::options()
                .write(true)
                .open(dir.join(name))
                .and_then(|f| f.set_modified(SystemTime::now() - Duration::from_hours(3)))
                .expect("age");
        };
        let others = [
            "srv_2_2026-01-01_00-00-00.log",
            "srv_notes.log",
            "other_2026-01-01_00-00-00.log",
        ];
        for name in others {
            aged(name);
        }
        aged("srv_2026-01-01_00-00-00.log");
        std::fs::write(dir.join("srv_2026-01-02_00-00-00.log"), "not by Nook").expect("write");

        let mut config = PtyLogConfig {
            path: dir.join("srv_2026-12-24_10-00-00.log"),
            timestamps: false,
            timestamp_format: String::new(),
            strip_ansi: true,
            retention_days: 0,
            max_bytes: header.len() as u64 + 20,
            own_files: None,
        };
        let read = |name: &str| {
            let text = std::fs::read_to_string(dir.join(name)).expect("read");
            let (first, rest) = text.split_once('\n').expect("header");
            assert!(first.starts_with(LOG_HEADER_PREFIX));
            rest.to_string()
        };
        let mut log = SessionLog::open(&config).expect("open");
        for chunk in [
            "0123456789",
            "0123456789",
            "end\nsecond part\n",
            "more text\n",
            "third\n",
        ] {
            log.write(chunk.as_bytes());
        }
        assert_eq!(
            read("srv_2026-12-24_10-00-00.log"),
            "01234567890123456789end\n"
        );
        assert_eq!(
            read("srv_2026-12-24_10-00-00_part002.log"),
            "second part\nmore text\n"
        );
        assert_eq!(read("srv_2026-12-24_10-00-00_part003.log"), "third\n");

        // The next session of the same name goes on in the last part, which its header fills.
        config.own_files = Some(OwnLogFiles::new("srv_${date}.log", 2));
        let mut log = SessionLog::open(&config).expect("open");
        log.write(b"fourth\n");
        assert!(read("srv_2026-12-24_10-00-00_part003.log").starts_with("third\n==="));
        assert_eq!(read("srv_2026-12-24_10-00-00_part004.log"), "fourth\n");
        assert!(!dir.join("srv_2026-01-01_00-00-00.log").exists());
        assert!(!dir.join("srv_2026-12-24_10-00-00.log").exists());
        assert!(!dir.join("srv_2026-12-24_10-00-00_part002.log").exists());
        assert!(dir.join("srv_2026-01-02_00-00-00.log").exists());
        assert!(others.iter().all(|name| dir.join(name).exists()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_lines_have_the_chosen_timestamp() {
        let dir = std::env::temp_dir().join(format!("nook-logs-{}", uuid::Uuid::new_v4()));
        for (format, length) in [("%H:%M:%S", 8), ("%Y-%m-%dT%H:%M:%SZ", 20), ("%Q", 19)] {
            let config = PtyLogConfig {
                path: dir.join(format!("{length}.log")),
                timestamps: true,
                timestamp_format: format.to_string(),
                strip_ansi: true,
                retention_days: 0,
                max_bytes: 0,
                own_files: None,
            };
            let mut log = SessionLog::open(&config).expect("open");
            log.write(b"te");
            log.write(b"xt\r\n");
            let text = std::fs::read_to_string(&config.path).expect("read");
            let line = text.lines().nth(1).expect("line");
            assert_eq!(line.find("] text"), Some(length + 1), "{line}");
        }
        let utc = chrono::Utc::now().format("%Y-%m-%dT%H").to_string();
        assert!(log_timestamp("%Y-%m-%dT%HZ").starts_with(&utc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_expired_logs_written_by_nook_are_deleted() {
        let dir = std::env::temp_dir().join(format!("nook-logs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let write = |name: &str, content: &str, days: u64| {
            let path = dir.join(name);
            std::fs::write(&path, content).expect("write");
            let when = SystemTime::now() - Duration::from_secs(days * 86_400);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_modified(when))
                .expect("age");
            path
        };
        let ours = format!("{LOG_HEADER_PREFIX}2020-01-01 00:00:00 ===\n");
        let expired = write("srv_old.log", &ours, 40);
        let recent = write("srv_new.log", &ours, 1);
        let foreign = write("other.log", "not written by Nook, and long enough\n", 400);
        let empty = write("empty.log", "", 400);

        prune_expired_logs(&dir, 30);

        assert!(!expired.exists());
        assert!(recent.exists() && foreign.exists() && empty.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod pty_utf8_tests {
    use super::decode_utf8_streaming;

    #[test]
    fn decode_utf8_streaming_preserves_multibyte_chars_across_chunks() {
        let mut carry = Vec::new();
        // "cafè 🚀" split mid-UTF-8 on both `è` (C3 A8) and `🚀` (F0 9F 9A 80)
        let full = "cafè 🚀!".as_bytes();
        let part1 = &full[..4]; // "caf" + 0xC3
        let part2 = &full[4..8]; // 0xA8 + " " + 0xF0 0x9F
        let part3 = &full[8..]; // 0x9A 0x80 + "!"

        let mut combined = String::new();
        combined.push_str(&decode_utf8_streaming(&mut carry, part1));
        assert_eq!(combined, "caf");
        assert_eq!(carry.len(), 1);

        combined.push_str(&decode_utf8_streaming(&mut carry, part2));
        assert_eq!(combined, "cafè ");
        assert_eq!(carry.len(), 2);

        combined.push_str(&decode_utf8_streaming(&mut carry, part3));
        assert_eq!(combined, "cafè 🚀!");
        assert!(carry.is_empty());
    }

    #[test]
    fn split_shell_words_preserves_quoted_paths_and_escapes() {
        let split_shell_words = |input| super::split_shell_words_for(input, false);
        assert_eq!(
            split_shell_words(r#""/Applications/My Shell/bin/zsh" -l --rc 'my config'"#),
            vec!["/Applications/My Shell/bin/zsh", "-l", "--rc", "my config",]
        );
        assert_eq!(
            split_shell_words(r"/usr/local/bin/my\ shell -i"),
            vec!["/usr/local/bin/my shell", "-i"]
        );
    }

    #[test]
    fn split_shell_words_keeps_the_backslashes_of_windows_paths() {
        let split = |input| super::split_shell_words_for(input, true);
        assert_eq!(
            split(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -NoLogo"),
            [
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
                "-NoLogo"
            ]
        );
        assert_eq!(
            split(r#""C:\Program Files\PowerShell\7\pwsh.exe" 'D:\my data' "say \"hi\"""#),
            [
                r"C:\Program Files\PowerShell\7\pwsh.exe",
                r"D:\my data",
                r#"say "hi""#
            ]
        );
        assert_eq!(split(r"\\nas\tools\run.exe"), [r"\\nas\tools\run.exe"]);
    }

    #[test]
    fn a_missing_program_is_told_whatever_the_language_of_windows() {
        let raw =
            "CreateProcessW \"x\" failed: Impossibile trovare il file specificato. (os error 2)";
        let told = |program| super::format_spawn_error_for(program, raw, true);
        assert_eq!(
            told("kubectl"),
            "'kubectl' is not installed or not found on PATH."
        );
        assert!(told("telnet").contains("Telnet Client"));
        assert!(told("mosh").contains("SSH"));
    }

    #[cfg(not(windows))]
    #[test]
    fn a_missing_program_comes_with_the_command_that_installs_it() {
        for program in ["picocom", "mosh", "telnet"] {
            let told = super::format_spawn_error_for(program, "No such file", false);
            assert!(told.ends_with(&format!(" install {program}")), "{told}");
        }
    }
}

#[cfg(test)]
mod history_tests {
    use super::{MAX_HISTORY_BYTES, PtyStreamState};

    #[test]
    fn a_second_window_gets_the_output_again_and_no_piece_twice() {
        let mut state = PtyStreamState::default();
        assert_eq!(state.on_chunk("a".to_string()), None, "no page yet");
        let first = state.attach();
        assert_eq!((first.chunks_b64.len(), first.replay), (1, false));
        // What is sent from now on has a place, which tells whether a snapshot has it.
        let shown = state.on_chunk("b".to_string()).expect("place");
        assert!(shown >= first.next_seq);
        let second = state.attach();
        assert_eq!(second.chunks_b64, ["a", "b"]);
        assert!(second.replay && shown < second.next_seq);
    }

    #[test]
    fn keeps_only_the_latest_output() {
        let mut state = PtyStreamState::default();
        let chunk = "x".repeat(4096);
        for _ in 0..(MAX_HISTORY_BYTES / 4096 + 10) {
            state.on_chunk(chunk.clone());
        }
        state.on_chunk("last".to_string());
        let kept = state.attach().chunks_b64;
        assert!(kept.iter().map(String::len).sum::<usize>() <= MAX_HISTORY_BYTES);
        assert_eq!(kept.last().map(String::as_str), Some("last"));
    }
}

#[cfg(test)]
mod ssh_question_tests {
    use super::awaits_ssh_login;

    #[test]
    fn a_question_of_ssh_is_not_the_end_of_its_login() {
        for waiting in [
            "",
            "\n",
            "ada@web.lan's password: ",
            "Enter passphrase for key 'C:\\Users\\ada\\.ssh\\id_ed25519': ",
            "Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
            "(ada@web.lan) Verification code: ",
            "Authorized users only\nada@web.lan's password: ",
        ] {
            assert!(awaits_ssh_login(waiting, 1000), "{waiting}");
        }
        for over in [
            "ada@web:~$ ",
            "Last login: Mon\nada@web:~$ ",
            // Windows moves the cursor where others begin a line.
            "ada@web.lan's password: ada@web:~$ ",
            "Change the password with passwd\n# ",
            "Password expires in 3 days",
        ] {
            assert!(!awaits_ssh_login(over, 1), "{over}");
            assert!(awaits_ssh_login(over, 0), "it may still go on: {over}");
        }
        // The server is looking at the password, until it takes too long to be only that.
        assert!(awaits_ssh_login("ada@web.lan's password: \n", 3));
        assert!(!awaits_ssh_login("ada@web.lan's password: \n", 20));
    }
}
