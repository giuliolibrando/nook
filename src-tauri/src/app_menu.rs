//! macOS application menu.
//!
//! The stock Quit item terminates the process without telling the app, so live sessions were
//! dropped without a question. Nook replaces it with an item that goes through the same
//! confirmation as the window close button. The File menu holds the actions of the app, because the
//! stock one only closes the window.

use std::collections::HashMap;
use std::sync::OnceLock;

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::settings_ext::{KeybindingGroupDto, list_keybindings};
use crate::{FrontendReady, tab_windows};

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
    ("export", "Export Connections…", "win.export"),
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

/// Stands for the name of the app in the texts of the menu.
const NAME_MARK: &str = "{name}";

/// The English texts of [`all_items`], as they were before the first translation.
static ENGLISH_TEXTS: OnceLock<Vec<String>> = OnceLock::new();

/// Shows the menu in the language of the interface. `texts` goes from the English text, with
/// `{name}` for the name of the app, to the translated one; an item that it lacks stays in English.
pub(crate) fn translate(app: &AppHandle, texts: &HashMap<String, String>) -> tauri::Result<()> {
    let Some(menu) = app.menu() else {
        return Ok(());
    };
    let name = &app.package_info().name;
    let items = all_items(menu.items()?)?;
    let english = if let Some(english) = ENGLISH_TEXTS.get() {
        english
    } else {
        let current = items
            .iter()
            .map(text_of)
            .collect::<tauri::Result<Vec<_>>>()?;
        ENGLISH_TEXTS.get_or_init(|| current)
    };
    for (item, source) in items.iter().zip(english) {
        let key = source.replace('&', "").replace(name.as_str(), NAME_MARK);
        // A separator has no text.
        if key.is_empty() {
            continue;
        }
        let text = texts.get(&key).unwrap_or(&key).replace(NAME_MARK, name);
        match item {
            MenuItemKind::MenuItem(i) => i.set_text(text)?,
            MenuItemKind::Submenu(i) => i.set_text(text)?,
            MenuItemKind::Predefined(i) => i.set_text(text)?,
            _ => {}
        }
    }
    Ok(())
}

fn all_items(items: Vec<MenuItemKind<Wry>>) -> tauri::Result<Vec<MenuItemKind<Wry>>> {
    let mut all = Vec::new();
    for item in items {
        let inner = match &item {
            MenuItemKind::Submenu(submenu) => all_items(submenu.items()?)?,
            _ => Vec::new(),
        };
        all.push(item);
        all.extend(inner);
    }
    Ok(all)
}

fn text_of(item: &MenuItemKind<Wry>) -> tauri::Result<String> {
    match item {
        MenuItemKind::MenuItem(i) => i.text(),
        MenuItemKind::Submenu(i) => i.text(),
        MenuItemKind::Predefined(i) => i.text(),
        _ => Ok(String::new()),
    }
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
        if app.state::<crate::app_lock::AppLockState>().is_locked() {
            return;
        }
        if *action == "close-tab" && crate::server_browser::close_focused(app) {
            return;
        }
        // A window with moved tabs can close them; the rest is for the main one.
        let tab_window = tab_windows::focused(app);
        let target = match &tab_window {
            Some(label) if *action == "close-tab" => label,
            _ => tab_windows::MAIN,
        };
        if tab_window.is_some() && target == tab_windows::MAIN {
            let _ = tab_windows::focus(app, target);
        }
        let _ = app.emit_to(target, MENU_ACTION_EVENT, action);
    }
}

/// Asks the frontend to quit, or quits at once when no frontend can answer.
fn request_quit(app: &AppHandle) {
    let can_ask = app
        .try_state::<FrontendReady>()
        .is_some_and(|ready| ready.get())
        && tab_windows::focus(app, tab_windows::MAIN).is_ok();
    if !can_ask
        || app
            .emit_to(tab_windows::MAIN, QUIT_REQUESTED_EVENT, ())
            .is_err()
    {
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
