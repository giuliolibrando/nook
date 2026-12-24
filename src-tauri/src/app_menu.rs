//! macOS application menu.
//!
//! The stock Quit item terminates the process without telling the app, so live sessions were
//! dropped without a question. Nook replaces it with an item that goes through the same
//! confirmation as the window close button. The File menu holds the actions of the app, because the
//! stock one only closes the window.

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::FrontendReady;
use crate::settings_ext::{KeybindingGroupDto, list_keybindings};

const QUIT_ID: &str = "nook-quit";
/// Event asking the frontend to confirm and then call `quit_app_cmd`.
const QUIT_REQUESTED_EVENT: &str = "app:quit-requested";

/// Event carrying a [`FILE_ITEMS`] action to the frontend.
const MENU_ACTION_EVENT: &str = "app:menu-action";
/// Action, label and keybinding of the File menu; an empty action is a separator.
const FILE_ITEMS: &[(&str, &str, &str)] = &[
    ("new-connection", "New Connection…", "win.new-connection"),
    ("quick-connect", "Quick Connect…", "win.quick-connect"),
    ("new-shell", "New Local Shell", "win.local-shell"),
    ("", "", ""),
    ("import", "Import Connections…", "win.import"),
    ("", "", ""),
    ("close-tab", "Close Tab", "win.close-tab"),
];

/// Builds the default Tauri menu with Quit routed through the app.
pub(crate) fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::default(app)?;
    let keybindings = list_keybindings().unwrap_or_default();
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
        for (action, label, keybinding) in FILE_ITEMS {
            if action.is_empty() {
                submenu.append(&PredefinedMenuItem::separator(app)?)?;
            } else {
                let shortcut = shortcut_of(&keybindings, keybinding);
                submenu.append(&MenuItem::with_id(app, *action, label, true, shortcut)?)?;
            }
        }
    }
    Ok(menu)
}

/// Shows the shortcuts the user has just changed.
pub(crate) fn update_shortcuts(app: &AppHandle, keybindings: &[KeybindingGroupDto]) {
    let Some(items) = app.menu().and_then(|menu| menu.items().ok()) else {
        return;
    };
    for submenu in items.iter().filter_map(MenuItemKind::as_submenu) {
        for (action, _, keybinding) in FILE_ITEMS {
            if let Some(MenuItemKind::MenuItem(item)) = submenu.get(*action)
                && let Err(err) = item.set_accelerator(shortcut_of(keybindings, keybinding))
            {
                tracing::warn!(%err, action, "The menu keeps showing the previous shortcut");
            }
        }
    }
}

/// The current shortcut of an action, as the menu wants it.
fn shortcut_of(keybindings: &[KeybindingGroupDto], action: &str) -> Option<String> {
    keybindings
        .iter()
        .flat_map(|group| &group.items)
        .find(|item| item.action == action)
        .and_then(|item| menu_accelerator(&item.current_accel))
}

/// Turns the first of the stored accelerators (`<Control><Shift>q|…`) into `Cmd+Shift+q`.
fn menu_accelerator(stored: &str) -> Option<String> {
    let first = stored.split('|').next()?;
    let mut parts = Vec::new();
    let mut key = first;
    while let Some((modifier, rest)) = key.strip_prefix('<').and_then(|k| k.split_once('>')) {
        parts.push(match modifier.to_ascii_lowercase().as_str() {
            "shift" => "Shift",
            "alt" => "Alt",
            // The app takes Ctrl and Cmd alike.
            _ => "Cmd",
        });
        key = rest;
    }
    if key.is_empty() {
        return None;
    }
    parts.push(key);
    Some(parts.join("+"))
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

#[cfg(test)]
mod tests {
    use super::menu_accelerator;

    #[test]
    fn stored_accelerators_become_menu_shortcuts() {
        let menu = |stored| menu_accelerator(stored);
        assert_eq!(menu("<Control>n").as_deref(), Some("Cmd+n"));
        assert_eq!(
            menu("<Control><Shift>q|<Control><Alt>q").as_deref(),
            Some("Cmd+Shift+q")
        );
        assert_eq!(menu("F9").as_deref(), Some("F9"));
        assert_eq!(menu(""), None);
    }
}
