//! Uploads, downloads and deletions of a selection in the SFTP browser.
//!
//! Every file is written under a temporary name next to its destination and takes its real name
//! once it is complete, so that a transfer that is cancelled or fails never leaves half a file
//! under a name that looks right. The exception is a file on the server that the user may write in
//! a folder where they may not create another: that one is written in place.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::sftp_browser::{
    FileEntryDto, check_local_name, expand_tilde_local, is_rename_refused, join_posix_path,
    normalize_posix_path, parse_sftp_ls_output, quote_sftp_arg,
};
use crate::sftp_session::{Cancel, ScriptError, ScriptLine, SftpSession};
use crate::vault::VaultState;

/// Folders nested deeper than this are refused.
const MAX_DEPTH: usize = 64;
/// How long removing a partial file on the server may take.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
/// Shortest time between two progress reports.
const REPORT_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Direction {
    Upload,
    Download,
}

/// A file or folder the user selected.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct TransferItem {
    pub(crate) path: String,
    pub(crate) is_dir: bool,
    #[serde(default)]
    pub(crate) size: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct TransferProgressDto {
    pub(crate) files_done: usize,
    pub(crate) files_total: usize,
    pub(crate) bytes_done: u64,
    pub(crate) bytes_total: u64,
    /// Name of the file being copied.
    pub(crate) current: String,
    /// Speed as `sftp` shows it, empty before the first measure.
    pub(crate) rate: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct TransferResultDto {
    pub(crate) files_done: usize,
    pub(crate) files_total: usize,
    /// Links and special files inside the folders, which are not copied.
    pub(crate) skipped: usize,
    pub(crate) cancelled: bool,
    /// What is already at the destination. Unless empty, nothing was copied: the user has to agree
    /// to overwrite first.
    pub(crate) conflicts: Vec<String>,
}

/// One file to copy.
#[derive(Debug)]
struct Step {
    source: String,
    part: String,
    dest: String,
    size: u64,
    /// Permissions of the file on the server that this one replaces.
    replaces: Option<String>,
}

#[derive(Debug)]
struct NewFolder {
    path: String,
    /// Permissions to set, when the default ones would show more than the original does.
    mode: Option<String>,
}

#[derive(Debug, Default)]
struct Plan {
    folders: Vec<NewFolder>,
    steps: Vec<Step>,
    skipped: usize,
    /// The files to replace, and the selected folders that would be merged into another.
    conflicts: Vec<String>,
}

fn part_name() -> String {
    format!(".nook-{}.part", &Uuid::new_v4().simple().to_string()[..12])
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', std::path::MAIN_SEPARATOR])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// The `rwx` permissions of an `ls -l` line in octal.
fn octal_of(permissions: &str) -> Option<u32> {
    let bits = permissions.get(1..10)?;
    Some(bits.chars().fold(0, |mode, c| {
        (mode << 1) | u32::from(!matches!(c, '-' | 'S' | 'T'))
    }))
}

/// The mode for a copy of a folder, if it has to be narrower than the usual 755.
fn folder_mode(original: u32) -> Option<String> {
    (original & 0o055 != 0o055).then(|| format!("{:04o}", (original & 0o755) | 0o700))
}

/// Lists several remote folders at once. Each comes with its own permissions. One that cannot be
/// read is an error if all that is inside is `needed`, and is empty otherwise.
async fn list_folders(
    session: &SftpSession,
    vault: &VaultState,
    folders: &[String],
    needed: bool,
) -> Result<Vec<(Option<u32>, Vec<FileEntryDto>)>, String> {
    let mut batch = String::new();
    for folder in folders {
        let _ = writeln!(batch, "cd {}\nls -la", quote_sftp_arg(folder)?);
    }
    let output = match session.run_listing(vault, &batch).await? {
        (_, Some(error)) if needed => return Err(error),
        (output, _) => output,
    };
    let listings: Vec<_> = output.split("sftp> cd ").skip(1).collect();
    if listings.len() != folders.len() {
        return Err("The server sent a folder listing that Nook cannot read".to_string());
    }
    Ok(listings
        .iter()
        .zip(folders)
        .map(|(listing, folder)| {
            let own = listing
                .lines()
                .find(|line| line.starts_with('d') && line.trim_end().ends_with(" ."))
                .and_then(octal_of);
            (own, parse_sftp_ls_output(listing, folder))
        })
        .collect())
}

/// What is inside remote folders, at any depth.
#[derive(Default)]
struct RemoteTree {
    /// Each folder after the one that holds it, with its permissions.
    folders: Vec<(String, Option<u32>)>,
    others: Vec<FileEntryDto>,
}

async fn walk_remote(
    session: &SftpSession,
    vault: &VaultState,
    roots: Vec<String>,
) -> Result<RemoteTree, String> {
    let mut tree = RemoteTree::default();
    let mut level = roots;
    let mut depth = 0;
    while !level.is_empty() {
        if depth == MAX_DEPTH {
            return Err(format!("\"{}\" is nested too deeply", level[0]));
        }
        depth += 1;
        let mut next = Vec::new();
        let listings = list_folders(session, vault, &level, true).await?;
        for (folder, (mode, entries)) in level.into_iter().zip(listings) {
            tree.folders.push((folder, mode));
            for entry in entries {
                if entry.is_dir {
                    next.push(entry.path);
                } else {
                    tree.others.push(entry);
                }
            }
        }
        level = next;
    }
    Ok(tree)
}

/// Where a remote path goes in `dir`, when `root` is what the user selected.
fn local_place(dir: &Path, root: &str, path: &str, windows: bool) -> Result<PathBuf, String> {
    let parent = root.rsplit_once('/').map_or("", |(parent, _)| parent);
    let inside = path.strip_prefix(parent).unwrap_or(path);
    let mut place = dir.to_path_buf();
    for name in inside.trim_start_matches('/').split('/') {
        check_local_name(name, windows)?;
        place.push(name);
    }
    Ok(place)
}

async fn plan_download(
    session: &SftpSession,
    vault: &VaultState,
    items: &[TransferItem],
    local_dir: &Path,
) -> Result<Plan, String> {
    let mut plan = Plan::default();
    let add = |plan: &mut Plan, source: String, dest: PathBuf, size: u64| {
        if std::fs::symlink_metadata(&dest).is_ok() {
            plan.conflicts.push(dest.display().to_string());
        }
        // A link is followed, as `sftp` does, and stays a link.
        let dest = dunce::canonicalize(&dest).unwrap_or(dest);
        if dest.is_dir() {
            return Err(format!("\"{}\" is already a folder", dest.display()));
        }
        plan.steps.push(Step {
            source,
            part: dest.with_file_name(part_name()).display().to_string(),
            dest: dest.display().to_string(),
            size,
            replaces: None,
        });
        Ok(())
    };
    for item in items {
        let source = normalize_posix_path(&item.path);
        let place = |path: &str| local_place(local_dir, &source, path, cfg!(windows));
        let dest = place(&source)?;
        if !item.is_dir {
            add(&mut plan, source, dest, item.size)?;
            continue;
        }
        if dest.exists() {
            plan.conflicts.push(dest.display().to_string());
        }
        let tree = walk_remote(session, vault, vec![source.clone()]).await?;
        for (folder, mode) in &tree.folders {
            plan.folders.push(NewFolder {
                path: place(folder)?.display().to_string(),
                mode: mode.and_then(folder_mode),
            });
        }
        for entry in tree.others {
            if entry.permissions.starts_with('-') {
                let dest = place(&entry.path)?;
                add(&mut plan, entry.path, dest, entry.size)?;
            } else {
                plan.skipped += 1;
            }
        }
    }
    Ok(plan)
}

/// A local folder to upload, with its depth below the destination.
struct LocalFolder {
    dest: String,
    mode: u32,
    depth: usize,
}

#[derive(Default)]
struct LocalTree {
    folders: Vec<LocalFolder>,
    /// Source, destination and size.
    files: Vec<(String, String, u64)>,
    skipped: usize,
}

#[cfg(unix)]
fn mode_of(meta: &std::fs::Metadata) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&meta.permissions())
}

