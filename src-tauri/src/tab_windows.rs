//! Tabs that the user has moved to a window of their own.
//!
//! Such a window loads the same page as the main one, which finds here the tab to show. The
//! sessions belong to the backend, so a terminal goes on running while it is moved.

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use uuid::Uuid;

pub(crate) const MAIN: &str = "main";
/// What the labels of these windows start with; the page and the capabilities know it too.
const PREFIX: &str = "tab-";
/// Tells the main window that one of them is gone.
const CLOSED_EVENT: &str = "tab-window:closed";

/// The tabs handed over to the windows, by label, as the page wrote them.
#[derive(Default)]
pub(crate) struct TabWindows(Mutex<HashMap<String, String>>);

impl TabWindows {
    fn put(&self, label: &str, tab: String) {
        if let Ok(mut tabs) = self.0.lock() {
            tabs.insert(label.to_string(), tab);
        }
    }

    fn take(&self, label: &str) -> Option<String> {
        self.0.lock().ok()?.remove(label)
    }
}

/// Opens a window that shows `tab`, and returns its label.
pub(crate) fn open(app: &AppHandle, title: String, tab: String) -> Result<String, String> {
    let failed = |e: tauri::Error| format!("Could not open a new window: {e}");
    let main = app.config().app.windows.first();
    let mut config = main.cloned().unwrap_or_default();
    config.label = format!("{PREFIX}{}", Uuid::new_v4());
    config.title = title;
    config.width = 1000.0;
    config.height = 680.0;
    config.min_width = Some(480.0);
    config.min_height = Some(320.0);
    // Over the main window it would hide where the tab comes from.
    config.center = false;

    let label = config.label.clone();
    app.state::<TabWindows>().put(&label, tab);
    let built =
        WebviewWindowBuilder::from_config(app, &config).and_then(WebviewWindowBuilder::build);
    let window = built.map_err(|e| {
        app.state::<TabWindows>().take(&label);
        failed(e)
    })?;
    let (handle, gone) = (app.clone(), label.clone());
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            handle.state::<TabWindows>().take(&gone);
            let _ = handle.emit_to(MAIN, CLOSED_EVENT, &gone);
        }
    });
    Ok(label)
}

/// The tab that `window` was opened for. Only the first time: a page that loads again must not
/// bring back what has been closed since.
pub(crate) fn take(window: &WebviewWindow) -> Option<String> {
    window.state::<TabWindows>().take(window.label())
}

/// Brings a window to the front.
pub(crate) fn focus(app: &AppHandle, label: &str) -> Result<(), String> {
    let window = app
        .get_webview_window(label)
        .ok_or("This window is closed")?;
    let _ = window.unminimize();
    window
        .set_focus()
        .map_err(|e| format!("Could not show the window: {e}"))
}

/// The label of the focused window, when it is one of these.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "only macOS has a menu shared by all windows")
)]
pub(crate) fn focused(app: &AppHandle) -> Option<String> {
    app.webview_windows()
        .into_iter()
        .find(|(label, window)| label.starts_with(PREFIX) && window.is_focused().unwrap_or(false))
        .map(|(label, _)| label)
}
