//! A window that browses the web through a server.
//!
//! The pages go through the SOCKS proxy of an `ssh` that runs in a tab of the main window. The
//! window has two web views: the bar, which is a page of Nook, and the page, which is remote and
//! cannot call anything of Nook.

mod address;
mod certificates;
mod forward;
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod native;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustconn_core::config::ConfigManager;
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
#[cfg(not(target_os = "linux"))]
use tauri::webview::DownloadEvent;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::window::WindowBuilder;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, Url, Webview, WebviewUrl,
    Window, WindowEvent,
};
use uuid::Uuid;

use crate::tab_windows::MAIN;
use forward::{Failures, Forwards, Proxy};

const WINDOW: &str = "browse-window-";
/// The page of Nook and the capabilities know it too.
const BAR: &str = "browse-bar-";
const PAGE: &str = "browse-page-";
/// Tells the bar what to show.
const STATE_EVENT: &str = "server-browser:state";
/// Tells the main window that one of these windows is gone.
const CLOSED_EVENT: &str = "server-browser:closed";
const BAR_HEIGHT: f64 = 44.0;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FailureKind {
    Timeout,
    Certificate,
    Unreachable,
    /// A port that browsers keep web pages away from.
    Port,
}

#[derive(Clone, Copy)]
enum Step {
    Back,
    Forward,
    Stop,
}

#[derive(Clone, Serialize)]
struct Failure {
    kind: FailureKind,
    host: String,
}

/// A certificate that the system does not trust, for the user to accept.
#[derive(Clone, Serialize)]
struct CertificateQuestion {
    host: String,
    fingerprint: String,
    /// The one accepted before, when the site now has another.
    previous: Option<String>,
}

#[derive(Clone, Serialize)]
struct LoginQuestion {
    host: String,
    /// The site did not take the last one.
    refused: bool,
}

#[derive(Clone, Serialize)]
struct Download {
    name: String,
    folder: String,
    done: bool,
    failed: bool,
}

/// What the bar shows.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a button or a notice of the bar"
)]
#[derive(Clone, Default, Serialize)]
pub(crate) struct BarState {
    connection_id: String,
    url: String,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    failure: Option<Failure>,
    certificate: Option<CertificateQuestion>,
    login: Option<LoginQuestion>,
    download: Option<Download>,
    tunnel_closed: bool,
}

struct Login {
    user: String,
    password: SecretString,
    /// How often it was sent for the current page. WebKit does not tell a refusal from the first
    /// question, and would send a wrong password again without end.
    sent: u32,
}

impl Login {
    /// Whether to send it once more. `opening`: the site is the one of a page that has not come
    /// yet, so it has refused what was sent before. Otherwise several parts of a page can ask at
    /// the same time.
    fn send(&mut self, opening: bool) -> bool {
        self.sent += 1;
        self.sent <= if opening { 1 } else { 40 }
    }
}

struct Inner {
    bar: BarState,
    bar_height: f64,
    /// Nothing of the page that is loading has come yet.
    waiting: bool,
    /// The next page that starts is still the one before: `WebView2` starts a page again when the
    /// site asks for a login.
    starts_again: bool,
    /// The page has started again, so the site has already had an answer.
    started_again: bool,
    forwards: Forwards,
    /// The fingerprints that the user has accepted, by `host:port`.
    accepted: BTreeMap<String, String>,
    /// The last fingerprint that each site has shown.
    seen: HashMap<String, String>,
    /// Only for as long as the window is open.
    logins: HashMap<String, Login>,
}

pub(crate) struct Browser {
    app: AppHandle,
    id: String,
    connection_id: String,
    title: String,
    /// "Cancel" in the language of the interface.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(
            dead_code,
            reason = "elsewhere the system shows the messages of a page"
        )
    )]
    cancel_label: String,
    /// The one of `ssh`.
    socks_port: u16,
    /// The one that the page uses.
    proxy: Proxy,
    failures: Failures,
    config_dir: PathBuf,
    inner: Mutex<Inner>,
}

/// The open windows, by id.
#[derive(Default)]
pub(crate) struct ServerBrowsers(
    Mutex<HashMap<String, Arc<Browser>>>,
    /// The last port of the proxy of each connection.
    Mutex<HashMap<String, u16>>,
);

