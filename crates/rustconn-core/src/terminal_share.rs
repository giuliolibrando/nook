//! The local socket through which the RustConn window lets an AI assistant's
//! MCP server (`rustconn-cli mcp --allow-terminals`) read the terminals the
//! user shared with it, one tab at a time.
//!
//! The window serves the socket while it runs. It answers about shared tabs
//! only: it lists them, returns the last lines of one, and types into one only
//! if the user shared it with **Read and Write** (and allowed it when asked).
//! It also asks the user, in the window, before the MCP server opens a
//! connection or runs a command. The socket lives in a directory
//! only this user can enter (`$XDG_RUNTIME_DIR`, or a `0700` directory of
//! their own under `/tmp` on macOS), and the window also checks that whoever
//! connects runs as the same user. It asks the user to confirm an action only
//! for a `rustconn-cli` program (see [`Peer`]), so another program cannot put
//! a question of its own in front of the user.
//!
//! In a Flatpak each instance has its own `$XDG_RUNTIME_DIR`, so the socket
//! goes under `$XDG_RUNTIME_DIR/app/<app id>`, the directory Flatpak shares
//! between the instances of one app and the host. A snap's apps share one
//! `$XDG_RUNTIME_DIR` already.
//!
//! Windows has no such directory: see `loopback`.
//!
//! The wire format is one JSON [`Request`] per line, answered by one JSON
//! [`Response`] line.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Lines `read` returns when the caller gives no number.
pub const DEFAULT_LINES: u32 = 200;
/// The most lines one `read` returns.
pub const MAX_LINES: u32 = 5000;
/// The most bytes one `send` types.
pub const MAX_SEND_BYTES: usize = 16 * 1024;
/// The longest request line accepted: a `send` of [`MAX_SEND_BYTES`], every
/// byte escaped, and its envelope.
const MAX_REQUEST_BYTES: u64 = 6 * MAX_SEND_BYTES as u64 + 1024;
/// The longest response a client reads.
const MAX_RESPONSE_BYTES: u64 = 8 * 1024 * 1024;
/// How long either side waits for the other.
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the window leaves a question to the user open before it answers
/// no by itself.
pub const USER_ANSWER_TIMEOUT: Duration = Duration::from_secs(120);
/// How often the accept loop looks whether it should stop.
const ACCEPT_POLL: Duration = Duration::from_millis(200);

#[cfg(any(not(unix), test))]
#[cfg_attr(
    unix,
    allow(dead_code, unreachable_pub, reason = "only its tests use it on Unix")
)]
mod loopback;
#[cfg(unix)]
mod unix;

#[cfg(not(unix))]
pub use loopback::{Server, client_socket_path, request, socket_path};
#[cfg(unix)]
pub use unix::{Server, client_socket_path, request, socket_path};

/// What the MCP server asks the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// The shared terminals.
    List,
    /// The last `lines` lines of one shared terminal, by session id or name.
    Read {
        /// The session id, or the tab's name.
        session: String,
        /// How many lines, [`DEFAULT_LINES`] when `None`, at most [`MAX_LINES`].
        lines: Option<u32>,
    },
    /// Types `text` into a terminal shared with **Read and Write**, as if the
    /// user typed it: `\r` is Enter, `\u{3}` is Ctrl+C. The first time, the
    /// window asks the user.
    Send {
        /// The session id, or the tab's name.
        session: String,
        /// What to type, at most [`MAX_SEND_BYTES`] bytes.
        text: String,
        /// What the assistant calls itself. Only for the question to the user: it is not verified.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client: Option<String>,
    },
    /// The saved connections that have a terminal. Only when the user gave access to all of them.
    ListConnections {
        /// Words that all have to be in the name, the host, the group or the environment.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        search: Option<String>,
    },
    /// Opens a saved connection in the window, which shares its terminal. Only when the user gave
    /// access to all connections; for a production system the window asks first.
    Open {
        /// The id of the connection, or its name.
        connection: String,
        /// What the assistant calls itself. Only for the question to the user: it is not verified.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client: Option<String>,
    },
    /// Asks the user, in the window, whether the MCP server may do `action`.
    Confirm {
        /// What the server is about to do.
        action: ConfirmAction,
    },
}

impl Request {
    /// Whether the window may ask the user before answering, so the client
    /// waits [`USER_ANSWER_TIMEOUT`] instead of a few seconds.
    #[must_use]
    pub const fn may_ask_user(&self) -> bool {
        matches!(
            self,
            Self::Send { .. } | Self::Open { .. } | Self::Confirm { .. }
        )
    }
}

/// What the MCP server asks the user to allow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConfirmAction {
    /// Open a saved connection in the window.
    Open {
        /// The connection's name.
        name: String,
        /// Its protocol and host, as the user knows them.
        detail: String,
    },
    /// Run a shell command over SSH on some hosts.
    Run {
        /// The command.
        command: String,
        /// The connections it runs on.
        hosts: Vec<String>,
    },
}