#[cfg(not(unix))]
fn mode_of(_meta: &std::fs::Metadata) -> u32 {
    0o755
}

fn walk_local(items: &[TransferItem], remote_dir: &str) -> Result<LocalTree, String> {
    let read_error =
        |path: &Path, e: std::io::Error| format!("Cannot read {}: {e}", path.display());
    let mut tree = LocalTree::default();
    let mut pending = Vec::new();
    for item in items {
        let path = expand_tilde_local(&item.path);
        // The selected item may be a link; the ones inside a folder are not followed.
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            // It leads nowhere: the others can go.
            Err(_) if path.is_symlink() => {
                tree.skipped += 1;
                continue;
            }
            Err(e) => return Err(read_error(&path, e)),
        };
        pending.push((path, meta, remote_dir.to_string(), 0));
    }
    while let Some((path, meta, parent, depth)) = pending.pop() {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("\"{}\" has a name that is not text", path.display()))?;
        let dest = join_posix_path(&parent, name);
        if meta.is_file() {
            tree.files
                .push((path.display().to_string(), dest, meta.len()));
        } else if !meta.is_dir() {
            tree.skipped += 1;
        } else if depth == MAX_DEPTH {
            return Err(format!("\"{}\" is nested too deeply", path.display()));
        } else {
            for entry in std::fs::read_dir(&path).map_err(|e| read_error(&path, e))? {
                let entry = entry.map_err(|e| read_error(&path, e))?;
                let meta = entry.metadata().map_err(|e| read_error(&entry.path(), e))?;
                pending.push((entry.path(), meta, dest.clone(), depth + 1));
            }
            tree.folders.push(LocalFolder {
                dest,
                mode: mode_of(&meta),
                depth,
            });
        }
    }
    tree.folders.sort_by_key(|folder| folder.depth);
    tree.files.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(tree)
}

async fn plan_upload(
    session: &SftpSession,
    vault: &VaultState,
    items: Vec<TransferItem>,
    remote_dir: String,
) -> Result<Plan, String> {
    let local = {
        let remote_dir = remote_dir.clone();
        tokio::task::spawn_blocking(move || walk_local(&items, &remote_dir))
            .await
            .map_err(|e| format!("Cannot read the selected files: {e}"))??
    };

    // What is already on the server where something will be written.
    let mut existing: HashMap<String, FileEntryDto> = HashMap::new();
    let mut to_list = vec![remote_dir];
    let mut depth = 0;
    while !to_list.is_empty() {
        for (_, entries) in list_folders(session, vault, &to_list, false).await? {
            existing.extend(entries.into_iter().map(|e| (e.path.clone(), e)));
        }
        to_list = local
            .folders
            .iter()
            .filter(|folder| folder.depth == depth && existing.contains_key(&folder.dest))
            .map(|folder| folder.dest.clone())
            .collect();
        for dest in &to_list {
            let entry = &existing[dest];
            // A link may lead to a folder: listing it tells.
            if !entry.is_dir && !entry.is_symlink {
                return Err(format!("\"{dest}\" is already a file on the server"));
            }
        }
        depth += 1;
    }

    let mut plan = Plan {
        skipped: local.skipped,
        ..Plan::default()
    };
    for folder in local.folders {
        if existing.contains_key(&folder.dest) {
            if folder.depth == 0 {
                plan.conflicts.push(folder.dest);
            }
        } else {
            plan.folders.push(NewFolder {
                path: folder.dest,
                mode: folder_mode(folder.mode),
            });
        }
    }
    for (source, dest, size) in local.files {
        let replaces = match existing.get(&dest) {
            Some(entry) if entry.is_symlink => {
                return Err(format!(
                    "\"{dest}\" is a link on the server. Upload to the file it points to instead."
                ));
            }
            Some(entry) if entry.is_dir => {
                return Err(format!("\"{dest}\" is already a folder on the server"));
            }
            Some(entry) => {
                plan.conflicts.push(dest.clone());
                octal_of(&entry.permissions).map(|mode| format!("{mode:04o}"))
            }
            None => None,
        };
        let parent = dest.rsplit_once('/').map_or("/", |(parent, _)| parent);
        plan.steps.push(Step {
            part: join_posix_path(parent, &part_name()),
            source,
            dest,
            size,
            replaces,
        });
    }
    Ok(plan)
}

