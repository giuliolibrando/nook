//! SSH host key verification (`known_hosts` lookup, `ssh-keyscan` probe, SHA-256 fingerprint,
//! and explicit user approval) so new hosts with saved vault passwords work safely without
//! `StrictHostKeyChecking=no` and changed host keys are blocked.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use data_encoding::{BASE64, BASE64_NOPAD};
use ring::digest;
use serde::Serialize;

/// Result of checking a remote SSH host's public key against `~/.ssh/known_hosts`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct SshHostKeyCheckDto {
    /// `"known"`, `"unknown"`, `"changed"`, or `"unreachable"`.
    pub(crate) status: String,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) key_type: Option<String>,
    pub(crate) fingerprint: Option<String>,
    pub(crate) expected_fingerprint: Option<String>,
    pub(crate) key_b64: Option<String>,
}

/// Formats a host/port pair in OpenSSH `known_hosts` notation (`host` for port 22, `[host]:port` otherwise).
#[must_use]
pub(crate) fn format_known_hosts_host(host: &str, port: u16) -> String {
    let trimmed = host.trim();
    if port == 22 {
        trimmed.to_string()
    } else {
        format!("[{trimmed}]:{port}")
    }
}

/// Computes the OpenSSH-compatible `SHA256:<unpadded-base64>` fingerprint of a base64 public key blob.
#[must_use]
pub(crate) fn compute_sha256_fingerprint(key_b64: &str) -> Option<String> {
    let raw = BASE64.decode(key_b64.trim().as_bytes()).ok()?;
    let hash = digest::digest(&digest::SHA256, &raw);
    Some(format!("SHA256:{}", BASE64_NOPAD.encode(hash.as_ref())))
}

/// Parses `ssh-keyscan` or `ssh-keygen -F` output lines into `(key_type, key_b64)` pairs.
#[must_use]
pub(crate) fn parse_host_key_lines(output: &str) -> Vec<(String, String)> {
    let mut keys = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let _host_token = parts.next();
        let Some(key_type) = parts.next() else {
            continue;
        };
        let Some(key_b64) = parts.next() else {
            continue;
        };
        if key_type.starts_with("ssh-")
            || key_type.starts_with("ecdsa-")
            || key_type.starts_with("sk-")
        {
            keys.push((key_type.to_string(), key_b64.to_string()));
        }
    }
    keys
}

fn key_type_priority(key_type: &str) -> u8 {
    match key_type {
        "ssh-ed25519" => 0,
        "ecdsa-sha2-nistp256" => 1,
        "ecdsa-sha2-nistp384" => 2,
        "ecdsa-sha2-nistp521" => 3,
        "ssh-rsa" => 4,
        _ => 5,
    }
}

/// Pure comparison of scanned server keys against `known_hosts` entries for `(host, port)`.
#[must_use]
pub(crate) fn evaluate_host_keys(
    host: &str,
    port: u16,
    scanned: &[(String, String)],
    known: &[(String, String)],
) -> SshHostKeyCheckDto {
    if scanned.is_empty() {
        return SshHostKeyCheckDto {
            status: "unreachable".to_string(),
            host: host.to_string(),
            port,
            key_type: None,
            fingerprint: None,
            expected_fingerprint: None,
            key_b64: None,
        };
    }

    // Pick the strongest scanned key to display to the user if prompting.
    let mut sorted_scanned = scanned.to_vec();
    sorted_scanned.sort_by_key(|(kt, _)| key_type_priority(kt));
    let (primary_type, primary_b64) = &sorted_scanned[0];
    let primary_fp = compute_sha256_fingerprint(primary_b64);

    if known.is_empty() {
        return SshHostKeyCheckDto {
            status: "unknown".to_string(),
            host: host.to_string(),
            port,
            key_type: Some(primary_type.clone()),
            fingerprint: primary_fp,
            expected_fingerprint: None,
            key_b64: Some(primary_b64.clone()),
        };
    }

    // Known if ANY presented key matches an existing known_hosts entry for this host.
    let matched = sorted_scanned
        .iter()
        .find(|(kt, b64)| known.iter().any(|(k_kt, k_b64)| k_kt == kt && k_b64 == b64));
    if let Some((m_type, m_b64)) = matched {
        return SshHostKeyCheckDto {
            status: "known".to_string(),
            host: host.to_string(),
            port,
            key_type: Some(m_type.clone()),
            fingerprint: compute_sha256_fingerprint(m_b64),
            expected_fingerprint: None,
            key_b64: None,
        };
    }

    // Host IS in known_hosts, but none of the presented keys match -> CHANGED (possible MITM).
    let expected_fp = known
        .iter()
        .find(|(k_kt, _)| k_kt == primary_type)
        .or_else(|| known.first())
        .and_then(|(_, k_b64)| compute_sha256_fingerprint(k_b64));

    SshHostKeyCheckDto {
        status: "changed".to_string(),
        host: host.to_string(),
        port,
        key_type: Some(primary_type.clone()),
        fingerprint: primary_fp,
        expected_fingerprint: expected_fp,
        key_b64: Some(primary_b64.clone()),
    }
}

fn default_known_hosts_path() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or_else(|| "Could not locate home directory".to_string())?;
    Ok(home.join(".ssh").join("known_hosts"))
}

