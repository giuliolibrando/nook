//! Local Unix socket bridge exposing Nook's shared PTY sessions to MCP clients
//! via `rustconn_core::terminal_share`, with interactive user approval
//! (`Allow Once` / `Allow All` / `Deny`) before any agent writes to a terminal.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, mpsc};

use serde::Serialize;
use tauri::AppHandle;

use crate::pty::PtyManager;

#[cfg(unix)]
use rustconn_core::terminal_share::{
    ConfirmAction, DEFAULT_LINES, MAX_LINES, Peer, Request, Response, Server, SharedTerminal,
    last_lines, socket_path,
};
#[cfg(unix)]
use std::time::Duration;
#[cfg(unix)]
use tauri::Emitter;
#[cfg(unix)]
use uuid::Uuid;

#[cfg(unix)]
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);

/// Decision returned by the user from the MCP approval popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApprovalDecision {
    AllowOnce,
    AllowAll,
    Deny,
}

/// Payload emitted on the `mcp:approval-request` event for the frontend approval dialog.
#[cfg_attr(
    not(unix),
    allow(dead_code, reason = "MCP approval events are emitted on Unix only")
)]
#[derive(Debug, Clone, Serialize)]
pub(crate) struct McpApprovalRequestEvent {
    pub(crate) request_id: String,
    pub(crate) kind: String,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) allow_all_supported: bool,
    /// The terminal the request is about, if it is about one.
    pub(crate) session_id: Option<String>,
}

/// Holds the background `terminal_share` Unix socket server and interactive approval state.
pub(crate) struct TerminalShareBridge {
    #[cfg(unix)]
    _server: Option<Server>,
    pending: Arc<Mutex<HashMap<String, mpsc::Sender<ApprovalDecision>>>>,
    allow_all_sessions: Arc<Mutex<HashSet<String>>>,
}

impl TerminalShareBridge {
    /// Starts the local MCP terminal sharing socket server (no-op on non-Unix platforms).
    pub(crate) fn start(app: AppHandle, pty: PtyManager) -> Self {
        let pending: Arc<Mutex<HashMap<String, mpsc::Sender<ApprovalDecision>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let allow_all_sessions: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));

        #[cfg(unix)]
        let server = {
            let pending_ref = Arc::clone(&pending);
            let allow_all_ref = Arc::clone(&allow_all_sessions);
            match socket_path(None) {
                Ok(path) => {
                    let handler = std::sync::Arc::new(move |req: Request, peer: &Peer| {
                        handle_mcp_request(&app, &pty, &pending_ref, &allow_all_ref, peer, req)
                    });

                    match Server::start(path.clone(), handler) {
                        Ok(srv) => {
                            tracing::info!(
                                socket = %srv.path().display(),
                                "MCP terminal share socket server listening"
                            );
                            Some(srv)
                        }
                        Err(err) => {
                            tracing::warn!(
                                %err,
                                path = %path.display(),
                                "Could not start MCP terminal share socket server"
                            );
                            None
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!(%err, "Could not resolve MCP terminal share socket path");
                    None
                }
            }
        };

        #[cfg(not(unix))]
        let _ = (app, pty);

        Self {
            #[cfg(unix)]
            _server: server,
            pending,
            allow_all_sessions,
        }
    }

    /// Delivers the user's decision (`allow_once`, `allow_all`, `deny`) to a waiting MCP request.
    pub(crate) fn resolve_approval(&self, request_id: &str, decision: &str) -> Result<(), String> {
        let parsed = match decision {
            "allow_once" => ApprovalDecision::AllowOnce,
            "allow_all" => ApprovalDecision::AllowAll,
            _ => ApprovalDecision::Deny,
        };
        let sender = {
            let mut guard = self
                .pending
                .lock()
                .map_err(|_| "Approval queue lock poisoned".to_string())?;
            guard.remove(request_id)
        };
        if let Some(tx) = sender {
            let _ = tx.send(parsed);
        }
        Ok(())
    }

    /// Clears any remembered `Allow All` permission when sharing is revoked or downgraded.
    pub(crate) fn revoke_allow_all(&self, session_id: &str) {
        if let Ok(mut guard) = self.allow_all_sessions.lock() {
            guard.remove(session_id);
        }
    }
}

#[cfg(unix)]
fn request_user_approval(
    app: &AppHandle,
    pending: &Arc<Mutex<HashMap<String, mpsc::Sender<ApprovalDecision>>>>,
    kind: &str,
    title: String,
    detail: String,
    session_id: Option<String>,
) -> Result<ApprovalDecision, String> {
    let request_id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel();
    {
        let mut guard = pending
            .lock()
            .map_err(|_| "Approval queue lock poisoned".to_string())?;
        guard.insert(request_id.clone(), tx);
    }

    let event = McpApprovalRequestEvent {
        request_id: request_id.clone(),
        kind: kind.to_string(),
        title,
        detail,
        allow_all_supported: session_id.is_some(),
        session_id,
    };
    if let Err(err) = app.emit("mcp:approval-request", event) {
        if let Ok(mut guard) = pending.lock() {
            guard.remove(&request_id);
        }
        return Err(format!("Failed to prompt user for approval: {err}"));
    }

    if let Ok(decision) = rx.recv_timeout(APPROVAL_TIMEOUT) {
        Ok(decision)
    } else {
        if let Ok(mut guard) = pending.lock() {
            guard.remove(&request_id);
        }
        // Without this the dialog would stay, and its answer would do nothing.
        if let Err(err) = app.emit("mcp:approval-expired", &request_id) {
            tracing::warn!(%err, "Could not withdraw an expired approval request");
        }
        Err("Approval request timed out".to_string())
    }
}