impl ServerBrowsers {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Arc<Browser>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the proxy of a connection, on the port that it had before: `WebView2` lives on for a
    /// while after its window, and then refuses to open the same store with another proxy.
    async fn start_proxy(
        &self,
        connection_id: &str,
        socks_port: u16,
        failures: Failures,
    ) -> std::io::Result<Proxy> {
        let ports = || self.1.lock().unwrap_or_else(PoisonError::into_inner);
        let last = ports().get(connection_id).copied().unwrap_or(0);
        let proxy = match forward::start_proxy(last, socks_port, failures.clone()).await {
            Err(_) if last != 0 => forward::start_proxy(0, socks_port, failures).await?,
            started => started?,
        };
        ports().insert(connection_id.to_string(), proxy.port);
        Ok(proxy)
    }

    /// The browser that a window or a bar belongs to.
    fn get(&self, label: &str) -> Result<Arc<Browser>, String> {
        [WINDOW, BAR]
            .iter()
            .find_map(|prefix| label.strip_prefix(prefix))
            .and_then(|id| self.lock().get(id).cloned())
            .ok_or_else(|| "This window is closed".to_string())
    }
}

impl Browser {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes what the bar shows.
    fn update(&self, change: impl FnOnce(&mut BarState)) {
        let bar = {
            let mut inner = self.lock();
            change(&mut inner.bar);
            inner.bar.clone()
        };
        let _ = self
            .app
            .emit_to(format!("{BAR}{}", self.id), STATE_EVENT, bar);
    }

    fn page(&self) -> Result<Webview, String> {
        self.app
            .get_webview(&format!("{PAGE}{}", self.id))
            .ok_or_else(|| "This window is closed".to_string())
    }

    fn window(&self) -> Option<Window> {
        self.app.get_window(&format!("{WINDOW}{}", self.id))
    }

    fn shown_url(&self, url: &str) -> Option<Url> {
        let url = Url::parse(url).ok()?;
        Some(self.lock().forwards.to_shown(&url))
    }

    /// `host:port` as the user knows it, for one that WebKit connects to.
    #[cfg(not(windows))]
    fn shown_host(&self, host: &str, port: u16) -> String {
        let host = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        // Always with a port that is not the default of the scheme, so that it stays.
        self.shown_url(&format!("http://{host}:{port}"))
            .map_or_else(
                || format!("{host}:{port}"),
                |url| address::host_and_port(&url),
            )
    }

    /// The site of a message; WebKit gives no port when it is the default one.
    #[cfg(target_os = "macos")]
    fn shown_site(&self, host: &str, port: u16) -> String {
        if port == 0 {
            host.to_string()
        } else {
            self.shown_host(host, port)
        }
    }

    /// Whether the user has accepted this certificate. Remembers it, to ask if the page fails.
    fn is_accepted(&self, host: &str, der: &[u8]) -> bool {
        let fingerprint = certificates::fingerprint(der);
        let mut inner = self.lock();
        let accepted = inner.accepted.get(host) == Some(&fingerprint);
        inner.seen.insert(host.to_string(), fingerprint);
        accepted
    }

    /// The login for a site, or `None` after having asked for it.
    fn login_for(&self, host: &str) -> Option<(String, String)> {
        let mut inner = self.lock();
        let page = Url::parse(&inner.bar.url).ok();
        let opening = (inner.waiting || inner.started_again)
            && page.is_some_and(|url| address::host_and_port(&url) == host);
        if let Some(login) = inner.logins.get_mut(host)
            && login.send(opening)
        {
            let password = login.password.expose_secret().to_string();
            return Some((login.user.clone(), password));
        }
        let refused = inner.logins.remove(host).is_some();
        drop(inner);
        self.update(|bar| {
            bar.login = Some(LoginQuestion {
                host: host.to_string(),
                refused,
            });
        });
        None
    }

    fn started(&self, url: Option<&str>) {
        let url = url.and_then(|url| self.shown_url(url));
        {
            let mut inner = self.lock();
            inner.waiting = true;
            inner.started_again = std::mem::take(&mut inner.starts_again);
            if inner.started_again {
                // The question stays, and a login that was sent is not sent once more.
                return;
            }
            for login in inner.logins.values_mut() {
                login.sent = 0;
            }
        }
        self.update(|bar| {
            bar.download = bar.download.take().filter(|d| !d.done && !d.failed);
            bar.loading = true;
            bar.failure = None;
            bar.certificate = None;
            bar.login = None;
            if let Some(url) = url.filter(address::is_web) {
                bar.url = url.into();
            }
        });
    }

