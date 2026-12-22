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
