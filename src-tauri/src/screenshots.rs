//! Screenshots of terminals: saving them, and copying or deleting one that was just taken.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rustconn_core::config::ConfigManager;
use tauri::State;

use crate::{clipboard, expand_home};

/// The files saved since Nook started. Only these can be copied or deleted.
#[derive(Default)]
pub(crate) struct Screenshots(Mutex<HashSet<String>>);

impl Screenshots {
    fn lock(&self) -> MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check(&self, path: &str) -> Result<(), String> {
        if self.lock().contains(path) {
            return Ok(());
        }
        Err(format!("Not a screenshot of this session: {path}"))
    }

    fn delete(&self, path: &str) -> Result<(), String> {
        self.check(path)?;
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("Failed to delete the screenshot: {e}"));
            }
            _ => {}
        }
        self.lock().remove(path);
        Ok(())
    }
}

/// Saves a base64-encoded PNG terminal screenshot into the configured screenshot
/// directory (or the user's Desktop / Pictures / Home by default) and returns the saved path.
#[tauri::command]
pub(crate) fn save_terminal_screenshot_cmd(
    taken: State<'_, Screenshots>,
    filename: String,
    png_base64: String,
) -> Result<String, String> {
    let raw = png_base64
        .trim()
        .strip_prefix("data:image/png;base64,")
        .unwrap_or_else(|| png_base64.trim());
    let bytes = data_encoding::BASE64
        .decode(raw.as_bytes())
        .map_err(|e| format!("Invalid PNG payload: {e}"))?;

    let safe_stem: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_name = if safe_stem.is_empty() {
        "nook-screenshot.png".to_string()
    } else if std::path::Path::new(&safe_stem)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        safe_stem
    } else {
        format!("{safe_stem}.png")
    };

    let configured_dir = ConfigManager::new()
        .ok()
        .and_then(|cm| cm.load_settings().ok())
        .and_then(|s| s.ui.screenshot_directory)
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty());

    let target_dir = if let Some(raw_dir) = configured_dir {
        let expanded = expand_home(&raw_dir);
        std::fs::create_dir_all(&expanded)
            .map_err(|e| format!("Failed to create screenshot directory: {e}"))?;
        expanded
    } else {
        dirs::desktop_dir()
            .or_else(dirs::picture_dir)
            .or_else(dirs::home_dir)
            .ok_or_else(|| "Could not locate Desktop or Home directory".to_string())?
    };

    let target_path = target_dir.join(&safe_name);
    std::fs::write(&target_path, bytes).map_err(|e| format!("Failed to save screenshot: {e}"))?;
    let path = target_path.display().to_string();
    taken.lock().insert(path.clone());
    Ok(path)
}

/// Puts the picture on the clipboard.
#[tauri::command]
pub(crate) async fn copy_screenshot_cmd(
    taken: State<'_, Screenshots>,
    path: String,
) -> Result<(), String> {
    taken.check(&path)?;
    tokio::task::spawn_blocking(move || clipboard::write_png(std::path::Path::new(&path)))
        .await
        .map_err(|e| format!("Failed to copy the screenshot: {e}"))?
}

#[tauri::command]
pub(crate) fn delete_screenshot_cmd(
    taken: State<'_, Screenshots>,
    path: String,
) -> Result<(), String> {
    taken.delete(&path)
}

#[cfg(test)]
mod tests {
    use super::Screenshots;

    #[test]
    fn only_a_screenshot_can_be_deleted() {
        let file = std::env::temp_dir().join(format!("nook-shot-{}.png", uuid::Uuid::new_v4()));
        std::fs::write(&file, "png").expect("write");
        let path = file.display().to_string();
        let taken = Screenshots::default();
        assert!(taken.delete(&path).is_err());
        assert!(file.exists());

        taken.lock().insert(path.clone());
        taken.delete(&path).expect("delete");
        assert!(!file.exists());
        assert!(taken.delete(&path).is_err());
    }
}
