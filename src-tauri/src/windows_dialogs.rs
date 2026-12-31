//! The file dialogs of Windows, over the window of Nook and as sharp as it is.

#![expect(unsafe_code, reason = "the dialogs of Windows have no safe interface")]
#![expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "every call to a COM library is one"
)]

use webview2_com::take_pwstr;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog,
    FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH,
};
use windows_core::{HSTRING, PCWSTR};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// What a dialog asks for.
pub(crate) enum Dialog {
    /// A file, with one of these extensions unless the user wants to see them all.
    Open(Vec<String>),
    Folder,
    /// Where to write a file that is called so unless the user changes it.
    Save(String),
}

/// Opens a dialog and waits for the path chosen in it; `None` when the user cancels.
pub(crate) fn choose(title: &str, dialog: Dialog) -> Result<Option<String>, String> {
    let title = title.to_string();
    // COM is started per thread, so this one is for the dialog alone.
    std::thread::spawn(move || {
        // SAFETY: nothing is passed besides how this new thread uses COM.
        let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let chosen = started.ok().and_then(|()| show(&title, &dialog));
        if started.is_ok() {
            // SAFETY: COM was started above, and `show` keeps none of its objects.
            unsafe { CoUninitialize() };
        }
        chosen
    })
    .join()
    .map_err(|_| "No file dialog could be opened".to_string())?
    .map_err(|e| format!("Failed to open Windows file dialog: {e}"))
}

/// The window of Nook that the user is working in.
fn owner() -> Option<HWND> {
    let mut process = 0;
    // SAFETY: Windows checks the window, and `process` outlives the call.
    let window = unsafe {
        let window = GetForegroundWindow();
        GetWindowThreadProcessId(window, &raw mut process);
        window
    };
    (process == std::process::id()).then_some(HWND(window))
}

fn show(title: &str, dialog: &Dialog) -> windows_core::Result<Option<String>> {
    let class = match dialog {
        Dialog::Open(_) | Dialog::Folder => &FileOpenDialog,
        Dialog::Save(_) => &FileSaveDialog,
    };
    let options = match dialog {
        Dialog::Open(_) => FOS_FILEMUSTEXIST,
        Dialog::Folder => FOS_PICKFOLDERS,
        Dialog::Save(_) => FOS_OVERWRITEPROMPT,
    };
    let filters = filters(dialog);
    let specs: Vec<COMDLG_FILTERSPEC> = filters
        .iter()
        .map(|filter| COMDLG_FILTERSPEC {
            pszName: PCWSTR(filter.as_ptr()),
            pszSpec: PCWSTR(filter.as_ptr()),
        })
        .collect();

    // SAFETY: this thread has started COM, and `specs` points into `filters`: both live until the
    // dialog is closed.
    unsafe {
        let window: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        window.SetTitle(&HSTRING::from(title))?;
        window.SetOptions(window.GetOptions()? | options | FOS_FORCEFILESYSTEM)?;
        if !specs.is_empty() {
            window.SetFileTypes(&specs)?;
        }
        if let Dialog::Save(name) = dialog {
            window.SetFileName(&HSTRING::from(name))?;
            if let Some((_, extension)) = name.rsplit_once('.') {
                window.SetDefaultExtension(&HSTRING::from(extension))?;
            }
        }
        match window.Show(owner()) {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(e) => Err(e),
            Ok(()) => {
                let path = window.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                Ok(Some(take_pwstr(path)))
            }
        }
    }
}

/// The kinds of file to choose from in the dialog, as patterns.
fn filters(dialog: &Dialog) -> Vec<HSTRING> {
    let known = match dialog {
        Dialog::Folder => return Vec::new(),
        Dialog::Open(extensions) => extensions
            .iter()
            .map(|extension| extension.trim_start_matches('.'))
            // Some are a whole name, such as `config`.
            .flat_map(|extension| [format!("*.{extension}"), extension.to_string()])
            .collect::<Vec<_>>()
            .join(";"),
        Dialog::Save(name) => name
            .rsplit_once('.')
            .map(|(_, extension)| format!("*.{extension}"))
            .unwrap_or_default(),
    };
    [known.as_str(), "*.*"]
        .into_iter()
        .filter(|patterns| !patterns.is_empty())
        .map(HSTRING::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Dialog, filters};

    #[test]
    fn a_dialog_offers_the_known_files_and_all_of_them() {
        let open = Dialog::Open(vec!["rdp".into(), "config".into()]);
        assert_eq!(
            filters(&open),
            ["*.rdp;rdp;*.config;config", "*.*"].map(windows_core::HSTRING::from)
        );
        let save = filters(&Dialog::Save("a.b.csv".into()));
        assert_eq!(save, ["*.csv", "*.*"].map(windows_core::HSTRING::from));
        assert!(filters(&Dialog::Folder).is_empty());
    }
}
