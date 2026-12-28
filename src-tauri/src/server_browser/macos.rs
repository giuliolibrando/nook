//! What Tauri does not offer for a page: a proxy of its own, a say on certificates and logins,
//! the reason why a page did not load, and the messages that a page shows.
//!
//! The delegates that Tauri gives to the web view stay. They only become instances of a subclass
//! with the missing methods.

#![expect(
    unsafe_code,
    clippy::multiple_unsafe_ops_per_block,
    reason = "WebKit has no safe interface; every message goes to an object that WebKit has just \
              handed over, on the main thread"
)]

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Arc, Mutex, PoisonError};

use block2::{Block, RcBlock};
use objc2::encode::{Encoding, RefEncode};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::{NSArray, NSData, NSString};

use tauri::webview::PlatformWebview;

use super::{Browser, FailureKind, Step};

#[repr(C)]
struct SecTrust([u8; 0]);

// SAFETY: this is how the Objective-C runtime describes a `SecTrustRef`.
unsafe impl RefEncode for SecTrust {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__SecTrust", &[]));
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTrustGetCertificateAtIndex(trust: *mut SecTrust, index: isize) -> *mut c_void;
    fn SecCertificateCopyData(certificate: *mut c_void) -> *mut NSData;
}

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// Looks in everything that is loaded (`RTLD_DEFAULT`).
const ANYWHERE: *mut c_void = std::ptr::without_provenance_mut(usize::MAX - 1);

/// The browser of each web view, by the address of the view.
static BROWSERS: Mutex<Option<HashMap<usize, Arc<Browser>>>> = Mutex::new(None);

fn browser_of(webview: *mut AnyObject) -> Option<Arc<Browser>> {
    let browsers = BROWSERS.lock().unwrap_or_else(PoisonError::into_inner);
    browsers.as_ref()?.get(&webview.addr()).cloned()
}

/// macOS never sends an address of the computer itself to a proxy.
pub(super) const PROXIES_LOOPBACK: bool = false;

/// Forgets a browser whose window is gone.
pub(super) fn detach(id: &str) {
    let mut browsers = BROWSERS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(browsers) = browsers.as_mut() {
        browsers.retain(|_, browser| browser.id != id);
    }
}

/// Sends the traffic of the page, and of every other with the same store, through a SOCKS proxy of
/// this computer. To be called on the main thread.
pub(super) fn use_proxy(view: &PlatformWebview, port: u16) -> Result<(), String> {
    // SAFETY: Tauri has just given the pointer of a live `WKWebView`, on the main thread.
    unsafe { set_proxy(view.inner().cast(), port) }
}

/// Makes `webview` go through the proxy and report to `browser`. To be called on the main thread,
/// before any page is loaded.
pub(super) fn attach(view: &PlatformWebview, browser: &Arc<Browser>) -> Result<(), String> {
    let webview: *mut AnyObject = view.inner().cast();
    // SAFETY: Tauri has just given the pointer of a live `WKWebView`, on the main thread.
    unsafe {
        set_proxy(webview, browser.proxy.port)?;
        {
            let mut browsers = BROWSERS.lock().unwrap_or_else(PoisonError::into_inner);
            browsers
                .get_or_insert_default()
                .insert(webview.addr(), Arc::clone(browser));
        }
        let delegate: *mut AnyObject = msg_send![webview, navigationDelegate];
        extend(delegate, c"NookNavigationDelegate", |class| {
            class.add_method(
                sel!(webView:didReceiveAuthenticationChallenge:completionHandler:),
                on_challenge as unsafe extern "C-unwind" fn(_, _, _, _, _),
            );
            class.add_method(
                sel!(webView:didStartProvisionalNavigation:),
                on_start as unsafe extern "C-unwind" fn(_, _, _, _),
            );
            class.add_method(
                sel!(webView:didFailProvisionalNavigation:withError:),
                on_failure as unsafe extern "C-unwind" fn(_, _, _, _, _),
            );
            class.add_method(
                sel!(webView:didFailNavigation:withError:),
                on_failure as unsafe extern "C-unwind" fn(_, _, _, _, _),
            );
        })?;
        let ui: *mut AnyObject = msg_send![webview, UIDelegate];
        extend(ui, c"NookPageMessages", |class| {
            class.add_method(
                sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:),
                on_alert as unsafe extern "C-unwind" fn(_, _, _, _, _, _),
            );
            class.add_method(
                sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
                on_confirm as unsafe extern "C-unwind" fn(_, _, _, _, _, _),
            );
        })?;
        // The web view asks only once which methods a delegate has.
        let nobody: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![webview, setNavigationDelegate: nobody];
        let _: () = msg_send![webview, setNavigationDelegate: delegate];
        let _: () = msg_send![webview, setUIDelegate: nobody];
        let _: () = msg_send![webview, setUIDelegate: ui];
    }
    Ok(())
}

