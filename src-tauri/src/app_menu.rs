//! macOS application menu.
//!
//! The stock Quit item terminates the process without telling the app, so live sessions were
//! dropped without a question. Nook replaces it with an item that goes through the same
//! confirmation as the window close button. The File menu holds the actions of the app, because the
//! stock one only closes the window.

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::FrontendReady;

const QUIT_ID: &str = "nook-quit";
/// Event asking the frontend to confirm and then call `quit_app_cmd`.
const QUIT_REQUESTED_EVENT: &str = "app:quit-requested";

/// Event carrying a [`FILE_ITEMS`] action to the frontend.
const MENU_ACTION_EVENT: &str = "app:menu-action";
/// Action, label and shortcut of the File menu; an empty action is a separator.
const FILE_ITEMS: &[(&str, &str, Option<&str>)] = &[
    ("new-connection", "New Connection…", Some("Cmd+N")),
    ("quick-connect", "Quick Connect…", Some("Cmd+Shift+Q")),
    ("new-shell", "New Local Shell", Some("Cmd+Shift+T")),
    ("", "", None),
    ("import", "Import Connections…", None),
    ("", "", None),
    ("close-tab", "Close Tab", Some("Cmd+W")),
];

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
    for item in menu.items()? {
        let MenuItemKind::Submenu(submenu) = item else {
            continue;
        };
        if submenu.text()? != "File" {
            continue;
        }
        for _ in submenu.items()? {
            submenu.remove_at(0)?;
        }
        for (action, label, shortcut) in FILE_ITEMS {
            if action.is_empty() {
                submenu.append(&PredefinedMenuItem::separator(app)?)?;
            } else {
                submenu.append(&MenuItem::with_id(app, *action, label, true, *shortcut)?)?;
            }
        }
    }
    Ok(menu)
}

/// Handles clicks and accelerators of the custom menu items.
pub(crate) fn handle_event(app: &AppHandle, event: &MenuEvent) {
    if event.id().as_ref() == QUIT_ID {
        request_quit(app);
    } else if let Some((action, ..)) = FILE_ITEMS.iter().find(|(id, ..)| event.id() == id) {
        let _ = app.emit(MENU_ACTION_EVENT, action);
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
