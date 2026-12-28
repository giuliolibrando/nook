//! The jobs the program does itself for `ssh` on Windows.
//!
//! Elsewhere the askpass helpers are `sh` scripts and a jump host with its own password starts
//! through `env`. Windows has neither, and a `.cmd` file is no substitute: `cmd` reads the prompt,
//! which the server writes, as commands. OpenSSH for Windows starts a program directly, without a
//! shell, so it starts this one again:
//!
//! * as `SSH_ASKPASS`, with the prompt as the only argument and [`ASKPASS_KIND_ENV`] in the
//!   environment, which names the question it may answer;
//! * as `ProxyCommand`, with [`PROXY_ARG`], the command for the other systems in base64, and the
//!   host and port to reach.
//!
//! [`run`] is the first thing the program calls.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use data_encoding::BASE64URL_NOPAD;

use crate::ssh_askpass::TARGET_PASSWORD_ENV;
use crate::ssh_tunnel::TUNNEL_ASKPASS_ENV_VAR;

/// Names what this program answers when `ssh` starts it as `SSH_ASKPASS`: the variable of a
/// password file, or one of the kinds below.
pub const ASKPASS_KIND_ENV: &str = "_RC_ASKPASS";
/// Any prompt, from the tunnel's file.
pub(crate) const KIND_TUNNEL: &str = "tunnel";
/// Any prompt, from the tunnel's file and only once.
pub(crate) const KIND_ONCE: &str = "once";
/// The passphrase of the key named by [`KEY_PATH_ENV`], from the tunnel's file and only once.
pub(crate) const KIND_KEY: &str = "key";
/// The key whose passphrase may be given. A path, not a secret.
pub(crate) const KEY_PATH_ENV: &str = "_RC_KEY_PASSPHRASE_FOR";

/// First argument of this program when it is a `ProxyCommand`.
const PROXY_ARG: &str = "ssh-proxy";

/// The askpass helper on Windows: this program.
pub(crate) fn program() -> std::io::Result<PathBuf> {
    std::env::current_exe()
}

/// Whether `path` is this program, which must never be cleaned up like a script.
pub(crate) fn is_program(path: &Path) -> bool {
    program().is_ok_and(|program| program == path)
}

/// Gives `command`, a `ProxyCommand` for a POSIX shell, the form that works on this system.
#[must_use]
pub fn proxy_command(command: String) -> String {
    if !cfg!(windows) || command.is_empty() {
        return command;
    }
    match program() {
        Ok(program) => through_program(&program, &command),
        Err(error) => {
            tracing::error!(%error, "Could not find this program for the ProxyCommand");
            command
        }
    }
}

fn through_program(program: &Path, command: &str) -> String {
    format!(
        "\"{}\" {PROXY_ARG} {} %h %p",
        program.display().to_string().replace('%', "%%"),
        BASE64URL_NOPAD.encode(command.as_bytes())
    )
}

/// Whether `command` is a `ProxyCommand` made by [`proxy_command`] on Windows.
#[must_use]
pub fn is_own_proxy_command(command: &str) -> bool {
    command.contains(&format!("\" {PROXY_ARG} "))
}

/// The command that was given to [`proxy_command`], or `command` itself when it is not one of ours.
#[must_use]
pub fn readable_proxy_command(command: &str) -> String {
    command
        .split_once(&format!("\" {PROXY_ARG} "))
        .and_then(|(_, rest)| {
            BASE64URL_NOPAD
                .decode(rest.split(' ').next()?.as_bytes())
                .ok()
        })
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| command.to_string())
}

/// Does the job this program was started for by `ssh`, and returns the exit code. `None` when it
/// was started as usual.
#[must_use]
pub fn run() -> Option<i32> {
    use std::io::Write as _;

    if !cfg!(windows) {
        return None;
    }
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match args.as_slice() {
        [arg, command, host, port] if arg == PROXY_ARG => {
            Some(run_proxy(command, host, port).unwrap_or_else(|error| {
                let _ = writeln!(std::io::stderr(), "{error}");
                255
            }))
        }
        [prompt] => {
            let kind = std::env::var(ASKPASS_KIND_ENV).ok()?;
            Some(answer(&kind, prompt))
        }
        _ => None,
    }
}

