//! SSH host key verification before a connection starts.
//!
//! A forced askpass helper cannot answer the question about an unknown key, so the key is read
//! and shown to the user first. `ssh` itself does the check, with the arguments of the real
//! connection: aliases, `ProxyCommand`, jump hosts, hashed names, `@revoked` and
//! `@cert-authority` entries then mean what they mean when connecting.

use std::collections::HashMap;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use data_encoding::{BASE64, BASE64_NOPAD};
use ring::digest;
use serde::Serialize;
use tokio::process::Command;

use rustconn_core::{
    ssh_askpass,
    ssh_tunnel::{askpass_disabled_proxy_prefix, shell_single_quote, shell_word},
};

use crate::jump_proxy::{JumpHop, destination_args, nested_proxy_command};

/// Long enough for jump hosts that answer slowly.
const PROBE_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostKeyStatus {
    Known,
    Unknown,
    Changed,
    Revoked,
    /// The server did not answer.
    Unreachable,
    /// The key cannot be read without the user, for example behind a jump host that asks for a
    /// password. `ssh` asks in the terminal instead.
    Unverified,
}

/// Result of checking a server's public key against the user's `known_hosts` files.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SshHostKeyCheckDto {
    pub(crate) status: HostKeyStatus,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) is_jump_host: bool,
    /// The name of the entry in `known_hosts`, such as `[host]:2222`.
    pub(crate) known_hosts_name: String,
    pub(crate) known_hosts_file: Option<String>,
    pub(crate) key_type: Option<String>,
    pub(crate) fingerprint: Option<String>,
    pub(crate) expected_fingerprint: Option<String>,
    pub(crate) detail: Option<String>,
}

/// Keys shown to the user and not yet accepted. The frontend names one by its fingerprint and
/// never supplies the key itself.
#[derive(Default)]
pub(crate) struct PendingHostKeys(Mutex<HashMap<(String, String), PendingKey>>);

struct PendingKey {
    line: String,
    file: PathBuf,
}

impl PendingHostKeys {
    /// Adds the key the user accepted to the user's `known_hosts` file.
    pub(crate) fn accept(&self, known_hosts_name: &str, fingerprint: &str) -> Result<(), String> {
        let pending = self
            .0
            .lock()
            .map_err(|_| "Host key registry lock poisoned".to_string())?
            .remove(&(known_hosts_name.to_string(), fingerprint.to_string()))
            .ok_or_else(|| "This host key is no longer waiting for approval".to_string())?;
        append_known_host(&pending.file, &pending.line)
    }
}

/// Computes the OpenSSH-compatible `SHA256:<unpadded-base64>` fingerprint of a base64 public key.
fn sha256_fingerprint(key_b64: &str) -> Option<String> {
    let raw = BASE64.decode(key_b64.trim().as_bytes()).ok()?;
    let hash = digest::digest(&digest::SHA256, &raw);
    Some(format!("SHA256:{}", BASE64_NOPAD.encode(hash.as_ref())))
}

/// Splits a `known_hosts` line into name, key type and key, without its marker.
fn known_hosts_fields(line: &str) -> Option<(&str, &str, &str)> {
    let mut fields = line.split_whitespace().skip_while(|f| f.starts_with('@'));
    Some((fields.next()?, fields.next()?, fields.next()?))
}

