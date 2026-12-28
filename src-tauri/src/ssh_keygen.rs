//! Makes new SSH keys in `~/.ssh`.

use std::path::Path;

use rustconn_core::ssh_key_setup::{
    KeyAlgorithm, KeySetupError, KeygenRequest, RunControl, default_key_comment,
    ensure_key_setup_dir, generate_key,
};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};

use crate::folder_source::is_given;
use crate::settings_ext::ssh_agent;

/// Files that `ssh` looks for in the same folder.
const NOT_KEYS: [&str; 6] = [
    "config",
    "known_hosts",
    "known_hosts.old",
    "authorized_keys",
    "authorized_keys2",
    "rc",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum KeyKind {
    Ed25519,
    Rsa4096,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct NewKey {
    /// The name of the file.
    pub(crate) name: String,
    pub(crate) kind: KeyKind,
    /// Empty for one that says where and when the key was made.
    pub(crate) comment: String,
    /// Load it into the SSH agent too.
    pub(crate) load: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct NewKeyDto {
    pub(crate) path: String,
    /// The line for `authorized_keys`.
    pub(crate) public_key: String,
    /// Why the agent did not take the key.
    pub(crate) load_error: Option<String>,
}

/// Refuses names that would leave the folder, hide the key or take the place of another file.
fn check_name(name: &str) -> Result<(), String> {
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if name.is_empty() || !plain || name.starts_with(['.', '-']) {
        return Err("Use only letters, digits, dots, dashes and underscores".to_string());
    }
    let is_public = Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pub"));
    if is_public || NOT_KEYS.contains(&name) {
        return Err(format!("\"{name}\" is not a name for a key"));
    }
    Ok(())
}

/// Makes the key `new` in `dir`. Slow with RSA: call it off the UI thread.
pub(crate) fn create_key_in(
    dir: &Path,
    new: &NewKey,
    passphrase: Option<SecretString>,
) -> Result<NewKeyDto, String> {
    let name = new.name.trim();
    check_name(name)?;
    let passphrase = passphrase.filter(|p| is_given(Some(p)));
    let failed = |e: KeySetupError| match e {
        KeySetupError::KeygenMissing => "ssh-keygen is not installed".to_string(),
        KeySetupError::KeyFileExists { path } => format!("{} is already there", path.display()),
        other => format!("Could not create the key: {other}"),
    };
    if !dir.exists() {
        ensure_key_setup_dir(dir).map_err(failed)?;
    }
    let comment = match new.comment.trim() {
        "" => default_key_comment(),
        comment => comment.to_string(),
    };
    let request = KeygenRequest {
        private_key_path: dir.join(name),
        algorithm: match new.kind {
            KeyKind::Ed25519 => KeyAlgorithm::Ed25519,
            KeyKind::Rsa4096 => KeyAlgorithm::Rsa4096,
        },
        comment,
        passphrase,
    };
    let key = generate_key(&request, &RunControl::default()).map_err(failed)?;

    let load_error = new.load.then(|| {
        let agent = ssh_agent();
        match &request.passphrase {
            Some(secret) => agent.add_own_key_with_passphrase(&key.private_key_path, secret),
            None => agent.add_own_key(&key.private_key_path),
        }
    });
    Ok(NewKeyDto {
        path: key.private_key_path.display().to_string(),
        public_key: key.public_key.as_str().to_string(),
        load_error: load_error.and_then(Result::err).map(|e| e.to_string()),
    })
}

pub(crate) fn create_key(
    new: &NewKey,
    passphrase: Option<SecretString>,
) -> Result<NewKeyDto, String> {
    let home = dirs::home_dir().ok_or("Could not find your home folder")?;
    create_key_in(&home.join(".ssh"), new, passphrase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_key(name: &str) -> NewKey {
        NewKey {
            name: name.to_string(),
            kind: KeyKind::Ed25519,
            comment: "me@here".to_string(),
            load: false,
        }
    }

    #[test]
    fn makes_a_key_without_a_passphrase() {
        let temp = crate::e2e_crud_tests::TempConfigDir::new("keygen-plain");
        let key = create_key_in(&temp.path.join(".ssh"), &new_key("plain"), None).expect("key");
        assert!(key.public_key.starts_with("ssh-ed25519 "));
        assert!(key.public_key.ends_with(" me@here"));
        assert!(Path::new(&key.path).is_file());
    }

    #[cfg(unix)]
    #[test]
    fn makes_a_key_that_only_its_passphrase_opens() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let temp = crate::e2e_crud_tests::TempConfigDir::new("keygen");
        let dir = temp.path.join(".ssh");
        let secret = SecretString::from("open sesame".to_string());
        let key = create_key_in(&dir, &new_key("work"), Some(secret)).expect("key");
        assert!(key.public_key.starts_with("ssh-ed25519 "));
        assert!(key.public_key.ends_with(" me@here"));

        let mode =
            |path: &Path| std::fs::metadata(path).expect("file").permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(Path::new(&key.path)), 0o600);

        let opens = |passphrase: &str| {
            Command::new("ssh-keygen")
                .args(["-y", "-P", passphrase, "-f", &key.path])
                .output()
                .expect("ssh-keygen")
                .status
                .success()
        };
        assert!(opens("open sesame"));
        assert!(!opens(""));

        let before = std::fs::read(&key.path).expect("key file");
        assert!(create_key_in(&dir, &new_key("work"), None).is_err());
        assert_eq!(std::fs::read(&key.path).expect("key file"), before);
    }

    #[test]
    fn refuses_names_that_are_not_for_a_key() {
        for name in [
            "", "../id", "a/b", ".hidden", "-f", "config", "id.pub", "a b",
        ] {
            assert!(check_name(name).is_err(), "{name}");
        }
        for name in ["id_ed25519", "work-2", "srv.old"] {
            assert!(check_name(name).is_ok(), "{name}");
        }
    }
}