    fn question_about(&self, host: &str) -> Option<CertificateQuestion> {
        let inner = self.lock();
        let fingerprint = inner.seen.get(host).cloned();
        let previous = inner.accepted.get(host).cloned();
        drop(inner);
        Some(CertificateQuestion {
            host: host.to_string(),
            fingerprint: fingerprint?,
            previous,
        })
    }

    /// The page did not load. Without a `kind` there is nothing to tell the user.
    fn failed(&self, kind: Option<FailureKind>, url: Option<&str>) {
        let url = url
            .and_then(|url| self.shown_url(url))
            .or_else(|| Url::parse(&self.lock().bar.url).ok());
        let host = url.as_ref().map(address::host_and_port).unwrap_or_default();
        let certificate = self
            .question_about(&host)
            .filter(|_| kind == Some(FailureKind::Certificate));
        self.update(|bar| {
            bar.loading = false;
            let Some(kind) = kind else {
                return;
            };
            if let Some(url) = url {
                bar.url = url.into();
            }
            bar.failure = certificate.is_none().then_some(Failure { kind, host });
            bar.certificate = certificate;
        });
    }

    /// Asks about a certificate that was refused, if the page is the one that needs it.
    #[cfg(windows)]
    fn refused_certificate(&self, host: &str) {
        let inner = self.lock();
        let page = Url::parse(&inner.bar.url).ok();
        let ours = inner.waiting && page.is_some_and(|url| address::host_and_port(&url) == host);
        drop(inner);
        if ours {
            self.failed(Some(FailureKind::Certificate), None);
        }
    }

    /// The address of the page, unless the user has a question about it to answer.
    #[cfg(windows)]
    fn page_without_question(&self) -> Option<Url> {
        let inner = self.lock();
        let asked = inner.bar.certificate.is_some() || inner.bar.login.is_some();
        Url::parse(&inner.bar.url)
            .ok()
            .filter(|url| !asked && address::is_web(url))
    }

    /// The page has ended because the site asks for a login, and starts again by itself.
    #[cfg(windows)]
    fn starts_again(&self) {
        self.lock().starts_again = true;
    }

    /// The local address that leads to one of the server itself.
    async fn forwarded(&self, url: &Url, host: String) -> Result<Url, String> {
        let known = self.lock().forwards.to_local(url);
        if let Some(local) = known {
            return Ok(local);
        }
        let port = url.port_or_known_default().unwrap_or(80);
        let opened = forward::open(self.socks_port, host, port, self.failures.clone())
            .await
            .map_err(|e| format!("Could not open a local port: {e}"))?;
        let mut inner = self.lock();
        inner.forwards.add(opened);
        let local = inner.forwards.to_local(url);
        drop(inner);
        // Never the address as it is: it would be a page of this computer.
        local.ok_or_else(|| "This is not a web address".to_string())
    }

    /// The server could not reach a host. Ends the page, if that is where it should come from.
    fn unreachable(&self, host: &str, port: u16) {
        let mut inner = self.lock();
        let url = Url::parse(&inner.bar.url).ok();
        let ours = inner.waiting && url.is_some_and(|url| address::leads_to(&url, host, port));
        inner.waiting = inner.waiting && !ours;
        drop(inner);
        if !ours {
            return;
        }
        self.failed(Some(FailureKind::Unreachable), None);
        if let Ok(page) = self.page() {
            let _ = page.with_webview(|view| native::step(&view, Step::Stop));
        }
    }

    /// Loads an address. One that means the server itself first gets a forward.
    async fn go(self: Arc<Self>, url: Url) -> Result<(), String> {
        let target = match address::loopback_host(&url) {
            Some(host) if !native::PROXIES_LOOPBACK => self.forwarded(&url, host).await?,
            _ => url.clone(),
        };
        self.update(|bar| {
            bar.url = url.into();
            bar.loading = true;
        });
        self.page()?
            .navigate(target)
            .map_err(|e| format!("Could not open the page: {e}"))
    }

