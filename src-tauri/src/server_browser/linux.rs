//! The proxy of a page, and a say on certificates, logins and failures, on `WebKitGTK`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use gtk::prelude::*;
use tauri::Url;
use tauri::webview::PlatformWebview;
use webkit2gtk::glib::gobject_ffi;
use webkit2gtk::glib::subclass::SignalId;
use webkit2gtk::glib::translate::{IntoGlib, ToGlibPtr, ToGlibPtrMut};
use webkit2gtk::{
    AuthenticationRequest, AuthenticationRequestExt, Credential, CredentialPersistence, Download,
    DownloadExt, LoadEvent, NetworkError, NetworkProxyMode, NetworkProxySettings, PolicyError,
    WebContextExt, WebView, WebViewExt, WebsiteDataManagerExt,
};

use super::{Browser, FailureKind, Step, address};

/// Here also `localhost` goes to the proxy, so the server answers for it.
pub(super) const PROXIES_LOOPBACK: bool = true;

/// Nothing is kept outside of the web view.
pub(super) fn detach(_id: &str) {}

/// Sends the traffic of the page, and of every other with the same store, through a SOCKS proxy of
/// this computer.
pub(super) fn use_proxy(view: &PlatformWebview, port: u16) -> Result<(), String> {
    let store = view
        .inner()
        .web_context()
        .and_then(|context| context.website_data_manager())
        .ok_or("The web view of the system is not as expected")?;
    let proxy = format!("socks5://127.0.0.1:{port}");
    let mut settings = NetworkProxySettings::new(Some(&proxy), &[]);
    store.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut settings));
    Ok(())
}

/// Makes the page go through the proxy and report to `browser`. To be called on the main thread,
/// before any page is loaded.
pub(super) fn attach(view: &PlatformWebview, browser: &Arc<Browser>) -> Result<(), String> {
    let webview = view.inner();
    use_proxy(view, browser.proxy.port)?;

    // Weak, because the web view would otherwise keep alive what keeps it alive.
    let weak = Arc::downgrade(browser);
    webview.connect_load_changed({
        let weak = Weak::clone(&weak);
        move |webview, event| {
            if event == LoadEvent::Started
                && let Some(browser) = weak.upgrade()
            {
                browser.started(webview.uri().as_deref());
            }
        }
    });
    webview.connect_load_failed({
        let weak = Weak::clone(&weak);
        move |_, _, url, error| {
            if let Some(browser) = weak.upgrade() {
                browser.failed(failure_of(error), Some(url));
            }
            // The bar tells it, instead of a page of WebKit.
            true
        }
    });
    let allowed = RefCell::new(HashSet::new());
    webview.connect_load_failed_with_tls_errors({
        let weak = Weak::clone(&weak);
        move |webview, url, certificate, _| {
            let Some(browser) = weak.upgrade() else {
                return true;
            };
            let der = certificate.certificate().map(|der| der.to_vec());
            let parsed = Url::parse(url).ok();
            if let (Some(der), Some(parsed)) = (der, parsed) {
                let accepted = browser.is_accepted(&address::host_and_port(&parsed), &der);
                let host = parsed.host_str().unwrap_or_default();
                // Only once, or one that WebKit refuses anyway would be loaded without end.
                if accepted
                    && allowed.borrow_mut().insert((host.to_string(), der))
                    && let Some(context) = webview.web_context()
                {
                    context.allow_tls_certificate_for_host(certificate, host);
                    webview.load_uri(url);
                    return true;
                }
            }
            browser.failed(Some(FailureKind::Certificate), Some(url));
            true
        }
    });
    webview.connect_authenticate({
        let weak = Weak::clone(&weak);
        move |_, request| {
            let login = weak
                .upgrade()
                .and_then(|browser| login_for(&browser, request));
            authenticate(request, login);
            true
        }
    });
    save_downloads(&webview, &weak);
    // The room for the page is what GTK gives to both web views: the window also counts its frame.
    let last = Cell::new((0, 0));
    if let Some(container) = webview.parent() {
        container.connect_size_allocate(move |_, room| {
            let size = (room.width(), room.height());
            if last.replace(size) != size
                && let Some(browser) = weak.upgrade()
            {
                browser.lay_out();
            }
        });
    }
    Ok(())
}

/// Saves what the page downloads. The `on_download` of Tauri stops working when the window is opened again: it
/// belongs to the store, which stays, and keeps asking the page that is gone.
fn save_downloads(webview: &WebView, browser: &Weak<Browser>) {
    let Some(context) = webview.web_context() else {
        return;
    };
    let page = webview.downgrade();
    let browser = Weak::clone(browser);
    let handler = context.connect_download_started(move |_, download| {
        if download.web_view() != page.upgrade() {
            return;
        }
        forget_destinations(download);
        download.connect_decide_destination({
            let browser = Weak::clone(&browser);
            move |download, name| {
                let folder = dirs::download_dir().or_else(dirs::home_dir);
                let (Some(browser), Some(folder)) = (browser.upgrade(), folder) else {
                    download.cancel();
                    return true;
                };
                let destination = free_name(&folder, Path::new(name));
                // As an address: before 2.40 WebKitGTK takes nothing else.
                let Ok(address) = Url::from_file_path(&destination) else {
                    download.cancel();
                    return true;
                };
                download.set_destination(address.as_str());
                browser.download_started(&destination);
                true
            }
        });
        // A download that failed also ends with "finished".
        let failed = Rc::new(Cell::new(false));
        download.connect_failed({
            let failed = Rc::clone(&failed);
            move |_, _| failed.set(true)
        });
        let browser = Weak::clone(&browser);
        download.connect_finished(move |_| {
            if let Some(browser) = browser.upgrade() {
                browser.download_ended(!failed.get());
            }
        });
    });
    let handler = Cell::new(Some(handler));
    webview.connect_destroy(move |_| {
        if let Some(handler) = handler.take() {
            context.disconnect(handler);
        }
    });
}

