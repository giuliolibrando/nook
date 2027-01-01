//! The nested `ProxyCommand` that reaches a server through its jump hosts, each with its own
//! key and password.

use std::path::PathBuf;

use rustconn_core::ssh_tunnel::{
    PROXY_STDIO_FORWARD, askpass_disabled_proxy_prefix, askpass_proxy_prefix,
    jump_host_pw_env_name, shell_word as plain_shell_word,
};

/// Quotes `text` for the shell. `ssh` counts the quotes of an option too, and takes the `\'` inside
/// the usual `'\''` for an escaped one as soon as it is quoted again for the next hop.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r#"'"'"'"#))
}

fn shell_word(text: &str) -> String {
    let word = plain_shell_word(text);
    if word == text { word } else { quoted(text) }
}

/// One jump host of a chain, with only the credentials that belong to it.
#[derive(Debug, Clone, Default)]
pub(crate) struct JumpHop {
    /// `[user@]host[:port]`.
    pub(crate) spec: String,
    pub(crate) identity: Option<PathBuf>,
    /// The askpass helper that answers with this hop's own password.
    pub(crate) askpass: Option<PathBuf>,
    /// The `ssh` options of the saved connection that this hop is, as `Name=value`.
    pub(crate) options: Vec<String>,
    /// How that connection reaches its host. No other hop is before it then.
    pub(crate) proxy_command: Option<String>,
}

impl JumpHop {
    /// Whether `-J` is not enough: it takes an address and nothing else.
    pub(crate) const fn needs_proxy_command(&self) -> bool {
        self.askpass.is_some()
            || self.identity.is_some()
            || !self.options.is_empty()
            || self.proxy_command.is_some()
    }

    /// The `ProxyCommand` of the hop, without the passwords of the others. `total` is how many
    /// hops there are.
    fn own_proxy(&self, total: usize) -> Option<String> {
        self.proxy_command.as_deref().map(|command| {
            let prefix = askpass_disabled_proxy_prefix(total).join(" ");
            format!("{prefix} sh -c {}", quoted(command))
        })
    }

    /// The arguments with which `ssh` reaches this hop itself, when no other hop is before it.
    pub(crate) fn own_args(&self, total: usize) -> Vec<String> {
        let proxy = self.own_proxy(total).map(|command| {
            let command = rustconn_core::ssh_helper::proxy_command(command);
            format!("ProxyCommand={command}")
        });
        self.options
            .iter()
            .cloned()
            .chain(proxy)
            .flat_map(|option| ["-o".to_string(), option])
            .collect()
    }
}

/// The `ssh` arguments that name the hop `spec` as the destination.
pub(crate) fn destination_args(spec: &str) -> Vec<String> {
    let (user, host_port) = spec
        .rsplit_once('@')
        .map_or((None, spec), |(user, rest)| (Some(user), rest));
    let is_port = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let (host, port) = match host_port.strip_prefix('[').and_then(|r| r.split_once(']')) {
        Some((host, after)) => (host, after.strip_prefix(':')),
        None => match host_port.rsplit_once(':') {
            // More than one colon is a bare IPv6 address.
            Some((host, port)) if is_port(port) && !host.contains(':') => (host, Some(port)),
            _ => (host_port, None),
        },
    };
    let mut args = Vec::new();
    if let Some(port) = port.filter(|p| is_port(p) && *p != "22") {
        args.extend(["-p".to_string(), port.to_string()]);
    }
    let destination = user.map_or_else(|| host.to_string(), |user| format!("{user}@{host}"));
    if destination.starts_with('-') {
        args.push("--".to_string());
    }
    args.push(destination);
    args
}

/// Builds the `ProxyCommand` through `hops`, nearest to the target first.
///
/// `offset` is the position of `hops[0]` in the whole chain of `total` hops. With `probe`, no hop
/// may ask anything and one whose key is unknown fails.
pub(crate) fn nested_proxy_command(
    hops: &[JumpHop],
    offset: usize,
    total: usize,
    probe: bool,
) -> String {
    rustconn_core::ssh_helper::proxy_command(posix_proxy_command(hops, offset, total, probe))
}