    /// Whether Tauri would take `url` for a page of Nook, which may call its commands: with
    /// `tauri dev` they come from a port of `localhost`.
    fn is_of_nook(&self, url: &Url) -> bool {
        #[cfg(windows)]
        if native::is_taken(url) {
            return true;
        }
        let own = self.app.config().build.dev_url.as_ref();
        tauri::is_dev() && own.is_some_and(|own| own.origin() == url.origin())
    }

    /// Whether the page may go to `url` as it is.
    fn allows(self: &Arc<Self>, url: &Url) -> bool {
        if !address::is_web(url) {
            // Above all not the pages of Nook, which may call its commands.
            return matches!(url.scheme(), "about" | "blob" | "data");
        }
        if native::PROXIES_LOOPBACK {
            return !self.is_of_nook(url);
        }
        if address::loopback_host(url).is_none() || self.lock().forwards.is_local(url) {
            return true;
        }
        let (browser, url) = (Arc::clone(self), url.clone());
        tauri::async_runtime::spawn(async move {
            if let Err(err) = browser.go(url).await {
                tracing::warn!(%err, "A page asked for an address that did not open");
            }
        });
        false
    }

    /// Tells the bar where the page is now.
    fn report_position(self: &Arc<Self>, loaded: bool) {
        let Ok(page) = self.page() else {
            return;
        };
        let browser = Arc::clone(self);
        let _ = page.with_webview(move |view| {
            let (url, back, forward) = native::position(&view);
            let url = url.and_then(|url| browser.shown_url(&url));
            browser.update(|bar| {
                bar.can_go_back = back;
                bar.can_go_forward = forward;
                if loaded {
                    bar.loading = false;
                }
                // After a failure the page still has the address of the one before.
                let failed = bar.failure.is_some() || bar.certificate.is_some();
                if let Some(url) = url.filter(|url| !failed && address::is_web(url)) {
                    bar.url = url.into();
                }
            });
        });
    }

    fn download_started(&self, destination: &Path) {
        let name = destination.file_name().unwrap_or_default();
        let folder = destination.parent().unwrap_or(destination);
        self.update(|bar| {
            bar.loading = false;
            bar.download = Some(Download {
                name: name.to_string_lossy().into_owned(),
                folder: folder.display().to_string(),
                done: false,
                failed: false,
            });
        });
    }

    fn download_ended(&self, success: bool) {
        self.update(|bar| {
            if let Some(download) = &mut bar.download {
                download.done = success;
                download.failed = !success;
            }
        });
    }

