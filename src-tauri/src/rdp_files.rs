//! Files copied between this computer and an RDP server.
//!
//! RDP has no dragging of its own: files travel with the clipboard. Those dropped on the session are
//! put on the clipboard of the server, which reads them when the user pastes; those that the user
//! copies on the server are announced here, and are read when the user saves them.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rustconn_core::rdp_client::{ClipboardFileInfo, RdpClientCommand, RdpCommandSender};
use serde::Serialize;
use tokio::sync::mpsc;

/// How much is asked for at a time.
const PART: u32 = 1024 * 1024;
/// The server is still reading the files of the last drop if it did so this recently.
const STILL_READING: Duration = Duration::from_secs(3);
/// The longest name that fits the list of files.
const MAX_NAME: usize = 259;

const SESSION_OVER: &str = "The remote session has ended";

/// An answer of the server to a request for a part of a file.
enum Part {
    Data(Vec<u8>),
    Refused,
    /// The files on its clipboard are no longer the same.
    Replaced,
    Cancelled,
}

#[derive(Default, PartialEq, Eq)]
enum Save {
    #[default]
    None,
    Running,
    Cancelled,
}

#[derive(Default)]
struct State {
    /// The files on the clipboard of the server.
    offered: Vec<ClipboardFileInfo>,
    /// The part that a running save waits for.
    waiting: Option<(u32, mpsc::UnboundedSender<Part>)>,
    save: Save,
    next_stream: u32,
    /// Private copy of the files dropped here, which the server may still read.
    dropped: Option<String>,
    last_read: Option<Instant>,
    unsupported: bool,
    over: bool,
}

/// The files that one RDP session copies.
pub(crate) struct RdpFiles {
    state: Mutex<State>,
    /// Whether the connection lets the clipboard of this computer reach the server.
    may_send: bool,
}

/// How far a save is.
#[derive(Clone, Serialize)]
pub(crate) struct SaveProgress {
    bytes_done: u64,
    bytes_total: u64,
    files_done: usize,
    files_total: usize,
    current: String,
    rate: String,
}

#[derive(Serialize)]
pub(crate) struct SavedFiles {
    files: usize,
    cancelled: bool,
}