/// Prints the secret `kind` allows for `prompt`. Returns the exit code.
fn answer(kind: &str, prompt: &str) -> i32 {
    use std::io::Write as _;

    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let Some(secret) = secret_for(kind, prompt, var) else {
        return 1;
    };
    let mut out = std::io::stdout();
    let written = out.write_all(&secret).and_then(|()| out.flush());
    i32::from(written.is_err())
}

fn secret_for(
    kind: &str,
    prompt: &str,
    var: impl Fn(&str) -> Option<String>,
) -> Option<zeroize::Zeroizing<Vec<u8>>> {
    let (allowed, file, once) = match kind {
        KIND_TUNNEL => (true, TUNNEL_ASKPASS_ENV_VAR, false),
        KIND_ONCE => (true, TUNNEL_ASKPASS_ENV_VAR, true),
        KIND_KEY => (
            asks_passphrase_of(prompt, &var(KEY_PATH_ENV)?),
            TUNNEL_ASKPASS_ENV_VAR,
            true,
        ),
        name if name == TARGET_PASSWORD_ENV || name.starts_with("_RC_JH_PW_FILE") => {
            (asks_account_password(prompt), name, false)
        }
        _ => return None,
    };
    if !allowed {
        return None;
    }
    let file = var(file)?;
    let secret = zeroize::Zeroizing::new(std::fs::read(&file).ok()?);
    if secret.is_empty() {
        return None;
    }
    if once {
        // An empty answer is what stops `ssh-add` from asking again.
        let _ = std::fs::write(&file, b"");
    } else if let Ok(file) = std::fs::OpenOptions::new().append(true).open(&file) {
        // Tells the owner that the password was used, so it can remove the file.
        let _ = file.set_modified(std::time::SystemTime::now());
    }
    Some(secret)
}

/// The same rule as the `sh` helper: see [`crate::ssh_askpass::script_contents`].
fn asks_account_password(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    !lower.contains("passphrase")
        && !lower.contains("verification code")
        && crate::connection::looks_like_password_prompt(prompt)
}

/// OpenSSH cuts the path at 100 bytes.
fn asks_passphrase_of(prompt: &str, key: &str) -> bool {
    let mut end = key.len().min(100);
    while !key.is_char_boundary(end) {
        end -= 1;
    }
    let short = &key[..end];
    prompt.starts_with(&format!("Enter passphrase for key '{key}':"))
        || prompt.starts_with(&format!("Enter passphrase for key '{short}':"))
        || prompt.starts_with(&format!("Enter passphrase for {key}:"))
}

/// What a `ProxyCommand` for a POSIX shell starts.
#[derive(Debug, PartialEq, Eq)]
enum ProxyCall {
    /// `ssh` with its arguments, after `env` with these variables.
    Ssh {
        env: Vec<(String, String)>,
        args: Vec<String>,
    },
    /// A command line of the user's, after `env` with these variables.
    Raw {
        env: Vec<(String, String)>,
        line: String,
    },
}

/// Reads one of the commands that Nook writes. `ssh` replaces the `%` tokens before a shell reads
/// the command, so this does the same, word by word.
fn parse_proxy(command: &str, host: &str, port: &str) -> Result<ProxyCall, String> {
    let words = shell_words::split(command).map_err(|e| format!("Wrong proxy command: {e}"))?;
    let mut words = words
        .into_iter()
        .map(|word| expand(&word, host, port))
        .peekable();
    let mut env = Vec::new();
    if words.next_if(|word| word == "env").is_some() {
        while let Some(word) = words.next_if(|word| word.contains('=')) {
            if let Some((name, value)) = word.split_once('=') {
                env.push((name.to_string(), value.to_string()));
            }
        }
    }
    let rest: Vec<String> = words.collect();
    match rest.split_first() {
        Some((program, args)) if program == "ssh" => {
            let args = args
                .iter()
                .map(|arg| match arg.strip_prefix("ProxyCommand=") {
                    Some(inner) => format!("ProxyCommand={}", proxy_command(inner.to_string())),
                    None => arg.clone(),
                })
                .collect();
            Ok(ProxyCall::Ssh { env, args })
        }
        Some((program, [flag, line])) if program == "sh" && flag == "-c" => Ok(ProxyCall::Raw {
            env,
            line: line.clone(),
        }),
        _ => Err("Wrong proxy command".to_string()),
    }
}

