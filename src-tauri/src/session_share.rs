//! Shows a terminal session to other people in their browsers, while the user wants it.
//!
//! Each share has a web server of its own, on the one address the user chose. The link carries a
//! long random secret after the `#`, where browsers send it to no server. Whoever has it can only
//! ask to watch, and sees nothing before the user agrees. Each viewer then gets a key of their own,
//! with which they can type once the user lets them, and only until the user takes that back.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use percent_encoding::percent_decode_str;
use ring::rand::SecureRandom as _;
use rustconn_core::session::share::{XTERM_CSS, XTERM_JS, constant_time_eq};
use rustconn_core::session::share_quic::{TlsAcceptor, self_signed_acceptor};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _, State};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{Semaphore, watch};

use crate::pty::{PtyManager, ShareFeed, SharedEvent};

const PAGE: &str = include_str!("share_page/index.html");
const PAGE_JS: &str = include_str!("share_page/viewer.js");
const WIDTHS_JS: &str = include_str!("../../src/lib/charWidths.js");

/// The first of the ports to try, so that a firewall can let them in.
const FIRST_PORT: u16 = 8123;
const PORTS: u16 = 20;
const MAX_CONNECTIONS: usize = 64;
/// Those who watch and those who wait for an answer.
const MAX_VIEWERS: usize = 16;
const MAX_REQUEST: usize = 16 * 1024;
/// Of one input, in bytes.
const MAX_INPUT: usize = 64 * 1024;
const REQUEST_TIME: Duration = Duration::from_secs(10);
const WRITE_TIME: Duration = Duration::from_secs(15);
/// How long the connection of someone who types stays open between two inputs.
const IDLE_TIME: Duration = Duration::from_mins(1);
const ANSWER_TIME: Duration = Duration::from_mins(5);
const PING_EVERY: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ViewerDto {
    id: u64,
    /// As they call themselves.
    name: String,
    address: String,
    /// The user has let them watch; until then they wait.
    allowed: bool,
    can_type: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionShareDto {
    session_id: String,
    title: String,
    url: String,
    /// Of the certificate, when the link is encrypted.
    fingerprint: Option<String>,
    viewers: Vec<ViewerDto>,
    /// It is over.
    ended: bool,
}

/// What the user lets a viewer do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Access {
    /// Not decided yet.
    #[serde(skip)]
    Pending,
    Watch,
    Type,
    None,
}

struct Viewer {
    dto: ViewerDto,
    /// Proves that an input comes from them.
    key: String,
    access: watch::Sender<Access>,
}

type Notify = Box<dyn Fn(SessionShareDto) + Send + Sync>;
/// Types into the terminal.
type Input = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

struct Share {
    session_id: String,
    title: String,
    secret: String,
    url: String,
    fingerprint: Option<String>,
    feed: ShareFeed,
    viewers: Mutex<Vec<Viewer>>,
    next_viewer: AtomicU64,
    over: AtomicBool,
    notify: Notify,
    input: Input,
}

