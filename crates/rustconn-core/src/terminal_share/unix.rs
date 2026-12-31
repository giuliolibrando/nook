//! The transport of [`super`] on macOS and Linux: a Unix socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use super::{
    ACCEPT_POLL, ConfirmCheck, Handler, IO_TIMEOUT, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Peer,
    Request, Response, ShareError, USER_ANSWER_TIMEOUT,
};

/// The id of RustConn's Flatpak, under which a Flatpak window serves.
const FLATPAK_APP_ID: &str = "io.github.giuliolibrando.nook";

/// The socket of the RustConn instance that uses `config_dir_override` (the
/// `--config-dir` of the window, the `--config` of the CLI), or the default
/// configuration when `None`.
///
/// Another configuration directory runs another window, so it gets its own
/// socket, named after a digest of the directory.
///
/// # Errors
///
/// [`ShareError::Unsafe`] when the directory cannot be made private to this
/// user, [`ShareError::Io`] when it cannot be created.
pub fn socket_path(config_dir_override: Option<&Path>) -> Result<PathBuf, ShareError> {
    let dir = socket_dir()?;
    let name = match config_dir_override {
        None => "ai-terminals.sock".to_string(),
        Some(config) => {
            let config = config
                .canonicalize()
                .unwrap_or_else(|_| config.to_path_buf());
            let digest =
                ring::digest::digest(&ring::digest::SHA256, config.as_os_str().as_encoded_bytes());
            let hex = hex::encode(&digest.as_ref()[..6]);
            format!("ai-terminals-{hex}.sock")
        }
    };
    Ok(dir.join(name))
}

/// `$XDG_RUNTIME_DIR/nook`, or `/tmp/nook-<uid>` without one (macOS):
/// a directory only this user can enter, checked before every use so that a
/// directory someone else made in its place is never trusted.
fn socket_dir() -> Result<PathBuf, ShareError> {
    let uid = nix::unistd::getuid().as_raw();
    let dir = choose_dir(
        runtime_dir().as_deref(),
        std::env::var("FLATPAK_ID").ok().as_deref(),
        uid,
    );
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    check_private_dir(&dir, uid)?;
    Ok(dir)
}

/// `$XDG_RUNTIME_DIR`, when it is set and a directory.
fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
}

/// Where the socket goes: `<runtime>/nook`; in a Flatpak (`flatpak_id`),
/// `<runtime>/app/<flatpak_id>/nook`, which Flatpak shares between the
/// app's instances (the window and `flatpak run --command=rustconn-cli`); and
/// without a runtime directory (macOS), `/tmp/nook-<uid>`.
fn choose_dir(runtime: Option<&Path>, flatpak_id: Option<&str>, uid: u32) -> PathBuf {
    match (runtime, flatpak_id.filter(|id| is_app_id(id))) {
        (Some(runtime), Some(id)) => runtime.join("app").join(id).join("nook"),
        (Some(runtime), None) => runtime.join("nook"),
        (None, _) => PathBuf::from(format!("/tmp/nook-{uid}")),
    }
}

/// A Flatpak app id such as `io.github.giuliolibrando.nook`: dotted names of
/// letters, digits, `_` and `-`, so it cannot step out of `app/`.
fn is_app_id(id: &str) -> bool {
    id.split('.').count() >= 2
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// Outside a Flatpak, the directory a Flatpak window of RustConn serves from,
/// so that a `rustconn-cli` installed on the host finds it.
fn flatpak_dir_from_host(runtime: Option<&Path>, flatpak_id: Option<&str>) -> Option<PathBuf> {
    if flatpak_id.is_some() {
        return None;
    }
    runtime.map(|runtime| runtime.join("app").join(FLATPAK_APP_ID).join("nook"))
}

/// The socket a client should talk to: [`socket_path`], or, when nothing is
/// there and RustConn runs as a Flatpak, the socket of the Flatpak window.
///
/// # Errors
///
/// As [`socket_path`].
pub fn client_socket_path(config_dir_override: Option<&Path>) -> Result<PathBuf, ShareError> {
    let path = socket_path(config_dir_override)?;
    if path.exists() {
        return Ok(path);
    }
    let uid = nix::unistd::getuid().as_raw();
    let flatpak = flatpak_dir_from_host(
        runtime_dir().as_deref(),
        std::env::var("FLATPAK_ID").ok().as_deref(),
    )
    .filter(|dir| check_private_dir(dir, uid).is_ok())
    .and_then(|dir| path.file_name().map(|name| dir.join(name)))
    .filter(|candidate| candidate.exists());
    Ok(flatpak.unwrap_or(path))
}

/// The directory is a real directory (not a link), owned by `uid`, and closed
/// to everyone else.
fn check_private_dir(dir: &Path, uid: u32) -> Result<(), ShareError> {
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(ShareError::Unsafe(format!(
            "{} is not a directory",
            dir.display()
        )));
    }
    if meta.uid() != uid {
        return Err(ShareError::Unsafe(format!(
            "{} belongs to another user",
            dir.display()
        )));
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err(ShareError::Unsafe(format!(
            "{} can be entered by other users",
            dir.display()
        )));
    }
    Ok(())
}

