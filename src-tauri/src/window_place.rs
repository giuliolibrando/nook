//! Remembers where the main window was and how big, for the next start.

use std::path::PathBuf;
use std::sync::Mutex;

use rustconn_core::fs_atomic::atomic_write;
use serde::{Deserialize, Serialize};
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::tab_windows::MAIN;

const FILE: &str = "window.json";
/// How much of the window must be on a screen, in pixels, for the user to take hold of it.
const VISIBLE: i64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    maximized: bool,
}

/// The last place of the window, kept until Nook closes.
#[derive(Default)]
pub(crate) struct WindowPlace(Mutex<Option<Place>>);

fn file() -> Option<PathBuf> {
    let config = rustconn_core::config::ConfigManager::new().ok()?;
    Some(config.config_dir().join(FILE))
}

/// Puts the window where it was, and follows it from now on.
pub(crate) fn restore(window: &WebviewWindow) {
    let saved = file()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<Place>(&bytes).ok());
    if let Some(place) = saved.filter(|place| place.width > 0 && place.height > 0) {
        put(window, place);
        remember(window, place);
    } else {
        // Its first place, to go back to if it is closed while maximized.
        follow(window);
    }
    let follower = window.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
            follow(&follower);
        }
    });
}

fn remember(window: &WebviewWindow, place: Place) {
    if let Ok(mut last) = window.state::<WindowPlace>().0.lock() {
        *last = Some(place);
    }
}

fn put(window: &WebviewWindow, place: Place) {
    let screens = window.available_monitors().unwrap_or_default();
    let on_screen = screens.iter().any(|screen| {
        let area = screen.work_area();
        reachable(place, area.position, area.size)
    });
    // The position comes first: it can bring the window to a screen with another scale.
    if on_screen {
        let _ = window.set_position(PhysicalPosition::new(place.x, place.y));
    }
    let _ = window.set_size(PhysicalSize::new(place.width, place.height));
    if place.maximized {
        let _ = window.maximize();
    }
}

/// Whether the top of a window, which moves it, can be reached on the screen at `at`.
fn reachable(place: Place, at: PhysicalPosition<i32>, size: PhysicalSize<u32>) -> bool {
    let (left, top) = (i64::from(at.x), i64::from(at.y));
    let (right, bottom) = (left + i64::from(size.width), top + i64::from(size.height));
    let (x, y) = (i64::from(place.x), i64::from(place.y));
    let shown = (x + i64::from(place.width)).min(right) - x.max(left);
    // A few pixels above the edge are the frame that Windows draws around the window.
    shown >= VISIBLE && y >= top - 16 && y + VISIBLE <= bottom
}

fn follow(window: &WebviewWindow) {
    // Minimized or on the full screen it has no place of its own.
    if window.is_minimized().unwrap_or(true) || window.is_fullscreen().unwrap_or(true) {
        return;
    }
    let state = window.state::<WindowPlace>();
    let Ok(mut last) = state.0.lock() else {
        return;
    };
    if window.is_maximized().unwrap_or(false) {
        if let Some(place) = last.as_mut() {
            place.maximized = true;
        }
        return;
    }
    let (Ok(at), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    if size.width > 0 && size.height > 0 {
        *last = Some(Place {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
            maximized: false,
        });
    }
}

/// Writes the last place of the window, once.
pub(crate) fn save(app: &tauri::AppHandle) {
    let place = app
        .state::<WindowPlace>()
        .0
        .lock()
        .ok()
        .and_then(|mut last| last.take());
    let (Some(place), Some(path)) = (place, file()) else {
        return;
    };
    let written = serde_json::to_vec(&place)
        .map_err(std::io::Error::other)
        .and_then(|bytes| atomic_write(&path, &bytes, 0o600));
    if let Err(e) = written {
        tracing::warn!("The place of the window {MAIN} is not kept: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::{PhysicalPosition, PhysicalSize, Place, reachable};

    #[test]
    fn a_window_comes_back_only_where_it_can_be_moved() {
        let place = |x, y| Place {
            x,
            y,
            width: 1280,
            height: 820,
            maximized: false,
        };
        let screen = (PhysicalPosition::new(0, 0), PhysicalSize::new(1920, 1040));
        let shown = |place| reachable(place, screen.0, screen.1);
        assert!(shown(place(0, 0)));
        // Snapped to the edge on Windows, where the frame is outside.
        assert!(shown(place(-11, -11)));
        assert!(shown(place(1700, 200)));
        // On a second screen that is gone.
        assert!(!shown(place(1920, 200)));
        assert!(!shown(place(-1300, 200)));
        // With its title under the taskbar, or above the screen.
        assert!(!shown(place(100, 1000)));
        assert!(!shown(place(100, -400)));
    }
}