impl Share {
    fn dto(&self) -> SessionShareDto {
        self.dto_with(&self.viewers.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn dto_with(&self, viewers: &[Viewer]) -> SessionShareDto {
        SessionShareDto {
            session_id: self.session_id.clone(),
            title: self.title.clone(),
            url: self.url.clone(),
            fingerprint: self.fingerprint.clone(),
            viewers: viewers.iter().map(|v| v.dto.clone()).collect(),
            ended: self.over.load(Ordering::Relaxed),
        }
    }

    /// Tells the windows. The list stays locked, so that they get the changes in order.
    fn changed(&self) {
        let viewers = self.viewers.lock().unwrap_or_else(PoisonError::into_inner);
        (self.notify)(self.dto_with(&viewers));
        drop(viewers);
    }

    fn set_access(&self, viewer: u64, access: Access) {
        let mut viewers = self.viewers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = viewers.iter_mut().find(|v| v.dto.id == viewer) {
            found.dto.allowed = matches!(access, Access::Watch | Access::Type);
            found.dto.can_type = access == Access::Type;
            found.access.send_replace(access);
        }
        drop(viewers);
        self.changed();
    }

    /// Types for the viewer with this key, if they may.
    fn type_for(&self, key: &str, text: &str) -> bool {
        let viewers = self.viewers.lock().unwrap_or_else(PoisonError::into_inner);
        let may = !self.over.load(Ordering::Relaxed)
            && viewers
                .iter()
                .any(|v| v.dto.can_type && constant_time_eq(v.key.as_bytes(), key.as_bytes()));
        // Still locked, so that nothing is typed once the user has taken it back.
        let typed = may && (self.input)(text).is_ok();
        drop(viewers);
        typed
    }

    /// From here on nothing is typed, not even an input that is still on its way.
    fn refuse_input(&self) {
        let viewers = self.viewers.lock().unwrap_or_else(PoisonError::into_inner);
        self.over.store(true, Ordering::Relaxed);
        drop(viewers);
    }

    /// Ends the share.
    fn end(&self) {
        self.refuse_input();
        self.feed.close();
    }

    fn enter(self: &Arc<Self>, name: String, address: IpAddr) -> Option<Seat> {
        let key = random_text()?;
        let mut viewers = self.viewers.lock().unwrap_or_else(PoisonError::into_inner);
        if viewers.len() >= MAX_VIEWERS {
            return None;
        }
        let id = self.next_viewer.fetch_add(1, Ordering::Relaxed);
        let (sender, access) = watch::channel(Access::Pending);
        viewers.push(Viewer {
            dto: ViewerDto {
                id,
                name,
                address: address.to_string(),
                allowed: false,
                can_type: false,
            },
            key: key.clone(),
            access: sender,
        });
        drop(viewers);
        self.changed();
        Some(Seat {
            share: Arc::clone(self),
            id,
            key,
            access,
        })
    }
}

/// 256 random bits, fit for a URL and a header.
fn random_text() -> Option<String> {
    let mut bytes = [0_u8; 32];
    ring::rand::SystemRandom::new().fill(&mut bytes).ok()?;
    Some(data_encoding::BASE64URL_NOPAD.encode(&bytes))
}

/// The place of a viewer on the list, for as long as they are connected.
struct Seat {
    share: Arc<Share>,
    id: u64,
    key: String,
    access: watch::Receiver<Access>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.share
            .viewers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|v| v.dto.id != self.id);
        self.share.changed();
    }
}

/// The sessions that are shared with other people.
#[derive(Clone, Default)]
pub(crate) struct Shares(Arc<Mutex<HashMap<String, Arc<Share>>>>);

impl Shares {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Share>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, session_id: &str) -> Option<Arc<Share>> {
        self.lock().get(session_id).cloned()
    }

    /// Ends every share.
    pub(crate) fn stop_all(&self) {
        for share in self.lock().values() {
            share.end();
        }
    }

    /// Serves `feed` on `address` until `ended`.
    async fn start(
        &self,
        what: (String, String),
        address: IpAddr,
        encrypted: bool,
        (feed, ended): (ShareFeed, watch::Receiver<bool>),
        (notify, input): (Notify, Input),
    ) -> Result<SessionShareDto, String> {
        let (tls, fingerprint) = if encrypted {
            let (tls, fingerprint) = self_signed_acceptor(address)
                .map_err(|e| format!("Could not share the session: {e}"))?;
            (Some(tls), Some(fingerprint))
        } else {
            (None, None)
        };
        let listener = listen(address)
            .await
            .map_err(|e| format!("Could not share the session: {e}"))?;
        let bound = listener
            .local_addr()
            .map_err(|e| format!("Could not share the session: {e}"))?;
        let secret = random_text()
            .ok_or_else(|| "Could not share the session: no random numbers".to_string())?;
        let scheme = if encrypted { "https" } else { "http" };
        let (session_id, title) = what;
        let share = Arc::new(Share {
            url: format!("{scheme}://{bound}/#{secret}"),
            session_id: session_id.clone(),
            title,
            secret,
            fingerprint,
            feed,
            viewers: Mutex::default(),
            next_viewer: AtomicU64::new(1),
            over: AtomicBool::new(false),
            notify,
            input,
        });
        self.lock().insert(session_id, Arc::clone(&share));
        let dto = share.dto();
        share.changed();
        let shares = self.clone();
        tokio::spawn(async move {
            accept(listener, tls, &share, ended).await;
            let mut all = shares.lock();
            if all
                .get(&share.session_id)
                .is_some_and(|s| Arc::ptr_eq(s, &share))
            {
                all.remove(&share.session_id);
            }
            drop(all);
            // Without closing the feed: the session may be shared again by now.
            share.refuse_input();
            share.changed();
        });
        Ok(dto)
    }
}

