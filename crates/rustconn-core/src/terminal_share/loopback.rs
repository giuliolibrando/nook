//! The transport of [`super`] where there are no Unix sockets: TCP on the loopback address.
//!
//! Any user of the computer can connect to a loopback port, and any can listen on one that is
//! free. So the window writes its port and a random key to a file that only its user can read,
//! and both sides prove that they know the key before the request is sent. The key itself never
//! crosses the connection, and each proof is good for one connection only.
//!
//! On Windows the file is under the user's local application data, which other users cannot read.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{
    ACCEPT_POLL, ConfirmCheck, Handler, IO_TIMEOUT, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Peer,
    Request, Response, ShareError, USER_ANSWER_TIMEOUT,
};

/// The longest line of the greeting.
const MAX_HELLO_BYTES: u64 = 512;
/// How long a client waits for the port to answer: it is on this computer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// What the window leaves for its clients.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Address {
    port: u16,
    key: String,
}

impl Address {
    fn read(path: &Path) -> Result<Self, ShareError> {
        let text = std::fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ShareError::NotServing,
            _ => e.into(),
        })?;
        Ok(serde_json::from_slice(&text)?)
    }

    fn key(&self) -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, self.key.as_bytes())
    }
}

/// The first line of the client.
#[derive(Serialize, Deserialize)]
struct Hello {
    nonce: String,
}

/// The window's answer to it.
#[derive(Serialize, Deserialize)]
struct Welcome {
    nonce: String,
    proof: String,
}

/// A [`Request`], as the text that `proof` is about.
#[derive(Serialize, Deserialize)]
struct Signed {
    request: String,
    proof: String,
}

/// The words that a proof covers. `side` keeps one side from sending back the other's.
fn covered(side: &str, client: &str, server: &str, request: &str) -> Vec<u8> {
    [side, client, server, request].join("\n").into_bytes()
}

fn sign(key: &hmac::Key, message: &[u8]) -> String {
    hex::encode(hmac::sign(key, message).as_ref())
}

fn is_proof(key: &hmac::Key, message: &[u8], proof: &str) -> bool {
    hex::decode(proof).is_ok_and(|tag| hmac::verify(key, message, &tag).is_ok())
}

fn random_hex() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| std::io::Error::other("no random numbers"))?;
    Ok(hex::encode(bytes))
}

fn write_line(mut stream: &TcpStream, value: &impl Serialize) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    line.push(b'\n');
    stream.write_all(&line)
}

fn read_line<T: DeserializeOwned>(
    reader: &mut BufReader<&TcpStream>,
    limit: u64,
) -> std::io::Result<T> {
    let mut line = String::new();
    reader.take(limit).read_line(&mut line)?;
    serde_json::from_str(&line).map_err(std::io::Error::other)
}

/// The file with the address of the window that uses `config_dir_override`, or the default
/// configuration when `None`.
///
/// # Errors
///
/// [`ShareError::Unsafe`] when the user has no directory for application data,
/// [`ShareError::Io`] when it cannot be created.
pub fn socket_path(config_dir_override: Option<&Path>) -> Result<PathBuf, ShareError> {
    let dir = match config_dir_override {
        Some(dir) => dir.to_path_buf(),
        None => dirs::data_local_dir()
            .ok_or_else(|| ShareError::Unsafe("no application data directory".to_string()))?
            .join("nook"),
    };
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("ai-terminals.json"))
}

/// The file a client looks in, the same as [`socket_path`].
///
/// # Errors
///
/// As [`socket_path`].
pub fn client_socket_path(config_dir_override: Option<&Path>) -> Result<PathBuf, ShareError> {
    socket_path(config_dir_override)
}