/// Turns `object` into an instance of a subclass, called `name`, of its own class.
unsafe fn extend(
    object: *mut AnyObject,
    name: &CStr,
    add_methods: impl FnOnce(&mut ClassBuilder),
) -> Result<(), String> {
    let failed = || "The web view of the system is not as expected".to_string();
    // SAFETY: a live object or null, says the caller.
    let object = unsafe { object.as_ref() }.ok_or_else(failed)?;
    let class = if let Some(class) = AnyClass::get(name) {
        class
    } else {
        let mut builder = ClassBuilder::new(name, object.class()).ok_or_else(failed)?;
        add_methods(&mut builder);
        builder.register()
    };
    if class.superclass() != Some(object.class()) {
        return Err(failed());
    }
    // SAFETY: the subclass has no variables of its own, so the object already has its layout.
    unsafe { AnyObject::set_class(object, class) };
    Ok(())
}

/// Sends the traffic of the web view through a SOCKS proxy of this computer. The functions are
/// looked up when needed: linked, they would keep Nook from starting before macOS 14.
unsafe fn set_proxy(webview: *mut AnyObject, port: u16) -> Result<(), String> {
    type NewEndpoint = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut AnyObject;
    type NewProxy = unsafe extern "C" fn(*mut AnyObject) -> *mut AnyObject;

    let too_old = || "Browsing through a server needs macOS 14 or later".to_string();
    // SAFETY: the types are those of the Network framework, and both functions return an object
    // that belongs to the caller. The web view is alive, says the caller.
    unsafe {
        let new_endpoint = dlsym(ANYWHERE, c"nw_endpoint_create_host".as_ptr());
        let new_proxy = dlsym(ANYWHERE, c"nw_proxy_config_create_socksv5".as_ptr());
        let configuration: Retained<AnyObject> = msg_send![webview, configuration];
        let store: Retained<AnyObject> = msg_send![&configuration, websiteDataStore];
        let settable: Bool = msg_send![&store, respondsToSelector: sel!(setProxyConfigurations:)];
        if new_endpoint.is_null() || new_proxy.is_null() || !settable.as_bool() {
            return Err(too_old());
        }
        let new_endpoint: NewEndpoint = std::mem::transmute(new_endpoint);
        let new_proxy: NewProxy = std::mem::transmute(new_proxy);
        let port = CString::new(port.to_string()).map_err(|_| too_old())?;
        let endpoint = Retained::from_raw(new_endpoint(c"127.0.0.1".as_ptr(), port.as_ptr()))
            .ok_or_else(too_old)?;
        let proxy = Retained::from_raw(new_proxy(Retained::as_ptr(&endpoint).cast_mut()))
            .ok_or_else(too_old)?;
        let proxies = NSArray::from_retained_slice(&[proxy]);
        let _: () = msg_send![&store, setProxyConfigurations: &*proxies];
    }
    Ok(())
}

/// `NSURLCredentialPersistenceForSession`.
const FOR_SESSION: usize = 1;
const USE_CREDENTIAL: isize = 0;
const DEFAULT_HANDLING: isize = 1;
type AnswerChallenge = Block<dyn Fn(isize, *mut AnyObject)>;

unsafe extern "C-unwind" fn on_challenge(
    _: *mut AnyObject,
    _: Sel,
    webview: *mut AnyObject,
    challenge: *mut AnyObject,
    answer: *mut AnswerChallenge,
) {
    // SAFETY: WebKit passes live objects, and a block that has to be called once.
    unsafe {
        let reply = browser_of(webview).map_or(Reply::Default, |b| reply_to(&b, challenge));
        let nothing: *mut AnyObject = std::ptr::null_mut();
        match reply {
            Reply::Use(credential) => {
                (*answer).call((USE_CREDENTIAL, Retained::as_ptr(&credential).cast_mut()));
            }
            Reply::WithoutLogin => (*answer).call((USE_CREDENTIAL, nothing)),
            Reply::Default => (*answer).call((DEFAULT_HANDLING, nothing)),
        }
    }
}

