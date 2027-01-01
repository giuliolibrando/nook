//! Says in plain words why an RDP or VNC session did not start or ended.

use rustconn_core::rdp_client::failure::{
    is_standard_security_only, warrants_tls_only_stall_fallback,
};
use rustconn_core::rdp_client::{AuthFailureKind, classify_auth_failure};

/// The message for the user. The engine's own, which is more exact, goes to the log.
pub(crate) fn explain(message: String) -> String {
    let explained = unreachable(&message).or_else(|| known(&message));
    if let Some(explained) = explained {
        tracing::warn!(%message, "Remote desktop session failed");
        return explained;
    }
    message
}

/// Tells the user what to check when nothing answers at the address.
fn unreachable(message: &str) -> Option<String> {
    let (server, reason) = message
        .strip_prefix("Connection failed: Failed to connect to ")?
        .split_once(": ")?;
    let has_code = |codes: &[u16]| {
        codes
            .iter()
            .any(|code| reason.contains(&format!("(os error {code})")))
    };
    // The numbers of macOS, Linux and Windows: the words are in the language of the system.
    let reason = if reason.starts_with("timed out after ") || has_code(&[60, 110, 10060]) {
        "no answer"
    } else if has_code(&[61, 111, 10061]) {
        "the connection was refused"
    } else if has_code(&[51, 65, 101, 113, 10051, 10065]) {
        "there is no route to it"
    } else if reason.contains("failed to lookup address") || has_code(&[11001]) {
        "its name was not found"
    } else {
        reason
    };
    Some(format!(
        "Could not connect to {server}. Check the address and the port, and that the computer is on ({reason})"
    ))
}

fn known(message: &str) -> Option<String> {
    let text = if message.contains("Wrong password") {
        "The user name or the password is wrong"
    } else if message.contains("Auth is required but no password provided") {
        "The server asks for a password"
    } else if let Some(kind) = message
        .strip_prefix("Unsupported security type: ")
        .map(|rest| rest.rsplit(": ").next().unwrap_or(rest))
    {
        return Some(format!(
            "The server offers only ways to sign in that Nook does not support ({kind})"
        ));
    } else if is_standard_security_only(message) {
        "The server offers only the old security of RDP, which Nook does not support"
    } else if warrants_tls_only_stall_fallback(message) {
        "The server answered, but the sign-in did not finish in time"
    } else {
        return sign_in(message);
    };
    Some(text.to_string())
}

fn sign_in(message: &str) -> Option<String> {
    let text = match classify_auth_failure(message)? {
        AuthFailureKind::InvalidCredentials => "The user name or the password is wrong",
        AuthFailureKind::NoKdc { .. } => {
            "No domain controller was found for the sign-in. Check the domain and the DNS of this computer"
        }
        AuthFailureKind::KdcUnreachable => {
            "The domain controller that checks the password does not answer"
        }
        AuthFailureKind::AccountRestriction => {
            "A restriction of the account does not allow this sign-in"
        }
        AuthFailureKind::LogonRestriction => {
            "The account may not sign in at this time or from this computer"
        }
        AuthFailureKind::PasswordExpired => "The password has expired",
        AuthFailureKind::PasswordMustChange => {
            "The password must be changed before the first sign-in"
        }
        AuthFailureKind::AccountDisabled => "The account is disabled",
        AuthFailureKind::AccountLockedOut => "The account is locked",
        AuthFailureKind::AccountExpired => "The account has expired",
        AuthFailureKind::AccountRevoked => "The account is disabled, locked or expired",
        AuthFailureKind::LogonTypeNotGranted => {
            "The account is not allowed to use Remote Desktop on this server"
        }
        AuthFailureKind::ClockSkew => {
            "The clock of this computer differs too much from the one of the domain"
        }
        AuthFailureKind::UnknownServerPrincipal => {
            "The domain does not know this server. Use its full name as the host, not its address or an alias"
        }
        // Nothing better is known than what the server said.
        AuthFailureKind::Generic => return None,
    };
    Some(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::explain;

    #[test]
    fn a_server_that_does_not_answer_is_told_in_plain_words() {
        for (reason, told) in [
            (
                "Connection refused (os error 111)",
                "the connection was refused",
            ),
            ("timed out after 10s", "no answer"),
            ("No route to host (os error 65)", "there is no route to it"),
            ("something else", "something else"),
        ] {
            let raw = format!("Connection failed: Failed to connect to [::1]:3389: {reason}");
            let text = explain(raw);
            assert!(
                text.starts_with("Could not connect to [::1]:3389. "),
                "{text}"
            );
            assert!(text.ends_with(&format!("({told})")), "{text}");
        }
        let other = "Protocol error: bad rectangle".to_string();
        assert_eq!(explain(other.clone()), other);
    }

    #[test]
    fn a_refused_sign_in_is_told_in_plain_words() {
        let said = |message: &str| explain(message.to_string());
        let wrong = "The user name or the password is wrong";
        assert_eq!(said("Authentication failed: Wrong password"), wrong);
        assert_eq!(
            said("Authentication failed: CredSSP [kind: 0xc000006d]"),
            wrong
        );
        assert_eq!(
            said("Authentication failed: CredSSP [kind: 0xc0000234]"),
            "The account is locked"
        );
        assert_eq!(
            said("Unsupported security type: Unknow VNC security type: 19"),
            "The server offers only ways to sign in that Nook does not support (19)"
        );
    }
}