    /// Puts the bar over the page.
    #[cfg(not(target_os = "linux"))]
    fn lay_out(self: &Arc<Self>) {
        let Some(window) = self.window() else {
            return;
        };
        if let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) {
            let size = size.to_logical::<f64>(scale);
            self.place(size.width, size.height);
        }
    }

    /// Puts the bar over the page.
    #[cfg(target_os = "linux")]
    fn lay_out(self: &Arc<Self>) {
        let browser = Arc::clone(self);
        if let Ok(page) = self.page() {
            let _ = page.with_webview(move |view| {
                if let Some((width, height)) = native::room(&view) {
                    browser.place(width, height);
                }
            });
        }
    }

    fn place(&self, width: f64, height: f64) {
        let bar = self.lock().bar_height;
        let place = |label: String, top: f64, height: f64| {
            if let Some(view) = self.app.get_webview(&label) {
                let _ = view.set_bounds(tauri::Rect {
                    position: LogicalPosition::new(0.0, top).into(),
                    size: LogicalSize::new(width, height.max(1.0)).into(),
                });
            }
        };
        place(format!("{BAR}{}", self.id), 0.0, bar);
        place(format!("{PAGE}{}", self.id), bar, height - bar);
    }

    fn build(self: &Arc<Self>) -> tauri::Result<Window> {
        let window = WindowBuilder::new(&self.app, format!("{WINDOW}{}", self.id))
            .title(&self.title)
            .inner_size(1100.0, 760.0)
            .min_inner_size(480.0, 320.0);
        // With the usual style the content starts under the title.
        #[cfg(target_os = "macos")]
        let window = window.title_bar_style(tauri::TitleBarStyle::Transparent);
        let window = window.build()?;
        let bar = WebviewBuilder::new(
            format!("{BAR}{}", self.id),
            WebviewUrl::App("index.html".into()),
        )
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false);
        let blank = Url::parse("about:blank").map_err(|_| tauri::Error::WindowNotFound)?;
        let mut page =
            WebviewBuilder::new(format!("{PAGE}{}", self.id), WebviewUrl::External(blank))
                .on_navigation({
                    let browser = Arc::clone(self);
                    move |url| browser.allows(url)
                })
                .on_page_load({
                    let browser = Arc::clone(self);
                    move |_, load| {
                        browser.lock().waiting = false;
                        browser.report_position(load.event() == PageLoadEvent::Finished);
                    }
                })
                .on_document_title_changed({
                    let browser = Arc::clone(self);
                    move |_, title| {
                        if let Some(window) = browser.window() {
                            let title = title.trim();
                            let _ = window.set_title(&if title.is_empty() {
                                browser.title.clone()
                            } else {
                                format!("{title} — {}", browser.title)
                            });
                        }
                        // Pages that change their address by themselves mostly change the title too.
                        browser.report_position(false);
                    }
                })
                .on_new_window({
                    let browser = Arc::clone(self);
                    move |url, _| {
                        if browser.allows(&url)
                            && address::is_web(&url)
                            && let Ok(page) = browser.page()
                        {
                            let _ = page.navigate(url);
                        }
                        NewWindowResponse::Deny
                    }
                });
        // Cookies and proxy belong to the store, so each server needs its own.
        let store = Uuid::parse_str(&self.connection_id).unwrap_or_else(|_| Uuid::new_v4());
        #[cfg(target_os = "macos")]
        {
            page = page.profile_identifier(*store.as_bytes());
        }
        #[cfg(not(target_os = "macos"))]
        {
            let data = self.app.path().app_local_data_dir()?.join("browser");
            std::fs::create_dir_all(&data)?;
            // Only for this user: the cookies are in there.
            #[cfg(unix)]
            std::fs::set_permissions(&data, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            page = page.data_directory(data.join(store.to_string()));
        }
        #[cfg(windows)]
        {
            page = page.additional_browser_args(&native::arguments(self.proxy.port));
        }
        #[cfg(not(target_os = "linux"))]
        {
            page = page.on_download({
                let browser = Arc::clone(self);
                move |_, event| {
                    match event {
                        DownloadEvent::Requested { destination, .. } => {
                            browser.download_started(destination);
                        }
                        DownloadEvent::Finished { success, .. } => browser.download_ended(success),
                        _ => {}
                    }
                    true
                }
            });
        }
        let start = LogicalPosition::new(0.0, 0.0);
        let size = LogicalSize::new(1100.0, BAR_HEIGHT);
        let views = window
            .add_child(page, start, size)
            .and_then(|_| window.add_child(bar, start, size));
        if let Err(err) = views {
            let _ = window.destroy();
            return Err(err);
        }
        Ok(window)
    }

    /// Runs `native::attach` on the main thread.
    async fn attach(self: &Arc<Self>) -> Result<(), String> {
        let (done, attached) = tokio::sync::oneshot::channel();
        let browser = Arc::clone(self);
        self.page()?
            .with_webview(move |view| {
                let _ = done.send(native::attach(&view, &browser));
            })
            .map_err(|e| format!("Could not open a new window: {e}"))?;
        attached
            .await
            .map_err(|_| "This window is closed".to_string())?
    }
}

