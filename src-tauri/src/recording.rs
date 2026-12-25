//! Recordings of terminal sessions, in the asciicast v2 format that `asciinema` and many other
//! programs read: <https://docs.asciinema.org/manual/asciicast/v2/>.
//!
//! What the user types is never recorded, since it may be a password. Only the moments when they
//! start a line and send it are, as input events without the text. With them, the reader of a
//! recording finds the commands in the output.

use std::fs::{File, OpenOptions};
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use rustconn_core::config::ConfigManager;
use rustconn_core::session::recording::redact_pieces;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::pty::decode_utf8_streaming;

/// A program that never stops printing must not fill the disk.
const MAX_BYTES: u64 = 50 * 1024 * 1024;
const EXTENSION: &str = "cast";

/// A recording under way.
struct Recorder {
    file: File,
    path: PathBuf,
    started: Instant,
    written: u64,
    utf8_carry: Vec<u8>,
    /// The user has begun a line that is not sent yet.
    typing: bool,
    size: (u16, u16),
}

impl Recorder {
    fn start(dir: &Path, name: &str, size: (u16, u16)) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let now = chrono::Local::now();
        let stem = format!(
            "{}_{}",
            crate::log_name(name),
            now.format("%Y-%m-%d_%H-%M-%S")
        );
        let (path, file) = create_new(dir, &stem)?;
        let mut recorder = Self {
            file,
            path,
            started: Instant::now(),
            written: 0,
            utf8_carry: Vec::new(),
            typing: false,
            size,
        };
        recorder.line(&json!({
            "version": 2,
            "width": size.0,
            "height": size.1,
            "timestamp": now.timestamp(),
            "title": name,
            "env": {"TERM": "xterm-256color"},
        }));
        Ok(recorder)
    }

    fn line(&mut self, value: &Value) {
        if self.written > MAX_BYTES {
            return;
        }
        // In one piece and at once, so that nothing is lost if the app ends abruptly.
        let mut line = format!("{value}\n");
        self.written += line.len() as u64;
        if self.written > MAX_BYTES {
            let at = self.started.elapsed().as_secs_f64();
            line = format!("{}\n", json!([at, "m", "The recording is full"]));
        }
        let _ = self.file.write_all(line.as_bytes());
    }

    fn event(&mut self, code: &str, data: &str) {
        // Microseconds, as asciinema writes them.
        let at = (self.started.elapsed().as_secs_f64() * 1e6).round() / 1e6;
        self.line(&json!([at, code, data]));
    }

    fn output(&mut self, bytes: &[u8]) {
        let text = decode_utf8_streaming(&mut self.utf8_carry, bytes);
        if !text.is_empty() {
            self.event("o", &text);
        }
    }

    fn input(&mut self, data: &str) {
        if is_terminal_reply(data) {
            return;
        }
        // The line breaks of a paste that the shell knows to be one send nothing.
        let mut pasting = false;
        let mut rest = data;
        while let Some(c) = rest.chars().next() {
            if let Some(after) = rest.strip_prefix("\x1b[200~") {
                (pasting, rest) = (true, after);
                continue;
            }
            if let Some(after) = rest.strip_prefix("\x1b[201~") {
                (pasting, rest) = (false, after);
                continue;
            }
            if !self.typing {
                self.typing = true;
                self.event("i", "");
            }
            if matches!(c, '\r' | '\n') && !pasting {
                self.event("i", "\r");
                self.typing = false;
            }
            rest = &rest[c.len_utf8()..];
        }
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        if self.size != (cols, rows) {
            self.size = (cols, rows);
            self.event("r", &format!("{cols}x{rows}"));
        }
    }

    fn finish(self) -> PathBuf {
        drop(self.file);
        if let Err(err) = redact(&self.path) {
            tracing::warn!(%err, "The secrets in a recording could not be removed");
        }
        self.path
    }
}