fn expand(word: &str, host: &str, port: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('h') => out.push_str(host),
            Some('p') => out.push_str(port),
            Some('%') | None => out.push('%'),
            Some(other) => out.extend(['%', other]),
        }
    }
    out
}

/// Splits a Windows command line into the program and the rest.
#[cfg_attr(not(windows), allow(dead_code, reason = "used on Windows"))]
fn split_program(line: &str) -> (&str, &str) {
    let line = line.trim();
    if let Some((program, rest)) = line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        return (program, rest);
    }
    line.split_once(' ').unwrap_or((line, ""))
}

fn run_proxy(command: &str, host: &str, port: &str) -> Result<i32, String> {
    let command = BASE64URL_NOPAD
        .decode(command.as_bytes())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or("Wrong proxy command")?;
    let (mut child, env) = match parse_proxy(&command, host, port)? {
        ProxyCall::Ssh { env, args } => {
            let mut child = std::process::Command::new("ssh");
            child.args(args);
            (child, env)
        }
        ProxyCall::Raw { env, line } => (raw_command(&line), env),
    };
    child
        .env_remove(ASKPASS_KIND_ENV)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    for (name, value) in env {
        if value.is_empty() {
            child.env_remove(name);
        } else {
            child.env(name, value);
        }
    }
    use_console_of_parent();
    let status = child
        .status()
        .map_err(|e| format!("Could not start the proxy: {e}"))?;
    Ok(status.code().unwrap_or(255))
}

#[cfg(windows)]
fn raw_command(line: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt as _;
    let (program, rest) = split_program(line);
    let mut command = std::process::Command::new(program);
    // As typed, like `ssh` does.
    command.raw_arg(rest);
    command
}

#[cfg(not(windows))]
fn raw_command(line: &str) -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", line]);
    command
}