async fn listen(address: IpAddr) -> std::io::Result<TcpListener> {
    for port in FIRST_PORT..FIRST_PORT + PORTS {
        match TcpListener::bind(SocketAddr::new(address, port)).await {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {}
            result => return result,
        }
    }
    TcpListener::bind(SocketAddr::new(address, 0)).await
}

/// Waits until a value is the wanted one, or can no longer change.
async fn until<T: PartialEq + Sync>(value: &mut watch::Receiver<T>, wanted: T) {
    let _ = value.wait_for(|v| *v == wanted).await;
}

trait Connection: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Connection for T {}

async fn accept(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    share: &Arc<Share>,
    mut ended: watch::Receiver<bool>,
) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let (stream, peer) = tokio::select! {
            () = until(&mut ended, true) => return,
            incoming = listener.accept() => match incoming {
                Ok(incoming) => incoming,
                Err(err) => {
                    tracing::debug!(%err, "A viewer could not connect");
                    // Out of files, most likely: trying at once would only burn time.
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
            },
        };
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            continue;
        };
        // Each key typed is a small packet, and should not wait for others.
        let _ = stream.set_nodelay(true);
        let (tls, share, ended) = (tls.clone(), Arc::clone(share), ended.clone());
        tokio::spawn(async move {
            let stream: Option<Box<dyn Connection>> = match tls {
                None => Some(Box::new(stream)),
                Some(tls) => match tokio::time::timeout(REQUEST_TIME, tls.accept(stream)).await {
                    Ok(Ok(stream)) => Some(Box::new(stream)),
                    _ => None,
                },
            };
            if let Some(mut stream) = stream {
                // It fails when the viewer goes away.
                let _ = Box::pin(serve(&mut *stream, peer.ip(), &share, ended)).await;
                let _ = tokio::time::timeout(REQUEST_TIME, stream.shutdown()).await;
            }
            drop(slot);
        });
    }
}

/// Reads the head of a request; what comes after it stays in `buffer`.
async fn read_head(stream: &mut dyn Connection, buffer: &mut Vec<u8>) -> std::io::Result<String> {
    let mut piece = [0_u8; 1024];
    loop {
        if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buffer.split_off(end + 4);
            let head = std::mem::replace(buffer, rest);
            return Ok(String::from_utf8_lossy(&head).into_owned());
        }
        let n = stream.read(&mut piece).await?;
        if n == 0 || buffer.len() > MAX_REQUEST {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        buffer.extend_from_slice(&piece[..n]);
    }
}

/// Reads the input that follows the head of a request.
async fn read_input(
    stream: &mut dyn Connection,
    head: &str,
    buffer: &mut Vec<u8>,
) -> std::io::Result<String> {
    let length = header(head, "content-length")
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| *n <= MAX_INPUT)
        .ok_or(std::io::ErrorKind::InvalidData)?;
    let mut piece = [0_u8; 4096];
    while buffer.len() < length {
        let n = stream.read(&mut piece).await?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buffer.extend_from_slice(&piece[..n]);
    }
    let rest = buffer.split_off(length);
    String::from_utf8(std::mem::replace(buffer, rest))
        .map_err(|_| std::io::ErrorKind::InvalidData.into())
}