/// Creates a file that only the user can read, with a number if the name is taken.
fn create_new(dir: &Path, stem: &str) -> std::io::Result<(PathBuf, File)> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut number = 1;
    loop {
        let name = if number == 1 {
            format!("{stem}.{EXTENSION}")
        } else {
            format!("{stem}_{number}.{EXTENSION}")
        };
        let path = dir.join(name);
        match options.open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && number < 1000 => number += 1,
            result => return result.map(|file| (path, file)),
        }
    }
}

/// An answer that the terminal itself gives to a program, such as where the cursor is.
fn is_terminal_reply(data: &str) -> bool {
    data.starts_with("\x1b]")
        || data.starts_with("\x1bP")
        || data.strip_prefix("\x1b[").is_some_and(|rest| {
            matches!(rest, "I" | "O")
                || rest.starts_with('<')
                || (rest.ends_with(['R', 'c', 'n', 'y', 't'])
                    && rest.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '?' | '>')))
        })
}

/// The text of a recording without its secrets, or `None` when there are none in it.
fn redacted(text: &str) -> Option<String> {
    let mut lines: Vec<Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let is_output = |v: &Value| v.get(1).and_then(Value::as_str) == Some("o");
    let mut pieces: Vec<String> = lines
        .iter()
        .filter(|v| is_output(v))
        .map(|v| v[2].as_str().unwrap_or_default().to_string())
        .collect();
    if !redact_pieces(&mut pieces) {
        return None;
    }
    for (line, piece) in lines.iter_mut().filter(|v| is_output(v)).zip(pieces) {
        line[2] = Value::String(piece);
    }
    let mut clean = String::with_capacity(text.len());
    for line in lines {
        clean.push_str(&line.to_string());
        clean.push('\n');
    }
    Some(clean)
}

/// Takes the secrets out of a finished recording.
fn redact(path: &Path) -> std::io::Result<()> {
    let Some(text) = redacted(&std::fs::read_to_string(path)?) else {
        return Ok(());
    };
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let (clean, mut file) = create_new(dir, &format!(".{}", uuid::Uuid::new_v4()))?;
    let written = file.write_all(text.as_bytes());
    drop(file);
    let written = written.and_then(|()| std::fs::rename(&clean, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&clean);
    }
    written
}

/// Where the recording of one session goes, if there is one now.
#[derive(Clone, Default)]
pub(crate) struct RecordingSlot(Arc<Mutex<Option<Recorder>>>);

impl RecordingSlot {
    pub(crate) fn is_on(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    fn with(&self, action: impl FnOnce(&mut Recorder)) {
        if let Some(recorder) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            action(recorder);
        }
    }

    pub(crate) fn start(&self, dir: &Path, name: &str, size: (u16, u16)) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            let recorder = Recorder::start(dir, name, size)
                .map_err(|e| format!("Could not start the recording: {e}"))?;
            *slot = Some(recorder);
        }
        drop(slot);
        Ok(())
    }

    /// Ends the recording and returns its name, or `None` when there was none.
    pub(crate) fn stop(&self) -> Option<String> {
        let recorder = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()?;
        Some(file_name(&recorder.finish()))
    }

    pub(crate) fn output(&self, bytes: &[u8]) {
        self.with(|r| r.output(bytes));
    }

    pub(crate) fn input(&self, data: &str) {
        self.with(|r| r.input(data));
    }

    pub(crate) fn resize(&self, cols: u16, rows: u16) {
        self.with(|r| r.resize(cols, rows));
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn recordings_dir(cm: &ConfigManager) -> PathBuf {
    cm.config_dir().join("recordings")
}

#[derive(Debug, Serialize)]
pub(crate) struct RecordingDto {
    /// The name of its file.
    id: String,
    title: String,
    /// In seconds since 1970.
    started_at: i64,
    size_bytes: u64,
}

#[derive(Deserialize)]
struct Header {
    #[serde(default)]
    title: String,
    #[serde(default)]
    timestamp: i64,
}

/// The recordings in `dir`, the latest first.
pub(crate) fn list(dir: &Path) -> Vec<RecordingDto> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<RecordingDto> = entries
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            let path = path_of(dir, &id).ok()?;
            let mut first = String::new();
            BufReader::new(File::open(path).ok()?)
                .read_line(&mut first)
                .ok()?;
            let header: Header = serde_json::from_str(&first).ok()?;
            Some(RecordingDto {
                id,
                title: header.title,
                started_at: header.timestamp,
                size_bytes: entry.metadata().ok()?.len(),
            })
        })
        .collect();
    found.sort_by(|a, b| (b.started_at, &b.id).cmp(&(a.started_at, &a.id)));
    found
}

