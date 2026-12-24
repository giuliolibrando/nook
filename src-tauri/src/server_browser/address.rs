//! What the user types in the address bar, and which addresses mean "this very computer".

use tauri::Url;

/// Ports on which a device usually answers with HTTPS only.
const HTTPS_PORTS: [u16; 5] = [443, 8006, 8443, 9443, 10443];

/// Turns what has been typed into a web address.
pub(super) fn parse(typed: &str) -> Result<Url, String> {
    let invalid = || "This is not a web address".to_string();
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(invalid());
    }
    let url = if typed.contains("://") {
        Url::parse(typed)
    } else {
        // Read as `http` first, only to find the port.
        Url::parse(&format!("http://{typed}")).and_then(|url| {
            let https = url.port().is_some_and(|port| HTTPS_PORTS.contains(&port));
            if https {
                Url::parse(&format!("https://{typed}"))
            } else {
                Ok(url)
            }
        })
    }
    .map_err(|_| invalid())?;
    if is_web(&url) && url.host().is_some() {
        Ok(url)
    } else {
        Err(invalid())
    }
}

pub(super) fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// The host to ask the server for, when `url` points at the computer itself. macOS never sends
/// such an address to a proxy, so it would show a page of this computer.
pub(super) fn loopback_host(url: &Url) -> Option<String> {
    let host = url.host_str()?.trim_end_matches('.');
    if host == "localhost" || host.ends_with(".localhost") {
        return Some("localhost".to_string());
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let ip: std::net::IpAddr = bare.parse().ok()?;
    let ip = match ip {
        std::net::IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, std::net::IpAddr::V4),
        std::net::IpAddr::V4(_) => ip,
    };
    if ip.is_unspecified() {
        return Some("localhost".to_string());
    }
    ip.is_loopback().then(|| ip.to_string())
}

/// Whether `url` leads to `host:port`, as the proxy names them.
pub(super) fn leads_to(url: &Url, host: &str, port: u16) -> bool {
    let shown = url.host_str().unwrap_or_default();
    let shown = shown.trim_start_matches('[').trim_end_matches(']');
    url.port_or_known_default() == Some(port)
        && (shown.eq_ignore_ascii_case(host) || loopback_host(url).as_deref() == Some(host))
}

/// `host:port`, under which certificates and logins are kept.
pub(super) fn host_and_port(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port_or_known_default() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{host_and_port, leads_to, loopback_host, parse};

    #[test]
    fn typed_addresses() {
        let parsed = |typed| parse(typed).map(String::from);
        assert_eq!(parsed(" intranet ").as_deref(), Ok("http://intranet/"));
        assert_eq!(
            parsed("localhost:3000/a").as_deref(),
            Ok("http://localhost:3000/a")
        );
        assert_eq!(parsed("pve:8006").as_deref(), Ok("https://pve:8006/"));
        assert_eq!(parsed("http://pve:8006").as_deref(), Ok("http://pve:8006/"));
        assert_eq!(parsed("[::1]:80").as_deref(), Ok("http://[::1]/"));
        for refused in ["", "file:///etc/passwd", "tauri://localhost", "a b"] {
            assert!(parsed(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn addresses_of_the_computer_itself() {
        let host = |url: &str| loopback_host(&url.parse().unwrap());
        assert_eq!(host("http://LOCALHOST:1/").as_deref(), Some("localhost"));
        assert_eq!(host("http://localhost./").as_deref(), Some("localhost"));
        assert_eq!(host("http://app.localhost/").as_deref(), Some("localhost"));
        assert_eq!(host("http://127.1:80/").as_deref(), Some("127.0.0.1"));
        assert_eq!(host("http://127.0.0.2/").as_deref(), Some("127.0.0.2"));
        assert_eq!(host("http://[::1]/").as_deref(), Some("::1"));
        assert_eq!(
            host("http://[::ffff:127.0.0.1]/").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(host("http://0.0.0.0:8080/").as_deref(), Some("localhost"));
        assert_eq!(host("http://10.0.0.1/"), None);
        assert_eq!(host("http://localhost.example.com/"), None);
    }

    #[test]
    fn keys_have_the_default_port() {
        assert_eq!(host_and_port(&"https://pve/x".parse().unwrap()), "pve:443");
    }

    #[test]
    fn a_failed_connection_is_matched_with_the_page() {
        let leads = |url: &str, host, port| leads_to(&url.parse().unwrap(), host, port);
        assert!(leads("https://pve/", "pve", 443));
        assert!(!leads("https://pve/", "cdn", 443));
        assert!(!leads("https://pve/", "pve", 80));
        assert!(leads("http://[fd00::1]/", "fd00::1", 80));
        assert!(leads("http://app.localhost:3000/", "localhost", 3000));
    }
}