/// Lets the `ssh` of the jump host ask in the terminal of the session. This program has no console
/// of its own, and without one Windows would open a new window.
#[cfg(windows)]
#[expect(unsafe_code, reason = "no safe wrapper for this call")]
fn use_console_of_parent() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: takes no pointers. It fails harmlessly when the parent has no console.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(not(windows))]
fn use_console_of_parent() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret_file(dir: &tempfile::TempDir) -> String {
        let path = dir.path().join("secret");
        std::fs::write(&path, "s3cret").expect("write");
        path.display().to_string()
    }

    #[test]
    fn answers_only_the_question_it_is_for() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = secret_file(&dir);
        let ask = |kind: &str, prompt: &str| {
            secret_for(kind, prompt, |_| Some(file.clone())).map(|s| s.to_vec())
        };
        for kind in ["_RC_TGT_PW_FILE", "_RC_JH_PW_FILE", "_RC_JH_PW_FILE_1"] {
            for prompt in ["ada@srv's password: ", "(root@esx) Password:", "Пароль: "] {
                assert_eq!(
                    ask(kind, prompt).as_deref(),
                    Some(&b"s3cret"[..]),
                    "{prompt}"
                );
            }
            for prompt in [
                "Enter passphrase for key 'C:\\k': ",
                "Verification code: ",
                "New password:",
                "Are you sure you want to continue connecting (yes/no)? ",
                "",
                "x\" & calc & \"",
            ] {
                assert!(ask(kind, prompt).is_none(), "{prompt}");
            }
        }
        assert!(ask(KIND_TUNNEL, "anything").is_some());
        assert!(ask("PATH", "Password:").is_none());
        // The second time there is nothing left.
        assert!(ask(KIND_ONCE, "Enter passphrase: ").is_some());
        assert!(ask(KIND_ONCE, "Bad passphrase, try again: ").is_none());
    }

    #[test]
    fn gives_a_passphrase_only_to_its_own_key() {
        let key = r"C:\Users\Ada Lovelace\.ssh\id";
        assert!(asks_passphrase_of(
            &format!("Enter passphrase for key '{key}': "),
            key
        ));
        assert!(asks_passphrase_of(
            &format!("Enter passphrase for {key}: "),
            key
        ));
        assert!(!asks_passphrase_of("ops@gate's password: ", key));
        assert!(!asks_passphrase_of(
            r"Enter passphrase for key 'C:\other': ",
            key
        ));
        let long = "é".repeat(80);
        let cut = &long[..100];
        assert!(asks_passphrase_of(
            &format!("Enter passphrase for key '{cut}': "),
            &long
        ));
    }

    #[test]
    fn reads_the_commands_that_nook_writes() {
        let hop = r#"env _RC_TGT_PW_FILE= 'SSH_ASKPASS=C:\Program Files\Nook\nook.exe' _RC_ASKPASS=_RC_JH_PW_FILE ssh -W "[%h]:%p" -i 'C:\Users\Ada L\100%%\id' ops@gate"#;
        let call = parse_proxy(hop, "srv", "22").expect("parsed");
        let ProxyCall::Ssh { env, args } = call else {
            panic!("not ssh")
        };
        assert_eq!(env[0], ("_RC_TGT_PW_FILE".into(), String::new()));
        assert_eq!(
            env[1],
            (
                "SSH_ASKPASS".into(),
                r"C:\Program Files\Nook\nook.exe".into()
            )
        );
        assert_eq!(
            args,
            [
                "-W",
                "[srv]:22",
                "-i",
                r"C:\Users\Ada L\100%\id",
                "ops@gate"
            ]
        );

        let own = parse_proxy("env A= sh -c 'nc -x p:1080 %h %p'", "srv", "2222");
        assert_eq!(
            own,
            Ok(ProxyCall::Raw {
                env: vec![("A".into(), String::new())],
                line: "nc -x p:1080 srv 2222".into()
            })
        );
        assert!(parse_proxy("calc", "srv", "22").is_err());
        assert!(parse_proxy("env A=1 calc ssh", "srv", "22").is_err());
    }

    #[test]
    fn a_nested_route_reaches_each_hop_with_its_own_address() {
        let command = crate::ssh_tunnel::build_nested_proxy_command(
            &["near", "far"],
            None,
            None,
            crate::ssh_tunnel::HopHostKeys::UserConfig,
        );
        let ProxyCall::Ssh { args, .. } = parse_proxy(&command, "srv", "22").expect("near") else {
            panic!("not ssh")
        };
        assert_eq!(args[..2], ["-W", "[srv]:22"]);
        assert_eq!(args.last().map(String::as_str), Some("near"));
        if !cfg!(windows) {
            let inner = args
                .iter()
                .find_map(|a| a.strip_prefix("ProxyCommand="))
                .expect("nested");
            let far = parse_proxy(inner, "near", "22").expect("far");
            assert_eq!(
                far,
                ProxyCall::Ssh {
                    env: vec![],
                    args: vec!["-W".into(), "[near]:22".into(), "far".into()]
                }
            );
        }
    }

    #[test]
    fn the_command_line_for_windows_needs_no_shell() {
        let line = through_program(
            Path::new(r"C:\Program Files\100%\nook.exe"),
            "ssh -W '[%h]:%p' gate",
        );
        let rest = line
            .strip_prefix(r#""C:\Program Files\100%%\nook.exe" ssh-proxy "#)
            .expect("program first");
        let (encoded, tokens) = rest.split_once(' ').expect("arguments");
        assert_eq!(tokens, "%h %p");
        assert!(!encoded.contains(['%', '"', '=', '+', '/']));
        assert_eq!(
            BASE64URL_NOPAD.decode(encoded.as_bytes()).expect("base64"),
            b"ssh -W '[%h]:%p' gate"
        );
        assert_eq!(readable_proxy_command(&line), "ssh -W '[%h]:%p' gate");
        assert_eq!(readable_proxy_command("nc %h %p"), "nc %h %p");
        assert!(is_own_proxy_command(&line));
        assert!(!is_own_proxy_command("ssh -W %h:%p gate"));
    }

    #[test]
    fn the_program_of_a_command_line_may_have_spaces() {
        assert_eq!(
            split_program(r#""C:\Program Files\Git\connect.exe" -S p:1 h 22"#),
            (r"C:\Program Files\Git\connect.exe", " -S p:1 h 22")
        );
        assert_eq!(split_program("ssh -W h:22 gate"), ("ssh", "-W h:22 gate"));
    }
}
