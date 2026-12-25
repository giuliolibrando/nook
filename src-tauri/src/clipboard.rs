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
        // `clip.exe` preserves arbitrary Unicode cleanly when given UTF-16LE with a BOM.
        let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
        bytes.extend_from_slice(&[0xFF, 0xFE]);
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        pipe_to_command("clip", &[], &[], &bytes)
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
    let mut cmd = Command::new(program);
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
        read_from_command(
            "powershell",
            &["-NoProfile", "-Command", "Get-Clipboard -Raw"],
            &[],
        )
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
