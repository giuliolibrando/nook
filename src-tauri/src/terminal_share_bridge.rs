//! Local bridge exposing Nook's shared PTY sessions to MCP clients ([`crate::mcp`])
//! via `rustconn_core::terminal_share`, with interactive user approval
//! (`Allow Once` / `Allow All` / `Deny`) before any agent writes to a terminal.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use serde::Serialize;
use tauri::{AppHandle, Manager as _};

use crate::pty::PtyManager;

use rustconn_core::terminal_share::{
    ConfirmAction, DEFAULT_LINES, MAX_LINES, Peer, Request, Response, Server, SharedTerminal,
    last_lines, socket_path,
};
use std::time::{Duration, Instant};
use tauri::Emitter;
use uuid::Uuid;

const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the same thing cannot be asked again after the user refused it.
const PAUSE_AFTER_DENIAL: Duration = Duration::from_secs(30);

const NO_LONGER_SHARED: &str = "This terminal is no longer shared";

const TURNED_OFF: &str = "Sharing with AI assistants is turned off in Nook's settings";

/// Decision returned by the user from the MCP approval popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApprovalDecision {
    AllowOnce,
    AllowAll,
    Deny,
    /// Sharing ended while the request waited; with the reason.
    Withdrawn(&'static str),
}

/// Payload emitted on the `mcp:approval-request` event for the frontend approval dialog.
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

/// The questions to the user.
#[derive(Default)]
struct Approvals {
    /// Those that wait for a decision, by request ID, with what they are about: a terminal, or a
    /// kind of action.
    waiting: HashMap<String, (String, mpsc::Sender<ApprovalDecision>)>,
    /// When the user last refused something.
    refused: HashMap<String, Instant>,
}

impl Approvals {
    /// Adds a question, unless the user has just refused the same.
    fn ask(
        &mut self,
        id: &str,
        subject: &str,
        answer: mpsc::Sender<ApprovalDecision>,
        now: Instant,
    ) -> Result<(), String> {
        self.refused
            .retain(|_, at| now.duration_since(*at) < PAUSE_AFTER_DENIAL);
        if self.refused.contains_key(subject) {
            return Err("The user has just refused: do not ask again now".to_string());
        }
        let waiting = (subject.to_string(), answer);
        self.waiting.insert(id.to_string(), waiting);
        Ok(())
    }

    /// Passes on the answer of the user. A refusal is for everything that waits about the same.
    fn answer(&mut self, id: &str, decision: ApprovalDecision, now: Instant) {
        let Some((subject, answer)) = self.waiting.remove(id) else {
            return;
        };
        let _ = answer.send(decision);
        if decision == ApprovalDecision::Deny {
            self.close(Some(&subject), decision);
            self.refused.insert(subject, now);
        }
    }

    /// Answers what waits about `subject`, or everything.
    fn close(&mut self, subject: Option<&str>, decision: ApprovalDecision) {
        self.waiting.retain(|_, (about, answer)| {
            let stays = subject.is_some_and(|s| s != about);
            if !stays {
                let _ = answer.send(decision);
            }
            stays
        });
    }
}

type Pending = Arc<Mutex<Approvals>>;

/// Holds the background `terminal_share` server and interactive approval state.
pub(crate) struct TerminalShareBridge {
    server: Mutex<Option<Server>>,
    app: AppHandle,
    pty: PtyManager,
    enabled: Arc<AtomicBool>,
    pending: Pending,
    allow_all_sessions: Arc<Mutex<HashSet<String>>>,
}