fn posix_proxy_command(hops: &[JumpHop], offset: usize, total: usize, probe: bool) -> String {
    let Some((hop, deeper)) = hops.split_first() else {
        return String::new();
    };
    let mut parts = hop.askpass.as_ref().map_or_else(
        || askpass_disabled_proxy_prefix(total),
        |script| askpass_proxy_prefix(script, offset, total),
    );
    // The prefix clears the password files of the other hops. This `ssh` starts the deeper ones,
    // so it has to pass theirs on: only their own helper reads them.
    for (index, _) in deeper
        .iter()
        .enumerate()
        .filter(|(_, h)| h.askpass.is_some())
    {
        let cleared = format!("{}=", jump_host_pw_env_name(offset + 1 + index));
        parts.retain(|part| *part != cleared);
    }
    parts.extend(["ssh", "-W", PROXY_STDIO_FORWARD].map(String::from));
    // The askpass helper would answer the question about an unknown key with the password. The
    // key was already shown to the user, see `host_key`.
    if probe || hop.askpass.is_some() {
        parts.extend(["-o", "StrictHostKeyChecking=yes"].map(String::from));
    }
    if hop.askpass.is_some() {
        parts.extend(["-o", "NumberOfPasswordPrompts=1"].map(String::from));
    }
    if probe && hop.askpass.is_none() {
        parts.extend(["-o", "BatchMode=yes"].map(String::from));
    }
    if let Some(key) = &hop.identity {
        parts.push("-i".to_string());
        parts.push(shell_word(&key.display().to_string().replace('%', "%%")));
        parts.extend(["-o", "IdentitiesOnly=yes"].map(String::from));
    }
    for option in &hop.options {
        // What a hop logs would be taken for what the `ssh` under test says.
        if probe && option.to_ascii_lowercase().starts_with("loglevel=") {
            continue;
        }
        parts.push("-o".to_string());
        parts.push(shell_word(&option.replace('%', "%%")));
    }
    let before = if deeper.is_empty() {
        hop.own_proxy(total)
    } else {
        Some(posix_proxy_command(deeper, offset + 1, total, probe))
    };
    if let Some(inner) = before {
        // This `ssh` expands the `%` tokens of the whole value, nested command included, so the
        // ones meant for the next `ssh` are escaped.
        let inner = inner.replace('%', "%%");
        parts.push("-o".to_string());
        parts.push(format!("ProxyCommand={}", quoted(&inner)));
    }
    parts.extend(destination_args(&hop.spec).iter().map(|a| shell_word(a)));
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::{JumpHop, destination_args, posix_proxy_command};

    #[test]
    fn destination_of_a_hop() {
        assert_eq!(destination_args("ops@gw:2222"), ["-p", "2222", "ops@gw"]);
        assert_eq!(destination_args("[::1]:2222"), ["-p", "2222", "::1"]);
        assert_eq!(destination_args("fe80::1"), ["fe80::1"]);
        assert_eq!(destination_args("gw:22"), ["gw"]);
        assert_eq!(destination_args("-oX"), ["--", "-oX"]);
    }

    #[test]
    fn each_hop_gets_only_its_own_key_and_its_own_address() {
        let hop = |spec: &str, key: Option<&str>| JumpHop {
            spec: spec.to_string(),
            identity: key.map(Into::into),
            ..JumpHop::default()
        };
        let hops = [
            hop("near", Some("/k/near")),
            hop("middle", None),
            hop("far", Some("/k/far")),
        ];
        let command = posix_proxy_command(&hops, 0, 3, false);
        let (near, rest) = command.split_once("ProxyCommand=").expect("nested");
        let (middle, far) = rest.split_once("ProxyCommand=").expect("nested twice");
        assert!(near.contains("/k/near") && !near.contains("/k/far"));
        assert!(!middle.contains("/k/"));
        assert!(far.contains("/k/far") && !far.contains("/k/near"));
        assert!(near.contains("-W \"[%h]:%p\""));
        assert!(middle.contains("-W \"[%%h]:%%p\""));
        assert!(far.contains("-W \"[%%%%h]:%%%%p\""));
    }

    /// The real `ssh` and the real shell read the command, whatever is in the options.
    #[cfg(unix)]
    #[test]
    fn the_options_and_the_proxy_of_a_hop_arrive_as_they_were_saved() {
        let dir = std::env::temp_dir().join(format!("nook-hop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let seen = dir.join("it's seen");
        let hop = JumpHop {
            spec: "ops@gate.example:2222".to_string(),
            askpass: Some("/ask".into()),
            options: vec![
                "HostKeyAlias=\"a b;c\"".to_string(),
                "StrictHostKeyChecking=no".to_string(),
                "LogLevel=DEBUG3".to_string(),
            ],
            proxy_command: Some(format!(
                "(echo to=%h:%p; env) | cat > \"{}\"",
                seen.display()
            )),
            ..JumpHop::default()
        };
        let probe = posix_proxy_command(std::slice::from_ref(&hop), 0, 1, true);
        assert!(!probe.contains("LogLevel"), "{probe}");
        // The first value is the one that `ssh` uses.
        let strict = probe.find("StrictHostKeyChecking=yes").expect("strict");
        assert!(strict < probe.find("StrictHostKeyChecking=no").expect("own"));
        assert!(probe.contains("'HostKeyAlias=\"a b;c\"'"), "{probe}");

        let command = posix_proxy_command(std::slice::from_ref(&hop), 0, 1, false);
        let output = rustconn_core::proc::quiet(std::process::Command::new("ssh"))
            .args(["-F", "none", "-o", "BatchMode=yes", "-o"])
            .arg(format!("ProxyCommand={command}"))
            .arg("target.example")
            .env("_RC_JH_PW_FILE", "/secret/file")
            .output()
            .expect("ssh");
        let env = std::fs::read_to_string(&seen).unwrap_or_else(|err| {
            let told = String::from_utf8_lossy(&output.stderr);
            panic!("the command of the hop did not run ({err}): {command}\n{told}")
        });
        let _ = std::fs::remove_dir_all(dir);
        assert!(env.contains("to=gate.example:2222"), "{env}");
        assert!(
            !env.contains("/secret/file") && !env.contains("/ask"),
            "{env}"
        );
    }

    #[test]
    fn the_password_file_of_a_deeper_hop_is_passed_on() {
        let hop = |spec: &str, askpass: Option<&str>| JumpHop {
            spec: spec.to_string(),
            askpass: askpass.map(Into::into),
            ..JumpHop::default()
        };
        for near in [None, Some("/ask-0")] {
            let hops = [hop("near", near), hop("far", Some("/ask-1"))];
            let command = posix_proxy_command(&hops, 0, 2, true);
            let (outer, inner) = command.split_once("ProxyCommand=").expect("nested");
            assert!(!command.contains("_RC_JH_PW_FILE_1="), "{command}");
            assert!(outer.contains("_RC_TGT_PW_FILE=") && inner.contains("_RC_TGT_PW_FILE="));
            assert!(inner.contains("_RC_JH_PW_FILE= "), "{command}");
        }
    }
}