/// Asks the window whose address is at `path`, and waits for its answer.
///
/// # Errors
///
/// [`ShareError::NotServing`] when no window serves it, or something else took its port;
/// [`ShareError::Io`] and [`ShareError::Protocol`] when the exchange fails.
pub fn request(path: &Path, request: &Request) -> Result<Response, ShareError> {
    let address = Address::read(path)?;
    let key = address.key();
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, address.port));
    let stream =
        TcpStream::connect_timeout(&at, CONNECT_TIMEOUT).map_err(|_| ShareError::NotServing)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut reader = BufReader::new(&stream);

    let nonce = random_hex()?;
    write_line(
        &stream,
        &Hello {
            nonce: nonce.clone(),
        },
    )?;
    let welcome: Welcome =
        read_line(&mut reader, MAX_HELLO_BYTES).map_err(|_| ShareError::NotServing)?;
    let expected = covered("window", &nonce, &welcome.nonce, "");
    if !is_proof(&key, &expected, &welcome.proof) {
        return Err(ShareError::NotServing);
    }

    let request_text = serde_json::to_string(request)?;
    let proof = sign(
        &key,
        &covered("client", &nonce, &welcome.nonce, &request_text),
    );
    write_line(
        &stream,
        &Signed {
            request: request_text,
            proof,
        },
    )?;
    if request.may_ask_user() {
        stream.set_read_timeout(Some(USER_ANSWER_TIMEOUT + IO_TIMEOUT))?;
    }
    let mut answer = String::new();
    reader.take(MAX_RESPONSE_BYTES).read_line(&mut answer)?;
    Ok(serde_json::from_str(&answer)?)
}

/// Serves requests until dropped.
pub struct Server {
    path: PathBuf,
    address: Address,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Listens on a free loopback port, and leaves its address at `path`.
    ///
    /// # Errors
    ///
    /// `AddrInUse` when another window serves this path, otherwise whatever the system says.
    pub fn start(path: PathBuf, handler: Handler) -> std::io::Result<Self> {
        Self::start_checking(path, handler, Peer::is_rustconn_cli)
    }

    /// As [`Self::start`], with a check of its own for who may ask the user. The program on the
    /// other side is not known here.
    ///
    /// # Errors
    ///
    /// As [`Self::start`].
    pub fn start_checking(
        path: PathBuf,
        handler: Handler,
        may_confirm: ConfirmCheck,
    ) -> std::io::Result<Self> {
        if request(&path, &Request::List).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "another window serves this address",
            ));
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let address = Address {
            port: listener.local_addr()?.port(),
            key: random_hex()?,
        };
        write_private(
            &path,
            &serde_json::to_vec(&address).map_err(std::io::Error::other)?,
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let key = address.key();
        let thread = std::thread::Builder::new()
            .name("ai-terminal-share".to_string())
            .spawn(move || accept_loop(&listener, &stopping, &handler, &key, may_confirm))?;
        Ok(Self {
            path,
            address,
            stop,
            thread: Some(thread),
        })
    }

    /// Where the address is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Another window may have left its own in the meantime.
        if Address::read(&self.path).is_ok_and(|a| a == self.address) {
            let _ = std::fs::remove_file(&self.path);
        }
        // The thread ends by itself: a request may be waiting for the user.
        drop(self.thread.take());
    }
}

/// Puts a new file in place of the one at `path`, readable by this user only.
fn write_private(path: &Path, text: &[u8]) -> std::io::Result<()> {
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text)
}

fn accept_loop(
    listener: &TcpListener,
    stop: &AtomicBool,
    handler: &Handler,
    key: &hmac::Key,
    may_confirm: ConfirmCheck,
) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let handler = Arc::clone(handler);
                let key = key.clone();
                let spawned = std::thread::Builder::new()
                    .name("ai-terminal-request".to_string())
                    .spawn(move || {
                        if let Err(e) = serve_one(&stream, &handler, &key, may_confirm) {
                            tracing::debug!(%e, "AI terminal share: a request failed");
                        }
                    });
                if let Err(e) = spawned {
                    tracing::warn!(%e, "AI terminal share: no thread for a request");
                }
            }
            Err(e) => {
                if e.kind() != std::io::ErrorKind::WouldBlock {
                    tracing::warn!(%e, "AI terminal share: accept failed");
                }
                std::thread::sleep(ACCEPT_POLL);
            }
        }
    }
}

