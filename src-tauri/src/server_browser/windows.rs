//! The proxy of a page, and a say on certificates, logins and failures, on `WebView2`.

#![expect(
    clippy::multiple_unsafe_ops_per_block,
    reason = "every call to a COM library is one"
)]

use std::sync::{Arc, Weak};

use data_encoding::BASE64;
use tauri::Url;
use tauri::webview::PlatformWebview;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW,
    COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL, COREWEBVIEW2_WEB_ERROR_STATUS,
    COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT,
    COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED,
    COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID,
    COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED,
    COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
    COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
    COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED, ICoreWebView2_10,
    ICoreWebView2_14, ICoreWebView2BasicAuthenticationRequestedEventArgs,
    ICoreWebView2NavigationCompletedEventArgs, ICoreWebView2NavigationCompletedEventArgs2,
    ICoreWebView2ServerCertificateErrorDetectedEventArgs,
};
use webview2_com::{
    BasicAuthenticationRequestedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, ServerCertificateErrorDetectedEventHandler, take_pwstr,
};
use windows_core::{BOOL, HSTRING, Interface, PWSTR};

use super::{Browser, FailureKind, Step, address};

/// With the arguments below also `localhost` goes to the proxy, so the server answers for it.
pub(super) const PROXIES_LOOPBACK: bool = true;

/// What the browser is started with. Names are only for the server to look up, and nothing may go
/// around the proxy.
pub(super) fn arguments(proxy_port: u16) -> String {
    [
        // The ones of Tauri, which these replace.
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection",
        &format!("--proxy-server=socks5://127.0.0.1:{proxy_port}"),
        "--proxy-bypass-list=<-loopback>",
        "--host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE 127.0.0.1\"",
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    ]
    .join(" ")
}

/// Whether Tauri answers for `url` itself: that is how its own addresses, the pages of Nook among
/// them, look on Windows.
pub(super) fn is_taken(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    ["tauri.", "ipc.", "asset."]
        .iter()
        .any(|scheme| host.starts_with(scheme))
        && (url.scheme() == "http" || host.ends_with(".localhost"))
}

/// Nothing is kept outside of the web view.
pub(super) fn detach(_id: &str) {}

/// Makes the page report to `browser`. To be called on the main thread, before any page is loaded.
pub(super) fn attach(view: &PlatformWebview, browser: &Arc<Browser>) -> Result<(), String> {
    connect(view, browser).map_err(|err| {
        tracing::warn!(%err, "The web view does not take the handlers");
        "The web view of the system is not as expected".to_string()
    })
}