fn header<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    request.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

async fn send(stream: &mut dyn Connection, text: &str) -> std::io::Result<()> {
    let write = async {
        stream.write_all(text.as_bytes()).await?;
        stream.flush().await
    };
    tokio::time::timeout(WRITE_TIME, write)
        .await
        .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
}

fn head(status: &str, kind: &str, length: Option<usize>) -> String {
    let length = length.map_or(String::new(), |n| {
        ["Content-Length: ", &n.to_string(), "\r\n"].concat()
    });
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\n{length}\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; \
         script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; \
         form-action 'none'; base-uri 'none'; frame-ancestors 'none'\r\n\
         Connection: close\r\n\r\n"
    )
}

async fn serve(
    stream: &mut dyn Connection,
    peer: IpAddr,
    share: &Arc<Share>,
    mut ended: watch::Receiver<bool>,
) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut request = tokio::time::timeout(REQUEST_TIME, read_head(stream, &mut buffer)).await??;
    // Whoever types keeps the connection for what they type next.
    while request.starts_with("POST /type ") {
        let input = read_input(stream, &request, &mut buffer);
        let input = tokio::time::timeout(REQUEST_TIME, input).await??;
        let key = header(&request, "x-key").unwrap_or_default();
        if !share.type_for(key, &input) {
            return send(stream, &head("403 Forbidden", "text/plain", Some(0))).await;
        }
        send(stream, "HTTP/1.1 204 No Content\r\n\r\n").await?;
        request = tokio::select! {
            () = until(&mut ended, true) => return Ok(()),
            next = tokio::time::timeout(IDLE_TIME, read_head(stream, &mut buffer)) => next??,
        };
    }
    let mut words = request.split_whitespace();
    let (method, path) = (words.next(), words.next().unwrap_or_default());
    let file = match path {
        _ if method != Some("GET") => None,
        "/" => Some(("text/html", PAGE)),
        "/viewer.js" => Some(("text/javascript", PAGE_JS)),
        "/charWidths.js" => Some(("text/javascript", WIDTHS_JS)),
        "/xterm.js" => Some(("text/javascript", XTERM_JS)),
        "/xterm.css" => Some(("text/css", XTERM_CSS)),
        "/watch" => {
            let given = header(&request, "x-secret").unwrap_or_default();
            if !constant_time_eq(given.as_bytes(), share.secret.as_bytes()) {
                return send(stream, &head("403 Forbidden", "text/plain", Some(0))).await;
            }
            let name = percent_decode_str(header(&request, "x-name").unwrap_or_default())
                .decode_utf8_lossy()
                .chars()
                .filter(|c| !c.is_control())
                .take(60)
                .collect::<String>();
            let Some(seat) = share.enter(name.trim().to_string(), peer) else {
                let head = head("503 Service Unavailable", "text/plain", Some(0));
                return send(stream, &head).await;
            };
            return watch_session(stream, seat, ended).await;
        }
        _ => None,
    };
    let Some((kind, content)) = file else {
        return send(stream, &head("404 Not Found", "text/plain", Some(0))).await;
    };
    send(stream, &head("200 OK", kind, Some(content.len()))).await?;
    send(stream, content).await
}

