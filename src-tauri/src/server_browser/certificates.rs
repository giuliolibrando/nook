//! The certificates that the user has accepted for the pages behind a server. The same name can
//! be another machine behind another server, so each connection has its own.

use std::collections::BTreeMap;
use std::path::Path;

use data_encoding::HEXUPPER;
use ring::digest;

use crate::config_write::config_write_lock;

const FILE: &str = "browser_certificates.json";

/// By connection, then by `host:port`.
type Accepted = BTreeMap<String, BTreeMap<String, String>>;

pub(super) fn fingerprint(der: &[u8]) -> String {
    let hash = HEXUPPER.encode(digest::digest(&digest::SHA256, der).as_ref());
    let pairs: Vec<&str> = (0..hash.len())
        .step_by(2)
        .map(|i| &hash[i..i + 2])
        .collect();
    pairs.join(":")
}

fn read(dir: &Path) -> Result<Accepted, String> {
    let failed = |e: String| format!("Could not read the accepted certificates: {e}");
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(json) => serde_json::from_str(&json).map_err(|e| failed(e.to_string())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Accepted::default()),
        Err(err) => Err(failed(err.to_string())),
    }
}

/// The accepted fingerprint of each `host:port` behind a connection.
pub(super) fn load(dir: &Path, connection_id: &str) -> Result<BTreeMap<String, String>, String> {
    Ok(read(dir)?.remove(connection_id).unwrap_or_default())
}

pub(super) fn accept(
    dir: &Path,
    connection_id: &str,
    host: &str,
    fingerprint: &str,
) -> Result<(), String> {
    let _lock = config_write_lock();
    let mut accepted = read(dir)?;
    accepted
        .entry(connection_id.to_string())
        .or_default()
        .insert(host.to_string(), fingerprint.to_string());
    let failed = |e: String| format!("Could not save the accepted certificate: {e}");
    let json = serde_json::to_string_pretty(&accepted).map_err(|e| failed(e.to_string()))?;
    // A crash halfway must not leave a broken file.
    let new = dir.join(format!("{FILE}.new"));
    std::fs::write(&new, json).map_err(|e| failed(e.to_string()))?;
    std::fs::rename(&new, dir.join(FILE)).map_err(|e| failed(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{accept, fingerprint, load};

    #[test]
    fn each_connection_has_its_own() {
        let tmp = crate::e2e_crud_tests::TempConfigDir::new("certificates");
        let dir = tmp.cm.config_dir();
        assert!(load(dir, "a").unwrap().is_empty());
        accept(dir, "a", "pve:8006", "AA").unwrap();
        accept(dir, "b", "pve:8006", "BB").unwrap();
        accept(dir, "a", "pve:8006", "CC").unwrap();
        assert_eq!(load(dir, "a").unwrap()["pve:8006"], "CC");
        assert_eq!(load(dir, "b").unwrap()["pve:8006"], "BB");
    }

    #[test]
    fn fingerprints_look_like_those_of_other_browsers() {
        let shown = fingerprint(b"abc");
        assert!(shown.starts_with("BA:78:16:BF:"));
        assert_eq!(shown.len(), 95);
    }
}