/// The file of a recording, which can only be one in `dir`.
fn path_of(dir: &Path, id: &str) -> Result<PathBuf, String> {
    let name = Path::new(id);
    let is_name = name.file_name().is_some_and(|n| n == name.as_os_str())
        && name.extension().is_some_and(|e| e == EXTENSION)
        && !id.starts_with('.');
    is_name
        .then(|| dir.join(name))
        .ok_or_else(|| format!("Recording not found: {id}"))
}

/// The text of a recording. One that has not ended, or was cut short, still has its secrets.
pub(crate) fn read(dir: &Path, id: &str) -> Result<String, String> {
    let text = std::fs::read_to_string(path_of(dir, id)?)
        .map_err(|e| format!("Could not read the recording: {e}"))?;
    Ok(redacted(&text).unwrap_or(text))
}

pub(crate) fn delete(dir: &Path, id: &str) -> Result<(), String> {
    std::fs::remove_file(path_of(dir, id)?)
        .map_err(|e| format!("Could not delete the recording: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("nook-recording-{}", uuid::Uuid::new_v4()))
    }

    fn events(text: &str) -> Vec<(String, String)> {
        text.lines()
            .skip(1)
            .map(|l| serde_json::from_str::<Value>(l).expect("event"))
            .map(|v| (v[1].as_str().unwrap().into(), v[2].as_str().unwrap().into()))
            .collect()
    }

    #[test]
    fn records_what_is_shown_and_never_what_is_typed() {
        let dir = temp();
        let slot = RecordingSlot::default();
        slot.output(b"before");
        slot.start(&dir, "Web 1", (80, 24)).expect("start");
        slot.output("caff\u{e8}".as_bytes().split_at(5).0);
        slot.output("caff\u{e8}".as_bytes().split_at(5).1);
        slot.input("s3cret");
        slot.input("\x1b[2;5R");
        slot.input("\r");
        slot.input("\x1b[200~a\rb\x1b[201~\r");
        slot.resize(80, 24);
        slot.resize(100, 30);
        slot.output(b"password: hunter2\r\n");
        // Also before it ends.
        let id = list(&dir).remove(0).id;
        let text = read(&dir, &id).expect("read");
        assert!(text.contains("[REDACTED]") && !text.contains("hunter2"));
        let id = slot.stop().expect("name");
        assert!(slot.stop().is_none());

        let text = read(&dir, &id).expect("read");
        assert_eq!(std::fs::read_to_string(dir.join(&id)).expect("file"), text);
        assert!(!text.contains("s3cret") && !text.contains("hunter2"));
        let header: Value = serde_json::from_str(text.lines().next().unwrap()).expect("header");
        assert_eq!(
            (&header["version"], &header["width"]),
            (&json!(2), &json!(80))
        );
        let wanted = [
            ("o", "caff"),
            ("o", "\u{e8}"),
            ("i", ""),
            ("i", "\r"),
            ("i", ""),
            ("i", "\r"),
            ("r", "100x30"),
            ("o", "[REDACTED]\r\n"),
        ];
        assert_eq!(events(&text), wanted.map(|(a, b)| (a.into(), b.into())));

        let listed = list(&dir);
        assert_eq!((listed.len(), listed[0].title.as_str()), (1, "Web 1"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(dir.join(&id))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        for bad in [
            "../x.cast",
            "/etc/passwd",
            "a/b.cast",
            "x.txt",
            "",
            ".x.cast",
        ] {
            assert!(
                read(&dir, bad).is_err() && delete(&dir, bad).is_err(),
                "{bad}"
            );
        }
        delete(&dir, &id).expect("delete");
        assert!(list(&dir).is_empty());
        std::fs::remove_dir_all(dir).expect("remove");
    }
}
