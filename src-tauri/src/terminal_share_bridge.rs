//! Local bridge exposing Nook's shared PTY sessions to MCP clients ([`crate::mcp`])
//! via `rustconn_core::terminal_share`, with interactive user approval
//! (`Allow Once` / `Allow All` / `Deny`) before any agent writes to a terminal.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use serde::Serialize;
use tauri::{AppHandle, Manager as _};

use crate::ai_connections::{self, Saved};
use crate::pty::PtyManager;

use rustconn_core::terminal_share::{
    ConfirmAction, DEFAULT_LINES, MAX_LINES, OpenableConnection, Peer, Request, Response, Server,
    SharedTerminal, last_lines, socket_path,
};
use std::time::{Duration, Instant};
use tauri::Emitter;
use uuid::Uuid;

const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);

/// How long the same thing cannot be asked again after the user refused it.
const PAUSE_AFTER_DENIAL: Duration = Duration::from_secs(30);

const NO_LONGER_SHARED: &str = "This terminal is no longer shared";

/// How long an assistant waits for a connection that the window is opening. With the question
/// before it, this has to be less than the assistant's side waits for an answer.
const OPEN_TIMEOUT: Duration = Duration::from_secs(45);

const NOT_ALL: &str = "The user shares single terminals only: see list_shared_terminals. Access to \
    every connection can be turned on in Nook's settings, by the user";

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
    /// The name of the protected system it is about, when that is not a terminal yet.
    pub(crate) production: Option<String>,
}

/// Asks the main window to open a connection.
#[derive(Debug, Clone, Serialize)]
struct OpenEvent {
    request_id: String,
    connection_id: String,
}

/// What the user is asked.
struct Question {
    kind: &'static str,
    title: String,
    detail: String,
    /// What a refusal is about: the same is not asked again for a while.
    subject: String,
    session_id: Option<String>,
    allow_all: bool,
    production: Option<String>,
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

/// The connections that the window is opening for an assistant, by request ID.
type Opening = Arc<Mutex<HashMap<String, mpsc::Sender<Result<String, String>>>>>;

/// What a request needs, on the thread that answers it.
#[derive(Clone)]
struct Access {
    app: AppHandle,
    pty: PtyManager,
    enabled: Arc<AtomicBool>,
    /// Whether every terminal and every saved connection is open to assistants.
    gives_all: Arc<AtomicBool>,
    pending: Pending,
    allow_all_sessions: Arc<Mutex<HashSet<String>>>,
    opening: Opening,
}

impl Access {
    fn is_locked(&self) -> bool {
        self.app
            .state::<crate::app_lock::AppLockState>()
            .is_locked()
    }

    /// Why nothing may be answered now, if so.
    fn refusal(&self) -> Option<&'static str> {
        if !self.enabled.load(Ordering::SeqCst) {
            return Some(TURNED_OFF);
        }
        self.is_locked()
            .then_some("Nook is locked. The user has to unlock it first")
    }

    /// Whether an assistant may reach the saved connections. Asked again after each wait, as the
    /// user may have turned it off or locked Nook meanwhile.
    fn check_all(&self) -> Result<(), String> {
        if let Some(why) = self.refusal() {
            return Err(why.to_string());
        }
        if self.gives_all.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(NOT_ALL.to_string())
        }
    }
}

/// Holds the background `terminal_share` server and interactive approval state.
pub(crate) struct TerminalShareBridge {
    server: Mutex<Option<Server>>,
    /// The user has ended the access to everything, but that could not be saved.
    ended_unsaved: AtomicBool,
    access: Access,
}

impl TerminalShareBridge {
    /// A bridge that is off until [`Self::set_enabled`].
    pub(crate) fn new(app: AppHandle, pty: PtyManager) -> Self {
        Self {
            server: Mutex::new(None),
            ended_unsaved: AtomicBool::new(false),
            access: Access {
                app,
                pty,
                enabled: Arc::default(),
                gives_all: Arc::default(),
                pending: Arc::default(),
                allow_all_sessions: Arc::default(),
                opening: Arc::default(),
            },
        }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.access.enabled.load(Ordering::SeqCst)
    }

    /// Whether every terminal and saved connection is open to assistants.
    pub(crate) fn gives_all(&self) -> bool {
        self.access.gives_all.load(Ordering::SeqCst)
    }

    /// Opens every terminal and saved connection to assistants, or ends that, and with it every
    /// share: the user did not choose those one by one.
    pub(crate) fn set_gives_all(&self, gives_all: bool) {
        let gives_all = gives_all && !self.ended_unsaved.load(Ordering::SeqCst);
        let before = self.access.gives_all.swap(gives_all, Ordering::SeqCst);
        if before && !gives_all {
            self.end_shares("The user no longer gives access to every connection");
        }
    }

    /// Keeps the access to everything ended, whatever the saved settings say, until `keep` is false.
    pub(crate) fn keep_ended(&self, keep: bool) {
        self.ended_unsaved.store(keep, Ordering::SeqCst);
    }