enum Reply {
    Use(Retained<AnyObject>),
    /// Shows what the site has for those who are not logged in. By default WebKit would send the
    /// last login again, also when it was refused.
    WithoutLogin,
    /// The system checks the certificate.
    Default,
}

unsafe fn reply_to(browser: &Browser, challenge: *mut AnyObject) -> Reply {
    // SAFETY: a live `NSURLAuthenticationChallenge`, says the caller.
    unsafe {
        if let Some(credential) = credential_for(browser, challenge) {
            return Reply::Use(credential);
        }
        let space: Retained<AnyObject> = msg_send![challenge, protectionSpace];
        let trust: *mut SecTrust = msg_send![&space, serverTrust];
        let method: Retained<NSString> = msg_send![&space, authenticationMethod];
        if trust.is_null() && LOGIN_METHODS.contains(&method.to_string().as_str()) {
            Reply::WithoutLogin
        } else {
            Reply::Default
        }
    }
}

const LOGIN_METHODS: [&str; 3] = [
    "NSURLAuthenticationMethodHTTPBasic",
    "NSURLAuthenticationMethodHTTPDigest",
    "NSURLAuthenticationMethodNTLM",
];

/// The accepted certificate of a site, or the login that the user has given for it.
unsafe fn credential_for(
    browser: &Browser,
    challenge: *mut AnyObject,
) -> Option<Retained<AnyObject>> {
    // SAFETY: a live `NSURLAuthenticationChallenge`, says the caller.
    unsafe {
        let space: Retained<AnyObject> = msg_send![challenge, protectionSpace];
        let host: Retained<NSString> = msg_send![&space, host];
        let port: isize = msg_send![&space, port];
        let method: Retained<NSString> = msg_send![&space, authenticationMethod];
        let is_proxy: Bool = msg_send![&space, isProxy];
        if is_proxy.as_bool() {
            return None;
        }
        let host = browser.shown_host(&host.to_string(), u16::try_from(port).ok()?);
        match method.to_string().as_str() {
            "NSURLAuthenticationMethodServerTrust" => {
                let trust: *mut SecTrust = msg_send![&space, serverTrust];
                if trust.is_null() {
                    return None;
                }
                let certificate = SecTrustGetCertificateAtIndex(trust, 0);
                if certificate.is_null() {
                    return None;
                }
                let der = Retained::from_raw(SecCertificateCopyData(certificate))?;
                if !browser.is_accepted(&host, &der.to_vec()) {
                    return None;
                }
                msg_send![class!(NSURLCredential), credentialForTrust: trust]
            }
            method if LOGIN_METHODS.contains(&method) => {
                let (user, password) = browser.login_for(&host)?;
                msg_send![
                    class!(NSURLCredential),
                    credentialWithUser: &*NSString::from_str(&user),
                    password: &*NSString::from_str(&password),
                    persistence: FOR_SESSION,
                ]
            }
            _ => None,
        }
    }
}

unsafe extern "C-unwind" fn on_start(
    _: *mut AnyObject,
    _: Sel,
    webview: *mut AnyObject,
    _navigation: *mut AnyObject,
) {
    if let Some(browser) = browser_of(webview) {
        // SAFETY: WebKit passes a live web view.
        browser.started(unsafe { url_of(webview) }.as_deref());
    }
}

unsafe extern "C-unwind" fn on_failure(
    _: *mut AnyObject,
    _: Sel,
    webview: *mut AnyObject,
    _navigation: *mut AnyObject,
    error: *mut AnyObject,
) {
    let Some(browser) = browser_of(webview) else {
        return;
    };
    // SAFETY: WebKit passes a live `NSError`.
    let (domain, code, url) = unsafe {
        let domain: Retained<NSString> = msg_send![error, domain];
        let code: isize = msg_send![error, code];
        let info: Retained<AnyObject> = msg_send![error, userInfo];
        let key = NSString::from_str("NSErrorFailingURLKey");
        let url: Option<Retained<AnyObject>> = msg_send![&info, objectForKey: &*key];
        let url = url.and_then(|url| {
            let text: Option<Retained<NSString>> = msg_send![&url, absoluteString];
            text.map(|t| t.to_string())
        });
        tracing::debug!(%domain, code, "A page did not load");
        (domain.to_string(), code, url)
    };
    let kind = match (domain.as_str(), code) {
        ("WebKitErrorDomain", 103) => Some(FailureKind::Port),
        // Stopped by the user or by another address, or turned into a download.
        ("NSURLErrorDomain", -999) | ("WebKitErrorDomain", _) => None,
        ("NSURLErrorDomain", -1001) => Some(FailureKind::Timeout),
        ("NSURLErrorDomain", -1204..=-1201) => Some(FailureKind::Certificate),
        _ => Some(FailureKind::Unreachable),
    };
    browser.failed(kind, url.as_deref());
}

