//! Cross-platform native OS clipboard writer.
//!
//! Avoids WebView transient user-activation failures (`navigator.clipboard.writeText`
//! rejecting after an async IPC call) and keeps secrets out of the WebView entirely.

use std::io::Write;
use std::process::{Command, Stdio};

/// Copies UTF-8 `text` to the system clipboard via the platform's native utility.
pub(crate) fn write_text(text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        pipe_to_command("pbcopy", &[], &[("LANG", "en_US.UTF-8")], text.as_bytes())
    }

    #[cfg(target_os = "windows")]
    {
        windows_text::write(text).map_err(|e| format!("Failed to write to the clipboard: {e}"))
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let mut errors = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            match pipe_to_command("wl-copy", &[], &[], text.as_bytes()) {
                Ok(()) => return Ok(()),
                Err(err) => errors.push(err),
            }
        }
        for (prog, args) in [
            ("xclip", &["-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--input"][..]),
            ("wl-copy", &[][..]),
        ] {
            match pipe_to_command(prog, args, &[], text.as_bytes()) {
                Ok(()) => return Ok(()),
                Err(err) => errors.push(err),
            }
        }
        Err(format!(
            "No clipboard helper available ({})",
            errors.join("; ")
        ))
    }
}

/// The text of the Windows clipboard, through the functions of the system itself: the programs that
/// come with it change letters outside the code page of the console.
#[cfg(windows)]
mod windows_text {
    use std::io::{Error, Result};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };

    /// `CF_UNICODETEXT`
    const UNICODE_TEXT: u32 = 13;

    /// The clipboard, open until this is dropped.
    struct Open;

    impl Open {
        fn new() -> Result<Self> {
            let mut tries = 0;
            loop {
                #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
                // SAFETY: a null window is allowed, and nothing is passed besides.
                let opened = unsafe { OpenClipboard(std::ptr::null_mut()) } != 0;
                if opened {
                    return Ok(Self);
                }
                let error = Error::last_os_error();
                tries += 1;
                // Another program has it open, usually for a moment.
                if tries == 20 {
                    return Err(error);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
            // SAFETY: this thread opened the clipboard in `new`.
            unsafe {
                CloseClipboard();
            }
        }
    }

    pub(super) fn write(text: &str) -> Result<()> {
        // Windows programs expect its own line ends, and a zero after the text.
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let _open = Open::new()?;
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: this thread has the clipboard open.
        let emptied = unsafe { EmptyClipboard() } != 0;
        if !emptied {
            return Err(Error::last_os_error());
        }
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: plain allocation; the result is checked.
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, units.len() * 2) };
        if memory.is_null() {
            return Err(Error::last_os_error());
        }
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: `memory` was allocated above and is not null.
        let place = unsafe { GlobalLock(memory) }.cast::<u16>();
        let mut given = false;
        if !place.is_null() {
            #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
            // SAFETY: `place` has room for exactly `units.len()` units, and does not overlap them.
            unsafe {
                std::ptr::copy_nonoverlapping(units.as_ptr(), place, units.len());
            }
            #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
            // SAFETY: locked above.
            unsafe {
                GlobalUnlock(memory);
            }
            #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
            // SAFETY: the clipboard is open and `memory` holds text that ends with a zero.
            let set = unsafe { SetClipboardData(UNICODE_TEXT, memory) };
            given = !set.is_null();
        }
        if given {
            // The memory belongs to the system now.
            return Ok(());
        }
        let error = Error::last_os_error();
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: the system did not take the memory, so it is still this function's.
        unsafe {
            GlobalFree(memory);
        }
        Err(error)
    }

    pub(super) fn read() -> Result<String> {
        let _open = Open::new()?;
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: only a number is passed.
        let has_text = unsafe { IsClipboardFormatAvailable(UNICODE_TEXT) } != 0;
        if !has_text {
            return Ok(String::new());
        }
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: this thread has the clipboard open.
        let memory = unsafe { GetClipboardData(UNICODE_TEXT) };
        if memory.is_null() {
            return Err(Error::last_os_error());
        }
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: `memory` is valid while the clipboard is open.
        let place = unsafe { GlobalLock(memory) }.cast::<u16>();
        if place.is_null() {
            return Err(Error::last_os_error());
        }
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: as above.
        let length = unsafe { GlobalSize(memory) } / 2;
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: the locked memory holds `length` units, and nobody writes to it meanwhile.
        let units = unsafe { std::slice::from_raw_parts(place, length) };
        let end = units.iter().position(|unit| *unit == 0).unwrap_or(length);
        let text = String::from_utf16_lossy(&units[..end]);
        #[expect(unsafe_code, reason = "the clipboard has no safe interface")]
        // SAFETY: locked above, and `units` is not used any more.
        unsafe {
            GlobalUnlock(memory);
        }
        Ok(text)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn letters_of_every_language_survive() {
            let text = "cafè àèìòù 🚀 — 日本語\r\nsecond line";
            super::write(text).expect("write");
            assert_eq!(super::read().expect("read"), text);
        }
    }
}