async fn create_folders(
    session: &SftpSession,
    vault: &VaultState,
    direction: Direction,
    folders: &[NewFolder],
) -> Result<(), String> {
    if direction == Direction::Download {
        for folder in folders {
            let path = Path::new(&folder.path);
            if path.is_dir() {
                continue;
            }
            std::fs::create_dir_all(path)
                .map_err(|e| format!("Failed to create \"{}\": {e}", folder.path))?;
            #[cfg(unix)]
            if let Some(mode) = &folder.mode
                && let Ok(mode) = u32::from_str_radix(mode, 8)
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
                    .map_err(|e| format!("Failed to protect \"{}\": {e}", folder.path))?;
            }
        }
        return Ok(());
    }
    if folders.is_empty() {
        return Ok(());
    }
    let mut batch = String::new();
    for folder in folders {
        let path = quote_sftp_arg(&folder.path)?;
        let _ = writeln!(batch, "mkdir {path}");
        if let Some(mode) = &folder.mode {
            let _ = writeln!(batch, "chmod {mode} {path}");
        }
    }
    session.run_batch(vault, &batch).await.map(drop)
}

/// The commands that copy `steps`. With `first_in_place`, the first one writes into the file it
/// replaces.
fn script(direction: Direction, steps: &[Step], first_in_place: bool) -> Result<String, String> {
    let mut script = "progress\n".to_string();
    for (index, step) in steps.iter().enumerate() {
        let source = quote_sftp_arg(&step.source)?;
        let part = quote_sftp_arg(&step.part)?;
        if direction == Direction::Download {
            let _ = writeln!(script, "get {source} {part}");
            continue;
        }
        if first_in_place && index == 0 {
            let _ = writeln!(script, "put {source} {}", quote_sftp_arg(&step.dest)?);
            continue;
        }
        let _ = writeln!(script, "put {source} {part}");
        if let Some(mode) = &step.replaces {
            let _ = writeln!(script, "chmod {mode} {part}");
        }
        let _ = writeln!(script, "rename {part} {}", quote_sftp_arg(&step.dest)?);
    }
    Ok(script)
}

/// Gives a downloaded file its real name and the permissions of the file it replaces.
fn finish_download(step: &Step) -> Result<(), String> {
    if let Ok(old) = std::fs::metadata(&step.dest) {
        let _ = std::fs::set_permissions(&step.part, old.permissions());
    }
    std::fs::rename(&step.part, &step.dest)
        .map_err(|e| format!("Failed to save \"{}\": {e}", step.dest))
}

/// Follows a running script through the files it copies.
struct Tracker<'a, F: FnMut(TransferProgressDto)> {
    direction: Direction,
    steps: &'a [Step],
    /// Files that are complete, under their real name.
    done: usize,
    /// Whether the script has started on `steps[done]`.
    started: bool,
    /// Whether that file is on the server and only its name is missing.
    renaming: bool,
    failure: Option<String>,
    /// Also stops a script whose files cannot be saved.
    cancel: Cancel,
    bytes_done: u64,
    bytes_total: u64,
    last_report: Option<Instant>,
    report: F,
}

impl<F: FnMut(TransferProgressDto)> Tracker<'_, F> {
    fn on_line(&mut self, line: ScriptLine) {
        match line {
            ScriptLine::Command(command) => match command.split(' ').next() {
                Some("get" | "put") => {
                    if self.started {
                        self.complete();
                    }
                    self.started = true;
                    self.send(0, "", false);
                }
                Some("rename") => self.renaming = true,
                _ => {}
            },
            ScriptLine::Progress { percent, rate } => self.send(percent, &rate, false),
        }
    }

    /// The file being copied is complete.
    fn complete(&mut self) {
        let Some(step) = self.steps.get(self.done) else {
            return;
        };
        if self.failure.is_some() {
            return;
        }
        if self.direction == Direction::Download
            && let Err(e) = finish_download(step)
        {
            self.failure = Some(e);
            self.cancel.cancel();
            return;
        }
        self.bytes_done += step.size;
        self.done += 1;
        self.started = false;
        self.renaming = false;
    }

    fn send(&mut self, percent: u8, rate: &str, always: bool) {
        let recent = |last: Instant| last.elapsed() < REPORT_INTERVAL;
        if !always && self.last_report.is_some_and(recent) {
            return;
        }
        self.last_report = Some(Instant::now());
        let step = self.steps.get(self.done);
        let part = step.map_or(0, |s| {
            u64::try_from(u128::from(s.size) * u128::from(percent) / 100).unwrap_or(0)
        });
        (self.report)(TransferProgressDto {
            files_done: self.done,
            files_total: self.steps.len(),
            bytes_done: self.bytes_done + part,
            bytes_total: self.bytes_total,
            current: step.map_or_else(String::new, |s| base_name(&s.dest).to_string()),
            rate: rate.to_string(),
        });
    }
}

