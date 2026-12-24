//! macOS application menu.
//!
//! The stock Quit item terminates the process without telling the app, so live sessions were
//! dropped without a question. Nook replaces it with an item that goes through the same
//! confirmation as the window close button.

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::FrontendReady;

const QUIT_ID: &str = "nook-quit";
/// Event asking the frontend to confirm and then call `quit_app_cmd`.
const QUIT_REQUESTED_EVENT: &str = "app:quit-requested";

/// Builds the default Tauri menu with Quit routed through the app.
pub(crate) fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next() {
        let count = app_menu.items()?.len();
        if count > 0 {
            // Quit is the last entry of the stock application submenu.
            app_menu.remove_at(count - 1)?;
        }
        let label = format!("Quit {}", app.package_info().name);
        app_menu.append(&MenuItem::with_id(
            app,
            QUIT_ID,
            label,
            true,
            Some("Cmd+Q"),
        )?)?;
    }
    Ok(menu)
}

/// Handles clicks and accelerators of the custom menu items.
pub(crate) fn handle_event(app: &AppHandle, event: &MenuEvent) {
    if event.id().as_ref() == QUIT_ID {
        request_quit(app);
    }
}

/// Asks the frontend to quit, or quits at once when no frontend can answer.
fn request_quit(app: &AppHandle) {
    let can_ask = app
        .try_state::<FrontendReady>()
        .is_some_and(|ready| ready.get())
        && app.get_webview_window("main").is_some();
    if !can_ask || app.emit(QUIT_REQUESTED_EVENT, ()).is_err() {
        app.exit(0);
    }
}