/// Waits for the answer of the user, then sends the terminal. Each line is one event: a letter
/// for its kind, then its data.
async fn watch_session(
    stream: &mut dyn Connection,
    mut seat: Seat,
    mut ended: watch::Receiver<bool>,
) -> std::io::Result<()> {
    send(stream, &head("200 OK", "text/plain", None)).await?;
    send(stream, "w\n").await?;
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut byte = [0_u8; 1];
    let deadline = tokio::time::sleep(ANSWER_TIME);
    tokio::pin!(deadline);
    loop {
        let access = *seat.access.borrow_and_update();
        match access {
            Access::Pending => {}
            Access::None => return send(stream, "n\n").await,
            Access::Watch | Access::Type => break,
        }
        tokio::select! {
            _ = seat.access.changed() => {}
            () = until(&mut ended, true) => return send(stream, "e\n").await,
            () = &mut deadline => return send(stream, "n\n").await,
            _ = ping.tick() => send(stream, "p\n").await?,
            // They send nothing more, so this is the end of the connection.
            _ = stream.read(&mut byte) => return Ok(()),
        }
    }
    let title = serde_json::Value::from(seat.share.title.as_str());
    send(stream, &format!("t{title}\nv{}\n", seat.key)).await?;
    // Tells whether they may type, also when that was decided at once.
    seat.access.mark_changed();
    'start: loop {
        let Some(mut start) = seat.share.feed.join() else {
            return send(stream, "e\n").await;
        };
        let mut screen = format!("s{}x{}\n", start.size.0, start.size.1);
        for chunk in &start.chunks {
            screen.push('o');
            screen.push_str(chunk);
            screen.push('\n');
        }
        send(stream, &screen).await?;
        loop {
            tokio::select! {
                event = start.events.recv() => match event {
                    Ok(event) => send(stream, &event_line(&event)).await?,
                    // Too slow for all of it: again from what there is now.
                    Err(RecvError::Lagged(_)) => continue 'start,
                    Err(RecvError::Closed) => return send(stream, "e\n").await,
                },
                _ = seat.access.changed() => {
                    let access = *seat.access.borrow_and_update();
                    match access {
                        Access::Type => send(stream, "i1\n").await?,
                        Access::Watch | Access::Pending => send(stream, "i0\n").await?,
                        Access::None => return send(stream, "k\n").await,
                    }
                }
                () = until(&mut ended, true) => {
                    // The last output came just before.
                    loop {
                        match start.events.try_recv() {
                            Ok(event) => send(stream, &event_line(&event)).await?,
                            Err(TryRecvError::Lagged(_)) => {}
                            Err(_) => return send(stream, "e\n").await,
                        }
                    }
                }
                _ = ping.tick() => send(stream, "p\n").await?,
                _ = stream.read(&mut byte) => return Ok(()),
            }
        }
    }
}