fn serve_one(
    stream: &TcpStream,
    handler: &Handler,
    key: &hmac::Key,
    may_confirm: ConfirmCheck,
) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut reader = BufReader::new(stream);

    let hello: Hello = read_line(&mut reader, MAX_HELLO_BYTES)?;
    let nonce = random_hex()?;
    let proof = sign(key, &covered("window", &hello.nonce, &nonce, ""));
    write_line(
        stream,
        &Welcome {
            nonce: nonce.clone(),
            proof,
        },
    )?;

    // Twice the size: the request is a JSON text inside another.
    let signed: Signed = read_line(&mut reader, 2 * MAX_REQUEST_BYTES)?;
    let expected = covered("client", &hello.nonce, &nonce, &signed.request);
    if !is_proof(key, &expected, &signed.proof) {
        return Err(std::io::Error::other("the client does not know the key"));
    }
    let peer = Peer::default();
    let response = match serde_json::from_str::<Request>(&signed.request) {
        Ok(Request::Confirm { .. }) if !may_confirm(&peer) => Response::Unverified {
            message: "the user cannot be asked for a program that is not known".to_string(),
        },
        Ok(request) => handler(request, &peer),
        Err(e) => Response::Error {
            message: format!("not a request: {e}"),
        },
    };
    write_line(stream, &response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handler() -> Handler {
        Arc::new(|request, _| match request {
            Request::Send { text, client, .. } => Response::Error {
                message: format!("{} {client:?}", text.len()),
            },
            _ => Response::Terminals {
                terminals: Vec::new(),
            },
        })
    }

    #[test]
    fn a_request_reaches_the_handler_and_comes_back() {
        let dir = tempfile::tempdir().expect("dir");
        let path = socket_path(Some(dir.path())).expect("path");
        assert!(matches!(
            request(&path, &Request::List),
            Err(ShareError::NotServing)
        ));
        let server = Server::start(path.clone(), handler()).expect("server");
        assert!(matches!(
            request(&path, &Request::List),
            Ok(Response::Terminals { .. })
        ));
        // The longest one, with every byte escaped.
        let send = Request::Send {
            session: "web".to_string(),
            text: "\u{1}".repeat(super::super::MAX_SEND_BYTES),
            client: Some("Claude".to_string()),
        };
        assert!(matches!(
            request(&path, &send),
            Ok(Response::Error { message }) if message == "16384 Some(\"Claude\")"
        ));
        assert!(Server::start(path.clone(), handler()).is_err(), "taken");
        drop(server);
        assert!(!path.exists());
    }

    #[test]
    fn whoever_does_not_know_the_key_gets_nothing() {
        let dir = tempfile::tempdir().expect("dir");
        let path = socket_path(Some(dir.path())).expect("path");
        let server = Server::start(path, handler()).expect("server");

        // A client with another key does not trust the window, and sends no request.
        let forged = Address {
            port: server.address.port,
            key: random_hex().expect("random"),
        };
        let elsewhere = dir.path().join("forged.json");
        write_private(&elsewhere, &serde_json::to_vec(&forged).expect("json")).expect("write");
        assert!(matches!(
            request(&elsewhere, &Request::List),
            Err(ShareError::NotServing)
        ));

        // One that goes on anyway gets no answer.
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, forged.port)).expect("connect");
        let mut reader = BufReader::new(&stream);
        let nonce = "00".to_string();
        write_line(&stream, &Hello { nonce }).expect("hello");
        let welcome: Welcome = read_line(&mut reader, MAX_HELLO_BYTES).expect("welcome");
        let request = serde_json::to_string(&Request::List).expect("json");
        // The window's own proof is not one of the client.
        let proof = welcome.proof;
        write_line(&stream, &Signed { request, proof }).expect("request");
        let mut answer = String::new();
        let _ = reader.read_line(&mut answer);
        assert_eq!(answer, "");
    }

    #[test]
    fn an_address_left_behind_is_replaced() {
        let dir = tempfile::tempdir().expect("dir");
        let path = socket_path(Some(dir.path())).expect("path");
        std::fs::write(&path, r#"{"port":1,"key":"00"}"#).expect("stale");
        let _server = Server::start(path.clone(), handler()).expect("replaces it");
        assert!(request(&path, &Request::List).is_ok());
    }
}
