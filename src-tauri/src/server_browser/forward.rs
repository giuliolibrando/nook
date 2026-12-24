//! What stands between the page and the SOCKS proxy of `ssh`.
//!
//! The page has a proxy of Nook, which only passes on to the one of `ssh`: that one accepts every
//! connection and closes it when the server cannot reach the host, and WebKit then waits for a
//! minute before it gives up. The services that a server only offers to itself have local ports,
//! because macOS never sends such an address to a proxy.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tauri::Url;
use tauri::async_runtime::JoinHandle;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinSet;

use super::address::loopback_host;

/// The host and port that the server could not reach.
pub(super) type Failures = UnboundedSender<(String, u16)>;

/// The proxy of one window. It ends with it.
pub(super) struct Proxy {
    pub(super) port: u16,
    task: JoinHandle<()>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Starts a proxy that passes on to the one of `ssh`. With `port` 0 the system chooses one.
pub(super) async fn start_proxy(
    port: u16,
    socks_port: u16,
    failures: Failures,
) -> io::Result<Proxy> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    let task = tauri::async_runtime::spawn(serve(listener, move |mut near| {
        let failures = failures.clone();
        async move {
            if let Ok((host, port)) = accept_socks(&mut near).await {
                pass_on(near, socks_port, host, port, &failures).await;
            }
        }
    }));
    Ok(Proxy { port, task })
}

struct Forward {
    /// The host as the server knows it.
    host: String,
    port: u16,
    local_port: u16,
    task: JoinHandle<()>,
}

/// The forwards of one window. They end with it.
#[derive(Default)]
pub(super) struct Forwards(Vec<Forward>);

impl Drop for Forwards {
    fn drop(&mut self) {
        for forward in &self.0 {
            forward.task.abort();
        }
    }
}

/// A forward that is ready, but not yet in the list.
pub(super) struct Opened(Forward);

impl Forwards {
    /// The address to load for `url`, if there is a forward to where it points.
    pub(super) fn to_local(&self, url: &Url) -> Option<Url> {
        let host = loopback_host(url)?;
        let port = url.port_or_known_default()?;
        let forward = self.0.iter().find(|f| f.host == host && f.port == port)?;
        let mut local = url.clone();
        // A name stays, because the service may look at it. An address may not lead here.
        if url.domain().is_none() {
            local.set_host(Some("127.0.0.1")).ok()?;
        }
        local.set_port(Some(forward.local_port)).ok()?;
        Some(local)
    }

    fn of_local(&self, url: &Url) -> Option<&Forward> {
        let host = loopback_host(url)?;
        let port = url.port_or_known_default()?;
        let near = host == "localhost" || host == "127.0.0.1";
        self.0.iter().find(|f| near && f.local_port == port)
    }

    /// Whether `url` already leads to the server.
    pub(super) fn is_local(&self, url: &Url) -> bool {
        self.of_local(url).is_some()
    }

    /// The address to show for one that is loaded.
    pub(super) fn to_shown(&self, url: &Url) -> Url {
        let mut shown = url.clone();
        if let Some(forward) = self.of_local(url) {
            if url.domain().is_none() {
                let host = if forward.host.contains(':') {
                    format!("[{}]", forward.host)
                } else {
                    forward.host.clone()
                };
                let _ = shown.set_host(Some(&host));
            }
            let _ = shown.set_port(Some(forward.port));
        }
        shown
    }

    pub(super) fn add(&mut self, opened: Opened) {
        self.0.push(opened.0);
    }
}

/// Opens a forward to `host:port` as the server sees it.
pub(super) async fn open(
    socks_port: u16,
    host: String,
    port: u16,
    failures: Failures,
) -> io::Result<Opened> {
    let (listeners, local_port) = listen(port).await?;
    let target = host.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut accepting = JoinSet::new();
        for listener in listeners {
            let (host, failures) = (target.clone(), failures.clone());
            accepting.spawn(serve(listener, move |near| {
                let (host, failures) = (host.clone(), failures.clone());
                async move { pass_on(near, socks_port, host, port, &failures).await }
            }));
        }
        while accepting.join_next().await.is_some() {}
    });
    Ok(Opened(Forward {
        host,
        port,
        local_port,
        task,
    }))
}