/// Tauri's web view has a handler that always chooses the place first, and only the first counts.
#[expect(unsafe_code, reason = "the library has no safe wrapper for this call")]
fn forget_destinations(download: &Download) {
    let Some(signal) = SignalId::lookup("decide-destination", Download::static_type()) else {
        return;
    };
    // SAFETY: the download is live for the call, which runs no handler and reads only the arguments
    // that the mask names.
    unsafe {
        gobject_ffi::g_signal_handlers_disconnect_matched(
            download.as_ptr().cast(),
            gobject_ffi::G_SIGNAL_MATCH_ID,
            signal.into_glib(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
    }
}

/// `name` in `folder`, with a number when there is already a file with that name.
fn free_name(folder: &Path, name: &Path) -> PathBuf {
    // The server chose the name: never a path.
    let name = Path::new(name.file_name().unwrap_or_else(|| "download".as_ref()));
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let mut path = folder.join(name);
    let mut number = 1;
    while path.exists() {
        path = folder.join(format!("{stem} ({number}){extension}"));
        number += 1;
    }
    path
}

/// `None` when there is nothing to tell the user.
fn failure_of(error: &webkit2gtk::Error) -> Option<FailureKind> {
    if error.matches(PolicyError::CannotUseRestrictedPort) {
        return Some(FailureKind::Port);
    }
    // Stopped by the user or by another address, or turned into a download.
    if error.matches(NetworkError::Cancelled) || error.kind::<PolicyError>().is_some() {
        return None;
    }
    tracing::debug!(%error, "A page did not load");
    if error.matches(gtk::gio::IOErrorEnum::TimedOut) {
        return Some(FailureKind::Timeout);
    }
    Some(FailureKind::Unreachable)
}

fn login_for(browser: &Browser, request: &AuthenticationRequest) -> Option<Credential> {
    if request.is_for_proxy() {
        return None;
    }
    let host = request.host()?;
    let port = u16::try_from(request.port()).ok()?;
    let (user, password) = browser.login_for(&browser.shown_host(&host, port))?;
    Some(Credential::new(
        &user,
        &password,
        CredentialPersistence::ForSession,
    ))
}

/// Answers a site that asks for a login. Without one, it shows what it has for everybody.
#[expect(unsafe_code, reason = "the library has no safe wrapper for this call")]
fn authenticate(request: &AuthenticationRequest, login: Option<Credential>) {
    // SAFETY: both pointers are live for the call, which copies the credential; it may be null.
    unsafe {
        let mut login = login;
        let credential = login
            .as_mut()
            .map_or(ptr::null_mut(), |login| login.to_glib_none_mut().0);
        webkit2gtk::ffi::webkit_authentication_request_authenticate(
            request.to_glib_none().0,
            credential,
        );
    }
}

/// Where the page is, and whether there is one before and after it.
pub(super) fn position(view: &PlatformWebview) -> (Option<String>, bool, bool) {
    let webview: WebView = view.inner();
    (
        webview.uri().map(Into::into),
        webview.can_go_back(),
        webview.can_go_forward(),
    )
}

pub(super) fn step(view: &PlatformWebview, step: Step) {
    let webview: WebView = view.inner();
    match step {
        Step::Back => webview.go_back(),
        Step::Forward => webview.go_forward(),
        Step::Stop => webview.stop_loading(),
    }
}

/// The room for the bar and the page together.
pub(super) fn room(view: &PlatformWebview) -> Option<(f64, f64)> {
    let room = view.inner().parent()?.allocation();
    // GTK gives this to what it has not laid out yet.
    (room.width() > 1 && room.height() > 1)
        .then(|| (f64::from(room.width()), f64::from(room.height())))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::free_name;

    #[test]
    fn a_download_does_not_replace_a_file() {
        let folder = std::env::temp_dir().join(format!("nook-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let name = Path::new("disk.iso");
        assert_eq!(free_name(&folder, name), folder.join("disk.iso"));
        std::fs::write(folder.join("disk.iso"), "").unwrap();
        std::fs::write(folder.join("disk (1).iso"), "").unwrap();
        assert_eq!(free_name(&folder, name), folder.join("disk (2).iso"));
        let outside = Path::new("../../.bashrc");
        assert_eq!(free_name(&folder, outside), folder.join(".bashrc"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
