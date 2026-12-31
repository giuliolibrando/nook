//! Finds out quickly that a server does not answer, before `ssh` or a viewer starts.
//!
//! A connection reads the host key of its server first, and `ssh` waits 10 seconds for one that is
//! turned off. So the port is tried before that, for as long as the user has chosen, and the
//! answer is kept for the start that follows.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use rustconn_core::config::AppSettings;
use rustconn_core::host_check::{Silence, check_host};
use rustconn_core::models::{Connection, ProtocolType};
use uuid::Uuid;

use crate::host_key::direct_address;
use crate::inventory::LaunchCommand;

/// How long an answer counts: the time from the check of the host key to the start.
const KEPT: Duration = Duration::from_secs(3);

/// What a try has given: nothing, or why the server does not answer.
type Answer = Result<(), String>;

/// The last answers, by connection.
#[derive(Default)]
struct Answers(Mutex<HashMap<Uuid, (Instant, Answer)>>);

impl Answers {
    fn keep(&self, id: Uuid, answer: Answer) {
        if let Ok(mut kept) = self.0.lock() {
            kept.retain(|_, (at, _)| at.elapsed() < KEPT);
            kept.insert(id, (Instant::now(), answer));
        }
    }

    /// Each answer counts once, so that "Retry" really tries again.
    fn take(&self, id: Uuid) -> Option<Answer> {
        let (at, answer) = self.0.lock().ok()?.remove(&id)?;
        (at.elapsed() < KEPT).then_some(answer)
    }
}

static ANSWERS: LazyLock<Answers> = LazyLock::new(Answers::default);

/// Tries the port before the host key is read. A task that runs before the connection may be what
/// makes the server reachable, such as a VPN, so then there is nothing to try yet.
pub(crate) async fn before_host_key(launch: &LaunchCommand) -> Result<(), String> {
    let Some((conn, _, _)) = &launch.vault_context else {
        return Ok(());
    };
    if conn.pre_connect_task.is_some() {
        return Ok(());
    }
    let answer = try_port(launch).await;
    ANSWERS.keep(conn.id, answer.clone());
    answer
}

/// Fails early when the server does not answer, if the user has asked for this check.
pub(crate) async fn before_connecting(launch: &LaunchCommand) -> Result<(), String> {
    let kept = launch
        .vault_context
        .as_ref()
        .and_then(|(conn, _, _)| ANSWERS.take(conn.id));
    match kept {
        Some(answer) => answer,
        None => try_port(launch).await,
    }
}

/// Fails when the check before the host key has just found that the server does not answer.
pub(crate) fn just_found(connection: Uuid) -> Result<(), String> {
    ANSWERS.take(connection).unwrap_or(Ok(()))
}

async fn try_port(launch: &LaunchCommand) -> Result<(), String> {
    let Some((conn, _, settings)) = &launch.vault_context else {
        return Ok(());
    };
    if !settings.connection.pre_connect_port_check
        || conn.skip_port_check
        || conn.host.trim().is_empty()
    {
        return Ok(());
    }
    let (host, port) = match conn.protocol {
        // The address `ssh` connects to, unless it goes through a jump host or a proxy command.
        ProtocolType::Ssh | ProtocolType::Sftp | ProtocolType::Mosh => {
            match direct_address(&launch.ssh_args()).await {
                Some(address) => address,
                None => return Ok(()),
            }
        }
        ProtocolType::Telnet => (conn.host.clone(), conn.port),
        _ => return Ok(()),
    };
    check_port(settings, &host, port).await
}

/// How long a remote desktop may take to answer, or `None` when the user has turned the check off.
/// It connects by itself, so there is no second connection just for the check: some VNC servers
/// take one for a failed login.
pub(crate) fn time_to_answer(settings: &AppSettings, conn: Option<&Connection>) -> Option<u64> {
    let checks =
        settings.connection.pre_connect_port_check && !conn.is_some_and(|c| c.skip_port_check);
    checks.then(|| answer_secs(settings))
}

fn answer_secs(settings: &AppSettings) -> u64 {
    u64::from(settings.connection.port_check_timeout_secs.clamp(1, 30))
}

/// Fails when nothing answers at `host:port`, unless the user has turned this check off.
pub(crate) async fn check_port(
    settings: &AppSettings,
    host: &str,
    port: u16,
) -> Result<(), String> {
    if !settings.connection.pre_connect_port_check {
        return Ok(());
    }
    let timeout_secs = answer_secs(settings);
    let checked = check_host(host, port, timeout_secs).await;
    checked.map_err(|silence| match silence {
        Silence::Refused => format!(
            "{host} refuses connections on port {port}. Check the port, and that the service is running"
        ),
        Silence::UnknownName => {
            format!("The name {host} was not found. Check that it is spelled right")
        }
        Silence::NoAnswer => format!(
            "Pre-connect check failed: {host}:{port} is unreachable (timeout {timeout_secs}s)"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_desktop_waits_as_long_as_the_user_has_chosen() {
        let mut settings = AppSettings::default();
        settings.connection.pre_connect_port_check = true;
        settings.connection.port_check_timeout_secs = 5;
        let mut conn = Connection::new_vnc("Desk".to_string(), "desk.example".to_string(), 5900);
        assert_eq!(time_to_answer(&settings, None), Some(5));
        assert_eq!(time_to_answer(&settings, Some(&conn)), Some(5));
        conn.skip_port_check = true;
        assert_eq!(time_to_answer(&settings, Some(&conn)), None);
        settings.connection.pre_connect_port_check = false;
        assert_eq!(time_to_answer(&settings, None), None);
    }

    #[test]
    fn an_answer_counts_once_and_not_for_long() {
        let answers = Answers::default();
        let (one, other) = (Uuid::new_v4(), Uuid::new_v4());
        answers.keep(one, Err("closed".to_string()));
        answers.keep(other, Ok(()));
        assert_eq!(answers.take(one), Some(Err("closed".to_string())));
        assert_eq!(answers.take(one), None, "the second time is a new try");
        assert_eq!(answers.take(other), Some(Ok(())));

        answers.keep(one, Ok(()));
        let long_ago = Instant::now().checked_sub(KEPT).expect("a moment ago");
        if let Some(kept) = answers.0.lock().expect("lock").get_mut(&one) {
            kept.0 = long_ago;
        }
        assert_eq!(answers.take(one), None);
    }
}