/// Copies the selected files and folders into `dest_dir`, reporting progress as it goes.
///
/// A cancelled transfer is not an error: the files copied until then stay. Without `overwrite`,
/// nothing is copied when something is already there, and the result says what.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a field of the request the frontend sends"
)]
pub(crate) async fn transfer(
    session: &SftpSession,
    vault: &VaultState,
    transfer_id: &str,
    direction: Direction,
    items: Vec<TransferItem>,
    dest_dir: &str,
    overwrite: bool,
    report: impl FnMut(TransferProgressDto) + Send,
) -> Result<TransferResultDto, String> {
    let guard = session.start_transfer(transfer_id);
    let planning = async {
        let plan = match direction {
            Direction::Download => {
                let local_dir = expand_tilde_local(dest_dir);
                plan_download(session, vault, &items, &local_dir).await?
            }
            Direction::Upload => {
                plan_upload(session, vault, items, normalize_posix_path(dest_dir)).await?
            }
        };
        // Built here to find a name that cannot be copied before anything is.
        script(direction, &plan.steps, false)?;
        if !overwrite && !plan.conflicts.is_empty() {
            return Ok(plan);
        }
        create_folders(session, vault, direction, &plan.folders).await?;
        Ok::<_, String>(plan)
    };
    let plan = tokio::select! {
        plan = planning => plan?,
        () = guard.cancel.cancelled() => return Ok(TransferResultDto {
            files_done: 0,
            files_total: 0,
            skipped: 0,
            cancelled: true,
            conflicts: Vec::new(),
        }),
    };
    if !overwrite && !plan.conflicts.is_empty() {
        return Ok(TransferResultDto {
            files_done: 0,
            files_total: plan.steps.len(),
            skipped: plan.skipped,
            cancelled: false,
            conflicts: plan.conflicts,
        });
    }

    let mut tracker = Tracker {
        direction,
        steps: &plan.steps,
        done: 0,
        started: false,
        renaming: false,
        failure: None,
        cancel: guard.cancel.clone(),
        bytes_done: 0,
        bytes_total: plan.steps.iter().map(|s| s.size).sum(),
        last_report: None,
        report,
    };
    let outcome = copy_files(session, vault, &guard.cancel, &mut tracker).await;
    let failure = tracker.failure.take();
    let result = TransferResultDto {
        files_done: tracker.done,
        files_total: plan.steps.len(),
        skipped: plan.skipped,
        cancelled: true,
        conflicts: Vec::new(),
    };
    let error = match (failure, outcome) {
        (Some(error), _) | (None, Err(ScriptError::Failed(error))) => error,
        (None, Err(ScriptError::Cancelled)) => return Ok(result),
        (None, Ok(())) => {
            tracker.send(0, "", true);
            return Ok(TransferResultDto {
                cancelled: false,
                ..result
            });
        }
    };
    Err(if result.files_total > 1 {
        format!(
            "{} of {} files copied. {error}",
            result.files_done, result.files_total
        )
    } else {
        error
    })
}

async fn copy_files<F: FnMut(TransferProgressDto) + Send>(
    session: &SftpSession,
    vault: &VaultState,
    cancel: &Cancel,
    tracker: &mut Tracker<'_, F>,
) -> Result<(), ScriptError> {
    let steps = tracker.steps;
    // The step that has to write into the file it replaces.
    let mut in_place = None;
    while tracker.done < steps.len() {
        let first_in_place = in_place == Some(tracker.done);
        let text = script(tracker.direction, &steps[tracker.done..], first_in_place)
            .map_err(ScriptError::Failed)?;
        tracker.started = false;
        tracker.renaming = false;
        let outcome = session
            .run_script(vault, &text, cancel, |line| tracker.on_line(line))
            .await;
        let Err(error) = outcome else {
            tracker.complete();
            if tracker.failure.is_some() {
                remove_parts(session, vault, tracker.direction, &steps[tracker.done..]).await;
            }
            return Ok(());
        };
        let step = &steps[tracker.done];
        if tracker.direction == Direction::Upload
            && tracker.started
            && let ScriptError::Failed(error) = &error
        {
            if in_place == Some(tracker.done) {
                if is_permission_denied(error) {
                    return Err(ScriptError::Failed(error.clone()));
                }
                return Err(ScriptError::Failed(format!(
                    "\"{}\" may be incomplete, because its folder does not allow a temporary \
                     file. {error}",
                    step.dest
                )));
            }
            match after_failed_upload(session, vault, step, tracker.renaming, error).await {
                Recovery::Done => {
                    tracker.complete();
                    continue;
                }
                Recovery::Replace => {
                    replace_remote(session, vault, step)
                        .await
                        .map_err(ScriptError::Failed)?;
                    tracker.complete();
                    continue;
                }
                Recovery::WriteInPlace => {
                    in_place = Some(tracker.done);
                    continue;
                }
                Recovery::None => {}
            }
        }
        if tracker.started {
            remove_parts(session, vault, tracker.direction, &steps[tracker.done..]).await;
        }
        return Err(error);
    }
    Ok(())
}

/// What to do about an upload that failed.
enum Recovery {
    /// The file has its real name: only the answer was lost.
    Done,
    /// The server does not rename over an existing file.
    Replace,
    /// The server does not create a file in that folder.
    WriteInPlace,
    None,
}

fn is_permission_denied(error: &str) -> bool {
    error.to_lowercase().contains("permission denied")
}

/// Looks at what an upload that failed has left on the server. The error alone does not tell: a
/// connection may be lost after the server did what it was asked.
async fn after_failed_upload(
    session: &SftpSession,
    vault: &VaultState,
    step: &Step,
    renaming: bool,
    error: &str,
) -> Recovery {
    let parent = step.dest.rsplit_once('/').map_or("/", |(dir, _)| dir);
    let parent = normalize_posix_path(parent);
    let Ok(listing) = list_folders(session, vault, &[parent], false).await else {
        return Recovery::None;
    };
    let find = |path: &str| {
        listing
            .iter()
            .flat_map(|(_, entries)| entries)
            .find(|entry| entry.path == path)
    };
    let (part, dest) = (find(&step.part), find(&step.dest));
    match (part, dest) {
        (None, Some(dest)) if renaming && dest.size == step.size => Recovery::Done,
        (Some(_), Some(_)) if renaming && step.replaces.is_some() && is_rename_refused(error) => {
            Recovery::Replace
        }
        (None, Some(_))
            if !renaming
                && step.replaces.is_some()
                && is_permission_denied(error)
                && std::fs::File::open(&step.source).is_ok() =>
        {
            Recovery::WriteInPlace
        }
        _ => Recovery::None,
    }
}

