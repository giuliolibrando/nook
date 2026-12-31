//! Remembers where the main window was and how big, for the next start.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use rustconn_core::fs_atomic::atomic_write;
use serde::{Deserialize, Serialize};
#[cfg(target_os = "linux")]
use tauri::{LogicalPosition, LogicalSize};
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::tab_windows::MAIN;

const FILE: &str = "window.json";
/// How much of the window must be on a screen, in pixels, for the user to take hold of it.
const VISIBLE: i64 = 120;
/// How long after a change it is written, for a Nook that is not closed but ends with the computer.
const WRITE_AFTER: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    maximized: bool,
}

#[derive(Default)]
struct Places {
    /// Where the window is.
    last: Option<Place>,
    /// What the file says.
    written: Option<Place>,
    /// A write is on its way.
    due: bool,
}

/// The last place of the window.
#[derive(Default)]
pub(crate) struct WindowPlace(Mutex<Places>);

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
            save_soon(&follower);
        }
    });
}

fn remember(window: &WebviewWindow, place: Place) {
    if let Ok(mut places) = window.state::<WindowPlace>().0.lock() {
        places.last = Some(place);
        places.written = Some(place);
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
    let Ok(mut places) = state.0.lock() else {
        return;
    };
    if window.is_maximized().unwrap_or(false) {
        if let Some(place) = places.last.as_mut() {
            place.maximized = true;
        }
        return;
    }
    let Some((at, size)) = measured(window) else {
        return;
    };
    if size.width > 0 && size.height > 0 {
        places.last = Some(Place {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
            maximized: false,
        });
    }
}

/// The position and the size to give back to `set_position` and `set_size`.
#[cfg(not(target_os = "linux"))]
fn measured(window: &WebviewWindow) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    Some((window.outer_position().ok()?, window.inner_size().ok()?))
}

/// The position and the size to give back to `set_position` and `set_size`. Those of Tauri count
/// the shadow and the title too, and the window would grow at every start.
#[cfg(target_os = "linux")]
fn measured(window: &WebviewWindow) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
    use gtk::prelude::GtkWindowExt;

    let scale = window.scale_factor().ok()?;
    let gtk = window.gtk_window().ok()?;
    let at = LogicalPosition::<i32>::from(gtk.position());
    let size = LogicalSize::<i32>::from(gtk.size());
    Some((at.to_physical(scale), size.to_physical(scale)))
}

/// Writes the place a little later, together with the changes that come in between.
fn save_soon(window: &WebviewWindow) {
    let state = window.state::<WindowPlace>();
    let Ok(mut places) = state.0.lock() else {
        return;
    };
    if std::mem::replace(&mut places.due, true) {
        return;
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(WRITE_AFTER).await;
        save(&app);
    });
}

/// Writes the last place of the window, if the file does not have it.
pub(crate) fn save(app: &tauri::AppHandle) {
    let state = app.state::<WindowPlace>();
    // Held while writing, so that an older place never replaces a newer one.
    let Ok(mut places) = state.0.lock() else {
        return;
    };
    places.due = false;
    if places.last == places.written {
        return;
    }
    let (Some(place), Some(path)) = (places.last, file()) else {
        return;
    };
    places.written = Some(place);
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