/// Walks up the parent process chain of the connected `rustconn-cli` MCP process
/// to identify which AI client launched it (e.g. Antigravity, Claude, Gemini, Cursor).
#[cfg(unix)]
fn detect_ai_client_name(peer: &Peer) -> Option<String> {
    let mut current_pid = peer.pid?;
    for _ in 0..8 {
        if current_pid <= 1 {
            break;
        }
        let output = std::process::Command::new("ps")
            .args(["-o", "ppid=,comm=", "-p", &current_pid.to_string()])
            .output()
            .ok()?;
        if !output.status.success() {
            break;
        }
        let line = String::from_utf8_lossy(&output.stdout);
        let trimmed = line.trim();
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let ppid = parts.next()?.trim().parse::<i32>().ok()?;
        let comm = parts.next().unwrap_or("").trim().to_ascii_lowercase();

        if comm.contains("antigravity") {
            return Some("Antigravity".to_string());
        }
        if comm.contains("claude") {
            return Some("Claude".to_string());
        }
        if comm.contains("gemini") {
            return Some("Gemini".to_string());
        }
        if comm.contains("cursor") {
            return Some("Cursor".to_string());
        }
        if comm.contains("windsurf") {
            return Some("Windsurf".to_string());
        }
        if comm.contains("codex") {
            return Some("Codex".to_string());
        }
        if comm.contains("zed") {
            return Some("Zed".to_string());
        }
        if comm.contains("visual studio code") || comm.ends_with("/code") || comm == "code" {
            return Some("VS Code".to_string());
        }
        if ppid == current_pid {
            break;
        }
        current_pid = ppid;
    }
    None
}

#[cfg(unix)]
fn format_agent_subject(peer: &Peer) -> String {
    detect_ai_client_name(peer).map_or_else(|| "AI Agent".to_string(), |name| format!("\"{name}\""))
}

#[cfg(unix)]
fn handle_mcp_request(
    app: &AppHandle,
    pty: &PtyManager,
    pending: &Arc<Mutex<HashMap<String, mpsc::Sender<ApprovalDecision>>>>,
    allow_all_sessions: &Arc<Mutex<HashSet<String>>>,
    peer: &Peer,
    req: Request,
) -> Response {
    match req {
        Request::List => {
            let terminals = pty
                .list_shared_sessions()
                .into_iter()
                .map(|(id, name, protocol, writable)| SharedTerminal {
                    id,
                    name,
                    protocol,
                    writable,
                })
                .collect();
            Response::Terminals { terminals }
        }
        Request::Read { session, lines } => match pty.read_shared_session(&session) {
            Ok((id, name, protocol, writable, full_text)) => {
                let count = lines.unwrap_or(DEFAULT_LINES).min(MAX_LINES);
                let (text, line_count) = last_lines(&full_text, count);
                Response::Text {
                    terminal: SharedTerminal {
                        id,
                        name,
                        protocol,
                        writable,
                    },
                    text,
                    lines: line_count,
                }
            }
            Err(message) => Response::Error { message },
        },
        Request::Send { session, text } => {
            let (session_id, name, _protocol) = match pty.check_shared_writable(&session) {
                Ok(info) => info,
                Err(message) => return Response::Error { message },
            };

            let already_allowed = allow_all_sessions
                .lock()
                .is_ok_and(|g| g.contains(&session_id));

            if !already_allowed {
                let agent = format_agent_subject(peer);
                match request_user_approval(
                    app,
                    pending,
                    "send",
                    format!("{agent} wants to send input to \"{name}\""),
                    text.clone(),
                    Some(session_id.clone()),
                ) {
                    Ok(ApprovalDecision::AllowOnce) => {}
                    Ok(ApprovalDecision::AllowAll) => {
                        if let Ok(mut guard) = allow_all_sessions.lock() {
                            guard.insert(session_id.clone());
                        }
                    }
                    Ok(ApprovalDecision::Deny) => {
                        return Response::Error {
                            message: "Command denied by user".to_string(),
                        };
                    }
                    Err(message) => return Response::Error { message },
                }
            }

            match pty.send_to_shared_session(&session_id, &text) {
                Ok((id, name, protocol, writable)) => Response::Sent {
                    terminal: SharedTerminal {
                        id,
                        name,
                        protocol,
                        writable,
                    },
                },
                Err(message) => Response::Error { message },
            }
        }
        Request::Confirm { action } => {
            let agent = format_agent_subject(peer);
            let (kind, title, detail) = match action {
                ConfirmAction::Open { name, detail } => {
                    ("open", format!("{agent} wants to open \"{name}\""), detail)
                }
                ConfirmAction::Run { command, hosts } => (
                    "run",
                    format!("{agent} wants to run a command on {}", hosts.join(", ")),
                    command,
                ),
            };
            let allowed = matches!(
                request_user_approval(app, pending, kind, title, detail, None),
                Ok(ApprovalDecision::AllowOnce | ApprovalDecision::AllowAll)
            );
            Response::Answer { allowed }
        }
    }
}