    /// Ends every share, forgets what was allowed and refuses what waits.
    fn end_shares(&self, why: &'static str) {
        self.access.pty.unshare_all();
        if let Ok(mut guard) = self.access.allow_all_sessions.lock() {
            guard.clear();
        }
        if let Ok(mut guard) = self.access.pending.lock() {
            guard.close(None, ApprovalDecision::Withdrawn(why));
        }
        if let Ok(mut guard) = self.access.opening.lock() {
            for (_, answer) in guard.drain() {
                let _ = answer.send(Err(why.to_string()));
            }
        }
    }

    /// Whether an assistant still waits for this opening, and may.
    pub(crate) fn waits_for(&self, request_id: &str) -> bool {
        self.access.check_all().is_ok()
            && self
                .access
                .opening
                .lock()
                .is_ok_and(|guard| guard.contains_key(request_id))
    }

    /// The window has opened a connection for an assistant, in this session, or could not.
    pub(crate) fn opened(&self, request_id: &str, outcome: Result<String, String>) {
        let answer = self
            .access
            .opening
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(request_id));
        if let Some(answer) = answer {
            let _ = answer.send(outcome);
        }
    }

    /// Starts or stops the local MCP socket server. Stopping also ends every share and refuses what waits for
    /// the user, so turning it on again shares nothing by itself.
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.access.enabled.store(enabled, Ordering::SeqCst);
        if let Ok(mut server) = self.server.lock() {
            if !enabled {
                *server = None;
            } else if server.is_none() {
                *server = self.serve();
            }
        }
        if !enabled {
            self.end_shares(TURNED_OFF);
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
        let access = self.access.clone();
        let handler = Arc::new(move |req: Request, peer: &Peer| {
            // A request may have come in just before the switch.
            if let Some(why) = access.refusal() {
                return Response::Error {
                    message: why.to_string(),
                };
            }
            handle_mcp_request(&access, peer, req)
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
        self.access
            .pending
            .lock()
            .map_err(|_| "Approval queue lock poisoned".to_string())?
            .answer(request_id, parsed, Instant::now());
        Ok(())
    }

    /// Clears any remembered `Allow All` permission when sharing is revoked or downgraded, and
    /// withdraws the questions about the terminal.
    pub(crate) fn revoke_allow_all(&self, session_id: &str) {
        if let Ok(mut guard) = self.access.allow_all_sessions.lock() {
            guard.remove(session_id);
        }
        if let Ok(mut guard) = self.access.pending.lock() {
            let withdrawn = ApprovalDecision::Withdrawn(NO_LONGER_SHARED);
            guard.close(Some(session_id), withdrawn);
        }
    }
}

fn request_user_approval(access: &Access, question: Question) -> Result<ApprovalDecision, String> {
    let Access { app, pending, .. } = access;
    let request_id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel();
    pending
        .lock()
        .map_err(|_| "Approval queue lock poisoned".to_string())?
        .ask(&request_id, &question.subject, tx, Instant::now())?;

    let event = McpApprovalRequestEvent {
        request_id: request_id.clone(),
        kind: question.kind.to_string(),
        title: question.title,
        detail: question.detail,
        allow_all_supported: question.allow_all,
        session_id: question.session_id,
        production: question.production,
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
    // The lock is taken first: the end of all shares ends them, then empties the list.
    if let Ok(mut guard) = sessions.lock() {
        pty.check_shared_writable(session_id)?;
        guard.insert(session_id.to_string());
    }
    Ok(())
}

fn handle_mcp_request(access: &Access, peer: &Peer, req: Request) -> Response {
    let pty = &access.pty;
    let answer = match req {
        Request::List => Ok(Response::Terminals {
            terminals: pty.list_shared_sessions(),
        }),
        Request::Read { session, lines } => {
            pty.read_shared_session(&session)
                .map(|(terminal, full_text)| {
                    let count = lines.unwrap_or(DEFAULT_LINES).min(MAX_LINES);
                    let (text, lines) = last_lines(&full_text, count);
                    Response::Text {
                        terminal,
                        text,
                        lines,
                    }
                })
        }
        Request::Send {
            session,
            text,
            client,
        } => send(access, peer, &session, &text, client.as_deref())
            .map(|terminal| Response::Sent { terminal }),
        Request::ListConnections { search } => {
            access
                .check_all()
                .and_then(|()| Saved::load())
                .map(|saved| {
                    let (connections, more) = saved.list(search.as_deref().unwrap_or_default());
                    Response::Connections { connections, more }
                })
        }
        Request::Open { connection, client } => open(access, peer, &connection, client.as_deref())
            .map(|terminal| Response::Opened { terminal }),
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
            let question = Question {
                kind,
                title,
                detail,
                subject: kind.to_string(),
                session_id: None,
                allow_all: false,
                production: None,
            };
            let allowed = matches!(
                request_user_approval(access, question),
                Ok(ApprovalDecision::AllowOnce | ApprovalDecision::AllowAll)
            );
            Ok(Response::Answer { allowed })
        }
    };
    answer.unwrap_or_else(|message| Response::Error { message })
}

/// Types into a shared terminal, once the user allows it.
fn send(
    access: &Access,
    peer: &Peer,
    session: &str,
    text: &str,
    client: Option<&str>,
) -> Result<SharedTerminal, String> {
    let Access {
        pty,
        allow_all_sessions,
        ..
    } = access;
    let SharedTerminal {
        id: session_id,
        name,
        protocol,
        ..
    } = pty.check_shared_writable(session)?;
    // Among all the connections an assistant can reach by itself, one in a protected environment
    // is asked about every time.
    // One that is not saved, as of Quick Connect, may be one too; a shell of this computer is not.
    let every_time = access.gives_all.load(Ordering::SeqCst)
        && match pty.connection_of_shared(&session_id) {
            Some(id) => ai_connections::is_protected(&id),
            None => protocol != "local",
        };
    let already_allowed = !every_time
        && allow_all_sessions
            .lock()
            .is_ok_and(|g| g.contains(&session_id));

    if !already_allowed {
        let agent = format_agent_subject(peer, client);
        let question = Question {
            kind: "send",
            title: format!("{agent} wants to send input to \"{name}\""),
            detail: text.to_string(),
            subject: session_id.clone(),
            session_id: Some(session_id.clone()),
            allow_all: !every_time,
            production: None,
        };
        match request_user_approval(access, question)? {
            ApprovalDecision::AllowOnce => {}
            ApprovalDecision::AllowAll if every_time => {}
            ApprovalDecision::AllowAll => allow_all(pty, allow_all_sessions, &session_id)?,
            ApprovalDecision::Deny | ApprovalDecision::Withdrawn(_) => {
                return Err("Command denied by user".to_string());
            }
        }
        if let Some(why) = access.refusal() {
            return Err(why.to_string());
        }
    }
    pty.send_to_shared_session(&session_id, text)
}

/// Has the window open a saved connection, and waits for its terminal. The user is asked first
/// when it is in a protected environment.
fn open(
    access: &Access,
    peer: &Peer,
    connection: &str,
    client: Option<&str>,
) -> Result<SharedTerminal, String> {
    access.check_all()?;
    let found = Saved::load()?.find(connection)?;
    let request_id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel();
    {
        let mut opening = access
            .opening
            .lock()
            .map_err(|_| "Approval queue lock poisoned".to_string())?;
        // One at a time, with its question: the user sees each, and hundreds cannot start together.
        if !opening.is_empty() {
            return Err("Nook is opening another connection: try again in a moment".to_string());
        }
        opening.insert(request_id.clone(), tx);
    }
    let outcome = open_in_window(access, peer, found, client, &request_id, &rx);
    if let Ok(mut opening) = access.opening.lock() {
        opening.remove(&request_id);
    }
    let session_id = outcome?;
    access.check_all()?;
    access
        .pty
        .list_shared_sessions()
        .into_iter()
        .find(|terminal| terminal.id == session_id)
        .ok_or_else(|| "The session ended as soon as it was opened".to_string())
}

/// The session in which the window has opened the connection.
fn open_in_window(
    access: &Access,
    peer: &Peer,
    found: OpenableConnection,
    client: Option<&str>,
    request_id: &str,
    answer: &mpsc::Receiver<Result<String, String>>,
) -> Result<String, String> {
    if ai_connections::is_protected(&found.id) {
        let agent = format_agent_subject(peer, client);
        let host = if found.host.is_empty() {
            String::new()
        } else {
            format!(" {}:{}", found.host, found.port)
        };
        let question = Question {
            kind: "open",
            title: format!("{agent} wants to open \"{}\"", found.name),
            detail: format!("{}{host}", found.protocol),
            subject: format!("open {}", found.id),
            session_id: None,
            allow_all: false,
            production: Some(found.name.clone()),
        };
        match request_user_approval(access, question)? {
            ApprovalDecision::AllowOnce | ApprovalDecision::AllowAll => {}
            ApprovalDecision::Deny | ApprovalDecision::Withdrawn(_) => {
                return Err("The user did not allow it".to_string());
            }
        }
        access.check_all()?;
    }

    let event = OpenEvent {
        request_id: request_id.to_string(),
        connection_id: found.id,
    };
    access
        .app
        .emit_to(crate::tab_windows::MAIN, "mcp:open-connection", event)
        .map_err(|e| format!("Could not ask the window: {e}"))
        .and_then(|()| {
            answer.recv_timeout(OPEN_TIMEOUT).map_err(|_| {
                "Nook is still opening it, and may be waiting for the user in its window. Look \
                 in list_shared_terminals later"
                    .to_string()
            })?
        })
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