fn event_line(event: &SharedEvent) -> String {
    match event {
        SharedEvent::Output(data) => format!("o{data}\n"),
        SharedEvent::Resize(cols, rows) => format!("r{cols}x{rows}\n"),
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct ShareAddressDto {
    address: String,
    /// Of the network interface.
    interface: String,
}

/// The addresses of this computer that others may reach, the most likely first.
#[tauri::command]
pub(crate) async fn share_addresses_cmd() -> Vec<ShareAddressDto> {
    let main = rustconn_core::network_scan::local_ipv4_guess().map(IpAddr::V4);
    let mut found = rustconn_core::network_scan::local_interfaces();
    found.sort_by_key(|i| (Some(i.address) != main, i.address.is_ipv6()));
    found
        .into_iter()
        .map(|i| ShareAddressDto {
            address: i.address.to_string(),
            interface: i.name,
        })
        .collect()
}

#[derive(serde::Deserialize)]
pub(crate) struct ShareOptions {
    title: String,
    /// The one of this computer to serve it on.
    address: String,
    encrypted: bool,
    /// What the terminal shows now; without it, viewers see the earlier output too.
    screen: Option<String>,
}

/// Shares a session with whoever the user will let watch.
#[tauri::command]
pub(crate) async fn start_session_share_cmd(
    app: AppHandle,
    shares: State<'_, Shares>,
    pty: State<'_, PtyManager>,
    session_id: String,
    options: ShareOptions,
) -> Result<SessionShareDto, String> {
    if let Some(share) = shares.get(&session_id) {
        return Ok(share.dto());
    }
    if !crate::extras::load_settings().is_ok_and(|s| s.shares_with_people()) {
        return Err("Sharing with people is turned off in the settings".to_string());
    }
    let ShareOptions {
        title,
        address,
        encrypted,
        screen,
    } = options;
    let address: IpAddr = address
        .parse()
        .map_err(|_| format!("Invalid address: {address}"))?;
    let (feed, ended) = ShareFeed::open(pty.stream_of(&session_id)?, screen.as_deref())?;
    let notify: Notify = Box::new(move |dto| {
        let _ = app.emit("session-share:changed", dto);
    });
    let (typist, target) = (pty.inner().clone(), session_id.clone());
    let input: Input = Box::new(move |text| typist.write(&target, text));
    let started = shares
        .start(
            (session_id, title),
            address,
            encrypted,
            (feed.clone(), ended),
            (notify, input),
        )
        .await;
    if started.is_err() {
        feed.close();
    }
    started
}

#[tauri::command]
pub(crate) async fn stop_session_share_cmd(
    shares: State<'_, Shares>,
    session_id: String,
) -> Result<(), String> {
    if let Some(share) = shares.get(&session_id) {
        share.end();
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn list_session_shares_cmd(
    shares: State<'_, Shares>,
) -> Result<Vec<SessionShareDto>, String> {
    Ok(shares.lock().values().map(|s| s.dto()).collect())
}

/// Lets a viewer watch, or type too, or sends them away.
#[tauri::command]
pub(crate) async fn set_viewer_access_cmd(
    shares: State<'_, Shares>,
    session_id: String,
    viewer: u64,
    access: Access,
) -> Result<(), String> {
    if let Some(share) = shares.get(&session_id) {
        share.set_access(viewer, access);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty::PtyStreamState;
    use tokio::io::{AsyncBufReadExt as _, BufReader, Lines};
    use tokio::net::TcpStream;

    struct Shared {
        state: Arc<Mutex<PtyStreamState>>,
        shares: Shares,
        dto: SessionShareDto,
        at: SocketAddr,
        secret: String,
        typed: Arc<Mutex<String>>,
    }

    async fn share(screen: Option<&str>) -> Shared {
        let state = Arc::new(Mutex::new(PtyStreamState::default()));
        say(&state, "before");
        let feed = ShareFeed::open(Arc::clone(&state), screen).expect("open");
        let shares = Shares::default();
        let what = ("id".to_string(), "web \"1\"".to_string());
        let typed = Arc::new(Mutex::new(String::new()));
        let target = Arc::clone(&typed);
        let input: Input = Box::new(move |text| {
            target.lock().expect("typed").push_str(text);
            Ok(())
        });
        let out = (Box::new(|_| ()) as Notify, input);
        let dto = shares
            .start(what, [127, 0, 0, 1].into(), false, feed, out)
            .await
            .expect("start");
        let (at, secret) = dto.url["http://".len()..].split_once("/#").expect("url");
        Shared {
            at: at.parse().expect("address"),
            secret: secret.to_string(),
            typed,
            state,
            shares,
            dto,
        }
    }

    fn say(state: &Mutex<PtyStreamState>, text: &str) {
        let text = data_encoding::BASE64.encode(text.as_bytes());
        state.lock().expect("state").on_chunk(text);
    }

    type Answers = Lines<BufReader<TcpStream>>;

    async fn get(at: SocketAddr, request: &str) -> (String, Answers) {
        let mut stream = TcpStream::connect(at).await.expect("connect");
        let request = format!("{request}\r\n\r\n");
        stream.write_all(request.as_bytes()).await.expect("write");
        let mut lines = BufReader::new(stream).lines();
        let status = lines.next_line().await.expect("read").expect("status");
        while lines
            .next_line()
            .await
            .expect("read")
            .is_some_and(|l| !l.is_empty())
        {}
        (status, lines)
    }

    /// The next event, with its data decoded, or `None` at the end.
    async fn next(lines: &mut Answers) -> Option<String> {
        loop {
            let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
                .await
                .expect("in time")
                .expect("read")?;
            // The key differs each time.
            if line == "p" || line.starts_with('v') {
                continue;
            }
            return Some(line.strip_prefix('o').map_or_else(
                || line.clone(),
                |data| {
                    let bytes = data_encoding::BASE64.decode(data.as_bytes()).expect("data");
                    format!("o{}", String::from_utf8_lossy(&bytes))
                },
            ));
        }
    }

    fn ask(secret: &str) -> String {
        format!("GET /watch HTTP/1.1\r\nX-Secret: {secret}\r\nX-Name: Zo%C3%AB%0A")
    }

    #[tokio::test]
    async fn shows_nothing_before_the_user_agrees_and_ends_with_the_session() {
        let shared = share(Some("screen")).await;
        let (status, _) = get(shared.at, &ask("wrong")).await;
        assert!(status.contains("403"), "{status}");
        assert!(
            shared
                .shares
                .get("id")
                .expect("share")
                .dto()
                .viewers
                .is_empty()
        );

        let (status, mut lines) = get(shared.at, &ask(&shared.secret)).await;
        assert!(status.contains("200"), "{status}");
        assert_eq!(next(&mut lines).await.as_deref(), Some("w"));
        let live = shared.shares.get("id").expect("share");
        let viewer = live.dto().viewers.remove(0);
        assert_eq!((viewer.name.as_str(), viewer.allowed), ("Zoë", false));
        say(&shared.state, "after");

        live.set_access(viewer.id, Access::Watch);
        assert_eq!(next(&mut lines).await.as_deref(), Some(r#"t"web \"1\"""#));
        assert_eq!(next(&mut lines).await.as_deref(), Some("s0x0"));
        assert_eq!(next(&mut lines).await.as_deref(), Some("oscreen"));
        assert_eq!(next(&mut lines).await.as_deref(), Some("oafter"));
        assert_eq!(next(&mut lines).await.as_deref(), Some("i0"));
        say(&shared.state, "live");
        assert_eq!(next(&mut lines).await.as_deref(), Some("olive"));

        say(&shared.state, "bye");
        shared.state.lock().expect("state").on_exit(Some(0));
        assert_eq!(next(&mut lines).await.as_deref(), Some("obye"));
        assert_eq!(next(&mut lines).await.as_deref(), Some("e"));
        assert_eq!(next(&mut lines).await, None);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(shared.shares.get("id").is_none());
        // Another test may have taken the port by now, but its link is another one.
        if TcpStream::connect(shared.at).await.is_ok() {
            let (status, _) = get(shared.at, &ask(&shared.secret)).await;
            assert!(!status.contains("200"), "{status}");
        }
    }

    #[tokio::test]
    async fn nothing_is_typed_once_the_user_has_stopped() {
        let shared = share(None).await;
        let live = shared.shares.get("id").expect("share");
        let (_, mut lines) = get(shared.at, &ask(&shared.secret)).await;
        next(&mut lines).await;
        live.set_access(1, Access::Type);
        let key = live.viewers.lock().expect("viewers")[0].key.clone();
        assert!(live.type_for(&key, "ls"));

        // An input that is on its way when the user stops.
        let mut stream = TcpStream::connect(shared.at).await.expect("connect");
        let head = format!("POST /type HTTP/1.1\r\nX-Key: {key}\r\nContent-Length: 4\r\n\r\nrm");
        stream.write_all(head.as_bytes()).await.expect("write");
        tokio::time::sleep(Duration::from_millis(100)).await;
        shared.shares.stop_all();
        assert!(!live.type_for(&key, "now"));
        live.set_access(1, Access::Type);
        assert!(!live.type_for(&key, "again"));
        let _ = stream.write_all(b" x").await;
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer).await;
        assert!(!answer.contains("204"), "{answer}");
        assert_eq!(*shared.typed.lock().expect("typed"), "ls");
    }

    #[tokio::test]
    async fn a_session_can_be_shared_again_at_once() {
        let shared = share(None).await;
        shared.shares.stop_all();
        let (again, _ended) = ShareFeed::open(Arc::clone(&shared.state), None).expect("open");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(shared.shares.get("id").is_none());
        assert!(again.join().is_some());
    }

    #[tokio::test]
    async fn sends_viewers_away_and_serves_nothing_else() {
        let shared = share(None).await;
        let live = shared.shares.get("id").expect("share");
        for (path, wanted) in [
            ("/", "200"),
            ("/viewer.js", "200"),
            ("/charWidths.js", "200"),
            ("/etc/passwd", "404"),
        ] {
            let (status, _) = get(shared.at, &format!("GET {path} HTTP/1.1")).await;
            assert!(status.contains(wanted), "{path}: {status}");
        }
        let (status, _) = get(shared.at, &ask(&shared.secret).replacen("GET", "POST", 1)).await;
        assert!(status.contains("404"), "{status}");

        let (_, mut refused) = get(shared.at, &ask(&shared.secret)).await;
        next(&mut refused).await;
        live.set_access(1, Access::None);
        assert_eq!(next(&mut refused).await.as_deref(), Some("n"));

        let (_, mut removed) = get(shared.at, &ask(&shared.secret)).await;
        next(&mut removed).await;
        live.set_access(2, Access::Watch);
        next(&mut removed).await;
        next(&mut removed).await;
        // The user chose to show it.
        assert_eq!(next(&mut removed).await.as_deref(), Some("obefore"));
        next(&mut removed).await;
        live.set_access(2, Access::None);
        assert_eq!(next(&mut removed).await.as_deref(), Some("k"));

        let (_, left) = get(shared.at, &ask(&shared.secret)).await;
        drop(left);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(live.dto().viewers.is_empty());
        assert!(!shared.dto.ended);
    }

    #[tokio::test]
    async fn types_only_for_whom_the_user_lets_and_while_they_do() {
        let shared = share(None).await;
        let live = shared.shares.get("id").expect("share");
        let (_, mut lines) = get(shared.at, &ask(&shared.secret)).await;
        next(&mut lines).await;
        let key = || live.viewers.lock().expect("viewers")[0].key.clone();
        let input = |key: &str, text: &str| {
            let length = text.len();
            format!("POST /type HTTP/1.1\r\nX-Key: {key}\r\nContent-Length: {length}\r\n\r\n{text}")
        };
        let typed = || shared.typed.lock().expect("typed").clone();
        for access in [Access::Pending, Access::Watch] {
            live.set_access(1, access);
            assert!(get(shared.at, &input(&key(), "no")).await.0.contains("403"));
        }
        live.set_access(1, Access::Type);
        for wrong in ["", "wrong", &shared.secret] {
            assert!(get(shared.at, &input(wrong, "no")).await.0.contains("403"));
        }
        assert_eq!(typed(), "");

        // Two on one connection, with a character of more than one byte.
        let mut stream = TcpStream::connect(shared.at).await.expect("connect");
        let both = input(&key(), "è") + &input(&key(), "ls\r");
        stream.write_all(both.as_bytes()).await.expect("write");
        let mut answers = [0_u8; 2 * "HTTP/1.1 204 No Content\r\n\r\n".len()];
        stream.read_exact(&mut answers).await.expect("answers");
        assert_eq!(typed(), "èls\r");

        live.set_access(1, Access::Watch);
        let late = input(&key(), "no");
        stream.write_all(late.as_bytes()).await.expect("write");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.expect("answer");
        assert!(answer.contains("403"), "{answer}");
        assert_eq!(typed(), "èls\r");
    }
}
