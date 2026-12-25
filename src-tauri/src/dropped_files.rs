//! Files dragged into the window from the system's file manager.
//!
//! The page gets their contents but not their paths, so it copies them to a private folder here
//! and uploads them from there.

use std::borrow::Cow;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use percent_encoding::percent_decode_str;
use tauri::ipc::{InvokeBody, Request};
use uuid::Uuid;

use crate::sftp_browser::new_preview_dir;

const NOT_OURS: &str = "These files were not dropped here";

/// Makes the folder for the files of one drop.
pub(crate) fn begin() -> Result<String, String> {
    new_preview_dir().map(|dir| dir.display().to_string())
}

/// Checks that `folder` is one that [`begin`] made.
pub(crate) fn own_folder(folder: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(folder);
    let prefix = format!("nook-sftp-open-{}-", std::process::id());
    let name = path.file_name().and_then(|n| n.to_str());
    let id = name.and_then(|n| n.strip_prefix(&prefix));
    let is_ours = path.parent() == Some(std::env::temp_dir().as_path())
        && id.is_some_and(|id| Uuid::parse_str(id).is_ok());
    is_ours.then_some(path).ok_or_else(|| NOT_OURS.to_string())
}

/// `relative` inside `folder`, which it cannot leave.
fn inside(folder: &Path, relative: &str) -> Result<PathBuf, String> {
    let relative = Path::new(relative);
    let stays = relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    if !stays || relative.as_os_str().is_empty() {
        return Err(NOT_OURS.to_string());
    }
    Ok(folder.join(relative))
}

/// Adds `bytes` to the end of a dropped file, or makes a folder without them.
fn add(folder: &str, relative: &str, bytes: Option<&[u8]>) -> Result<(), String> {
    let path = inside(&own_folder(folder)?, relative)?;
    let failed = |e: std::io::Error| format!("Could not read the dropped files: {e}");
    let Some(bytes) = bytes else {
        return std::fs::create_dir_all(path).map_err(failed);
    };
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(failed)
}

/// Adds the next part of a dropped file: its bytes are the body, its place is in the headers.
pub(crate) fn add_part(request: &Request<'_>) -> Result<(), String> {
    let header = |name: &str| {
        let value = request.headers().get(name).and_then(|v| v.to_str().ok());
        let decoded = value.and_then(|v| percent_decode_str(v).decode_utf8().ok());
        decoded.map(Cow::into_owned).ok_or(NOT_OURS)
    };
    let (folder, path) = (header("nook-folder")?, header("nook-path")?);
    match request.body() {
        InvokeBody::Raw(bytes) => add(&folder, &path, Some(bytes)),
        // Where the webview cannot send bytes they come as a list of numbers.
        InvokeBody::Json(value) => {
            let bytes: Vec<u8> = serde_json::from_value(value.clone()).map_err(|_| NOT_OURS)?;
            add(&folder, &path, Some(&bytes))
        }
    }
}

pub(crate) fn add_folder(folder: &str, path: &str) -> Result<(), String> {
    add(folder, path, None)
}

/// Forgets the files of a drop.
pub(crate) fn end(folder: &str) -> Result<(), String> {
    std::fs::remove_dir_all(own_folder(folder)?)
        .map_err(|e| format!("Could not remove the temporary copy: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_dropped_files_in_their_folder() {
        let folder = begin().expect("folder");
        add_folder(&folder, "site/img").expect("folder in it");
        add(&folder, "site/img/a.bin", Some(b"one")).expect("first part");
        add(&folder, "site/img/a.bin", Some(b" two")).expect("second part");
        let file = Path::new(&folder).join("site/img/a.bin");
        assert_eq!(std::fs::read(file).expect("file"), b"one two");

        for outside in ["../x", "/etc/x", "site/../../x", ""] {
            assert!(add(&folder, outside, Some(b"x")).is_err(), "{outside}");
        }
        end(&folder).expect("end");
        assert!(!Path::new(&folder).exists());
    }

    #[test]
    fn leaves_other_folders_alone() {
        let other = std::env::temp_dir().join(format!("other-{}", Uuid::new_v4()));
        std::fs::create_dir(&other).expect("folder");
        let text = other.display().to_string();
        assert!(end(&text).is_err());
        assert!(add(&text, "x", Some(b"x")).is_err());
        assert!(other.exists());
        std::fs::remove_dir(&other).expect("remove");
    }
}