/// Sends `request` to the window that serves `path` and returns its answer.
///
/// # Errors
///
/// [`ShareError::NotServing`] when nothing listens there, or the I/O or
/// protocol error of the exchange.
pub fn request(path: &Path, request: &Request) -> Result<Response, ShareError> {
    let mut stream = match UnixStream::connect(path) {
        Ok(stream) => stream,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Err(ShareError::NotServing);
        }
        Err(e) => return Err(e.into()),
    };
    let wait = if request.may_ask_user() {
        USER_ANSWER_TIMEOUT + IO_TIMEOUT
    } else {
        IO_TIMEOUT
    };
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(stream.take(MAX_RESPONSE_BYTES)).read_line(&mut answer)?;
    Ok(serde_json::from_str(&answer)?)
}

impl Peer {
    /// The program at the other end of `stream`.
    #[must_use]
    pub fn of(stream: &UnixStream) -> Self {
        let pid = peer_pid(stream);
        Self {
            program: pid.and_then(program_of),
            pid,
        }
    }
}

/// The process id at the other end of `stream`, when the system gives one
/// that means something here (not 0, as for a process in another PID
/// namespace).
fn peer_pid(stream: &UnixStream) -> Option<i32> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let pid = nix::sys::socket::getsockopt(stream, nix::sys::socket::sockopt::PeerCredentials)
        .ok()
        .map(|cred| cred.pid());
    #[cfg(target_vendor = "apple")]
    let pid = nix::sys::socket::getsockopt(stream, nix::sys::socket::sockopt::LocalPeerPid).ok();
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    let pid: Option<i32> = {
        let _ = stream;
        None
    };
    pid.filter(|pid| *pid > 0)
}

/// The executable of process `pid`.
fn program_of(pid: i32) -> Option<PathBuf> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        std::fs::read_link(format!("/proc/{pid}/exe")).ok()
    }
    #[cfg(target_vendor = "apple")]
    {
        // `ps` prints the path the process was started from, as the kernel
        // keeps it; there is no safe call for it in the standard library.
        let output = std::process::Command::new("/bin/ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        path.is_absolute().then_some(path)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", target_vendor = "apple")))]
    {
        let _ = pid;
        None
    }
}

/// A running socket server. Dropping it stops the server and removes the
/// socket file.
pub struct Server {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Listens on `path` and answers each connection through `handler`, one
    /// request per connection, each on a thread of its own, so a question
    /// left open to the user holds up no other request.
    ///
    /// A stale socket file left by a window that crashed is replaced; one that
    /// another running window still serves is not.
    ///
    /// # Errors
    ///
    /// The I/O error of binding the socket, or [`std::io::ErrorKind::AddrInUse`]
    /// when another window serves it.
    pub fn start(path: PathBuf, handler: Handler) -> std::io::Result<Self> {
        Self::start_checking(path, handler, Peer::is_rustconn_cli)
    }

    /// [`Server::start`], with `may_confirm` deciding for which programs the
    /// window asks the user to confirm an action.
    ///
    /// # Errors
    ///
    /// As [`Server::start`].
    pub fn start_checking(
        path: PathBuf,
        handler: Handler,
        may_confirm: ConfirmCheck,
    ) -> std::io::Result<Self> {
        if UnixStream::connect(&path).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "another RustConn window serves this socket",
            ));
        }
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("ai-terminal-share".to_string())
            .spawn(move || accept_loop(&listener, &stopping, &handler, may_confirm))?;
        Ok(Self {
            path,
            stop,
            thread: Some(thread),
        })
    }

    /// Where the server listens.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Server {
    /// Removes the socket and tells the thread to stop, without waiting for
    /// it: the window may drop the server while answering a request the
    /// thread is waiting on, and waiting here would hold both. The thread
    /// finishes that request (with an error, the window having gone on) and
    /// stops within [`ACCEPT_POLL`]; nothing can connect to it meanwhile.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::fs::remove_file(&self.path);
        drop(self.thread.take());
    }
}