/// Listens on `wanted`, so that the page finds itself at the address it expects, or else on a port
/// that nobody uses. Both on IPv4 and IPv6, because `localhost` can mean either.
async fn listen(wanted: u16) -> io::Result<(Vec<TcpListener>, u16)> {
    if !in_use(wanted).await
        && let Ok(listeners) = bind(wanted).await
    {
        return Ok(listeners);
    }
    let mut result = bind(0).await;
    for _ in 0..10 {
        if result.is_ok() {
            break;
        }
        result = bind(0).await;
    }
    result
}

/// Whether a program of this computer answers on `port`. Binding alone does not tell: macOS lets a
/// second program take the port on one address.
async fn in_use(port: u16) -> bool {
    let answers = |address: SocketAddr| async move {
        let connected = TcpStream::connect(address);
        matches!(
            tokio::time::timeout(Duration::from_millis(500), connected).await,
            Ok(Ok(_)) | Err(_)
        )
    };
    answers((Ipv4Addr::LOCALHOST, port).into()).await
        || answers((Ipv6Addr::LOCALHOST, port).into()).await
}

async fn bind(port: u16) -> io::Result<(Vec<TcpListener>, u16)> {
    let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let port = v4.local_addr()?.port();
    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await {
        Ok(v6) => Ok((vec![v4, v6], port)),
        Err(err) if err.kind() == io::ErrorKind::AddrInUse => Err(err),
        // No IPv6 here.
        Err(_) => Ok((vec![v4], port)),
    }
}

/// Handles every connection until the task ends, and with it all that are open.
async fn serve<F>(listener: TcpListener, handle: impl Fn(TcpStream) -> F + Send)
where
    F: Future<Output = ()> + Send + 'static,
{
    let mut open = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((near, _)) => {
                    open.spawn(handle(near));
                }
                // Too many open files, for example: try again a little later.
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            },
            Some(_) = open.join_next() => {}
        }
    }
}

/// Joins `near` with `host:port` behind the server.
async fn pass_on(
    mut near: TcpStream,
    socks_port: u16,
    host: String,
    port: u16,
    failures: &Failures,
) {
    let Ok(mut far) = socks_connect(socks_port, &host, port).await else {
        let _ = failures.send((host, port));
        return;
    };
    match wait_for_answer(&mut near, &mut far).await {
        Ok(true) => {
            let _ = tokio::io::copy_bidirectional(&mut near, &mut far).await;
        }
        Ok(false) => {}
        Err(_) => {
            let _ = failures.send((host, port));
        }
    }
}

/// Passes on what the page sends until the other side answers. `false` when the page has gone
/// first, an error when the other side has closed without a word.
async fn wait_for_answer(near: &mut TcpStream, far: &mut TcpStream) -> io::Result<bool> {
    let (mut sent, mut answer) = (vec![0; 16 * 1024], vec![0; 16 * 1024]);
    loop {
        tokio::select! {
            read = near.read(&mut sent) => match read {
                Ok(0) | Err(_) => return Ok(false),
                Ok(length) => far.write_all(&sent[..length]).await?,
            },
            read = far.read(&mut answer) => return match read? {
                0 => Err(io::ErrorKind::UnexpectedEof.into()),
                length => Ok(near.write_all(&answer[..length]).await.is_ok()),
            },
        }
    }
}

/// Takes the request of a SOCKS5 client, and lets it start to talk.
async fn accept_socks(stream: &mut TcpStream) -> io::Result<(String, u16)> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let mut greeting = [0; 2];
    stream.read_exact(&mut greeting).await?;
    if greeting[0] != 5 {
        return Err(invalid());
    }
    let mut methods = vec![0; usize::from(greeting[1])];
    stream.read_exact(&mut methods).await?;
    stream.write_all(&[5, 0]).await?;
    let mut request = [0; 4];
    stream.read_exact(&mut request).await?;
    if request[1] != 1 {
        return Err(invalid());
    }
    let host = match request[3] {
        1 => Ipv4Addr::from(stream.read_u32().await?).to_string(),
        4 => Ipv6Addr::from(stream.read_u128().await?).to_string(),
        3 => {
            let mut name = vec![0; usize::from(stream.read_u8().await?)];
            stream.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| invalid())?
        }
        _ => return Err(invalid()),
    };
    let port = stream.read_u16().await?;
    stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    Ok((host, port))
}