async fn replace_remote(
    session: &SftpSession,
    vault: &VaultState,
    step: &Step,
) -> Result<(), String> {
    let part = quote_sftp_arg(&step.part)?;
    let dest = quote_sftp_arg(&step.dest)?;
    let batch = format!("rm {dest}\nrename {part} {dest}\n");
    // The old file may be gone by now, so the new one is not removed here.
    session
        .run_batch(vault, &batch)
        .await
        .map(drop)
        .map_err(|e| {
            format!(
                "\"{}\" could not be replaced. The new file is complete, as \"{}\". {e}",
                step.dest, step.part
            )
        })
}

/// Removes what a script that stopped has left. `steps` starts with the file it was copying.
async fn remove_parts(
    session: &SftpSession,
    vault: &VaultState,
    direction: Direction,
    steps: &[Step],
) {
    if direction == Direction::Download {
        // More than one when a file could not be saved while the script went on.
        for step in steps {
            let _ = std::fs::remove_file(&step.part);
        }
    } else if let Some(Ok(part)) = steps.first().map(|step| quote_sftp_arg(&step.part)) {
        let batch = format!("-rm {part}\n");
        let _ = tokio::time::timeout(CLEANUP_TIMEOUT, session.run_batch(vault, &batch)).await;
    }
}

