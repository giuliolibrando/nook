//! The clipboard and the file dialogs of GTK, which Nook is linked with on Linux anyway: they
//! need no other program, on X11 as on Wayland, and in a sandbox they go through its portal.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{FileChooserAction, FileChooserNative, FileFilter, ResponseType, gdk, glib};
use zeroize::Zeroizing;

/// How long another program may take to hand over what it has on the clipboard.
const CLIPBOARD_WAIT: Duration = Duration::from_secs(10);

/// Runs `start` on the main thread, the only one that may use GTK, and waits for what it sends.
/// Never to be called from the main thread itself, which would wait for its own answer.
fn on_main_thread<T: Send + 'static>(
    wait: Option<Duration>,
    start: impl FnOnce(Sender<T>) + Send + 'static,
) -> Option<T> {
    let (sender, answer) = channel();
    glib::timeout_add_once(Duration::ZERO, move || start(sender));
    match wait {
        Some(wait) => answer.recv_timeout(wait).ok(),
        None => answer.recv().ok(),
    }
}

fn clipboard() -> gtk::Clipboard {
    gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD)
}

pub(crate) fn write_text(text: &str) -> Result<(), String> {
    // It may be a password.
    let text = Zeroizing::new(text.to_string());
    on_main_thread(Some(CLIPBOARD_WAIT), move |done| {
        clipboard().set_text(&text);
        let _ = done.send(());
    })
    .ok_or_else(|| "The clipboard does not answer".to_string())
}

/// The text of the clipboard, empty when it has none.
pub(crate) fn read_text() -> Result<String, String> {
    on_main_thread(Some(CLIPBOARD_WAIT), |done| {
        clipboard().request_text(move |_, text| {
            let _ = done.send(text.unwrap_or_default().to_string());
        });
    })
    .ok_or_else(|| "The clipboard does not answer".to_string())
}

pub(crate) fn write_png(path: &Path) -> Result<(), String> {
    let path = path.to_path_buf();
    on_main_thread(Some(CLIPBOARD_WAIT), move |done| {
        let picture = gdk::gdk_pixbuf::Pixbuf::from_file(&path);
        let _ = done.send(
            picture
                .map(|picture| clipboard().set_image(&picture))
                .map_err(|e| format!("Failed to read the screenshot: {e}")),
        );
    })
    .unwrap_or_else(|| Err("The clipboard does not answer".to_string()))
}

/// What a file dialog is for.
pub(crate) enum Dialog {
    /// To open a file with one of these extensions, or any when there are none.
    Open(Vec<String>),
    Folder,
    /// To save a file, with this name unless the user writes another.
    Save(String),
}

/// Shows a file dialog over the window in use. `None` when the user cancelled.
pub(crate) fn choose(title: &str, dialog: Dialog) -> Result<Option<PathBuf>, String> {
    let title = title.to_string();
    on_main_thread(None, move |done| {
        let action = match dialog {
            Dialog::Open(_) => FileChooserAction::Open,
            Dialog::Folder => FileChooserAction::SelectFolder,
            Dialog::Save(_) => FileChooserAction::Save,
        };
        let parent = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::Window>().ok())
            .find(gtk::Window::is_active);
        // Without labels GTK writes its own, in the language of the system.
        let chooser = FileChooserNative::new(Some(&title), parent.as_ref(), action, None, None);
        chooser.set_modal(true);
        match &dialog {
            Dialog::Open(extensions) => add_filters(&chooser, extensions),
            Dialog::Folder => {}
            Dialog::Save(name) => {
                chooser.set_do_overwrite_confirmation(true);
                chooser.set_current_name(name);
            }
        }
        // GTK does not keep the dialog alive: this reference does, until there is an answer.
        let keep = std::cell::Cell::new(Some(chooser.clone()));
        chooser.connect_response(move |chooser, response| {
            let chosen = (response == ResponseType::Accept)
                .then(|| chooser.filename())
                .flatten();
            let _ = done.send(chosen);
            drop(keep.take());
        });
        chooser.show();
    })
    .ok_or_else(|| "No file dialog could be opened".to_string())
}

fn add_filters(chooser: &FileChooserNative, extensions: &[String]) {
    if extensions.is_empty() {
        return;
    }
    let known = FileFilter::new();
    known.set_name(Some(&patterns(extensions, false).join(", ")));
    // Some are a whole name, such as `config`.
    for pattern in patterns(extensions, true).iter().chain(extensions) {
        known.add_pattern(pattern);
    }
    chooser.add_filter(known);
    let any = FileFilter::new();
    any.set_name(Some("*"));
    any.add_pattern("*");
    chooser.add_filter(any);
}

/// The patterns of file names with these extensions, also in capitals when `both_cases`.
fn patterns(extensions: &[String], both_cases: bool) -> Vec<String> {
    extensions
        .iter()
        .flat_map(|extension| {
            let extension = extension.trim_start_matches('.');
            let lower = format!("*.{}", extension.to_lowercase());
            let upper = both_cases.then(|| format!("*.{}", extension.to_uppercase()));
            std::iter::once(lower).chain(upper)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gtk::prelude::*;

    use super::{Dialog, choose, patterns, read_text, write_png, write_text};

    /// Runs `work` away from the thread of GTK, as the application does, and answers what it asks.
    fn serve<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, each: impl Fn()) -> T {
        let work = std::thread::spawn(work);
        let started = Instant::now();
        while !work.is_finished() {
            assert!(started.elapsed() < Duration::from_secs(30), "no answer");
            gtk::main_iteration_do(false);
            each();
            std::thread::sleep(Duration::from_millis(1));
        }
        work.join().expect("work")
    }

    #[test]
    fn the_clipboard_and_the_dialogs_answer() {
        // GTK takes the first thread that starts it, and needs a display.
        if gtk::init().is_err() {
            return;
        }
        let text = "cafè 🚀 日本語\nsecond line";
        let read = serve(move || write_text(text).and_then(|()| read_text()), || {});
        assert_eq!(read.as_deref(), Ok(text));

        let picture = std::env::temp_dir().join(format!("nook-{}.png", uuid::Uuid::new_v4()));
        std::fs::write(&picture, include_bytes!("../icons/32x32.png")).expect("picture");
        let path = picture.clone();
        assert_eq!(serve(move || write_png(&path), || {}), Ok(()));
        assert!(super::clipboard().wait_is_image_available());
        // Without text on it there is nothing to paste, which is no error.
        assert_eq!(serve(read_text, || {}), Ok(String::new()));
        std::fs::remove_file(&picture).expect("remove");
        assert!(serve(move || write_png(&picture), || {}).is_err());

        let cancel = || {
            for window in gtk::Window::list_toplevels() {
                if let Ok(dialog) = window.downcast::<gtk::FileChooserDialog>() {
                    dialog.response(gtk::ResponseType::Cancel);
                }
            }
        };
        for dialog in [
            Dialog::Open(vec!["rdp".to_string()]),
            Dialog::Folder,
            Dialog::Save("a.csv".to_string()),
        ] {
            assert_eq!(serve(move || choose("Title", dialog), cancel), Ok(None));
        }
    }

    #[test]
    fn a_filter_takes_an_extension_in_capitals_too() {
        let extensions = ["rdp".to_string(), ".xml".to_string()];
        assert_eq!(patterns(&extensions, false), ["*.rdp", "*.xml"]);
        assert_eq!(
            patterns(&extensions, true),
            ["*.rdp", "*.RDP", "*.xml", "*.XML"]
        );
    }
}