#[expect(unsafe_code, reason = "WebView2 is a COM library")]
fn connect(view: &PlatformWebview, browser: &Arc<Browser>) -> windows_core::Result<()> {
    // Weak, because the web view would otherwise keep alive what keeps it alive.
    let weak = Arc::downgrade(browser);
    let mut token = 0;
    // SAFETY: the web view is live, this is its thread, and each handler gets live arguments.
    unsafe {
        let webview = view.controller().CoreWebView2()?;
        webview.Settings()?.SetIsBuiltInErrorPageEnabled(false)?;
        webview.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new({
                let browser = Weak::clone(&weak);
                move |_, args| {
                    let (Some(args), Some(browser)) = (args, browser.upgrade()) else {
                        return Ok(());
                    };
                    let mut cancelled = BOOL::default();
                    args.Cancel(&raw mut cancelled)?;
                    if !cancelled.as_bool() {
                        browser.started(Some(&text(|url| args.Uri(url))?));
                    }
                    Ok(())
                }
            })),
            &raw mut token,
        )?;
        // Tauri asks only about the page itself.
        webview.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new({
                let browser = Weak::clone(&weak);
                move |_, args| {
                    let (Some(args), Some(browser)) = (args, browser.upgrade()) else {
                        return Ok(());
                    };
                    let url = Url::parse(&text(|url| args.Uri(url))?);
                    args.SetCancel(url.is_ok_and(|url| browser.is_of_nook(&url)))
                }
            })),
            &raw mut token,
        )?;
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new({
                let browser = Weak::clone(&weak);
                move |_, args| match (args, browser.upgrade()) {
                    (Some(args), Some(browser)) => completed(&browser, &args),
                    _ => Ok(()),
                }
            })),
            &raw mut token,
        )?;
        webview
            .cast::<ICoreWebView2_14>()?
            .add_ServerCertificateErrorDetected(
                &ServerCertificateErrorDetectedEventHandler::create(Box::new({
                    let browser = Weak::clone(&weak);
                    move |_, args| {
                        let Some(args) = args else {
                            return Ok(());
                        };
                        let accepted = match browser.upgrade() {
                            Some(browser) => is_accepted(&browser, &args)?,
                            None => false,
                        };
                        args.SetAction(if accepted {
                            COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW
                        } else {
                            COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL
                        })
                    }
                })),
                &raw mut token,
            )?;
        webview
            .cast::<ICoreWebView2_10>()?
            .add_BasicAuthenticationRequested(
                &BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, args| match (
                    args,
                    weak.upgrade(),
                ) {
                    (Some(args), Some(browser)) => log_in(&browser, &args),
                    (Some(args), None) => args.SetCancel(true),
                    _ => Ok(()),
                })),
                &raw mut token,
            )?;
    }
    Ok(())
}