/// Copies the PNG picture in the file `path` to the system clipboard.
pub(crate) fn write_png(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let script = "on run argv\nset the clipboard to (read (POSIX file (item 1 of argv)) as «class PNGf»)\nend run";
        let path = path.to_string_lossy();
        pipe_to_command("osascript", &["-e", script, "--", &path], &[], &[])
    }

    #[cfg(target_os = "windows")]
    {
        // The path is not part of the script, where its quotes would mean something.
        let script = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; \
            $i = [System.Drawing.Image]::FromFile($env:NOOK_PICTURE); \
            [System.Windows.Forms.Clipboard]::SetImage($i); $i.Dispose()";
        let path = path.to_string_lossy();
        pipe_to_command(
            "powershell",
            &["-NoProfile", "-STA", "-Command", script],
            &[("NOOK_PICTURE", &path)],
            &[],
        )
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let picture =
            std::fs::read(path).map_err(|e| format!("Failed to read the screenshot: {e}"))?;
        let wayland = ("wl-copy", &["--type", "image/png"][..]);
        let x11 = (
            "xclip",
            &["-selection", "clipboard", "-t", "image/png", "-i"][..],
        );
        let helpers = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            [wayland, x11]
        } else {
            [x11, wayland]
        };
        let mut errors = Vec::new();
        for (program, args) in helpers {
            match pipe_to_command(program, args, &[], &picture) {
                Ok(()) => return Ok(()),
                Err(err) => errors.push(err),
            }
        }
        Err(format!(
            "No clipboard helper available ({})",
            errors.join("; ")
        ))
    }
}

fn pipe_to_command(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    payload: &[u8],
) -> Result<(), String> {
    let mut cmd = rustconn_core::proc::quiet(Command::new(program));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start {program}: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload)
            .map_err(|e| format!("Failed to write to {program}: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for {program}: {e}"))?;
    if !status.success() {
        return Err(format!("{program} exited with status {status}"));
    }
    Ok(())
}

/// Reads UTF-8 text from the system clipboard via the platform's native utility.
pub(crate) fn read_text() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        read_from_command("pbpaste", &[], &[("LANG", "en_US.UTF-8")])
    }

    #[cfg(target_os = "windows")]
    {
        windows_text::read().map_err(|e| format!("Failed to read the clipboard: {e}"))
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let mut errors = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            match read_from_command("wl-paste", &["--no-newline"], &[]) {
                Ok(text) => return Ok(text),
                Err(err) => errors.push(err),
            }
        }
        for (prog, args) in [
            ("xclip", &["-selection", "clipboard", "-o"][..]),
            ("xsel", &["--clipboard", "--output"][..]),
            ("wl-paste", &["--no-newline"][..]),
        ] {
            match read_from_command(prog, args, &[]) {
                Ok(text) => return Ok(text),
                Err(err) => errors.push(err),
            }
        }
        Err(format!(
            "No clipboard helper available ({})",
            errors.join("; ")
        ))
    }
}

#[cfg(not(windows))]
fn read_from_command(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("Failed to start {program}: {e}"))?;
    if !output.status.success() {
        return Err(format!("{program} exited with status {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