unsafe fn url_of(webview: *mut AnyObject) -> Option<String> {
    // SAFETY: a live web view, says the caller.
    unsafe {
        let url: Option<Retained<AnyObject>> = msg_send![webview, URL];
        let text: Option<Retained<NSString>> = msg_send![&url?, absoluteString];
        text.map(|t| t.to_string())
    }
}

/// Where the page is, and whether there is one before and after it.
pub(super) fn position(view: &PlatformWebview) -> (Option<String>, bool, bool) {
    let webview: *mut AnyObject = view.inner().cast();
    // SAFETY: Tauri has just given the pointer of a live `WKWebView`, on the main thread.
    unsafe {
        let back: Bool = msg_send![webview, canGoBack];
        let forward: Bool = msg_send![webview, canGoForward];
        (url_of(webview), back.as_bool(), forward.as_bool())
    }
}

pub(super) fn step(view: &PlatformWebview, step: Step) {
    let webview: *mut AnyObject = view.inner().cast();
    // SAFETY: Tauri has just given the pointer of a live `WKWebView`, on the main thread.
    unsafe {
        match step {
            Step::Back => {
                let _: Option<Retained<AnyObject>> = msg_send![webview, goBack];
            }
            Step::Forward => {
                let _: Option<Retained<AnyObject>> = msg_send![webview, goForward];
            }
            Step::Stop => {
                let _: () = msg_send![webview, stopLoading];
            }
        }
    }
}

unsafe extern "C-unwind" fn on_alert(
    _: *mut AnyObject,
    _: Sel,
    webview: *mut AnyObject,
    message: *mut NSString,
    frame: *mut AnyObject,
    done: *mut Block<dyn Fn()>,
) {
    // SAFETY: WebKit passes live objects; the copy of the block outlives this call.
    unsafe {
        let done = (*done).copy();
        ask(webview, message, frame, false, move |_| done.call(()));
    }
}

unsafe extern "C-unwind" fn on_confirm(
    _: *mut AnyObject,
    _: Sel,
    webview: *mut AnyObject,
    message: *mut NSString,
    frame: *mut AnyObject,
    done: *mut Block<dyn Fn(Bool)>,
) {
    // SAFETY: WebKit passes live objects; the copy of the block outlives this call.
    unsafe {
        let done = (*done).copy();
        ask(webview, message, frame, true, move |yes| {
            done.call((Bool::new(yes),));
        });
    }
}

/// Shows a message of the page on its window, with the site it comes from.
unsafe fn ask(
    webview: *mut AnyObject,
    message: *mut NSString,
    frame: *mut AnyObject,
    can_refuse: bool,
    answer: impl Fn(bool) + 'static,
) {
    const FIRST_BUTTON: isize = 1000;
    // SAFETY: live objects, says the caller; `NSAlert` is used on the main thread.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send![webview, window];
        let (Some(window), Some(browser)) = (window, browser_of(webview)) else {
            answer(false);
            return;
        };
        let origin: Retained<AnyObject> = msg_send![frame, securityOrigin];
        let host: Retained<NSString> = msg_send![&origin, host];
        let port: isize = msg_send![&origin, port];
        let port = u16::try_from(port).unwrap_or_default();
        let site = browser.shown_site(&host.to_string(), port);
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&alert, setMessageText: &*NSString::from_str(&site)];
        let _: () = msg_send![&alert, setInformativeText: message];
        let _: Retained<AnyObject> =
            msg_send![&alert, addButtonWithTitle: &*NSString::from_str("OK")];
        if can_refuse {
            let cancel = NSString::from_str(&browser.cancel_label);
            let _: Retained<AnyObject> = msg_send![&alert, addButtonWithTitle: &*cancel];
        }
        let chosen = RcBlock::new(move |button: isize| answer(button == FIRST_BUTTON));
        let _: () = msg_send![
            &alert,
            beginSheetModalForWindow: &*window,
            completionHandler: &*chosen,
        ];
    }
}