/// Asks a SOCKS5 proxy of this computer for a connection.
async fn socks_connect(socks_port: u16, host: &str, port: u16) -> io::Result<TcpStream> {
    let refused = || io::Error::other("the proxy refused the connection");
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, socks_port)).await?;
    stream.write_all(&[5, 1, 0]).await?;
    let mut greeting = [0; 2];
    stream.read_exact(&mut greeting).await?;
    if greeting != [5, 0] {
        return Err(refused());
    }
    let length = u8::try_from(host.len()).map_err(|_| refused())?;
    let mut request = vec![5, 1, 0, 3, length];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await?;
    let mut reply = [0; 4];
    stream.read_exact(&mut reply).await?;
    if reply[1] != 0 {
        return Err(refused());
    }
    let address = match reply[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(stream.read_u8().await?),
        _ => return Err(refused()),
    };
    let mut bound = vec![0; address + 2];
    stream.read_exact(&mut bound).await?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A proxy that answers every connection with the target it was asked for.
    async fn echo_proxy() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut greeting = [0; 3];
                stream.read_exact(&mut greeting).await.unwrap();
                stream.write_all(&[5, 0]).await.unwrap();
                let mut head = [0; 5];
                stream.read_exact(&mut head).await.unwrap();
                let mut rest = vec![0; usize::from(head[4]) + 2];
                stream.read_exact(&mut rest).await.unwrap();
                let (host, port) = rest.split_at(usize::from(head[4]));
                let port = u16::from_be_bytes([port[0], port[1]]);
                let answer = format!("{}:{port}", String::from_utf8_lossy(host));
                // As `ssh` does: first it accepts, then it closes.
                let answer = if host == b"nowhere" { "" } else { &answer };
                stream
                    .write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])
                    .await
                    .unwrap();
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        port
    }

    async fn ask(port: u16) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    }

    fn nobody() -> Failures {
        tokio::sync::mpsc::unbounded_channel().0
    }

    #[tokio::test]
    async fn the_proxy_tells_what_the_server_cannot_reach() {
        let (failures, mut failed) = tokio::sync::mpsc::unbounded_channel();
        let proxy = start_proxy(0, echo_proxy().await, failures).await.unwrap();
        let mut answer = String::new();
        let mut stream = socks_connect(proxy.port, "pve", 8006).await.unwrap();
        stream.read_to_string(&mut answer).await.unwrap();
        assert_eq!(answer, "pve:8006");
        assert!(failed.try_recv().is_err());

        let mut stream = socks_connect(proxy.port, "nowhere", 80).await.unwrap();
        let _ = stream.read_to_string(&mut answer).await;
        assert_eq!(failed.recv().await, Some(("nowhere".to_string(), 80)));
    }

    #[tokio::test]
    async fn a_port_used_here_is_left_alone() {
        let mine = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await.unwrap();
        let port = mine.local_addr().unwrap().port();
        let proxy = echo_proxy().await;
        let mut forwards = Forwards::default();
        forwards.add(
            open(proxy, "localhost".into(), port, nobody())
                .await
                .unwrap(),
        );

        let url: Url = format!("http://localhost:{port}/a?b").parse().unwrap();
        assert!(!forwards.is_local(&url));
        let local = forwards.to_local(&url).unwrap();
        assert_ne!(local.port(), Some(port));
        assert!(forwards.is_local(&local));
        assert_eq!(forwards.to_shown(&local), url);
        assert_eq!(
            ask(local.port().unwrap()).await,
            format!("localhost:{port}")
        );
    }

    #[tokio::test]
    #[cfg_attr(
        windows,
        ignore = "Windows has no forwards, and takes two seconds to refuse a connection"
    )]
    async fn a_free_port_stays_the_same() {
        let port = {
            let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            free.local_addr().unwrap().port()
        };
        let proxy = echo_proxy().await;
        let mut forwards = Forwards::default();
        forwards.add(open(proxy, "::1".into(), port, nobody()).await.unwrap());
        let url: Url = format!("https://[::1]:{port}/").parse().unwrap();
        let local = forwards.to_local(&url).unwrap();
        assert_eq!(local.as_str(), format!("https://127.0.0.1:{port}/"));
        assert_eq!(forwards.to_shown(&local), url);
        assert_eq!(ask(port).await, format!("::1:{port}"));

        drop(forwards);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!in_use(port).await, "the forward ends with the window");
    }
}