fn accept_loop(
    listener: &UnixListener,
    stop: &AtomicBool,
    handler: &Handler,
    may_confirm: ConfirmCheck,
) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let handler = Arc::clone(handler);
                let spawned = std::thread::Builder::new()
                    .name("ai-terminal-request".to_string())
                    .spawn(move || {
                        if let Err(e) = serve_one(&stream, &handler, may_confirm) {
                            tracing::debug!(%e, "AI terminal share: a request failed");
                        }
                    });
                if let Err(e) = spawned {
                    tracing::warn!(%e, "AI terminal share: no thread for a request");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(e) => {
                tracing::warn!(%e, "AI terminal share: accept failed");
                std::thread::sleep(ACCEPT_POLL);
            }
        }
    }
}

fn serve_one(
    stream: &UnixStream,
    handler: &Handler,
    may_confirm: ConfirmCheck,
) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let response = if peer_is_this_user(stream) {
        let mut line = String::new();
        BufReader::new(stream.take(MAX_REQUEST_BYTES)).read_line(&mut line)?;
        match serde_json::from_str::<Request>(&line) {
            Ok(request) => {
                let peer = Peer::of(stream);
                if matches!(request, Request::Confirm { .. }) && !may_confirm(&peer) {
                    tracing::warn!(
                        program = %peer.describe(),
                        "AI terminal share: a confirmation not asked by rustconn-cli"
                    );
                    Response::Unverified {
                        message: format!(
                            "RustConn asks the user only for rustconn-cli, and this \
                             request came from {}",
                            peer.describe()
                        ),
                    }
                } else {
                    handler(request, &peer)
                }
            }
            Err(e) => Response::Error {
                message: format!("not a request: {e}"),
            },
        }
    } else {
        Response::Error {
            message: "only the user running RustConn may read its terminals".to_string(),
        }
    };
    let mut out = serde_json::to_vec(&response).map_err(std::io::Error::other)?;
    out.push(b'\n');
    let mut writer = stream;
    writer.write_all(&out)
}

