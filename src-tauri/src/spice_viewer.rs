//! SPICE desktops, which `remote-viewer` shows in a window of its own.
//!
//! The address and the password reach the viewer in a private connection file, because every
//! program of this computer can read a command line.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustconn_core::config::ConfigManager;
use rustconn_core::models::{
    Connection, ConnectionHistoryEntry, ProtocolConfig, SpiceConfig, SpiceImageCompression,
};
use rustconn_core::spice_client::{HOST_VIEWER_PREFIX, SpiceSharedFolder};
use rustconn_core::{
    SpiceClientConfig, SpiceCompression, build_spice_extra_flags, build_spice_viewer_args,
    build_vv_file, find_remote_viewer,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::desktop::StartedDesktopSession;
use crate::inventory::resolve_desktop_connection;
use crate::session_record::SessionRecord;
use crate::vault::VaultState;

/// The viewer reads its file while it starts, and deletes it. This is for one that does not.
const FILE_LIFETIME: Duration = Duration::from_secs(60);
/// A viewer that ends with an error before this has not shown the desktop.
const SETTLED: Duration = Duration::from_secs(3);
/// How long a viewer has to close by itself.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

const NO_VIEWER: &str = if cfg!(target_os = "macos") {
    "Nook opens SPICE desktops with RemoteViewer, which is not installed. Download it from spice-space.org, put it in Applications and try again."
} else if cfg!(windows) {
    "Nook opens SPICE desktops with remote-viewer, which is not installed. Install virt-viewer from virt-manager.org and try again."
} else {
    "Nook opens SPICE desktops with remote-viewer, which is not installed. Install the virt-viewer package, for example with \"sudo apt install virt-viewer\" or \"sudo dnf install virt-viewer\", and try again."
};

#[derive(Deserialize)]
pub(crate) struct SpiceStartInput {
    /// None for a quick connection, which uses the host and the port.
    pub(crate) connection_id: Option<String>,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) password: Option<SecretString>,
    #[serde(default)]
    pub(crate) use_vault_credentials: bool,
    #[serde(default)]
    pub(crate) save_password_to_vault: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum SpiceEvent {
    /// The viewer is closed; `error` says why when it was not the user.
    Ended { error: Option<String> },
}

/// A file that only the user can read, deleted when this is dropped.
struct PrivateFile(PathBuf);

impl PrivateFile {
    fn create(contents: &str) -> std::io::Result<Self> {
        let dir = rustconn_core::secret_file_dir().unwrap_or_else(std::env::temp_dir);
        // The start of Nook looks for this name, to delete what a crash left.
        let path = dir.join(format!("rustconn-spice-{}.vv", Uuid::new_v4()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path)?;
        let private = Self(path);
        file.write_all(contents.as_bytes())?;
        Ok(private)
    }
}

impl Drop for PrivateFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Viewer {
    child: Mutex<Child>,
    file: Mutex<Option<PrivateFile>>,
    /// Closed from Nook, so how it ends is no error.
    closing: AtomicBool,
    record: SessionRecord,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Viewer {
    /// Asks the viewer to close.
    fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
        let mut child = lock(&self.child);
        // Once it has ended, its number can belong to another program.
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        #[cfg(unix)]
        if let Ok(pid) = i32::try_from(child.id()) {
            use nix::sys::signal::{Signal, kill};
            if kill(nix::unistd::Pid::from_raw(pid), Signal::SIGTERM).is_ok() {
                return;
            }
        }
        let _ = child.kill();
    }

    /// Waits until the viewer ends. Returns why, when it was an error.
    fn wait(&self, stderr: &Mutex<Vec<u8>>) -> Option<String> {
        let started = Instant::now();
        let mut closing_since = None;
        let status = loop {
            let polled = lock(&self.child).try_wait();
            match polled {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(err) => return Some(format!("Could not follow the SPICE viewer: {err}")),
            }
            if started.elapsed() >= FILE_LIFETIME {
                lock(&self.file).take();
            }
            if started.elapsed() >= SETTLED {
                self.record.mark_ready();
            }
            if self.closing.load(Ordering::SeqCst)
                && closing_since.get_or_insert_with(Instant::now).elapsed() >= CLOSE_GRACE
            {
                let _ = lock(&self.child).kill();
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        if status.success() || self.closing.load(Ordering::SeqCst) {
            self.record.mark_ready();
            return None;
        }
        // Lets the reader take what was written just before the exit.
        std::thread::sleep(Duration::from_millis(50));
        let message = last_message(&String::from_utf8_lossy(&lock(stderr)));
        Some(message.map_or_else(
            || format!("The SPICE viewer ended unexpectedly ({status})"),
            |message| format!("The SPICE viewer ended with an error: {message}"),
        ))
    }
}

/// The last line that is not one of the warnings that GTK programs always write.
fn last_message(stderr: &str) -> Option<String> {
    stderr
        .lines()
        .map(str::trim)
        .rfind(|line| {
            !line.is_empty()
                && !["-WARNING **", "-CRITICAL **", "-Message:", "-DEBUG:"]
                    .iter()
                    .any(|noise| line.contains(noise))
        })
        .map(|line| line.chars().take(300).collect())
}

/// The viewers that are open.
#[derive(Default)]
pub(crate) struct SpiceViewers(Arc<Mutex<HashMap<String, Arc<Viewer>>>>);

impl SpiceViewers {
    pub(crate) async fn start(
        &self,
        vault: &VaultState,
        input: SpiceStartInput,
        on_event: impl Fn(SpiceEvent) + Send + 'static,
    ) -> Result<StartedDesktopSession, String> {
        // Before anything that takes time or is saved.
        let viewer = tokio::task::spawn_blocking(find_remote_viewer)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| NO_VIEWER.to_string())?;
        let target = Box::pin(resolve_target(vault, input)).await?;
        let file = build_vv_file(&target.config)
            .map(|contents| PrivateFile::create(&contents))
            .transpose()
            .map_err(|e| format!("Could not write the file for the SPICE viewer: {e}"))?;
        let record = SessionRecord::default().with_history(Some(target.history));
        let mut command = viewer_command(&viewer, &target.config, file.as_ref().map(|f| &*f.0))?;
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start the SPICE viewer: {e}"))?;

        let stderr = Arc::new(Mutex::new(Vec::new()));
        if let Some(pipe) = child.stderr.take() {
            let stderr = Arc::clone(&stderr);
            std::thread::spawn(move || keep_last(pipe, &stderr));
        }
        let open = Arc::new(Viewer {
            child: Mutex::new(child),
            file: Mutex::new(file),
            closing: AtomicBool::new(false),
            record,
        });
        let session_id = Uuid::new_v4().to_string();
        lock(&self.0).insert(session_id.clone(), Arc::clone(&open));

        let (viewers, id) = (Arc::clone(&self.0), session_id.clone());
        std::thread::spawn(move || {
            let error = open.wait(&stderr);
            lock(&open.file).take();
            lock(&viewers).remove(&id);
            // First, so that the frontend finds the end in the history.
            open.record.finish(None, error.clone());
            on_event(SpiceEvent::Ended { error });
        });

        Ok(StartedDesktopSession {
            session_id,
            title: target.title,
            protocol: "spice".to_string(),
            target_preview: target.preview,
            vault_warning: target.vault_warning,
        })
    }

    /// Closes a viewer. Does nothing for a session that is not one.
    pub(crate) fn close(&self, session_id: &str) {
        let viewer = lock(&self.0).get(session_id).cloned();
        if let Some(viewer) = viewer {
            viewer.close();
        }
    }

    /// Closes every viewer when Nook quits, without waiting for them.
    pub(crate) fn close_all(&self) {
        for (_, viewer) in lock(&self.0).drain() {
            viewer.close();
            lock(&viewer.file).take();
            viewer.record.mark_ready();
            viewer.record.finish(None, None);
        }
    }
}

/// Reads what the viewer writes, so that it never waits, and keeps the end of it.
fn keep_last(mut pipe: impl std::io::Read, kept: &Mutex<Vec<u8>>) {
    let mut buf = [0u8; 1024];
    while let Ok(n @ 1..) = pipe.read(&mut buf) {
        let mut kept = lock(kept);
        kept.extend_from_slice(&buf[..n]);
        let excess = kept.len().saturating_sub(8192);
        kept.drain(..excess);
    }
}

struct Target {
    title: String,
    preview: String,
    config: SpiceClientConfig,
    history: ConnectionHistoryEntry,
    vault_warning: Option<String>,
}

async fn resolve_target(vault: &VaultState, input: SpiceStartInput) -> Result<Target, String> {
    let typed = input
        .password
        .filter(|password| !password.expose_secret().is_empty());
    let Some(id) = &input.connection_id else {
        let host = input.host.trim().to_string();
        if host.is_empty() {
            return Err("Host cannot be empty".to_string());
        }
        let port = if input.port == 0 { 5900 } else { input.port };
        let mut config = SpiceClientConfig::new(host.clone()).with_port(port);
        config.password = typed;
        let settings = ConfigManager::new()
            .ok()
            .and_then(|cm| cm.load_settings().ok())
            .unwrap_or_default();
        crate::port_check::check_port(&settings, &host, port).await?;
        let protocol = "spice".to_string();
        return Ok(Target {
            preview: preview(&config),
            history: ConnectionHistoryEntry::new_quick_connect(host.clone(), port, protocol, None),
            title: host,
            config,
            vault_warning: None,
        });
    };

    let resolved = resolve_desktop_connection(id)?;
    let conn = &resolved.connection;
    let mut config = client_config(conn)?;
    // Through a proxy the address only has a meaning for the proxy.
    if !conn.skip_port_check && config.proxy.is_none() && config.unix_socket_path.is_none() {
        crate::port_check::check_port(&resolved.settings, &config.host, config.port).await?;
    }
    let mut vault_warning = None;
    config.password = match typed {
        Some(password) => {
            if input.save_password_to_vault {
                let (username, domain) = (resolved.effective_username, resolved.effective_domain);
                let saving = vault.store_for_connection(id, username, password.clone(), domain);
                vault_warning = Box::pin(saving).await.err();
            }
            Some(password)
        }
        None if input.use_vault_credentials => {
            let found = vault.resolve_for_connection(conn, &resolved.groups, &resolved.settings);
            let found = Box::pin(found).await.ok().flatten();
            found.and_then(|credentials| credentials.password)
        }
        None => None,
    };
    Ok(Target {
        title: conn.name.clone(),
        preview: preview(&config),
        config,
        history: resolved.history_entry,
        vault_warning,
    })
}

fn preview(config: &SpiceClientConfig) -> String {
    rustconn_core::spice_client::build_spice_uri(
        config.unix_socket_path.as_deref(),
        config.tls_enabled,
        &config.host,
        config.port,
    )
}

/// What the viewer needs to know of a saved connection, without its password.
fn client_config(conn: &Connection) -> Result<SpiceClientConfig, String> {
    let mut config = SpiceClientConfig::new(conn.host.trim()).with_port(conn.port);
    let ProtocolConfig::Spice(spice) = &conn.protocol_config else {
        return Ok(config);
    };
    config.unix_socket_path = spice.unix_socket_path.clone();
    if spice.jump_host_id.is_some() && config.unix_socket_path.is_none() {
        return Err("This connection is set to go through an SSH server, which Nook cannot do for SPICE. Turn that off in its protocol settings.".to_string());
    }
    config.tls_enabled = spice.tls_enabled;
    config.skip_cert_verify =
        spice.skip_cert_verify && crate::policy::current().allows_ignoring_certificates();
    // Before it had a field of its own, the importer kept the subject in a tag.
    config.host_subject = spice.host_subject.clone().or_else(|| {
        let mut subjects = conn
            .tags
            .iter()
            .filter_map(|t| t.strip_prefix("host-subject:"));
        subjects.next().map(str::to_string)
    });
    if let Some(ca) = given(spice.ca_cert_path.as_deref())
        && spice.tls_enabled
        && config.unix_socket_path.is_none()
    {
        let is_pem = std::fs::read_to_string(&ca).is_ok_and(|s| s.contains("-----BEGIN"));
        if !is_pem {
            return Err(format!(
                "The CA certificate '{}' is missing or is not a PEM file",
                ca.display()
            ));
        }
        config.ca_cert_path = Some(ca);
    }
    config.proxy = spice.proxy.clone().filter(|p| !p.trim().is_empty());
    config.usb_redirection = spice.usb_redirection;
    config.image_compression = match spice.image_compression.unwrap_or_default() {
        SpiceImageCompression::Auto => SpiceCompression::Auto,
        SpiceImageCompression::Off => SpiceCompression::Off,
        SpiceImageCompression::Glz => SpiceCompression::Glz,
        SpiceImageCompression::Lz => SpiceCompression::Lz,
        SpiceImageCompression::Quic => SpiceCompression::Quic,
    };
    // The viewer shares one folder.
    if let Some(folder) = spice.shared_folders.first() {
        let path = crate::expand_home(&folder.local_path.to_string_lossy());
        if !path.is_dir() {
            return Err(format!(
                "The shared folder '{}' does not exist",
                path.display()
            ));
        }
        config.shared_folders = vec![SpiceSharedFolder::new(path, folder.share_name.clone())];
    }
    Ok(config)
}

fn given(path: Option<&Path>) -> Option<PathBuf> {
    path.filter(|p| !p.as_os_str().is_empty())
        .map(|p| crate::expand_home(&p.to_string_lossy()))
}

/// The command that opens `file`, or the socket of the connection when there is none.
fn viewer_command(
    viewer: &str,
    config: &SpiceClientConfig,
    file: Option<&Path>,
) -> Result<Command, String> {
    let on_host = viewer.strip_prefix(HOST_VIEWER_PREFIX);
    let mut command = if let Some(name) = on_host {
        let mut command = Command::new("flatpak-spawn");
        command.args(["--host", "--watch-bus", name]);
        command
    } else {
        Command::new(viewer)
    };
    if let Some(file) = file {
        let file = if on_host.is_some() {
            rustconn_core::flatpak::host_visible_path(file).ok_or_else(|| {
                "The SPICE viewer cannot read files of Nook from outside its sandbox".to_string()
            })?
        } else {
            file.to_path_buf()
        };
        command.args(build_spice_extra_flags(config)).arg(file);
    } else {
        command.args(build_spice_viewer_args(config));
    }
    if let Some(app_dir) = std::env::var("APPDIR").ok().filter(|dir| !dir.is_empty()) {
        for (name, value) in std::env::vars_os() {
            let Ok(value) = value.into_string() else {
                continue;
            };
            match without_dir(&value, &app_dir) {
                Some(rest) if rest.is_empty() => command.env_remove(name),
                Some(rest) => command.env(name, rest),
                None => continue,
            };
        }
    }
    Ok(command)
}

/// A list of paths without those in `dir`, if it has any. An AppImage points GTK at its own
/// libraries, which a program of the system cannot use.
fn without_dir(list: &str, dir: &str) -> Option<String> {
    list.contains(dir).then(|| {
        let others: Vec<&str> = list.split(':').filter(|p| !p.contains(dir)).collect();
        others.join(":")
    })
}

/// The SPICE settings of the connection form.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of the form"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SpiceOptionsDto {
    pub(crate) tls: bool,
    pub(crate) ca_cert: String,
    pub(crate) skip_cert_verify: bool,
    pub(crate) host_subject: String,
    pub(crate) proxy: String,
    pub(crate) unix_socket: String,
    pub(crate) usb_redirection: bool,
    pub(crate) shared_folder: String,
    pub(crate) compression: SpiceImageCompression,
    /// Set by an import. Nook has no such tunnel, so the form can only turn it off.
    pub(crate) through_ssh: bool,
}

fn shown(path: Option<&PathBuf>) -> String {
    path.map_or_else(String::new, |p| p.to_string_lossy().into_owned())
}

impl From<&SpiceConfig> for SpiceOptionsDto {
    fn from(spice: &SpiceConfig) -> Self {
        Self {
            tls: spice.tls_enabled,
            ca_cert: shown(spice.ca_cert_path.as_ref()),
            skip_cert_verify: spice.skip_cert_verify,
            host_subject: spice.host_subject.clone().unwrap_or_default(),
            proxy: spice.proxy.clone().unwrap_or_default(),
            unix_socket: shown(spice.unix_socket_path.as_ref()),
            usb_redirection: spice.usb_redirection,
            shared_folder: shown(spice.shared_folders.first().map(|f| &f.local_path)),
            compression: spice.image_compression.unwrap_or_default(),
            through_ssh: spice.jump_host_id.is_some(),
        }
    }
}

impl SpiceOptionsDto {
    /// Changes in `spice` what the form shows. The rest stays, because an export can need it.
    pub(crate) fn apply(&self, spice: &mut SpiceConfig) {
        let text = |value: &str| Some(value.trim().to_string()).filter(|v| !v.is_empty());
        let was = Self::from(&*spice);
        spice.tls_enabled = self.tls;
        spice.ca_cert_path = text(&self.ca_cert).map(PathBuf::from);
        spice.skip_cert_verify = self.skip_cert_verify;
        spice.host_subject = text(&self.host_subject);
        spice.proxy = text(&self.proxy);
        spice.unix_socket_path = text(&self.unix_socket).map(PathBuf::from);
        spice.usb_redirection = self.usb_redirection;
        if self.compression != was.compression {
            spice.image_compression = Some(self.compression);
        }
        if !self.through_ssh {
            spice.jump_host_id = None;
        }
        if self.shared_folder != was.shared_folder {
            let folder = text(&self.shared_folder).map(PathBuf::from);
            spice.shared_folders = folder
                .map(|local_path| rustconn_core::models::SharedFolder {
                    share_name: local_path.file_name().map_or_else(
                        || "Nook".to_string(),
                        |name| name.to_string_lossy().into_owned(),
                    ),
                    local_path,
                })
                .into_iter()
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustconn_core::models::SharedFolder;

    fn connection(spice: SpiceConfig) -> Connection {
        Connection::new(
            "VM".to_string(),
            "vm.example.com".to_string(),
            5901,
            ProtocolConfig::Spice(spice),
        )
    }

    fn args(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_settings_of_a_connection_reach_the_viewer() {
        let dir = std::env::temp_dir().join(format!("nook-spice-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let ca = dir.join("ca.pem");
        let spice = SpiceConfig {
            tls_enabled: true,
            ca_cert_path: Some(ca.clone()),
            proxy: Some("http://proxy.example.com:3128".to_string()),
            image_compression: Some(SpiceImageCompression::Glz),
            usb_redirection: true,
            shared_folders: vec![SharedFolder {
                local_path: dir.clone(),
                share_name: "share".to_string(),
            }],
            ..SpiceConfig::default()
        };
        let mut conn = connection(spice);
        conn.tags = vec!["host-subject:O=Example,CN=vm".to_string()];
        assert!(client_config(&conn).is_err_and(|e| e.contains("PEM")));

        std::fs::write(&ca, "-----BEGIN CERTIFICATE-----\nAA\n").expect("ca");
        let config = client_config(&conn).expect("config");
        let file = build_vv_file(&config).expect("file");
        for line in [
            "host=vm.example.com",
            "tls-port=5901",
            "host-subject=O=Example,CN=vm",
            "proxy=http://proxy.example.com:3128",
        ] {
            assert!(file.lines().any(|l| l == line), "{line} in {file}");
        }
        assert!(file.contains("ca=-----BEGIN"));
        let command = viewer_command("viewer", &config, Some(Path::new("/x.vv"))).expect("command");
        let args = args(&command);
        assert_eq!(args.last().map(String::as_str), Some("/x.vv"));
        assert!(args.contains(&"--spice-preferred-compression=glz".to_string()));
        assert!(args.contains(&"--spice-usbredir-auto-redirect-filter".to_string()));
        assert!(args.contains(&dir.to_string_lossy().into_owned()));

        let ProtocolConfig::Spice(spice) = &mut conn.protocol_config else {
            unreachable!()
        };
        spice.shared_folders[0].local_path = dir.join("gone");
        assert!(client_config(&conn).is_err_and(|e| e.contains("does not exist")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_socket_needs_no_file_and_a_tunnel_is_refused() {
        let mut spice = SpiceConfig {
            jump_host_id: Some(Uuid::new_v4()),
            ..SpiceConfig::default()
        };
        assert!(client_config(&connection(spice.clone())).is_err_and(|e| e.contains("SSH")));

        spice.unix_socket_path = Some("/run/vm.sock".into());
        let config = client_config(&connection(spice)).expect("config");
        assert!(build_vv_file(&config).is_none());
        let command = viewer_command("viewer", &config, None).expect("command");
        assert!(args(&command).contains(&"spice+unix:///run/vm.sock".to_string()));
    }

    #[test]
    fn the_form_leaves_what_it_does_not_show() {
        let folder = |name: &str| SharedFolder {
            local_path: format!("/srv/{name}").into(),
            share_name: format!("{name} share"),
        };
        let original = SpiceConfig {
            clipboard_enabled: false,
            show_local_cursor: false,
            jump_host_id: Some(Uuid::new_v4()),
            shared_folders: vec![folder("one"), folder("two")],
            ..SpiceConfig::default()
        };
        let mut spice = original.clone();
        let mut form = SpiceOptionsDto::from(&spice);
        form.apply(&mut spice);
        assert_eq!(spice, original);

        form.shared_folder = "/srv/three".to_string();
        form.through_ssh = false;
        form.proxy = "  ".to_string();
        form.apply(&mut spice);
        assert_eq!(spice.shared_folders.len(), 1);
        assert_eq!(spice.shared_folders[0].share_name, "three");
        assert_eq!(spice.jump_host_id, None);
        assert_eq!(spice.proxy, None);
        assert!(!spice.clipboard_enabled);
    }

    #[test]
    fn the_reason_skips_the_warnings_of_gtk() {
        let stderr = "\n(remote-viewer:7): Gtk-WARNING **: 10:00:00: no theme\nCannot open display\n\
                      (remote-viewer:7): GLib-GObject-CRITICAL **: 10:00:00: ref\n";
        assert_eq!(last_message(stderr).as_deref(), Some("Cannot open display"));
        assert_eq!(last_message("(x:1): Gtk-WARNING **: y\n"), None);
    }

    #[test]
    fn the_paths_of_an_appimage_are_left_out() {
        let list = "/tmp/.mount_a/usr/lib:/usr/lib";
        assert_eq!(
            without_dir(list, "/tmp/.mount_a").as_deref(),
            Some("/usr/lib")
        );
        assert_eq!(
            without_dir("/tmp/.mount_a/x", "/tmp/.mount_a").as_deref(),
            Some("")
        );
        assert_eq!(without_dir("/usr/lib", "/tmp/.mount_a"), None);
    }

    /// Runs `launches_the_viewer_of_the_path` in a process with a home, a configuration and a
    /// `PATH` of its own, where the only viewer is a script.
    #[cfg(unix)]
    #[test]
    fn opens_a_saved_connection_in_the_viewer() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = std::env::temp_dir().join(format!("nook-spice-{}", Uuid::new_v4()));
        for name in ["bin", "home", "config", "run"] {
            std::fs::create_dir_all(dir.join(name)).expect("dir");
        }
        let script = dir.join("bin/remote-viewer");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > \"$OUT/args\"\n\
             for last; do :; done\n\
             ls -l \"$last\" > \"$OUT/mode\"\n\
             cp \"$last\" \"$OUT/file\"\n\
             grep -q 'port=5999' \"$last\" && { echo 'Unable to connect' >&2; exit 1; }\n\
             touch \"$OUT/ready\"\n\
             exec sleep 30\n",
        )
        .expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");

        let path = format!("{}:/usr/bin:/bin", dir.join("bin").display());
        let output = Command::new(std::env::current_exe().expect("exe"))
            .args(["--exact", "--ignored", "--nocapture"])
            .arg("spice_viewer::tests::launches_the_viewer_of_the_path")
            .env("PATH", path)
            .env("HOME", dir.join("home"))
            .env("XDG_RUNTIME_DIR", dir.join("run"))
            .env("RUSTCONN_CONFIG_DIR", dir.join("config"))
            .env("OUT", &dir)
            .output()
            .expect("test process");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "started by opens_a_saved_connection_in_the_viewer, with an environment of its own"]
    async fn launches_the_viewer_of_the_path() {
        let out = PathBuf::from(std::env::var_os("OUT").expect("OUT"));
        let read = |name: &str| std::fs::read_to_string(out.join(name)).expect("output");
        let secret_files = || std::fs::read_dir(out.join("run")).expect("run").count();
        // Something must answer the check of the port.
        let server = std::net::TcpListener::bind("127.0.0.1:0").expect("server");
        let port = server.local_addr().expect("address").port();

        let cm = ConfigManager::new().expect("config");
        assert_eq!(cm.config_dir(), out.join("config"));
        let mut conn = connection(SpiceConfig::default());
        conn.host = "127.0.0.1".to_string();
        conn.port = port;
        let mut closed = connection(SpiceConfig::default());
        closed.host = "127.0.0.1".to_string();
        closed.port = 5999;
        closed.skip_port_check = true;
        cm.save_connections(&[conn.clone(), closed.clone()])
            .expect("save");

        let input = |conn: &Connection| SpiceStartInput {
            connection_id: Some(conn.id.to_string()),
            host: String::new(),
            port: 0,
            password: Some(SecretString::from("s3cret pass")),
            use_vault_credentials: false,
            save_password_to_vault: false,
        };
        let (viewers, vault) = (SpiceViewers::default(), VaultState::new());
        let (tx, rx) = std::sync::mpsc::channel();
        let ended = || {
            let SpiceEvent::Ended { error } =
                rx.recv_timeout(Duration::from_secs(20)).expect("the end");
            error
        };

        let sender = tx.clone();
        let started = viewers
            .start(&vault, input(&conn), move |e| {
                let _ = sender.send(e);
            })
            .await
            .expect("start");
        assert_eq!(started.target_preview, format!("spice://127.0.0.1:{port}"));
        let begun = Instant::now();
        while !out.join("ready").exists() {
            assert!(begun.elapsed() < Duration::from_secs(20), "no viewer");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!read("args").contains("s3cret"));
        assert!(read("file").contains("password=s3cret\\spass\n"));
        assert!(read("file").contains(&format!("\nport={port}\n")));
        assert!(read("mode").starts_with("-rw-------"));
        assert_eq!(secret_files(), 1);

        viewers.close(&started.session_id);
        assert_eq!(ended(), None);
        assert_eq!(secret_files(), 0);

        // One that fails says why, also in the history.
        viewers
            .start(&vault, input(&closed), move |e| {
                let _ = tx.send(e);
            })
            .await
            .expect("start");
        let error = ended().expect("error");
        assert!(error.ends_with("Unable to connect"), "{error}");
        assert_eq!(secret_files(), 0);
        let history = cm.load_history().expect("history");
        assert_eq!(history.len(), 2);
        assert!(history[0].successful);
        assert!(!history[1].successful);
        assert_eq!(history[1].error_message.as_ref(), Some(&error));

        // Nothing is started when nobody answers, or without a viewer.
        drop(server);
        let refused = viewers.start(&vault, input(&conn), |_| {}).await;
        assert!(refused.is_err_and(|e| e.contains("refuses connections")));
        std::fs::remove_file(out.join("bin/remote-viewer")).expect("uninstall");
        if find_remote_viewer().is_none() {
            let missing = viewers.start(&vault, input(&conn), |_| {}).await;
            assert_eq!(missing.expect_err("no viewer"), NO_VIEWER);
        }
    }
}