/// The text that `read` gives.
fn text(read: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> windows_core::Result<String> {
    let mut text = PWSTR::null();
    read(&raw mut text)?;
    Ok(take_pwstr(text))
}

#[expect(unsafe_code, reason = "WebView2 is a COM library")]
fn completed(
    browser: &Browser,
    args: &ICoreWebView2NavigationCompletedEventArgs,
) -> windows_core::Result<()> {
    let (mut loaded, mut status) = (BOOL::default(), COREWEBVIEW2_WEB_ERROR_STATUS::default());
    let mut answer = 0;
    // SAFETY: all are live for the calls.
    unsafe {
        args.IsSuccess(&raw mut loaded)?;
        args.WebErrorStatus(&raw mut status)?;
        args.cast::<ICoreWebView2NavigationCompletedEventArgs2>()?
            .HttpStatusCode(&raw mut answer)?;
    }
    tracing::debug!(
        loaded = loaded.as_bool(),
        status = status.0,
        answer,
        "A page ended"
    );
    if status == COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED {
        browser.starts_again();
    }
    // A site that answered with an error still has a page.
    if loaded.as_bool() || answer != 0 {
        return Ok(());
    }
    // A question to the user also ends the page, and says more than the reason given here.
    if let Some(url) = browser.page_without_question() {
        browser.failed(failure_of(status, &url), None);
    }
    Ok(())
}

/// `None` when there is nothing to tell the user.
fn failure_of(status: COREWEBVIEW2_WEB_ERROR_STATUS, url: &Url) -> Option<FailureKind> {
    if url.port().is_some_and(|port| BLOCKED_PORTS.contains(&port)) {
        return Some(FailureKind::Port);
    }
    match status {
        // Stopped by the user or by another address, or turned into a download.
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED => None,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => Some(FailureKind::Timeout),
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED => Some(FailureKind::Certificate),
        _ => Some(FailureKind::Unreachable),
    }
}

/// The ports that browsers keep web pages away from, by the Fetch standard. `WebView2` does not
/// tell this reason from others.
const BLOCKED_PORTS: [u16; 83] = [
    0, 1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101,
    102, 103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427,
    465, 512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990,
    993, 995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667,
    6668, 6669, 6679, 6697, 10080,
];

#[expect(unsafe_code, reason = "WebView2 is a COM library")]
fn is_accepted(
    browser: &Browser,
    args: &ICoreWebView2ServerCertificateErrorDetectedEventArgs,
) -> windows_core::Result<bool> {
    // SAFETY: both are live for the call.
    let (url, pem) = unsafe {
        (
            text(|url| args.RequestUri(url))?,
            text(|pem| args.ServerCertificate()?.ToPemEncoding(pem))?,
        )
    };
    Ok(match (Url::parse(&url), der_of(&pem)) {
        (Ok(url), Some(der)) => {
            let host = address::host_and_port(&url);
            let accepted = browser.is_accepted(&host, &der);
            if !accepted {
                // The page itself then ends as if the user had stopped it.
                browser.refused_certificate(&host);
            }
            accepted
        }
        _ => false,
    })
}

fn der_of(pem: &str) -> Option<Vec<u8>> {
    let base64: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .flat_map(|line| line.split_ascii_whitespace())
        .collect();
    BASE64
        .decode(base64.as_bytes())
        .ok()
        .filter(|der| !der.is_empty())
}

/// Answers a site that asks for a login. Without one, it shows what it has for everybody.
#[expect(unsafe_code, reason = "WebView2 is a COM library")]
fn log_in(
    browser: &Browser,
    args: &ICoreWebView2BasicAuthenticationRequestedEventArgs,
) -> windows_core::Result<()> {
    // SAFETY: the arguments are live for the call, which copies the texts.
    unsafe {
        let url = Url::parse(&text(|url| args.Uri(url))?);
        let login = url
            .ok()
            .and_then(|url| browser.login_for(&address::host_and_port(&url)));
        let Some((user, password)) = login else {
            return args.SetCancel(true);
        };
        let response = args.Response()?;
        response.SetUserName(&HSTRING::from(user))?;
        response.SetPassword(&HSTRING::from(password))
    }
}

/// Where the page is, and whether there is one before and after it.
#[expect(unsafe_code, reason = "WebView2 is a COM library")]
pub(super) fn position(view: &PlatformWebview) -> (Option<String>, bool, bool) {
    let (mut back, mut forward) = (BOOL::default(), BOOL::default());
    // SAFETY: the web view is live and this is its thread.
    let url = unsafe {
        view.controller().CoreWebView2().and_then(|webview| {
            webview.CanGoBack(&raw mut back)?;
            webview.CanGoForward(&raw mut forward)?;
            text(|url| webview.Source(url))
        })
    };
    (url.ok(), back.as_bool(), forward.as_bool())
}

#[expect(unsafe_code, reason = "WebView2 is a COM library")]
pub(super) fn step(view: &PlatformWebview, step: Step) {
    // SAFETY: the web view is live and this is its thread.
    let done = unsafe {
        view.controller()
            .CoreWebView2()
            .and_then(|webview| match step {
                Step::Back => webview.GoBack(),
                Step::Forward => webview.GoForward(),
                Step::Stop => webview.Stop(),
            })
    };
    if let Err(err) = done {
        tracing::debug!(%err, "The web view did not do a step");
    }
}

#[cfg(test)]
mod tests {
    use super::{der_of, is_taken};

    #[test]
    fn reads_a_certificate() {
        let pem = "-----BEGIN CERTIFICATE-----\r\nAQID\r\nBAU=\r\n-----END CERTIFICATE-----\r\n";
        assert_eq!(der_of(pem), Some(vec![1, 2, 3, 4, 5]));
        assert_eq!(der_of("AQID"), Some(vec![1, 2, 3]));
        assert_eq!(der_of("-----BEGIN CERTIFICATE-----"), None);
    }

    #[test]
    fn knows_the_addresses_of_nook() {
        let taken = |url: &str| is_taken(&url.parse().unwrap());
        assert!(taken("http://tauri.localhost/index.html"));
        assert!(taken("https://tauri.localhost/"));
        assert!(taken("http://ipc.localhost/get_inventory"));
        // The filter of the web view looks only at the start of the name.
        assert!(taken("http://ipc.example.com/"));
        assert!(!taken("https://tauri.app/"));
        assert!(!taken("http://localhost:3000/"));
        assert!(!taken("http://intranet/tauri.localhost"));
    }
}