impl RdpFiles {
    pub(crate) fn new(may_send: bool) -> Self {
        Self {
            state: Mutex::default(),
            may_send,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The server cannot copy files at all.
    pub(crate) fn set_unsupported(&self) {
        self.lock().unsupported = true;
    }

    /// The clipboard of the server has other files, or none. Returns their number and size.
    pub(crate) fn set_offered(&self, files: Vec<ClipboardFileInfo>) -> (usize, u64) {
        let mut state = self.lock();
        let plain = files.iter().filter(|f| !f.is_directory());
        let summary = (plain.clone().count(), plain.map(|f| f.size).sum());
        state.offered = files;
        // The numbers in the requests now mean other files.
        answer(&mut state, None, Part::Replaced);
        drop(state);
        summary
    }

    pub(crate) fn part_received(&self, stream: u32, data: Vec<u8>) {
        answer(&mut self.lock(), Some(stream), Part::Data(data));
    }

    pub(crate) fn part_refused(&self, stream: u32) {
        answer(&mut self.lock(), Some(stream), Part::Refused);
    }

    /// The server reads a file that was dropped here.
    pub(crate) fn being_read(&self) {
        self.lock().last_read = Some(Instant::now());
    }

    pub(crate) fn cancel(&self) {
        let mut state = self.lock();
        if state.save == Save::Running {
            state.save = Save::Cancelled;
        }
        answer(&mut state, None, Part::Cancelled);
        drop(state);
    }

    /// Forgets everything at the end of the session.
    pub(crate) fn close(&self) {
        let dropped = {
            let mut state = self.lock();
            state.over = true;
            state.waiting = None;
            state.offered.clear();
            state.dropped.take()
        };
        if let Some(folder) = dropped {
            let _ = crate::dropped_files::end(&folder);
        }
    }

    /// Puts the files of a drop on the clipboard of the server, and keeps them until the next drop
    /// or the end of the session. Returns how many there are.
    pub(crate) fn offer(&self, tx: &RdpCommandSender, folder: String) -> Result<usize, String> {
        let result = self.try_offer(tx, &folder);
        let old = match &result {
            Ok(_) => self.lock().dropped.replace(folder),
            Err(_) => Some(folder),
        };
        if let Some(old) = old {
            let _ = crate::dropped_files::end(&old);
        }
        result
    }

    fn try_offer(&self, tx: &RdpCommandSender, folder: &str) -> Result<usize, String> {
        if !self.may_send {
            return Err(
                "The clipboard settings of this connection do not let files reach the server"
                    .to_string(),
            );
        }
        {
            let state = self.lock();
            if state.over {
                return Err(SESSION_OVER.to_string());
            }
            if state.unsupported {
                return Err("The remote computer does not support copying files".to_string());
            }
            if state
                .last_read
                .is_some_and(|at| at.elapsed() < STILL_READING)
            {
                return Err(
                    "The remote computer is still copying the files from before".to_string()
                );
            }
        }
        let root = crate::dropped_files::own_folder(folder)?;
        let (mut paths, mut files) = (Vec::new(), Vec::new());
        list(&root, "", &mut paths, &mut files)?;
        let count = files.iter().filter(|f| !f.is_directory()).count();
        if files.is_empty() {
            return Err("There are no files to copy".to_string());
        }
        tx.send(RdpClientCommand::InitiateFileCopy { paths, files })
            .map_err(|_| SESSION_OVER.to_string())?;
        Ok(count)
    }

    /// Saves the files on the clipboard of the server into `folder`, without replacing any there.
    pub(crate) async fn save(
        &self,
        tx: &RdpCommandSender,
        folder: &Path,
        mut report: impl FnMut(SaveProgress) + Send,
    ) -> Result<SavedFiles, String> {
        let files = {
            let mut state = self.lock();
            if state.over {
                return Err(SESSION_OVER.to_string());
            }
            if state.save != Save::None {
                return Err("The files are already being saved".to_string());
            }
            if state.offered.is_empty() {
                return Err(
                    "There are no files on the clipboard of the remote computer".to_string()
                );
            }
            state.save = Save::Running;
            state.offered.clone()
        };
        let result = self.save_all(tx, folder, &files, &mut report).await;
        let mut state = self.lock();
        state.waiting = None;
        let cancelled = std::mem::take(&mut state.save) == Save::Cancelled;
        drop(state);
        match result {
            Err((files, _)) if cancelled => Ok(SavedFiles {
                files,
                cancelled: true,
            }),
            Err((_, error)) => Err(error),
            Ok(files) => Ok(SavedFiles {
                files,
                cancelled: false,
            }),
        }
    }

    /// On failure, also tells how many files were saved.
    async fn save_all(
        &self,
        tx: &RdpCommandSender,
        folder: &Path,
        files: &[ClipboardFileInfo],
        report: &mut (impl FnMut(SaveProgress) + Send),
    ) -> Result<usize, (usize, String)> {
        let plain = || files.iter().filter(|f| !f.is_directory());
        let mut progress = SaveProgress {
            bytes_done: 0,
            bytes_total: plain().map(|f| f.size).sum(),
            files_done: 0,
            files_total: plain().count(),
            current: String::new(),
            rate: String::new(),
        };
        // The new names of what is at the top and was already there.
        let mut tops: Vec<(String, PathBuf)> = Vec::new();
        for file in files {
            let done = progress.files_done;
            let failed = |e: String| (done, e);
            let path = destination(folder, &file.name, &mut tops).map_err(failed)?;
            if file.is_directory() {
                std::fs::create_dir_all(&path)
                    .map_err(|e| failed(format!("Could not create a folder: {e}")))?;
                continue;
            }
            progress.current.clone_from(&file.name);
            report(progress.clone());
            self.save_one(tx, file, &path, &mut progress, report)
                .await
                .map_err(failed)?;
            progress.files_done += 1;
        }
        report(progress.clone());
        Ok(progress.files_done)
    }

    async fn save_one(
        &self,
        tx: &RdpCommandSender,
        file: &ClipboardFileInfo,
        path: &Path,
        progress: &mut SaveProgress,
        report: &mut (impl FnMut(SaveProgress) + Send),
    ) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("Could not save \"{}\": {e}", file.name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(failed)?;
        }
        let mut target = std::fs::File::create_new(path).map_err(failed)?;
        let mut offset = 0;
        let result = loop {
            let data = match self.part(tx, file.index, offset).await {
                Ok(data) => data,
                Err(e) => break Err(e),
            };
            if data.is_empty() {
                break if offset < file.size {
                    Err(format!("\"{}\" did not arrive whole", file.name))
                } else {
                    Ok(())
                };
            }
            if let Err(e) = target.write_all(&data) {
                break Err(failed(e));
            }
            offset += data.len() as u64;
            progress.bytes_done += data.len() as u64;
            report(progress.clone());
        };
        if result.is_err() {
            drop(target);
            // Half a file looks like a whole one.
            let _ = std::fs::remove_file(path);
        }
        result
    }

    /// Asks for the part of a file from `offset`; an empty one is its end.
    async fn part(
        &self,
        tx: &RdpCommandSender,
        index: u32,
        offset: u64,
    ) -> Result<Vec<u8>, String> {
        let (answer, mut answers) = mpsc::unbounded_channel();
        let stream_id = {
            let mut state = self.lock();
            if state.save == Save::Cancelled {
                return Err("Cancelled".to_string());
            }
            if state.over {
                return Err(SESSION_OVER.to_string());
            }
            state.next_stream = state.next_stream.wrapping_add(1);
            state.waiting = Some((state.next_stream, answer));
            state.next_stream
        };
        tx.send(RdpClientCommand::RequestFileContents {
            stream_id,
            file_index: index,
            request_size: false,
            offset,
            length: PART,
        })
        .map_err(|_| SESSION_OVER.to_string())?;
        match answers.recv().await {
            Some(Part::Data(data)) => Ok(data),
            Some(Part::Refused) => Err("The remote computer refused to send the file".to_string()),
            Some(Part::Replaced) => {
                Err("Something else was copied on the remote computer in the meantime".to_string())
            }
            Some(Part::Cancelled) => Err("Cancelled".to_string()),
            None => Err(SESSION_OVER.to_string()),
        }
    }
}

/// Hands a part to the save that waits for it, if it is the one with this number.
fn answer(state: &mut State, stream: Option<u32>, part: Part) {
    if let Some((_, waiting)) = state
        .waiting
        .take_if(|(id, _)| stream.is_none_or(|s| s == *id))
    {
        let _ = waiting.send(part);
    }
}

/// Lists what is in `folder`, each folder before what it holds.
fn list(
    folder: &Path,
    prefix: &str,
    paths: &mut Vec<PathBuf>,
    files: &mut Vec<ClipboardFileInfo>,
) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Could not read the dropped files: {e}");
    let mut entries = std::fs::read_dir(folder)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(failed)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if MAX_NAME < name.encode_utf16().count() {
            return Err(format!("The name \"{name}\" is too long to copy"));
        }
        let meta = entry.metadata().map_err(failed)?;
        let index = u32::try_from(files.len()).map_err(|_| "Too many files".to_string())?;
        let (size, kind) = if meta.is_dir() {
            (0, ClipboardFileInfo::FILE_ATTRIBUTE_DIRECTORY)
        } else {
            // FILE_ATTRIBUTE_NORMAL
            (meta.len(), 0x80)
        };
        paths.push(entry.path());
        files.push(ClipboardFileInfo::new(name.clone(), size, kind, 0, index));
        if meta.is_dir() {
            list(&entry.path(), &format!("{name}\\"), paths, files)?;
        }
    }
    Ok(())
}

