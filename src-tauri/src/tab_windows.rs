//! Tabs that the user has moved to a window of their own.
//!
//! Such a window loads the same page as the main one, which finds here the tab to show. The
//! sessions belong to the backend, so a terminal goes on running while it is moved.

use std::collections::HashMap;
use std::sync::Mutex;

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};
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
    fit(&window);
    let (handle, gone) = (app.clone(), label.clone());
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            handle.state::<TabWindows>().take(&gone);
            let _ = handle.emit_to(MAIN, CLOSED_EVENT, &gone);
        }
    });
    Ok(label)
}

/// Makes a new window smaller where it would go under the taskbar. On Linux the desktop does it.
pub(crate) fn fit(window: &WebviewWindow) {
    if cfg!(target_os = "linux") {
        return;
    }
    let (Ok(Some(monitor)), Ok(outer), Ok(inner)) = (
        window.current_monitor(),
        window.outer_size(),
        window.inner_size(),
    ) else {
        return;
    };
    let area = monitor.work_area();
    let Some(size) = fitting(inner, outer, area.size) else {
        return;
    };
    let frame = (outer.width - inner.width, outer.height - inner.height);
    let left = |free: u32, used: u32| i32::try_from(free.saturating_sub(used) / 2).unwrap_or(0);
    let position = PhysicalPosition::new(
        area.position.x + left(area.size.width, size.width + frame.0),
        area.position.y + left(area.size.height, size.height + frame.1),
    );
    let done = window
        .set_size(size)
        .and_then(|()| window.set_position(position));
    if let Err(e) = done {
        tracing::warn!("The window keeps its size: {e}");
    }
}

/// The size inside the frame with which a window fits in `area`, unless it does already.
fn fitting(
    inner: PhysicalSize<u32>,
    outer: PhysicalSize<u32>,
    area: PhysicalSize<u32>,
) -> Option<PhysicalSize<u32>> {
    let over = (
        outer.width.saturating_sub(area.width),
        outer.height.saturating_sub(area.height),
    );
    (over != (0, 0)).then(|| {
        PhysicalSize::new(
            inner.width.saturating_sub(over.0),
            inner.height.saturating_sub(over.1),
        )
    })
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

#[cfg(test)]
mod tests {
    use super::{PhysicalSize, fitting};

    #[test]
    fn a_window_loses_only_what_does_not_fit() {
        let size = PhysicalSize::new;
        // 1280x820 at 200%, over a screen with 1574 points left by the taskbar.
        let fits = fitting(size(2560, 1640), size(2586, 1711), size(2660, 1574));
        assert_eq!(fits, Some(size(2560, 1503)));
        assert_eq!(
            fitting(size(800, 600), size(810, 640), size(810, 640)),
            None
        );
    }
}