/// Probes `(host, port)` via `ssh-keyscan` and checks `~/.ssh/known_hosts` via `ssh-keygen -F`.
pub(crate) fn check_ssh_host_key(host: &str, port: u16) -> Result<SshHostKeyCheckDto, String> {
    let clean_host = host.trim();
    if clean_host.is_empty() {
        return Err("Host cannot be empty".to_string());
    }
    let known_hosts_path = default_known_hosts_path()?;
    let host_pattern = format_known_hosts_host(clean_host, port);

    // 1. Query existing entries in ~/.ssh/known_hosts (handles both plain & hashed entries).
    let known_entries = if known_hosts_path.is_file() {
        let out = Command::new("ssh-keygen")
            .args(["-F", &host_pattern, "-f"])
            .arg(&known_hosts_path)
            .output();
        match out {
            Ok(o) if o.status.success() => {
                parse_host_key_lines(&String::from_utf8_lossy(&o.stdout))
            }
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };

    // 2. Fetch live server host keys via ssh-keyscan (5s timeout).
    let scan = Command::new("ssh-keyscan")
        .args(["-T", "5", "-p", &port.to_string(), clean_host])
        .output()
        .map_err(|e| format!("Failed to run ssh-keyscan: {e}"))?;

    let scanned_entries = parse_host_key_lines(&String::from_utf8_lossy(&scan.stdout));
    Ok(evaluate_host_keys(
        clean_host,
        port,
        &scanned_entries,
        &known_entries,
    ))
}

/// Appends an explicitly user-approved host key entry into `known_hosts_path`.
pub(crate) fn accept_host_key_into(
    known_hosts_path: &Path,
    host: &str,
    port: u16,
    key_type: &str,
    key_b64: &str,
) -> Result<(), String> {
    let clean_host = host.trim();
    let clean_type = key_type.trim();
    let clean_b64 = key_b64.trim();

    if clean_host.is_empty() || clean_type.is_empty() || clean_b64.is_empty() {
        return Err("Invalid host key parameters".to_string());
    }
    if clean_host.contains(['\n', '\r', ' '])
        || clean_type.contains(['\n', '\r', ' '])
        || clean_b64.contains(['\n', '\r', ' '])
    {
        return Err("Host key fields must not contain whitespace or newlines".to_string());
    }
    if compute_sha256_fingerprint(clean_b64).is_none() {
        return Err("Host key payload is not valid base64".to_string());
    }

    if let Some(parent) = known_hosts_path.parent()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create ~/.ssh directory: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }

    let host_pattern = format_known_hosts_host(clean_host, port);
    let line = format!("{host_pattern} {clean_type} {clean_b64}\n");

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(known_hosts_path)
        .map_err(|e| format!("Failed to open known_hosts: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(known_hosts_path, std::fs::Permissions::from_mode(0o600));
    }

    file.write_all(line.as_bytes())
        .map_err(|e| format!("Failed to write known_hosts: {e}"))?;
    Ok(())
}

/// Appends an explicitly user-approved host key entry into `~/.ssh/known_hosts`.
pub(crate) fn accept_ssh_host_key(
    host: &str,
    port: u16,
    key_type: &str,
    key_b64: &str,
) -> Result<(), String> {
    let path = default_known_hosts_path()?;
    accept_host_key_into(&path, host, port, key_type, key_b64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_unknown_known_and_changed_host_keys() {
        let key_a = BASE64.encode(b"fake-ed25519-key-material-A");
        let key_b = BASE64.encode(b"fake-ed25519-key-material-B");
        let scanned_a = vec![("ssh-ed25519".to_string(), key_a)];
        let scanned_b = vec![("ssh-ed25519".to_string(), key_b)];

        // Unknown host
        let unk = evaluate_host_keys("10.0.0.5", 2222, &scanned_a, &[]);
        assert_eq!(unk.status, "unknown");
        assert!(
            unk.fingerprint
                .as_deref()
                .is_some_and(|f| f.starts_with("SHA256:"))
        );

        // Known matching host
        let known = evaluate_host_keys("10.0.0.5", 2222, &scanned_a, &scanned_a);
        assert_eq!(known.status, "known");

        // Changed host key (MITM)
        let changed = evaluate_host_keys("10.0.0.5", 2222, &scanned_b, &scanned_a);
        assert_eq!(changed.status, "changed");
        assert_ne!(changed.fingerprint, changed.expected_fingerprint);
        assert!(changed.expected_fingerprint.is_some());
    }

    #[test]
    fn accept_host_key_writes_formatted_line_to_known_hosts() {
        let tmp_dir = std::env::temp_dir().join(format!("nook-hk-{}", uuid::Uuid::new_v4()));
        let kh = tmp_dir.join("known_hosts");
        let key_b64 = BASE64.encode(b"valid-host-key-bytes");

        accept_host_key_into(&kh, "192.168.1.42", 2201, "ssh-ed25519", &key_b64)
            .expect("accept host key");

        let content = std::fs::read_to_string(&kh).expect("read known_hosts");
        assert_eq!(
            content,
            format!("[192.168.1.42]:2201 ssh-ed25519 {key_b64}\n")
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