impl TerminalShareBridge {
    /// A bridge that is off until [`Self::set_enabled`].
    pub(crate) fn new(app: AppHandle, pty: PtyManager) -> Self {
        Self {
            server: Mutex::new(None),
            app,
            pty,
            enabled: Arc::new(AtomicBool::new(false)),
            pending: Arc::default(),
            allow_all_sessions: Arc::default(),
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Starts or stops the local MCP socket server. Stopping also ends every share and refuses what waits for
    /// the user, so turning it on again shares nothing by itself.
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        if let Ok(mut server) = self.server.lock() {
            if !enabled {
                *server = None;
            } else if server.is_none() {
                *server = self.serve();
            }
        }
        if !enabled {
            self.pty.unshare_all();
            if let Ok(mut guard) = self.allow_all_sessions.lock() {
                guard.clear();
            }
            if let Ok(mut guard) = self.pending.lock() {
                guard.close(None, ApprovalDecision::Withdrawn(TURNED_OFF));
            }
        }
    }

    fn serve(&self) -> Option<Server> {
        let path = match socket_path(crate::chosen_config_dir().as_deref()) {
            Ok(path) => path,
            Err(err) => {
                tracing::warn!(%err, "Could not resolve MCP terminal share socket path");
                return None;
            }
        };
        let app = self.app.clone();
        let pty = self.pty.clone();
        let enabled = Arc::clone(&self.enabled);
        let pending = Arc::clone(&self.pending);
        let allow_all = Arc::clone(&self.allow_all_sessions);
        let handler = Arc::new(move |req: Request, peer: &Peer| {
            // A request may have come in just before the switch.
            if !enabled.load(Ordering::SeqCst) {
                return Response::Error {
                    message: TURNED_OFF.to_string(),
                };
            }
            if app.state::<crate::app_lock::AppLockState>().is_locked() {
                return Response::Error {
                    message: "Nook is locked. The user has to unlock it first".to_string(),
                };
            }
            handle_mcp_request(&app, &pty, &pending, &allow_all, peer, req)
        });
        match Server::start(path.clone(), handler) {
            Ok(server) => {
                tracing::info!(
                    socket = %server.path().display(),
                    "MCP terminal share socket server listening"
                );
                Some(server)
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

    /// Delivers the user's decision (`allow_once`, `allow_all`, `deny`) to a waiting MCP request.
    pub(crate) fn resolve_approval(&self, request_id: &str, decision: &str) -> Result<(), String> {
        let parsed = match decision {
            "allow_once" => ApprovalDecision::AllowOnce,
            "allow_all" => ApprovalDecision::AllowAll,
            _ => ApprovalDecision::Deny,
        };
        self.pending
            .lock()
            .map_err(|_| "Approval queue lock poisoned".to_string())?
            .answer(request_id, parsed, Instant::now());
        Ok(())
    }

    /// Clears any remembered `Allow All` permission when sharing is revoked or downgraded, and
    /// withdraws the questions about the terminal.
    pub(crate) fn revoke_allow_all(&self, session_id: &str) {
        if let Ok(mut guard) = self.allow_all_sessions.lock() {
            guard.remove(session_id);
        }
        if let Ok(mut guard) = self.pending.lock() {
            let withdrawn = ApprovalDecision::Withdrawn(NO_LONGER_SHARED);
            guard.close(Some(session_id), withdrawn);
        }
    }
}

fn request_user_approval(
    app: &AppHandle,
    pending: &Pending,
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
        let subject = session_id.as_deref().unwrap_or(kind);
        guard.ask(&request_id, subject, tx, Instant::now())?;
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
            guard.waiting.remove(&request_id);
        }
        return Err(format!("Failed to prompt user for approval: {err}"));
    }

    let decision = rx.recv_timeout(APPROVAL_TIMEOUT);
    if let Ok(mut guard) = pending.lock() {
        guard.waiting.remove(&request_id);
    }
    // Every window asks, so that the user sees it in the one in front. Without this the dialog
    // would stay in the others, or after the time is over, and its answer would do nothing.
    if let Err(err) = app.emit("mcp:approval-over", &request_id) {
        tracing::warn!(%err, "Could not withdraw an approval request");
    }
    match decision {
        Ok(ApprovalDecision::Withdrawn(reason)) => Err(reason.to_string()),
        Ok(decision) => Ok(decision),
        Err(_) => Err("Approval request timed out".to_string()),
    }
}

/// Walks up the parent process chain of the connected MCP process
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

/// The processes that led to the request are not looked up here.
#[cfg(not(unix))]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same signature as the Unix version"
)]
const fn detect_ai_client_name(_peer: &Peer) -> Option<String> {
    None
}