/// Opens a window that browses through the proxy on `socks_port`, and returns its label.
#[tauri::command]
pub(crate) async fn open_server_browser_cmd(
    app: AppHandle,
    connection_id: String,
    title: String,
    cancel_label: String,
    socks_port: u16,
) -> Result<String, String> {
    let config = ConfigManager::new().map_err(|e| e.to_string())?;
    let config_dir = config.config_dir().to_path_buf();
    let accepted = certificates::load(&config_dir, &connection_id)?;
    let (failures, mut failed) = tokio::sync::mpsc::unbounded_channel();
    let proxy = app
        .state::<ServerBrowsers>()
        .start_proxy(&connection_id, socks_port, failures.clone())
        .await
        .map_err(|e| format!("Could not open a local port: {e}"))?;
    let browser = Arc::new(Browser {
        app: app.clone(),
        id: Uuid::new_v4().to_string(),
        title,
        cancel_label,
        socks_port,
        proxy,
        failures,
        inner: Mutex::new(Inner {
            bar: BarState {
                connection_id: connection_id.clone(),
                ..BarState::default()
            },
            bar_height: BAR_HEIGHT,
            waiting: false,
            starts_again: false,
            started_again: false,
            forwards: Forwards::default(),
            accepted,
            seen: HashMap::new(),
            logins: HashMap::new(),
        }),
        connection_id,
        config_dir,
    });
    let weak = Arc::downgrade(&browser);
    tauri::async_runtime::spawn(async move {
        while let Some((host, port)) = failed.recv().await {
            let Some(browser) = weak.upgrade() else {
                break;
            };
            browser.unreachable(&host, port);
        }
    });
    let id = browser.id.clone();
    // Before the window: the bar asks for its state at once.
    app.state::<ServerBrowsers>()
        .lock()
        .insert(id.clone(), Arc::clone(&browser));
    let forget = |app: &AppHandle| {
        app.state::<ServerBrowsers>().lock().remove(&id);
        native::detach(&id);
    };
    let window = browser.build().map_err(|e| {
        forget(&app);
        format!("Could not open a new window: {e}")
    })?;
    // It may have locked while the tunnel was opening.
    if app.state::<crate::app_lock::AppLockState>().is_locked() {
        let _ = window.hide();
    }
    if let Err(err) = browser.attach().await {
        forget(&app);
        let _ = window.destroy();
        return Err(err);
    }
    browser.lay_out();
    let label = window.label().to_string();
    window.on_window_event({
        let (app, id, label) = (app.clone(), id.clone(), label.clone());
        let browser = Arc::downgrade(&browser);
        move |event| match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(browser) = browser.upgrade() {
                    browser.lay_out();
                }
            }
            WindowEvent::Destroyed => {
                let closed = app.state::<ServerBrowsers>().lock().remove(&id);
                #[cfg(not(windows))]
                if let Some(closed) = &closed {
                    give_back_proxy(&app, &closed.connection_id);
                }
                drop(closed);
                native::detach(&id);
                let _ = app.emit_to(MAIN, CLOSED_EVENT, &label);
            }
            _ => {}
        }
    });
    Ok(label)
}

/// Two windows of a connection share the store, which goes through the proxy of the last one
/// opened: when that closes, another that is still open puts its own back.
#[cfg(not(windows))]
fn give_back_proxy(app: &AppHandle, connection_id: &str) {
    let other = app
        .state::<ServerBrowsers>()
        .lock()
        .values()
        .find(|browser| browser.connection_id == connection_id)
        .cloned();
    let Some(other) = other else { return };
    let port = other.proxy.port;
    let changed = other.page().map(|page| {
        page.with_webview(move |view| {
            if let Err(error) = native::use_proxy(&view, port) {
                tracing::warn!(%error, "The other window of the connection has no proxy");
            }
        })
    });
    if !matches!(changed, Ok(Ok(()))) {
        tracing::warn!("The other window of the connection has no proxy");
    }
}

#[tauri::command]
pub(crate) fn server_browser_state_cmd(
    browsers: State<'_, ServerBrowsers>,
    webview: Webview,
) -> Result<BarState, String> {
    Ok(browsers.get(webview.label())?.lock().bar.clone())
}

/// Opens what the user has typed.
#[tauri::command]
pub(crate) async fn server_browser_go_cmd(
    browsers: State<'_, ServerBrowsers>,
    webview: Webview,
    address: String,
) -> Result<(), String> {
    let browser = browsers.get(webview.label())?;
    let url = address::parse(&address)?;
    Arc::clone(&browser).go(url).await?;
    let _ = browser.page()?.set_focus();
    Ok(())
}

/// The buttons of the bar: `back`, `forward`, `stop` and `reload`.
#[tauri::command]
pub(crate) async fn server_browser_step_cmd(
    browsers: State<'_, ServerBrowsers>,
    webview: Webview,
    step: String,
) -> Result<(), String> {
    let browser = browsers.get(webview.label())?;
    let step = match step.as_str() {
        "back" => Step::Back,
        "forward" => Step::Forward,
        "stop" => Step::Stop,
        _ => return browser.reload().await,
    };
    browser
        .page()?
        .with_webview(move |view| native::step(&view, step))
        .map_err(|e| e.to_string())
}