/// Deletes files, and folders with all they hold, on the server.
pub(crate) async fn delete_remote(
    session: &SftpSession,
    vault: &VaultState,
    items: &[TransferItem],
) -> Result<(), String> {
    let (folders, files): (Vec<_>, Vec<_>) = items.iter().partition(|item| item.is_dir);
    let roots = folders
        .iter()
        .map(|item| normalize_posix_path(&item.path))
        .collect();
    let tree = walk_remote(session, vault, roots).await?;

    let mut batch = String::new();
    let selected = files.iter().map(|item| normalize_posix_path(&item.path));
    for path in selected.chain(tree.others.into_iter().map(|entry| entry.path)) {
        let _ = writeln!(batch, "rm {}", quote_sftp_arg(&path)?);
    }
    for (path, _) in tree.folders.iter().rev() {
        let _ = writeln!(batch, "rmdir {}", quote_sftp_arg(path)?);
    }
    session.run_batch(vault, &batch).await.map(drop)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_link_that_leads_nowhere_does_not_stop_the_others() {
        let base = std::env::temp_dir().join(format!("nook-walk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&base).expect("dir");
        fs::write(base.join("good"), "x").expect("file");
        std::os::unix::fs::symlink(base.join("gone"), base.join("broken")).expect("link");
        let item = |name: &str| TransferItem {
            path: base.join(name).display().to_string(),
            is_dir: false,
            size: 0,
        };
        let tree = walk_local(&[item("broken"), item("good")], "/srv").expect("walk");
        assert_eq!((tree.files.len(), tree.skipped), (1, 1));
        assert!(walk_local(&[item("missing")], "/srv").is_err());
        let _ = fs::remove_dir_all(&base);
    }

    /// A folder for each side, and a session with a local `sftp-server`.
    struct Fixture {
        base: PathBuf,
        local: PathBuf,
        remote: PathBuf,
        session: SftpSession,
        vault: VaultState,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    impl Fixture {
        fn new() -> Option<Self> {
            Self::with(None, "")
        }

        fn with(speed_limit: Option<u32>, server_options: &str) -> Option<Self> {
            let Some(server) = [
                "/usr/libexec/sftp-server",
                "/usr/lib/openssh/sftp-server",
                "/usr/libexec/openssh/sftp-server",
                "/usr/lib/ssh/sftp-server",
            ]
            .into_iter()
            .find(|path| Path::new(path).exists()) else {
                tracing::warn!("skipped: no sftp-server");
                return None;
            };
            let base = std::env::temp_dir().join(format!("nook-transfer-{}", Uuid::new_v4()));
            let base = {
                fs::create_dir_all(&base).expect("create");
                fs::canonicalize(&base).expect("canonicalize")
            };
            let (local, remote) = (base.join("local"), base.join("remote"));
            fs::create_dir(&local).expect("local");
            fs::create_dir(&remote).expect("remote");
            let wrapper = base.join("server");
            fs::write(
                &wrapper,
                format!("#!/bin/sh\nexec {server} {server_options}\n"),
            )
            .expect("wrapper");
            fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700)).expect("chmod");
            Some(Self {
                session: SftpSession::local(wrapper, speed_limit),
                vault: VaultState::new(),
                base,
                local,
                remote,
            })
        }

        async fn run(
            &self,
            direction: Direction,
            names: &[&str],
            report: impl FnMut(TransferProgressDto) + Send,
        ) -> Result<TransferResultDto, String> {
            self.run_with(direction, names, true, report).await
        }

        async fn run_with(
            &self,
            direction: Direction,
            names: &[&str],
            overwrite: bool,
            report: impl FnMut(TransferProgressDto) + Send,
        ) -> Result<TransferResultDto, String> {
            let (from, to) = match direction {
                Direction::Upload => (&self.local, &self.remote),
                Direction::Download => (&self.remote, &self.local),
            };
            transfer(
                &self.session,
                &self.vault,
                "t",
                direction,
                names.iter().map(|name| item(&from.join(name))).collect(),
                to.to_str().expect("text"),
                overwrite,
                report,
            )
            .await
        }
    }

    fn item(path: &Path) -> TransferItem {
        let meta = fs::symlink_metadata(path).expect("selected item");
        TransferItem {
            path: path.display().to_string(),
            is_dir: meta.is_dir(),
            size: meta.len(),
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .expect("list")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    const BOTH: [Direction; 2] = [Direction::Upload, Direction::Download];

    #[tokio::test]
    async fn a_selection_of_files_and_folders_is_copied_both_ways() {
        for direction in BOTH {
            let Some(f) = Fixture::new() else { return };
            let (from, to) = match direction {
                Direction::Upload => (&f.local, &f.remote),
                Direction::Download => (&f.remote, &f.local),
            };
            fs::write(from.join("a[1]*.txt"), "glob").expect("write");
            fs::write(from.join("a1zz.txt"), "not selected").expect("write");
            fs::write(from.join("50% è \"q\" 🚀"), "odd").expect("write");
            fs::write(from.join(" blanks "), "blanks").expect("write");
            fs::write(from.join("blanks"), "not selected").expect("write");
            fs::create_dir_all(from.join("dir/sub/empty")).expect("dirs");
            fs::write(from.join("dir/sub/.hidden"), "deep").expect("write");
            fs::write(from.join("dir/none"), "").expect("write");
            std::os::unix::fs::symlink("none", from.join("dir/link")).expect("link");
            fs::set_permissions(from.join("dir/sub"), fs::Permissions::from_mode(0o700))
                .expect("chmod");

            let mut reports = Vec::new();
            let result = f
                .run(
                    direction,
                    &["a[1]*.txt", "50% è \"q\" 🚀", " blanks ", "dir"],
                    |p| reports.push(p),
                )
                .await
                .expect("transfer");

            assert_eq!((result.files_done, result.files_total), (5, 5));
            assert_eq!((result.skipped, result.cancelled), (1, false));
            assert_eq!(
                names(to),
                [" blanks ", "50% è \"q\" 🚀", "a[1]*.txt", "dir"]
            );
            assert_eq!(fs::read(to.join(" blanks ")).expect("read"), b"blanks");
            assert_eq!(fs::read(to.join("a[1]*.txt")).expect("read"), b"glob");
            assert_eq!(names(&to.join("dir")), ["none", "sub"]);
            assert_eq!(names(&to.join("dir/sub")), [".hidden", "empty"]);
            assert_eq!(mode(&to.join("dir/sub")), 0o700);
            let last = reports.last().expect("progress");
            assert_eq!((last.files_done, last.bytes_done), (5, 17));
            assert_eq!(last.bytes_total, 17);
        }
    }

    #[test]
    fn a_server_cannot_choose_where_a_download_goes() {
        let place = |path: &str, windows| local_place(Path::new("/dl"), "/srv/dir", path, windows);
        for windows in [false, true] {
            assert_eq!(place("/srv/dir", windows), Ok("/dl/dir".into()));
            let deep = place("/srv/dir/sub/file", windows);
            assert_eq!(deep, Ok("/dl/dir/sub/file".into()));
        }
        for name in [r"..\..\evil.bat", r"C:\evil.bat", "sub/NUL"] {
            assert!(place(&format!("/srv/dir/{name}"), true).is_err(), "{name}");
        }
        assert!(local_place(Path::new("/dl"), "/", "/", false).is_err());
    }

    #[tokio::test]
    async fn nothing_is_replaced_until_the_user_agrees() {
        for direction in BOTH {
            let Some(f) = Fixture::new() else { return };
            let (from, to) = match direction {
                Direction::Upload => (&f.local, &f.remote),
                Direction::Download => (&f.remote, &f.local),
            };
            for dir in [from, to] {
                fs::create_dir_all(dir.join("dir/sub")).expect("dirs");
            }
            for name in ["a", "new", "dir/sub/deep", "dir/new"] {
                fs::write(from.join(name), "new").expect("write");
            }
            for name in ["a", "dir/sub/deep"] {
                fs::write(to.join(name), "old").expect("write");
            }

            let selected = ["a", "new", "dir"];
            let asked = f.run_with(direction, &selected, false, |_| {}).await;
            let mut asked = asked.expect("a question is not an error");
            asked.conflicts.sort();
            let there = ["a", "dir", "dir/sub/deep"].map(|n| to.join(n).display().to_string());
            assert_eq!(asked.conflicts, there);
            assert_eq!((asked.files_done, asked.files_total), (0, 4));
            assert_eq!(names(to), ["a", "dir"]);
            assert_eq!(names(&to.join("dir")), ["sub"]);
            assert_eq!(fs::read(to.join("a")).expect("read"), b"old");

            let agreed = f.run_with(direction, &selected, true, |_| {}).await;
            assert_eq!(agreed.expect("transfer").files_done, 4);
            for name in ["a", "new", "dir/sub/deep", "dir/new"] {
                assert_eq!(fs::read(to.join(name)).expect("read"), b"new", "{name}");
            }
        }
    }

    #[tokio::test]
    async fn renaming_on_the_server_replaces_a_file_only_when_told() {
        // The second server cannot rename over an existing file.
        for options in ["", "-P posix-rename"] {
            let Some(f) = Fixture::with(None, options) else {
                return;
            };
            let rename = async |from: &str, to: &str, overwrite: bool| {
                let [from, to] = [from, to].map(|n| f.remote.join(n).display().to_string());
                crate::sftp_browser::rename_remote(&f.session, &f.vault, &from, &to, overwrite)
                    .await
            };
            fs::write(f.remote.join("a"), "a").expect("write");
            fs::write(f.remote.join("b"), "b").expect("write");
            fs::create_dir(f.remote.join("dir")).expect("dir");

            assert_eq!(rename("a", "b", false).await, Ok(false));
            assert_eq!(names(&f.remote), ["a", "b", "dir"]);
            assert!(rename("a", "dir", true).await.is_err());
            assert_eq!(rename("a", "b", true).await, Ok(true));
            assert_eq!(fs::read(f.remote.join("b")).expect("read"), b"a");
            assert_eq!(rename("b", "c", false).await, Ok(true));
            assert_eq!(names(&f.remote), ["c", "dir"]);
        }
    }

    #[tokio::test]
    async fn a_replaced_file_keeps_its_permissions() {
        for direction in BOTH {
            // The second server cannot rename over an existing file.
            for options in ["", "-P posix-rename"] {
                let Some(f) = Fixture::with(None, options) else {
                    return;
                };
                let (from, to) = match direction {
                    Direction::Upload => (&f.local, &f.remote),
                    Direction::Download => (&f.remote, &f.local),
                };
                for name in ["one", "run.sh", "two"] {
                    fs::write(from.join(name), "new").expect("write");
                }
                fs::write(to.join("run.sh"), "old and longer").expect("write");
                fs::set_permissions(to.join("run.sh"), fs::Permissions::from_mode(0o750))
                    .expect("chmod");

                let result = f.run(direction, &["one", "run.sh", "two"], |_| {}).await;
                assert_eq!(result.expect("transfer").files_done, 3, "{options}");
                assert_eq!(fs::read(to.join("run.sh")).expect("read"), b"new");
                assert_eq!(mode(&to.join("run.sh")), 0o750);
                assert_eq!(names(to), ["one", "run.sh", "two"]);
            }
        }
    }

    #[tokio::test]
    async fn a_file_in_a_folder_that_is_not_writable_is_replaced_in_place() {
        use std::os::unix::fs::MetadataExt;

        let Some(f) = Fixture::new() else { return };
        for name in ["a", "b"] {
            fs::write(f.local.join(name), "new").expect("write");
            fs::write(f.remote.join(name), "old and longer").expect("write");
        }
        fs::set_permissions(f.remote.join("b"), fs::Permissions::from_mode(0o640)).expect("chmod");
        let inode = |name: &str| fs::metadata(f.remote.join(name)).expect("metadata").ino();
        let before = ["a", "b"].map(inode);
        fs::set_permissions(&f.remote, fs::Permissions::from_mode(0o500)).expect("chmod");
        if fs::write(f.remote.join("probe"), "").is_ok() {
            return; // Permissions do not bind root.
        }

        let result = f.run(Direction::Upload, &["a", "b"], |_| {}).await;
        assert_eq!(result.expect("transfer").files_done, 2);
        for name in ["a", "b"] {
            assert_eq!(fs::read(f.remote.join(name)).expect("read"), b"new");
        }
        assert_eq!(["a", "b"].map(inode), before);
        assert_eq!(mode(&f.remote.join("b")), 0o640);
        fs::set_permissions(&f.remote, fs::Permissions::from_mode(0o700)).expect("chmod");
    }

    #[tokio::test]
    async fn an_upload_whose_last_answer_was_lost_is_not_deleted() {
        let Some(f) = Fixture::new() else { return };
        let path = |name: &str| f.remote.join(name).display().to_string();
        let step = Step {
            source: f.local.join("a").display().to_string(),
            part: path(".nook-x.part"),
            dest: path("a"),
            size: 3,
            replaces: Some("0644".to_string()),
        };
        let recovery =
            async |error: &str| after_failed_upload(&f.session, &f.vault, &step, true, error).await;
        let lost = "Connection closed";
        let refused = "remote rename \"/x/.nook-x.part\" to \"/x/a\": Failure";

        // The server had renamed it: there is nothing left to replace it with.
        fs::write(f.remote.join("a"), "new").expect("write");
        for error in [lost, refused] {
            assert!(matches!(recovery(error).await, Recovery::Done));
        }
        fs::write(f.remote.join("a"), "the old version").expect("write");
        assert!(matches!(recovery(refused).await, Recovery::None));
        // It had not.
        fs::write(f.remote.join(".nook-x.part"), "new").expect("write");
        assert!(matches!(recovery(lost).await, Recovery::None));
        assert!(matches!(recovery(refused).await, Recovery::Replace));
    }

    #[tokio::test]
    async fn a_remote_file_being_edited_is_private_on_this_computer() {
        let Some(f) = Fixture::new() else { return };
        fs::write(f.remote.join("open"), "text").expect("write");
        fs::set_permissions(f.remote.join("open"), fs::Permissions::from_mode(0o666))
            .expect("chmod");
        let staged = crate::sftp_session::private_temp_file("view", b"").expect("create");
        let path = &staged.0[0];
        assert_eq!(mode(path), 0o600);
        let batch = format!(
            "get \"{}\" \"{}\"\n",
            f.remote.join("open").display(),
            path.display()
        );
        f.session.run_batch(&f.vault, &batch).await.expect("get");
        assert_eq!(fs::read(path).expect("read"), b"text");
        assert_eq!(mode(path), 0o600, "`sftp` keeps what is there");
    }

    #[tokio::test]
    async fn cancelling_leaves_whole_files_only() {
        for direction in BOTH {
            // One megabyte per second.
            let Some(f) = Fixture::with(Some(8192), "") else {
                return;
            };
            let (from, to) = match direction {
                Direction::Upload => (&f.local, &f.remote),
                Direction::Download => (&f.remote, &f.local),
            };
            fs::write(from.join("a-small"), "whole").expect("write");
            fs::write(from.join("b-large"), vec![7_u8; 20 << 20]).expect("write");
            fs::write(to.join("b-large"), "the old version").expect("write");

            let mut partial = false;
            let result = f
                .run(direction, &["a-small", "b-large"], |p| {
                    if p.current == "b-large" && p.bytes_done > 5 {
                        partial = names(to).iter().any(|n| n.starts_with(".nook-"));
                        assert!(f.session.cancel_transfer("t"));
                    }
                })
                .await
                .expect("a cancelled transfer is not an error");

            assert!(result.cancelled);
            assert_eq!((result.files_done, result.files_total), (1, 2));
            assert!(partial, "the file was being written under another name");
            assert_eq!(names(to), ["a-small", "b-large"]);
            assert_eq!(fs::read(to.join("a-small")).expect("read"), b"whole");
            assert_eq!(
                fs::read(to.join("b-large")).expect("read"),
                b"the old version"
            );
            assert!(!f.session.cancel_transfer("t"), "it is over");
        }
    }

    #[tokio::test]
    async fn closing_the_browser_stops_its_transfer() {
        let Some(f) = Fixture::with(Some(8192), "") else {
            return;
        };
        fs::write(f.local.join("large"), vec![7_u8; 20 << 20]).expect("write");
        let (started, start) = tokio::sync::oneshot::channel();
        let mut started = Some(started);
        let running = f.run(Direction::Upload, &["large"], |p| {
            if p.bytes_done > 0
                && let Some(started) = started.take()
            {
                let _ = started.send(());
            }
        });
        let close = async {
            start.await.expect("started");
            f.session.close().await;
            assert!(names(&f.remote).is_empty(), "cleaned before close returns");
        };
        let (result, ()) = tokio::join!(running, close);
        assert!(result.expect("transfer").cancelled);
    }

    #[tokio::test]
    async fn a_failure_says_what_was_copied_and_leaves_no_partial_file() {
        for direction in BOTH {
            let Some(f) = Fixture::new() else { return };
            let (from, to) = match direction {
                Direction::Upload => (&f.local, &f.remote),
                Direction::Download => (&f.remote, &f.local),
            };
            for name in ["a", "b", "c"] {
                fs::write(from.join(name), name).expect("write");
            }
            fs::set_permissions(from.join("b"), fs::Permissions::from_mode(0o000)).expect("chmod");
            if fs::read(from.join("b")).is_ok() {
                return; // Permissions do not bind root.
            }
            let error = f
                .run(direction, &["a", "b", "c"], |_| {})
                .await
                .expect_err("unreadable");
            assert!(error.starts_with("1 of 3 files copied. "), "{error}");
            assert!(
                error.to_lowercase().contains("permission denied"),
                "{error}"
            );
            assert_eq!(names(to), ["a"]);
        }
    }

    #[tokio::test]
    async fn a_folder_that_cannot_be_read_is_not_taken_for_an_empty_one() {
        let Some(f) = Fixture::new() else { return };
        let inner = f.remote.join("dir/closed");
        fs::create_dir_all(&inner).expect("mkdir");
        fs::write(inner.join("a"), "a").expect("write");
        fs::set_permissions(&inner, fs::Permissions::from_mode(0o311)).expect("chmod");
        let is_root = fs::read_dir(&inner).is_ok();
        let result = f.run(Direction::Download, &["dir"], |_| {}).await;
        fs::set_permissions(&inner, fs::Permissions::from_mode(0o755)).expect("chmod back");
        if is_root {
            return; // Permissions do not bind root.
        }
        let error = result.expect_err("unreadable");
        assert!(
            error.starts_with("The server does not let you read the folder"),
            "{error}"
        );
        assert!(names(&f.local).is_empty());
    }

    #[tokio::test]
    async fn files_can_be_left_in_a_folder_that_cannot_be_read() {
        let Some(f) = Fixture::new() else { return };
        fs::write(f.local.join("a"), "a").expect("write");
        fs::set_permissions(&f.remote, fs::Permissions::from_mode(0o311)).expect("chmod");
        let result = f.run(Direction::Upload, &["a"], |_| {}).await;
        fs::set_permissions(&f.remote, fs::Permissions::from_mode(0o755)).expect("chmod back");
        assert_eq!(result.expect("upload").files_done, 1);
        assert_eq!(names(&f.remote), ["a"]);
    }

    #[tokio::test]
    async fn a_link_to_a_folder_is_told_from_one_to_a_file() {
        let Some(f) = Fixture::new() else { return };
        fs::create_dir(f.remote.join("real")).expect("folder");
        fs::write(f.remote.join("real/inside"), "text").expect("write");
        for (to, name) in [
            ("real", "one"),
            ("real", "t*wo [x] è"),
            ("real/inside", "file"),
            ("gone", "broken"),
        ] {
            std::os::unix::fs::symlink(to, f.remote.join(name)).expect("link");
        }
        let path = |name: &str| f.remote.join(name).display().to_string();
        let links = ["file", "one", "broken", "t*wo [x] è"].map(path).to_vec();
        let found = crate::sftp_browser::linked_folders(&f.session, &f.vault, links).await;
        assert_eq!(found, Ok(vec![path("one"), path("t*wo [x] è")]));

        // Chosen by the user, it is copied like the folder it leads to.
        let chosen = TransferItem {
            path: path("one"),
            is_dir: true,
            size: 0,
        };
        let to = f.local.to_str().expect("text");
        let copied = transfer(
            &f.session,
            &f.vault,
            "t",
            Direction::Download,
            vec![chosen],
            to,
            false,
            |_| {},
        )
        .await;
        assert_eq!(copied.expect("download").files_done, 1);
        assert_eq!(names(&f.local.join("one")), ["inside"]);
    }

    #[tokio::test]
    async fn a_link_on_the_server_is_not_replaced() {
        let Some(f) = Fixture::new() else { return };
        fs::write(f.local.join("conf"), "new").expect("write");
        fs::write(f.remote.join("real"), "old").expect("write");
        std::os::unix::fs::symlink("real", f.remote.join("conf")).expect("link");
        let error = f
            .run(Direction::Upload, &["conf"], |_| {})
            .await
            .expect_err("link");
        assert!(error.contains("is a link"), "{error}");
        assert_eq!(names(&f.remote), ["conf", "real"]);
    }

    #[tokio::test]
    async fn a_name_with_a_line_break_stops_the_transfer_before_it_starts() {
        let Some(f) = Fixture::new() else { return };
        fs::write(f.local.join("a"), "a").expect("write");
        fs::write(f.local.join("b\n!touch pwned"), "b").expect("write");
        let result = f
            .run(Direction::Upload, &["a", "b\n!touch pwned"], |_| {})
            .await;
        assert!(result.expect_err("refused").contains("control character"));
        assert!(names(&f.remote).is_empty());
    }

    #[tokio::test]
    async fn a_selection_is_deleted_with_all_it_holds() {
        let Some(f) = Fixture::new() else { return };
        fs::create_dir_all(f.remote.join("dir/sub/deep")).expect("dirs");
        fs::write(f.remote.join("dir/sub/file"), "x").expect("write");
        fs::write(f.remote.join("a[1]"), "x").expect("write");
        fs::write(f.remote.join("a1"), "kept").expect("write");
        fs::create_dir(f.remote.join("kept")).expect("dir");
        fs::write(f.remote.join("kept/file"), "x").expect("write");
        std::os::unix::fs::symlink("../kept", f.remote.join("dir/link")).expect("link");

        fs::write(f.remote.join("a1 "), "x").expect("write");

        let items = ["dir", "a[1]", "a1 "].map(|name| item(&f.remote.join(name)));
        delete_remote(&f.session, &f.vault, &items)
            .await
            .expect("delete");
        assert_eq!(names(&f.remote), ["a1", "kept"]);
        assert_eq!(names(&f.remote.join("kept")), ["file"]);
    }
}