/// One terminal the user shared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedTerminal {
    /// The session id.
    pub id: String,
    /// The tab's name.
    pub name: String,
    /// The session's protocol (`ssh`, `local`, `telnet`, …).
    pub protocol: String,
    /// The user shared it with **Read and Write**, so `send` may type in it.
    #[serde(default)]
    pub writable: bool,
    /// Its session is over: what it showed can still be read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
}

/// A saved connection that can be opened in a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenableConnection {
    /// The connection's id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its protocol (`ssh`, `telnet`, …).
    pub protocol: String,
    /// Its host; empty for one without, such as a local command.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// The names of the groups it is in, from the top, with `/` between them.
    pub group: String,
    /// Its environment, such as `production`; empty when none is set.
    pub environment: String,
}

/// The window's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    /// The shared terminals, in the order they were shared.
    Terminals {
        /// The terminals.
        terminals: Vec<SharedTerminal>,
    },
    /// The text of a terminal.
    Text {
        /// The terminal.
        terminal: SharedTerminal,
        /// Its last lines, oldest first, without trailing blank lines.
        text: String,
        /// How many lines `text` holds.
        lines: u32,
    },
    /// The saved connections that were found.
    Connections {
        /// The connections.
        connections: Vec<OpenableConnection>,
        /// How many more there are.
        more: usize,
    },
    /// The connection is open in this terminal, which may still be logging in.
    Opened {
        /// The terminal.
        terminal: SharedTerminal,
    },
    /// The user's answer to a [`Request::Confirm`].
    Answer {
        /// The user allowed it.
        allowed: bool,
    },
    /// The text was typed into the terminal.
    Sent {
        /// The terminal.
        terminal: SharedTerminal,
    },
    /// The window does not ask the user for this program: only a request
    /// from `rustconn-cli` gets a question in the window.
    Unverified {
        /// Why, naming the program when the system says which it is.
        message: String,
    },
    /// The request could not be answered.
    Error {
        /// Why.
        message: String,
    },
}

/// Why a client request failed.
#[derive(Debug, thiserror::Error)]
pub enum ShareError {
    /// No socket: RustConn is not running.
    #[error(
        "RustConn is not running: open it, then choose Share with AI Assistant in a \
         terminal tab's menu"
    )]
    NotServing,
    /// The socket directory cannot be used safely.
    #[error("the RustConn socket directory is not private: {0}")]
    Unsafe(String),
    /// Reading or writing the socket failed.
    #[error("talking to RustConn failed: {0}")]
    Io(#[from] std::io::Error),
    /// The answer was not understood.
    #[error("RustConn sent an answer this version does not understand: {0}")]
    Protocol(#[from] serde_json::Error),
}

/// Answers requests on the window's side; called on the server's thread.
pub type Handler = Arc<dyn Fn(Request, &Peer) -> Response + Send + Sync>;

/// Decides whether the window may ask the user to confirm an action for the
/// program at the other end; [`Peer::is_rustconn_cli`] unless a test says
/// otherwise.
pub type ConfirmCheck = fn(&Peer) -> bool;

/// The program at the other end of a request.
///
/// Any program running as this user can reach the socket. Only the window's
/// question is kept for `rustconn-cli`: the user would read a question another
/// program put there as one from their assistant. This tells programs apart by
/// their executable, so it stops a different program, not one that copies or
/// renames `rustconn-cli`; such a program could run `rustconn-cli` itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Peer {
    /// The executable, when the system says which it is: not for a process in
    /// another PID namespace, such as another Flatpak instance.
    pub program: Option<PathBuf>,
    /// The process id of the connected client, when reported by the OS.
    pub pid: Option<i32>,
}

impl Peer {
    /// Whether the request comes from a `rustconn-cli` executable (any file
    /// whose name starts with `rustconn-cli`, such as `rustconn-cli-dev`)
    /// that is still on disk.
    #[must_use]
    pub fn is_rustconn_cli(&self) -> bool {
        self.program
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("rustconn-cli") && !name.ends_with(" (deleted)"))
    }

    /// The program for a message: its path, or a word that it is not known.
    #[must_use]
    pub fn describe(&self) -> String {
        self.program.as_deref().map_or_else(
            || "a program RustConn cannot identify".to_string(),
            |path| path.display().to_string(),
        )
    }
}

/// The last `lines` lines of `text`, without the blank lines at its end (the
/// empty rows below a prompt), and how many lines that is.
#[must_use]
pub fn last_lines(text: &str, lines: u32) -> (String, u32) {
    let all: Vec<&str> = text.trim_end().lines().collect();
    let keep = usize::try_from(lines.min(MAX_LINES)).unwrap_or(usize::MAX);
    let tail = &all[all.len().saturating_sub(keep)..];
    (
        tail.join("\n"),
        u32::try_from(tail.len()).unwrap_or(u32::MAX),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_lines_drops_trailing_blank_rows() {
        let text = "a\nb\nc\n$ \n\n\n";
        assert_eq!(last_lines(text, 2), ("c\n$".to_string(), 2));
        assert_eq!(last_lines(text, 100), ("a\nb\nc\n$".to_string(), 4));
        assert_eq!(last_lines("", 5), (String::new(), 0));
    }
}