fn append_known_host(path: &Path, line: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    let is_new = !path.exists();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
    #[cfg(unix)]
    if is_new {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = is_new;

    // Without a newline at the end of the file, the new entry would become part of the last one.
    let mut last = *b"\n";
    if file.seek(SeekFrom::End(-1)).is_ok() {
        let _ = file.read_exact(&mut last);
    }
    let separator = if last == *b"\n" { "" } else { "\n" };
    file.write_all(format!("{separator}{}\n", line.trim()).as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

/// What `ssh -G` says about a destination.
struct EffectiveConfig {
    host: String,
    port: u16,
    known_hosts_name: String,
    user_files: Vec<String>,
    global_files: Vec<String>,
    accepts_new_keys: bool,
    proxy_jump: Option<String>,
    proxy_command: Option<String>,
}

/// The files of a line of `ssh -G`, which does not quote a path with blanks in it.
fn split_paths(line: &str) -> Vec<String> {
    let starts_path = |word: &str| {
        let bytes = word.as_bytes();
        word.starts_with(['/', '~', '\\', '"', '%'])
            || word.starts_with("__PROGRAMDATA__")
            || (bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':'))
    };
    let mut paths: Vec<String> = Vec::new();
    for word in line.split(' ') {
        match paths.last_mut() {
            Some(path) if !starts_path(word) => {
                path.push(' ');
                path.push_str(word);
            }
            _ => paths.push(word.to_string()),
        }
    }
    paths
        .iter()
        .map(|path| path.trim().trim_matches('"'))
        .filter(|path| !path.is_empty())
        .map(|path| expand_config_path(path).display().to_string())
        .collect()
}

/// A path as people know it: `ssh` on Windows writes `C:\Users\me/.ssh/known_hosts`.
fn shown_path(path: &str, windows: bool) -> String {
    if windows {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

/// `~` and the folder for the data of all users, which `ssh` of Windows writes as a placeholder.
fn expand_config_path(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("__PROGRAMDATA__")
        && let Some(dir) = std::env::var_os("ProgramData")
    {
        return PathBuf::from(dir).join(rest.trim_start_matches(['/', '\\']));
    }
    rustconn_core::home_path::expand_tilde(path)
}

impl EffectiveConfig {
    fn parse(output: &str) -> Self {
        let get = |key: &str| {
            output.lines().find_map(|line| {
                let (name, value) = line.split_once(' ')?;
                (name == key && value != "none").then(|| value.trim().to_string())
            })
        };
        let files =
            |key: &str| -> Vec<String> { get(key).map(|v| split_paths(&v)).unwrap_or_default() };
        let host = get("hostname").unwrap_or_default();
        let port = get("port").and_then(|p| p.parse().ok()).unwrap_or(22);
        let name = get("hostkeyalias").unwrap_or_else(|| host.clone());
        Self {
            known_hosts_name: if port == 22 {
                name
            } else {
                format!("[{name}]:{port}")
            },
            user_files: files("userknownhostsfile"),
            global_files: files("globalknownhostsfile"),
            accepts_new_keys: get("stricthostkeychecking")
                .is_some_and(|v| matches!(v.as_str(), "false" | "no" | "off" | "accept-new")),
            proxy_jump: get("proxyjump"),
            proxy_command: get("proxycommand"),
            host,
            port,
        }
    }

    async fn resolve(ssh_args: &[String]) -> Result<Self, String> {
        let output = rustconn_core::proc::quiet(Command::new("ssh"))
            .arg("-G")
            .args(ssh_args)
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(|e| format!("Failed to run ssh: {e}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(Self::parse(&String::from_utf8_lossy(&output.stdout)))
    }

    const fn has_proxy(&self) -> bool {
        self.proxy_jump.is_some() || self.proxy_command.is_some()
    }

    /// Whether any `known_hosts` file has an entry for the destination.
    async fn has_entry(&self) -> bool {
        for file in self.user_files.iter().chain(&self.global_files) {
            let found = rustconn_core::proc::quiet(Command::new("ssh-keygen"))
                .args(["-F", &self.known_hosts_name, "-f", file])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            if found.is_ok_and(|status| status.success()) {
                return true;
            }
        }
        false
    }

    fn result(&self, status: HostKeyStatus) -> SshHostKeyCheckDto {
        SshHostKeyCheckDto {
            status,
            host: self.host.clone(),
            port: self.port,
            is_jump_host: false,
            known_hosts_name: self.known_hosts_name.clone(),
            known_hosts_file: self
                .user_files
                .first()
                .map(|file| shown_path(file, cfg!(windows))),
            key_type: None,
            fingerprint: None,
            expected_fingerprint: None,
            detail: None,
        }
    }
}

/// Whether `ssh` will connect without a question about the host key. A forced askpass helper
/// would answer that question with the password.
pub(crate) async fn asks_no_host_key_question(ssh_args: &[String]) -> bool {
    match EffectiveConfig::resolve(ssh_args).await {
        Ok(config) => config.accepts_new_keys || config.has_entry().await,
        // `ssh` reports the same problem itself.
        Err(_) => true,
    }
}

/// The address `ssh` connects to, or `None` when it goes through a proxy.
pub(crate) async fn direct_address(ssh_args: &[String]) -> Option<(String, u16)> {
    let config = EffectiveConfig::resolve(ssh_args).await.ok()?;
    (!config.has_proxy()).then_some((config.host, config.port))
}

/// The `ProxyCommand` that takes the same route as `ssh_args`, without the password of the target.
///
/// The user's own `ProxyCommand` or `ProxyJump`, also from `~/.ssh/config`, often starts another
/// `ssh`. That one would inherit the askpass helper and give the password to the jump host. `None`
/// when there is no such route, or it is one of ours.
pub(crate) async fn proxy_without_password(ssh_args: &[String]) -> Option<String> {
    let config = EffectiveConfig::resolve(ssh_args).await.ok()?;
    shielded_proxy(
        config.proxy_jump.as_deref(),
        config.proxy_command.as_deref(),
    )
    .map(rustconn_core::ssh_helper::proxy_command)
}

fn shielded_proxy(jump: Option<&str>, command: Option<&str>) -> Option<String> {
    let prefix = askpass_disabled_proxy_prefix(0).join(" ");
    let Some(jump) = jump else {
        let command = command?;
        let is_ours = command.starts_with(&format!("env {}=", ssh_askpass::TARGET_PASSWORD_ENV))
            || rustconn_core::ssh_helper::is_own_proxy_command(command);
        return (!is_ours).then(|| format!("{prefix} sh -c {}", shell_single_quote(command)));
    };
    // As `ssh` itself does it: the last host is the nearest to the target.
    let (before, nearest) = jump
        .rsplit_once(',')
        .map_or((None, jump), |(before, nearest)| (Some(before), nearest));
    let mut parts = vec![prefix, "ssh -W '[%h]:%p'".to_string()];
    parts.extend(before.map(|hosts| format!("-J {}", shell_word(hosts))));
    parts.extend(destination_args(nearest).iter().map(|a| shell_word(a)));
    Some(parts.join(" "))
}

/// The options that make `ssh` stop after the key check, writing a new key to `scratch`.
fn probe_options(scratch: &Path, config: &EffectiveConfig) -> Vec<String> {
    let quoted: Vec<String> = std::iter::once(scratch.display().to_string())
        .chain(config.user_files.iter().cloned())
        .map(|f| format!("\"{}\"", f.replace('%', "%%")))
        .collect();
    let known_hosts = format!("UserKnownHostsFile={}", quoted.join(" "));
    [
        known_hosts.as_str(),
        "StrictHostKeyChecking=accept-new",
        "HashKnownHosts=no",
        "UpdateHostKeys=no",
        "CheckHostIP=no",
        "BatchMode=yes",
        "PreferredAuthentications=none",
        "ConnectTimeout=10",
        "LogLevel=DEBUG1",
        "ControlMaster=no",
        "ControlPath=none",
        "ClearAllForwardings=yes",
        "ForwardAgent=no",
        "PermitLocalCommand=no",
        "RemoteCommand=none",
        "RequestTTY=no",
    ]
    .iter()
    .flat_map(|option| ["-o".to_string(), (*option).to_string()])
    .collect()
}

/// The fingerprint of the entry named by `Offending … key in <file>:<line>`.
fn offending_fingerprint(stderr: &str) -> Option<String> {
    let place = stderr
        .lines()
        .find_map(|l| l.strip_prefix("Offending ")?.split_once(" key in "))?
        .1;
    let (file, number) = place.trim().rsplit_once(':')?;
    let index = number.parse::<usize>().ok()?.checked_sub(1)?;
    let content = std::fs::read_to_string(file).ok()?;
    let (_, _, key) = known_hosts_fields(content.lines().nth(index)?)?;
    sha256_fingerprint(key)
}

/// The result for a server that is known not to answer, for the reason in `detail`.
pub(crate) async fn unreachable(
    ssh_args: &[String],
    detail: String,
) -> Result<SshHostKeyCheckDto, String> {
    let config = EffectiveConfig::resolve(ssh_args).await?;
    let mut result = config.result(HostKeyStatus::Unreachable);
    result.detail = Some(detail);
    Ok(result)
}

/// Connects far enough to read the server's key.
async fn probe(
    ssh_args: &[String],
    env: &[(String, String)],
    pending: &PendingHostKeys,
) -> Result<SshHostKeyCheckDto, String> {
    let config = EffectiveConfig::resolve(ssh_args).await?;
    let scratch = std::env::temp_dir().join(format!("nook-host-key-{}", uuid::Uuid::new_v4()));
    let child = rustconn_core::proc::quiet(Command::new("ssh"))
        .args(probe_options(&scratch, &config))
        .args(ssh_args)
        .arg("exit")
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(PROBE_TIMEOUT, child).await;
    let new_key = std::fs::read_to_string(&scratch).unwrap_or_default();
    let _ = std::fs::remove_file(&scratch);
    let stderr = match output {
        Ok(Ok(out)) => String::from_utf8_lossy(&out.stderr).into_owned(),
        Ok(Err(e)) => return Err(format!("Failed to run ssh: {e}")),
        Err(_) => "Timed out while reading the host key".to_string(),
    };

    if let Some(line) = new_key.lines().next()
        && let Some((name, key_type, key)) = known_hosts_fields(line)
        && let Some(fingerprint) = sha256_fingerprint(key)
    {
        let file = config
            .user_files
            .first()
            .map(PathBuf::from)
            .or_else(|| Some(dirs::home_dir()?.join(".ssh").join("known_hosts")))
            .ok_or_else(|| "Could not locate the known_hosts file".to_string())?;
        if let Ok(mut keys) = pending.0.lock() {
            keys.insert(
                (name.to_string(), fingerprint.clone()),
                PendingKey {
                    line: line.to_string(),
                    file,
                },
            );
        }
        let mut result = config.result(HostKeyStatus::Unknown);
        result.known_hosts_name = name.to_string();
        result.key_type = Some(key_type.to_string());
        result.fingerprint = Some(fingerprint);
        return Ok(result);
    }
    if stderr.contains("REVOKED HOST KEY DETECTED") {
        return Ok(config.result(HostKeyStatus::Revoked));
    }
    if stderr.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        let mut result = config.result(HostKeyStatus::Changed);
        result.fingerprint = stderr
            .lines()
            .find(|l| l.starts_with("SHA256:"))
            .map(|l| l.trim_end_matches('.').to_string());
        result.key_type = stderr.lines().find_map(|l| {
            let rest = l.strip_prefix("The fingerprint for the ")?;
            Some(rest.split_once(" key sent")?.0.to_string())
        });
        result.expected_fingerprint = offending_fingerprint(&stderr);
        return Ok(result);
    }
    if stderr.contains(" is known and matches the ") {
        return Ok(config.result(HostKeyStatus::Known));
    }

    let status = if !config.has_proxy() {
        HostKeyStatus::Unreachable
    } else if config.has_entry().await {
        // `ssh` still refuses a key that differs from the entry.
        HostKeyStatus::Known
    } else {
        HostKeyStatus::Unverified
    };
    let mut result = config.result(status);
    result.detail = stderr
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.starts_with("debug") && !l.starts_with("OpenSSH_"))
        .map(String::from);
    Ok(result)
}

fn through(hops: &[JumpHop], offset: usize, total: usize) -> Vec<String> {
    if hops.is_empty() {
        return Vec::new();
    }
    let command = nested_proxy_command(hops, offset, total, true);
    vec!["-o".to_string(), format!("ProxyCommand={command}")]
}

/// Checks the keys on the way to a server and its own, and returns the first one that needs the
/// user, or the server's. `hops` are its jump hosts, the nearest to the server first, and `env`
/// holds their secrets.
pub(crate) async fn check_host_keys(
    ssh_args: &[String],
    hops: &[JumpHop],
    env: &[(String, String)],
    pending: &PendingHostKeys,
) -> Result<SshHostKeyCheckDto, String> {
    let total = hops.len();
    let mut target_args = through(hops, 0, total);
    target_args.extend_from_slice(ssh_args);
    let target = probe(&target_args, env, pending).await?;
    if hops.is_empty() || matches!(target.status, HostKeyStatus::Known | HostKeyStatus::Unknown) {
        return Ok(target);
    }
    for index in (0..total).rev() {
        let mut args = through(&hops[index + 1..], index + 1, total);
        if index + 1 == total {
            args.extend(hops[index].own_args(total));
        } else {
            args.extend(
                hops[index]
                    .options
                    .iter()
                    .flat_map(|option| ["-o".to_string(), option.clone()]),
            );
        }
        args.extend(destination_args(&hops[index].spec));
        let mut hop = probe(&args, env, pending).await?;
        if hop.status != HostKeyStatus::Known {
            hop.is_jump_host = true;
            return Ok(hop);
        }
    }
    Ok(target)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_shown_with_the_separator_of_the_system() {
        let path = r"C:\Users\ops/.ssh/known_hosts";
        assert_eq!(
            super::shown_path(path, true),
            r"C:\Users\ops\.ssh\known_hosts"
        );
        let path = r"/home/a\b/.ssh/known_hosts";
        assert_eq!(super::shown_path(path, false), path);
    }

    #[test]
    fn known_hosts_files_with_blanks_stay_whole() {
        assert_eq!(
            super::split_paths("/Users/Mario Rossi/.ssh/known_hosts /etc/ssh/known_hosts2"),
            [
                "/Users/Mario Rossi/.ssh/known_hosts",
                "/etc/ssh/known_hosts2"
            ]
        );
        assert_eq!(
            super::split_paths(
                r"C:\Users\Mario Rossi/.ssh/known_hosts C:\Users\Mario Rossi/.ssh/known_hosts2"
            ),
            [
                r"C:\Users\Mario Rossi/.ssh/known_hosts",
                r"C:\Users\Mario Rossi/.ssh/known_hosts2"
            ]
        );
        let home = dirs::home_dir().expect("home").join("x");
        assert_eq!(super::split_paths("~/x"), [home.display().to_string()]);
    }

    #[cfg(unix)]
    #[test]
    fn a_proxy_of_the_user_never_sees_the_password_of_the_target() {
        let dir = std::env::temp_dir().join(format!("nook-proxy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let seen = dir.join("it's seen");
        // What `ssh` starts, with quotes, a pipe and a token of the user.
        let command = format!("(echo host=%h; env) | cat > \"{}\"", seen.display());
        let proxy = shielded_proxy(None, Some(&command)).expect("shielded");
        let _ = rustconn_core::proc::quiet(std::process::Command::new("ssh"))
            .args(["-F", "none", "-o", "BatchMode=yes", "-o"])
            .arg(format!("ProxyCommand={proxy}"))
            .arg("target.example")
            .env(ssh_askpass::TARGET_PASSWORD_ENV, "/secret/file")
            .env("SSH_ASKPASS", "/helper")
            .env("SSH_ASKPASS_REQUIRE", "force")
            .output()
            .expect("ssh");
        let env = std::fs::read_to_string(&seen).expect("the command ran");
        assert!(env.contains("host=target.example"), "{env}");
        assert!(
            !env.contains("/secret/file") && !env.contains("/helper"),
            "{env}"
        );
        assert!(!env.contains("force"), "{env}");
        let _ = std::fs::remove_dir_all(dir);

        assert_eq!(shielded_proxy(None, Some(&proxy)), None, "already shielded");
        assert_eq!(shielded_proxy(None, None), None);
        let jump = shielded_proxy(Some("a@one:2200,b@[::1]:2201"), None).expect("jump");
        assert!(
            jump.ends_with(" ssh -W '[%h]:%p' -J a@one:2200 -p 2201 b@::1"),
            "{jump}"
        );
    }

    /// A real `sshd`, started by `ssh` itself through a `ProxyCommand`. Tests are skipped where
    /// it is not installed.
    struct Lab {
        dir: PathBuf,
    }

    impl Lab {
        fn new() -> Option<Self> {
            if !Path::new("/usr/sbin/sshd").exists() {
                return None;
            }
            let dir = std::env::temp_dir().join(format!("nook-hk-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).expect("dir");
            std::fs::write(dir.join("sshd_config"), "UsePAM no\n").expect("config");
            let lab = Self { dir };
            lab.keygen("server");
            lab.keygen("other");
            Some(lab)
        }

        fn keygen(&self, name: &str) {
            let status = rustconn_core::proc::quiet(std::process::Command::new("ssh-keygen"))
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(self.dir.join(name))
                .status()
                .expect("ssh-keygen");
            assert!(status.success());
        }

        fn public_key(&self, name: &str) -> String {
            let line = std::fs::read_to_string(self.dir.join(format!("{name}.pub"))).expect("pub");
            let mut fields = line.split_whitespace();
            format!(
                "{} {}",
                fields.next().expect("type"),
                fields.next().expect("key")
            )
        }

        fn known_hosts(&self) -> PathBuf {
            self.dir.join("known_hosts")
        }

        /// The arguments for `alias`, defined only in an ssh configuration file.
        fn args(&self) -> Vec<String> {
            let dir = self.dir.display();
            let config = format!(
                "Host alias\n  HostName server.invalid\n  Port 2201\n  UserKnownHostsFile {dir}/known_hosts\n  GlobalKnownHostsFile /dev/null\n  ProxyCommand /usr/sbin/sshd -i -f {dir}/sshd_config -h {dir}/server 2>/dev/null\n"
            );
            let path = self.dir.join("ssh_config");
            std::fs::write(&path, config).expect("ssh_config");
            vec!["-F".into(), path.display().to_string(), "alias".into()]
        }

        async fn status(&self, pending: &PendingHostKeys) -> SshHostKeyCheckDto {
            check_host_keys(&self.args(), &[], &[], pending)
                .await
                .expect("check")
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[tokio::test]
    async fn an_accepted_key_is_known_even_after_a_line_without_a_newline() {
        let Some(lab) = Lab::new() else { return };
        let unrelated = format!("unrelated.invalid {}", lab.public_key("other"));
        std::fs::write(lab.known_hosts(), &unrelated).expect("known_hosts");
        let pending = PendingHostKeys::default();

        let found = lab.status(&pending).await;
        assert_eq!(found.status, HostKeyStatus::Unknown, "{found:?}");
        assert_eq!(found.known_hosts_name, "[server.invalid]:2201");
        assert!(!asks_no_host_key_question(&lab.args()).await);
        let fingerprint = found.fingerprint.expect("fingerprint");
        assert!(
            pending
                .accept(&found.known_hosts_name, "SHA256:other")
                .is_err()
        );
        pending
            .accept(&found.known_hosts_name, &fingerprint)
            .expect("accept");

        let content = std::fs::read_to_string(lab.known_hosts()).expect("read");
        assert_eq!(content.lines().next(), Some(unrelated.as_str()));
        assert_eq!(lab.status(&pending).await.status, HostKeyStatus::Known);
        assert!(asks_no_host_key_question(&lab.args()).await);
    }

    #[tokio::test]
    async fn changed_and_revoked_keys_are_reported() {
        let Some(lab) = Lab::new() else { return };
        let pending = PendingHostKeys::default();
        let other = lab.public_key("other");
        std::fs::write(
            lab.known_hosts(),
            format!("# comment\n[server.invalid]:2201 {other}\n"),
        )
        .expect("known_hosts");
        let changed = lab.status(&pending).await;
        assert_eq!(changed.status, HostKeyStatus::Changed, "{changed:?}");
        assert_eq!(
            changed.expected_fingerprint,
            sha256_fingerprint(other.split_once(' ').expect("key").1)
        );
        assert!(
            changed.fingerprint.is_some() && changed.fingerprint != changed.expected_fingerprint
        );

        let server = lab.public_key("server");
        std::fs::write(lab.known_hosts(), format!("@revoked * {server}\n")).expect("known_hosts");
        assert_eq!(lab.status(&pending).await.status, HostKeyStatus::Revoked);
    }

    #[tokio::test]
    async fn a_server_that_does_not_answer_is_unreachable() {
        let args = ["-F", "/dev/null", "-p", "1", "127.0.0.1"].map(String::from);
        let result = check_host_keys(&args, &[], &[], &PendingHostKeys::default())
            .await
            .expect("check");
        assert_eq!(result.status, HostKeyStatus::Unreachable);
        assert!(result.detail.is_some_and(|d| d.contains("refused")));
    }
}