/// Where a file of the server goes. A name that is taken at the top of `folder` gets a number, and
/// so does everything inside it.
fn destination(
    folder: &Path,
    name: &str,
    tops: &mut Vec<(String, PathBuf)>,
) -> Result<PathBuf, String> {
    let mut parts = name.split(['/', '\\']).filter(|p| !p.is_empty());
    let top = parts.next().unwrap_or_default();
    for part in std::iter::once(top).chain(parts.clone()) {
        if part == "." || part == ".." || part.is_empty() {
            return Err(format!("\"{name}\" is not a valid file name"));
        }
        crate::sftp_browser::check_local_name(part, cfg!(windows))?;
    }
    let known = tops.iter().find(|(known, _)| known == top);
    let base = if let Some((_, path)) = known {
        path.clone()
    } else {
        let path = free_name(folder, top);
        tops.push((top.to_string(), path.clone()));
        path
    };
    Ok(parts.fold(base, |path, part| path.join(part)))
}

fn free_name(folder: &Path, name: &str) -> PathBuf {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let taken = |path: &PathBuf| path.symlink_metadata().is_ok();
    std::iter::once(folder.join(name))
        .chain((2..10_000).map(|n| folder.join(format!("{stem} ({n}){extension}"))))
        .find(|path| !taken(path))
        .unwrap_or_else(|| folder.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nook-rdp-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).expect("folder");
        dir
    }

    #[test]
    fn lists_folders_before_what_they_hold() {
        let dir = temp();
        std::fs::create_dir(dir.join("site")).expect("folder");
        std::fs::write(dir.join("site/b.txt"), "abc").expect("file");
        std::fs::write(dir.join("a.txt"), "").expect("file");
        let (mut paths, mut files) = (Vec::new(), Vec::new());
        list(&dir, "", &mut paths, &mut files).expect("list");
        let listed: Vec<_> = files
            .iter()
            .map(|f| (f.name.as_str(), f.size, f.is_directory(), f.index))
            .collect();
        assert_eq!(
            listed,
            [
                ("a.txt", 0, false, 0),
                ("site", 0, true, 1),
                ("site\\b.txt", 3, false, 2)
            ]
        );
        assert_eq!(paths[2], dir.join("site/b.txt"));
        std::fs::remove_dir_all(dir).expect("remove");
    }

    #[test]
    fn never_replaces_a_file_nor_leaves_the_folder() {
        let dir = temp();
        std::fs::write(dir.join("a.txt"), "mine").expect("file");
        std::fs::create_dir(dir.join("site")).expect("folder");
        let mut tops = Vec::new();
        let mut at = |name: &str| destination(&dir, name, &mut tops);
        assert_eq!(at("a.txt").expect("path"), dir.join("a (2).txt"));
        assert_eq!(at("site").expect("path"), dir.join("site (2)"));
        assert_eq!(at("site\\x\\b").expect("path"), dir.join("site (2)/x/b"));
        assert_eq!(at(".profile").expect("path"), dir.join(".profile"));
        for bad in ["", "..\\x", "a\\..\\..\\x", "/.."] {
            assert!(at(bad).is_err(), "{bad}");
        }
        std::fs::remove_dir_all(dir).expect("remove");
    }

    /// Answers like a server that has `content` as each of its files.
    fn serve(
        files: &std::sync::Arc<RdpFiles>,
        content: &'static [u8],
        refuse_after: usize,
    ) -> RdpCommandSender {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let files = std::sync::Arc::clone(files);
        tokio::spawn(async move {
            let mut answered = 0;
            while let Some(command) = rx.recv().await {
                let RdpClientCommand::RequestFileContents {
                    stream_id, offset, ..
                } = command
                else {
                    continue;
                };
                if answered == refuse_after {
                    files.part_refused(stream_id);
                    continue;
                }
                answered += 1;
                let from = usize::try_from(offset).expect("offset").min(content.len());
                let to = (from + 2).min(content.len());
                files.part_received(stream_id, content[from..to].to_vec());
            }
        });
        tx
    }

    #[tokio::test]
    async fn saves_whole_files_and_no_halves() {
        let info = |name: &str, size, kind, index| {
            ClipboardFileInfo::new(name.to_string(), size, kind, 0, index)
        };
        let dir = temp();
        let files = std::sync::Arc::new(RdpFiles::new(true));
        let offered = vec![
            info("site", 0, ClipboardFileInfo::FILE_ATTRIBUTE_DIRECTORY, 0),
            info("site\\a.txt", 5, 0x80, 1),
        ];
        assert_eq!(files.set_offered(offered.clone()), (1, 5));
        let mut last = None;
        let tx = serve(&files, b"hello", usize::MAX);
        let saved = files
            .save(&tx, &dir, |p| last = Some((p.bytes_done, p.files_done)))
            .await
            .expect("saved");
        assert_eq!((saved.files, saved.cancelled), (1, false));
        assert_eq!(last, Some((5, 1)));
        let read = std::fs::read(dir.join("site/a.txt")).expect("file");
        assert_eq!(read, b"hello");

        files.set_offered(offered);
        let tx = serve(&files, b"hello", 1);
        assert!(files.save(&tx, &dir, |_| ()).await.is_err());
        assert!(dir.join("site (2)").exists());
        assert!(!dir.join("site (2)/a.txt").exists());
        std::fs::remove_dir_all(dir).expect("remove");
    }

    #[tokio::test]
    async fn a_save_ends_with_its_session_and_when_other_files_come() {
        let files = RdpFiles::new(true);
        for (stream, end) in [
            (1, RdpFiles::close as fn(&RdpFiles)),
            (2, |f: &RdpFiles| {
                f.set_offered(Vec::new());
            }),
        ] {
            let (sender, mut answers) = mpsc::unbounded_channel();
            files.lock().waiting = Some((stream, sender));
            files.part_received(9, vec![1]);
            assert!(
                files.lock().waiting.is_some(),
                "an answer to another request"
            );
            end(&files);
            assert!(!matches!(answers.recv().await, Some(Part::Data(_))));
        }
    }
}
