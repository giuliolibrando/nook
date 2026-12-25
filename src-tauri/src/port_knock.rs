//! Port knocking: a firewall that opens the port of a server only after a few packets to the
//! right ports.

use rustconn_core::connection::knock::{KnockSequence, execute_knock_sequence};
use rustconn_core::models::{Connection, ConnectionGroup, ProtocolType};
use serde::Deserialize;

use crate::host_key::direct_address;
use crate::inventory::{JumpLaunchContext, ssh_login_args};

/// A sequence as the connection form has it.
#[derive(Debug, Deserialize)]
pub(crate) struct KnockDto {
    pub(crate) sequence: String,
    pub(crate) delay_ms: u32,
    pub(crate) settle_ms: u32,
}

impl KnockDto {
    pub(crate) fn parse(&self) -> Result<KnockSequence, String> {
        let parsed = KnockSequence::parse(&self.sequence)
            .map_err(|e| format!("Invalid Port Knock sequence: {e}"))?;
        Ok(KnockSequence {
            knocks: parsed.knocks,
            delay_ms: self.delay_ms,
            settle_ms: self.settle_ms,
        })
    }
}

/// A server that wants a knock before it answers.
#[derive(Clone)]
pub(crate) struct Door {
    host: String,
    sequence: KnockSequence,
}

impl Door {
    /// The door on the way to `conn`, if there is one. Only the first server on the way can have
    /// it, which is the first jump host if there are any: this computer cannot knock at the others.
    pub(crate) async fn on_the_way(
        conn: &Connection,
        groups: &[ConnectionGroup],
        jump: Option<&JumpLaunchContext>,
    ) -> Option<Self> {
        let first = match jump {
            // The nearest to the target comes first.
            Some(jump) => jump.hop_connections.last()?.as_ref()?,
            None => conn,
        };
        let uses_ssh = matches!(
            first.protocol,
            ProtocolType::Ssh | ProtocolType::Sftp | ProtocolType::Mosh
        );
        let sequence = first.knock_sequence.clone().filter(|_| uses_ssh)?;
        // `~/.ssh/config` can give the host another address, or a way through a proxy.
        let mut args = ssh_login_args(first, groups);
        args.extend(["--".to_string(), first.host.trim().to_string()]);
        let (host, _) = direct_address(&args).await?;
        Some(Self { host, sequence })
    }

    /// Knocks, and waits until the server has had the time to open. A failure is left to the
    /// connection that follows, which tells the user more about it.
    pub(crate) async fn knock(&self) {
        knock(self.host.clone(), self.sequence.clone()).await;
    }
}

pub(crate) async fn knock(host: String, sequence: KnockSequence) {
    let done = tokio::task::spawn_blocking(move || execute_knock_sequence(&host, &sequence)).await;
    if let Ok(Err(err)) = done {
        tracing::warn!(%err, "Could not knock at the ports of a server");
    }
}

/// Knocks at the server on the way to `conn` that wants it, if there is one.
pub(crate) async fn knock_on_the_way(
    conn: &Connection,
    groups: &[ConnectionGroup],
    jump: Option<&JumpLaunchContext>,
) {
    if let Some(door) = Door::on_the_way(conn, groups, jump).await {
        door.knock().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::build_jump_launch_context;
    use rustconn_core::config::NetworkSettings;
    use rustconn_core::models::{ProtocolConfig, SshConfig};

    fn server(host: &str, ports: &[u16], jump: Option<&Connection>) -> Connection {
        let config = SshConfig {
            jump_host_id: jump.map(|c| c.id),
            ..SshConfig::default()
        };
        let mut conn = Connection::new(host.into(), host.into(), 22, ProtocolConfig::Ssh(config));
        conn.knock_sequence = (!ports.is_empty()).then(|| KnockSequence::from_tcp_ports(ports));
        conn
    }

    async fn door(conn: &Connection, all: &[Connection]) -> Option<(String, Vec<u16>)> {
        let jump = build_jump_launch_context(conn, all, &[], &NetworkSettings::default())
            .expect("jump hosts");
        let door = Door::on_the_way(conn, &[], jump.as_ref()).await?;
        let ports = door.sequence.knocks.iter().map(|k| k.port).collect();
        Some((door.host, ports))
    }

    #[tokio::test]
    async fn only_the_first_server_on_the_way_gets_a_knock() {
        let outer = server("192.0.2.1", &[1000, 2000], None);
        let inner = server("192.0.2.2", &[3000], Some(&outer));
        let target = server("192.0.2.3", &[4000], Some(&inner));
        let closed_behind_open = server("192.0.2.4", &[5000], Some(&server("x", &[], None)));
        let all = [outer.clone(), inner.clone(), target.clone()];

        let first = Some(("192.0.2.1".to_string(), vec![1000, 2000]));
        assert_eq!(door(&outer, &all).await, first);
        assert_eq!(door(&inner, &all).await, first);
        assert_eq!(door(&target, &all).await, first);

        let open = server("192.0.2.5", &[], None);
        assert_eq!(door(&open, &all).await, None);
        let mut behind = closed_behind_open;
        if let ProtocolConfig::Ssh(ssh) = &mut behind.protocol_config {
            ssh.jump_host_id = Some(open.id);
        }
        assert_eq!(door(&behind, &[open, behind.clone()]).await, None);
    }

    #[tokio::test]
    async fn a_proxy_command_leaves_no_door() {
        let mut conn = server("192.0.2.1", &[1000], None);
        if let ProtocolConfig::Ssh(ssh) = &mut conn.protocol_config {
            ssh.proxy_command = Some("nc %h %p".into());
        }
        assert_eq!(door(&conn, std::slice::from_ref(&conn)).await, None);
    }

    #[test]
    fn the_form_gives_the_pauses_too() {
        let mut dto = KnockDto {
            sequence: "7000, 8000/udp".into(),
            delay_ms: 5,
            settle_ms: 6,
        };
        let sequence = dto.parse().expect("sequence");
        assert_eq!(sequence.display(), "7000/tcp 8000/udp");
        assert_eq!((sequence.delay_ms, sequence.settle_ms), (5, 6));
        dto.sequence = "door".into();
        assert!(dto.parse().is_err());
    }

    /// The knocks arrive in order, and the port opens only after them.
    #[tokio::test]
    async fn the_server_hears_the_whole_sequence() {
        use tokio::net::{TcpListener, UdpSocket};
        let first = TcpListener::bind("127.0.0.1:0").await.expect("first");
        let second = UdpSocket::bind("127.0.0.1:0").await.expect("second");
        let port = |a: std::io::Result<std::net::SocketAddr>| a.expect("address").port();
        let text = format!(
            "{}, {}/udp",
            port(first.local_addr()),
            port(second.local_addr())
        );
        let dto = KnockDto {
            sequence: text,
            delay_ms: 10,
            settle_ms: 10,
        };
        let heard = async {
            first.accept().await.expect("the first knock");
            second.recv_from(&mut [0; 8]).await.expect("the second one");
        };
        let sent = knock("127.0.0.1".into(), dto.parse().expect("sequence"));
        let both = async { tokio::join!(heard, sent) };
        let waited = tokio::time::timeout(std::time::Duration::from_secs(5), both).await;
        assert!(waited.is_ok(), "a knock did not arrive");
    }
}