/// Whether the process at the other end runs as this user. The directory
/// already keeps others out; this is the second lock.
fn peer_is_this_user(stream: &UnixStream) -> bool {
    let me = nix::unistd::getuid().as_raw();
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        nix::sys::socket::getsockopt(stream, nix::sys::socket::sockopt::PeerCredentials)
            .is_ok_and(|cred| cred.uid() == me)
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        nix::unistd::getpeereid(stream).is_ok_and(|(uid, _)| uid.as_raw() == me)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::{ConfirmAction, MAX_SEND_BYTES, SharedTerminal};
    use super::*;

    fn handler() -> Handler {
        Arc::new(|request, _peer| match request {
            Request::List => Response::Terminals {
                terminals: vec![SharedTerminal {
                    id: "1".to_string(),
                    name: "web".to_string(),
                    protocol: "ssh".to_string(),
                    writable: false,
                    ended: false,
                }],
            },
            Request::Read { session, lines } => Response::Error {
                message: format!("{session} {lines:?}"),
            },
            Request::Send { session, text, .. } => Response::Error {
                message: format!("{session} {}", text.len()),
            },
            other @ (Request::ListConnections { .. } | Request::Open { .. }) => Response::Error {
                message: format!("{other:?}"),
            },
            Request::Confirm { action } => Response::Answer {
                allowed: matches!(action, ConfirmAction::Open { .. }),
            },
        })
    }

    #[test]
    fn a_request_reaches_the_handler_and_comes_back() {
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .expect("dir");
        let path = dir.path().join("s.sock");
        let server = Server::start(path.clone(), handler()).expect("server");
        let mode = std::fs::metadata(&path)
            .expect("socket")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(matches!(
            request(&path, &Request::List),
            Ok(Response::Terminals { terminals }) if terminals.len() == 1
        ));
        let read = Request::Read {
            session: "web".to_string(),
            lines: Some(3),
        };
        assert!(matches!(
            request(&path, &read),
            Ok(Response::Error { message }) if message == "web Some(3)"
        ));
        // A second window does not take over a socket that is served.
        assert!(Server::start(path.clone(), handler()).is_err());
        drop(server);
        assert!(!path.exists());
        assert!(matches!(
            request(&path, &Request::List),
            Err(ShareError::NotServing)
        ));
    }

    #[test]
    fn a_question_to_the_user_holds_up_no_other_request() {
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .expect("dir");
        let path = dir.path().join("s.sock");
        let (asked, question) = std::sync::mpsc::channel();
        let (answer, answered) = std::sync::mpsc::channel::<()>();
        let answered = std::sync::Mutex::new(answered);
        let others = handler();
        // The user answers only after the other request has got its reply.
        let handler: Handler = Arc::new(move |request, peer| {
            if matches!(request, Request::Confirm { .. }) {
                let _ = asked.send(());
                let answered = answered.lock().expect("lock");
                return Response::Answer {
                    allowed: answered.recv_timeout(Duration::from_secs(20)).is_ok(),
                };
            }
            others(request, peer)
        });
        let _server = Server::start_checking(path.clone(), handler, |_| true).expect("server");
        let asking = {
            let path = path.clone();
            std::thread::spawn(move || {
                request(
                    &path,
                    &Request::Confirm {
                        action: ConfirmAction::Run {
                            command: "uptime".to_string(),
                            hosts: vec!["web".to_string()],
                        },
                    },
                )
            })
        };
        question
            .recv_timeout(Duration::from_secs(20))
            .expect("question");
        assert!(request(&path, &Request::List).is_ok());
        answer.send(()).expect("still asking");
        assert!(matches!(
            asking.join().expect("join"),
            Ok(Response::Answer { allowed: true })
        ));
        assert!(
            Request::Confirm {
                action: ConfirmAction::Open {
                    name: "web".to_string(),
                    detail: String::new()
                }
            }
            .may_ask_user()
        );
        assert!(!Request::List.may_ask_user());
    }

    #[test]
    fn a_stale_socket_is_replaced() {
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .expect("dir");
        let path = dir.path().join("s.sock");
        drop(UnixListener::bind(&path).expect("stale"));
        let _server = Server::start(path.clone(), handler()).expect("replaces it");
        assert!(request(&path, &Request::List).is_ok());
    }

    #[test]
    fn an_open_directory_is_refused() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        let uid = nix::unistd::getuid().as_raw();
        assert!(matches!(
            check_private_dir(dir.path(), uid),
            Err(ShareError::Unsafe(_))
        ));
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
            .expect("chmod");
        assert!(check_private_dir(dir.path(), uid).is_ok());
        assert!(matches!(
            check_private_dir(dir.path(), uid + 1),
            Err(ShareError::Unsafe(_))
        ));
    }

    #[test]
    fn each_configuration_gets_its_own_socket() {
        let default = socket_path(None).expect("default");
        let other = socket_path(Some(Path::new("/tmp/rc-other"))).expect("other");
        assert_ne!(default, other);
        assert_eq!(
            other,
            socket_path(Some(Path::new("/tmp/rc-other"))).expect("again")
        );
        assert!(other.as_os_str().len() < 100, "{}", other.display());
    }
    #[test]
    fn requests_and_responses_keep_their_wire_shape() {
        let read: Request =
            serde_json::from_str(r#"{"op":"read","session":"web","lines":10}"#).expect("read");
        assert_eq!(
            read,
            Request::Read {
                session: "web".to_string(),
                lines: Some(10)
            }
        );
        let list = serde_json::to_string(&Request::List).expect("list");
        assert_eq!(list, r#"{"op":"list"}"#);
        // A window from before writing existed answers without `writable`.
        let old: SharedTerminal =
            serde_json::from_str(r#"{"id":"1","name":"web","protocol":"ssh"}"#).expect("old");
        assert!(!old.writable);
    }

    #[test]
    fn the_longest_send_fits_in_a_request() {
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .expect("dir");
        let path = dir.path().join("s.sock");
        let _server = Server::start(path.clone(), handler()).expect("server");
        // Control characters are escaped six bytes each on the wire.
        let send = Request::Send {
            session: "web".to_string(),
            text: "\u{3}".repeat(MAX_SEND_BYTES),
            client: None,
        };
        let expected = format!("web {MAX_SEND_BYTES}");
        assert!(matches!(
            request(&path, &send),
            Ok(Response::Error { message }) if message == expected
        ));
    }

    fn peer(path: &str) -> Peer {
        Peer {
            program: Some(PathBuf::from(path)),
            pid: None,
        }
    }

    #[test]
    fn only_a_rustconn_cli_program_may_ask_for_a_confirmation() {
        assert!(peer("/usr/bin/rustconn-cli").is_rustconn_cli());
        assert!(peer("/home/u/.local/bin/rustconn-cli-dev").is_rustconn_cli());
        assert!(peer("/snap/rustconn/12/usr/bin/rustconn-cli").is_rustconn_cli());
        assert!(!peer("/usr/bin/rustconn").is_rustconn_cli());
        assert!(!peer("/usr/bin/python3").is_rustconn_cli());
        assert!(!peer("/tmp/rustconn-cli/evil").is_rustconn_cli());
        assert!(!peer("/usr/bin/rustconn-cli (deleted)").is_rustconn_cli());
        assert!(!Peer::default().is_rustconn_cli());
    }

    #[test]
    fn the_peer_is_the_program_that_connected() {
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .expect("dir");
        let path = dir.path().join("s.sock");
        let echo: Handler = Arc::new(|_request, peer| Response::Error {
            message: peer.describe(),
        });
        let _server = Server::start(path.clone(), echo).expect("server");
        let Response::Error { message } = request(&path, &Request::List).expect("answer") else {
            panic!("expected the peer back");
        };
        let me = std::env::current_exe().expect("exe");
        assert_eq!(
            Path::new(&message).file_name(),
            me.file_name(),
            "the server saw {message}"
        );
    }

    #[test]
    fn a_confirmation_from_another_program_is_not_shown() {
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .expect("dir");
        let path = dir.path().join("s.sock");
        // The default check: this test binary is not rustconn-cli.
        let _server = Server::start(path.clone(), handler()).expect("server");
        let answer = request(
            &path,
            &Request::Confirm {
                action: ConfirmAction::Open {
                    name: "web".to_string(),
                    detail: "SSH web.example".to_string(),
                },
            },
        )
        .expect("answer");
        let Response::Unverified { message } = answer else {
            panic!("expected Unverified, got {answer:?}");
        };
        assert!(message.contains("rustconn-cli"), "{message}");
        // Other requests still reach the window.
        assert!(matches!(
            request(&path, &Request::List),
            Ok(Response::Terminals { .. })
        ));
    }

    #[test]
    fn the_socket_directory_follows_flatpak_and_the_runtime_directory() {
        let run = Path::new("/run/user/1000");
        assert_eq!(
            choose_dir(Some(run), None, 1000),
            PathBuf::from("/run/user/1000/nook")
        );
        assert_eq!(
            choose_dir(Some(run), Some("io.github.giuliolibrando.nook"), 1000),
            PathBuf::from("/run/user/1000/app/io.github.giuliolibrando.nook/nook")
        );
        // A snap sets its own runtime directory, shared by its apps.
        assert_eq!(
            choose_dir(Some(Path::new("/run/user/1000/snap.rustconn")), None, 1000),
            PathBuf::from("/run/user/1000/snap.rustconn/nook")
        );
        assert_eq!(choose_dir(None, None, 501), PathBuf::from("/tmp/nook-501"));
        // An id that could leave app/ is not used.
        for bad in ["../..", "a/b.c", "single", "a..b", ""] {
            assert_eq!(
                choose_dir(Some(run), Some(bad), 1000),
                PathBuf::from("/run/user/1000/nook"),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_host_cli_looks_for_a_flatpak_window() {
        let run = Path::new("/run/user/1000");
        assert_eq!(
            flatpak_dir_from_host(Some(run), None),
            Some(PathBuf::from(
                "/run/user/1000/app/io.github.giuliolibrando.nook/nook"
            ))
        );
        assert_eq!(
            flatpak_dir_from_host(Some(run), Some("io.github.giuliolibrando.nook")),
            None
        );
        assert_eq!(flatpak_dir_from_host(None, None), None);
    }
}
