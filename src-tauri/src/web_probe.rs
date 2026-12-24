//! Finds out why an embedded web page stays blank.
//!
//! The frame gives no reason when a page does not load, so Nook asks the server itself.

use std::error::Error as _;
use std::time::Duration;

use reqwest::header::{CONTENT_SECURITY_POLICY, HeaderMap, X_FRAME_OPTIONS};

/// Describes a request error with its underlying cause: `reqwest` alone only says that the
/// request could not be sent.
pub(crate) fn describe_request_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        return "the server did not answer in time".to_string();
    }
    let mut cause = err.to_string();
    let mut source = err.source();
    while let Some(inner) = source {
        cause = inner.to_string();
        source = inner.source();
    }
    cause
}

/// Returns why the page refuses to be shown inside another one, if it does.
fn framing_refusal(headers: &HeaderMap) -> Option<&'static str> {
    const REFUSED: &str =
        "This site does not allow being shown inside another app. Use Open External instead.";
    let ancestors: Vec<String> = headers
        .get_all(CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split([';', ',']))
        .filter_map(|directive| {
            directive
                .trim()
                .to_ascii_lowercase()
                .strip_prefix("frame-ancestors")
                .map(str::to_string)
        })
        .collect();
    if !ancestors.is_empty() {
        // `frame-ancestors` replaces `X-Frame-Options` when both are present.
        let allows_any = ancestors
            .iter()
            .all(|list| list.split_whitespace().any(|source| source == "*"));
        return (!allows_any).then_some(REFUSED);
    }
    let denied = headers
        .get_all(X_FRAME_OPTIONS)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| {
            let v = v.to_ascii_lowercase();
            v.contains("deny") || v.contains("sameorigin")
        });
    denied.then_some(REFUSED)
}

/// Checks that `url` can be reached and shown in a frame; the error says why not.
pub(crate) async fn probe_web_page(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|e| format!("Invalid address: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Only http:// and https:// addresses can be opened".to_string());
    }
    let host = parsed.host_str().unwrap_or_default().to_string();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;
    let response = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| format!("Could not load {host}: {}", describe_request_error(&e)))?;
    framing_refusal(response.headers()).map_or(Ok(()), |reason| Err(reason.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Serves one response with the given extra headers and returns its address.
    fn serve(headers: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\n{headers}Content-Length: 2\r\nConnection: close\r\n\r\nok"
            );
        });
        format!("http://{addr}/")
    }

    #[tokio::test]
    async fn tells_reachable_refusing_and_unreachable_pages_apart() {
        assert_eq!(probe_web_page(&serve("")).await, Ok(()));
        let any = serve("Content-Security-Policy: frame-ancestors *\r\nX-Frame-Options: DENY\r\n");
        assert_eq!(probe_web_page(&any).await, Ok(()));
        for refusing in [
            "X-Frame-Options: SAMEORIGIN\r\n",
            "Content-Security-Policy: default-src 'self'; frame-ancestors 'none'\r\n",
        ] {
            let err = probe_web_page(&serve(refusing)).await.expect_err(refusing);
            assert!(err.contains("does not allow"), "{err}");
        }

        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .expect("free port");
        let err = probe_web_page(&format!("http://{closed}/"))
            .await
            .expect_err("closed port");
        assert!(err.to_lowercase().contains("refused"), "{err}");
        assert!(probe_web_page("file:///etc/hosts").await.is_err());
    }

    #[test]
    fn the_app_policy_allows_web_frames_and_nothing_more() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("valid JSON");
        let csp = conf["app"]["security"]["csp"].as_str().expect("csp");
        let directive = |name: &str| {
            csp.split(';')
                .map(str::trim)
                .find_map(|d| d.strip_prefix(name))
                .map(str::trim)
        };
        assert_eq!(directive("frame-src "), Some("http: https:"));
        assert_eq!(directive("script-src "), Some("'self'"));
    }
}