/// Who asks, for the user. `declared` is what the assistant calls itself.
fn format_agent_subject(peer: &Peer, declared: Option<&str>) -> String {
    detect_ai_client_name(peer)
        .or_else(|| declared.and_then(plain_name))
        .map_or_else(|| "AI Agent".to_string(), |name| format!("\"{name}\""))
}

/// A name given by a program, without what could make the question read as another.
fn plain_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || " .-_".contains(*c))
        .take(32)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Remembers that everything may be typed into a terminal, unless it is no longer shared: that may
/// have changed while the question was open.
fn allow_all(
    pty: &PtyManager,
    sessions: &Mutex<HashSet<String>>,
    session_id: &str,
) -> Result<(), String> {
    pty.check_shared_writable(session_id)?;
    if let Ok(mut guard) = sessions.lock() {
        guard.insert(session_id.to_string());
    }
    Ok(())
}

fn handle_mcp_request(
    app: &AppHandle,
    pty: &PtyManager,
    pending: &Pending,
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
        Request::Send {
            session,
            text,
            client,
        } => {
            let (session_id, name, _protocol) = match pty.check_shared_writable(&session) {
                Ok(info) => info,
                Err(message) => return Response::Error { message },
            };

            let already_allowed = allow_all_sessions
                .lock()
                .is_ok_and(|g| g.contains(&session_id));

            if !already_allowed {
                let agent = format_agent_subject(peer, client.as_deref());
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
                        if let Err(message) = allow_all(pty, allow_all_sessions, &session_id) {
                            return Response::Error { message };
                        }
                    }
                    Ok(ApprovalDecision::Deny | ApprovalDecision::Withdrawn(_)) => {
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
            let agent = format_agent_subject(peer, None);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declared_name_cannot_rewrite_the_question() {
        assert_eq!(plain_name("Claude Code").as_deref(), Some("Claude Code"));
        assert_eq!(
            plain_name("x\" wants nothing.\n\u{202e}").as_deref(),
            Some("x wants nothing.")
        );
        assert_eq!(plain_name("\"\n"), None);
    }

    #[test]
    fn a_refusal_ends_the_questions_about_the_same_terminal_for_a_while() {
        let mut approvals = Approvals::default();
        let start = Instant::now();
        let ask = |approvals: &mut Approvals, id: &str, subject: &str, now| {
            let (tx, rx) = mpsc::channel();
            approvals.ask(id, subject, tx, now).map(|()| rx)
        };
        let first = ask(&mut approvals, "1", "a", start).expect("asked");
        let second = ask(&mut approvals, "2", "a", start).expect("asked");
        let other = ask(&mut approvals, "3", "b", start).expect("asked");
        approvals.answer("1", ApprovalDecision::Deny, start);
        assert_eq!(first.try_recv(), Ok(ApprovalDecision::Deny));
        assert_eq!(second.try_recv(), Ok(ApprovalDecision::Deny));
        assert!(other.try_recv().is_err());
        assert!(ask(&mut approvals, "4", "a", start).is_err());
        assert!(ask(&mut approvals, "5", "a", start + PAUSE_AFTER_DENIAL).is_ok());

        // The end of the sharing withdraws the questions, and is no refusal.
        let withdrawn = ApprovalDecision::Withdrawn(NO_LONGER_SHARED);
        approvals.close(Some("b"), withdrawn);
        assert_eq!(other.try_recv(), Ok(withdrawn));
        assert!(ask(&mut approvals, "6", "b", start).is_ok());
    }
}