impl Browser {
    /// Loads the shown address again: the page may never have got there.
    async fn reload(self: Arc<Self>) -> Result<(), String> {
        let shown = self.lock().bar.url.clone();
        if shown.is_empty() {
            return Ok(());
        }
        let page = self.page()?;
        let current = page.url().ok().and_then(|url| self.shown_url(url.as_str()));
        if current.is_some_and(|url| url.as_str() == shown) {
            return page.reload().map_err(|e| e.to_string());
        }
        self.go(address::parse(&shown)?).await
    }
}

/// Accepts the certificate that the bar has shown, and loads the page.
#[tauri::command]
pub(crate) async fn server_browser_trust_cmd(
    browsers: State<'_, ServerBrowsers>,
    webview: Webview,
    host: String,
    fingerprint: String,
) -> Result<(), String> {
    let browser = browsers.get(webview.label())?;
    certificates::accept(
        &browser.config_dir,
        &browser.connection_id,
        &host,
        &fingerprint,
    )?;
    browser.lock().accepted.insert(host, fingerprint);
    browser.reload().await
}

/// Uses a login for a site until the window is closed.
#[tauri::command]
pub(crate) async fn server_browser_login_cmd(
    browsers: State<'_, ServerBrowsers>,
    webview: Webview,
    host: String,
    user: String,
    password: String,
) -> Result<(), String> {
    let browser = browsers.get(webview.label())?;
    let login = Login {
        user,
        password: SecretString::from(password),
        sent: 0,
    };
    {
        let mut inner = browser.lock();
        inner.logins.insert(host, login);
        inner.starts_again = false;
    }
    browser.reload().await
}

/// Makes room for what the bar has to say.
#[tauri::command]
pub(crate) async fn server_browser_bar_height_cmd(
    browsers: State<'_, ServerBrowsers>,
    webview: Webview,
    height: f64,
) -> Result<(), String> {
    let browser = browsers.get(webview.label())?;
    browser.lock().bar_height = height.clamp(BAR_HEIGHT, 280.0);
    browser.lay_out();
    Ok(())
}

/// Tells a window whether its tunnel is up.
#[tauri::command]
pub(crate) async fn server_browser_tunnel_cmd(
    browsers: State<'_, ServerBrowsers>,
    label: String,
    open: bool,
) -> Result<(), String> {
    browsers
        .get(&label)?
        .update(|bar| bar.tunnel_closed = !open);
    Ok(())
}

#[tauri::command]
pub(crate) async fn focus_server_browser_cmd(
    browsers: State<'_, ServerBrowsers>,
    label: String,
) -> Result<(), String> {
    let window = browsers.get(&label)?.window();
    let window = window.ok_or("This window is closed")?;
    let _ = window.unminimize();
    window
        .set_focus()
        .map_err(|e| format!("Could not show the window: {e}"))
}

#[tauri::command]
pub(crate) async fn close_server_browser_cmd(
    browsers: State<'_, ServerBrowsers>,
    label: String,
) -> Result<(), String> {
    // It may have been closed by the user in the meantime.
    if let Some(window) = browsers.get(&label).ok().and_then(|b| b.window()) {
        let _ = window.destroy();
    }
    Ok(())
}

/// Hides these windows while the app is locked, and shows them again.
pub(crate) fn hide_all(app: &AppHandle, hide: bool) {
    for (label, window) in app.windows() {
        if label.starts_with(WINDOW) {
            let _ = if hide { window.hide() } else { window.show() };
        }
    }
}

/// Closes the focused window, for the menu shared by all windows, when it is one of these.
#[cfg(target_os = "macos")]
pub(crate) fn close_focused(app: &AppHandle) -> bool {
    let window = app
        .windows()
        .into_values()
        .find(|window| window.label().starts_with(WINDOW) && window.is_focused().unwrap_or(false));
    window.is_some_and(|window| window.close().is_ok())
}

#[cfg(test)]
mod tests {
    use super::{Login, SecretString};

    #[test]
    fn a_refused_login_is_not_sent_again() {
        let mut login = Login {
            user: "admin".into(),
            password: SecretString::from("wrong"),
            sent: 0,
        };
        assert!(login.send(true));
        assert!(!login.send(true));
        login.sent = 0;
        // The images of a page.
        assert!((0..40).all(|_| login.send(false)));
        assert!(!login.send(false));
    }
}
