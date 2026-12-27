//! The password that guards the windows of the app.
//!
//! It lives in `app_lock.toml`, apart from `config.toml`: a backup or a sync of the settings must
//! not carry a lock to a computer whose user never set one.
//!
//! The file holds an Argon2id salt and a verifier, never the password. This is a lock on the
//! windows, not encryption: whoever can write the user's files can delete it.

use std::path::PathBuf;

use data_encoding::BASE64;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

use super::ConfigManager;
use crate::error::{ConfigError, ConfigResult};
use crate::secret::local_crypto::{
    PassphraseKdfParams, derive_passphrase_key, fill_random, open_with_key, seal_with_key,
};

const APP_LOCK_FILE: &str = "app_lock.toml";
/// Binds the verifier to its purpose, so no other sealed blob passes for one.
const VERIFIER_AAD: &[u8] = b"rustconn-app-lock-v1";
const SALT_LEN: usize = 16;

/// The cost of deriving a key. What the unit tests check does not depend on it.
fn kdf_params() -> PassphraseKdfParams {
    let mut params = PassphraseKdfParams::default();
    if cfg!(test) {
        (params.m_cost, params.t_cost, params.p_cost) = (64, 1, 1);
    }
    params
}

/// A lock that was set. Its absence means that there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLock {
    /// Minutes without input before the app locks by itself; 0 never does.
    #[serde(default)]
    pub idle_minutes: u32,
    /// Wrong passwords since the last right one, so that a restart does not start over.
    #[serde(default)]
    pub wrong_attempts: u32,
    salt: String,
    /// Nothing, sealed under the derived key: it opens only with the right password.
    verifier: String,
    kdf_params: PassphraseKdfParams,
}

impl AppLock {
    /// The shortest password a lock accepts, in characters.
    pub const MIN_PASSWORD_CHARS: usize = 8;

    /// Creates a lock that opens with `password`. Takes about half a second.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Validation`] for a password that is too short, or when the random
    /// source or the key derivation fails.
    pub fn new(password: &SecretString, idle_minutes: u32) -> ConfigResult<Self> {
        if password.expose_secret().chars().count() < Self::MIN_PASSWORD_CHARS {
            return Err(invalid(format!(
                "the password is shorter than {} characters",
                Self::MIN_PASSWORD_CHARS
            )));
        }
        let kdf_params = kdf_params();
        let mut salt = [0u8; SALT_LEN];
        fill_random(&mut salt).map_err(invalid)?;
        let key = derive_passphrase_key(password.expose_secret().as_bytes(), &salt, &kdf_params)
            .map_err(invalid)?;
        let verifier = seal_with_key(&key, VERIFIER_AAD, &[]).map_err(invalid)?;
        Ok(Self {
            idle_minutes,
            wrong_attempts: 0,
            salt: BASE64.encode(&salt),
            verifier: BASE64.encode(&verifier),
            kdf_params,
        })
    }

    /// Whether `password` opens the lock. Takes about half a second.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Validation`] when the stored values are damaged, which must be
    /// treated as locked.
    pub fn verify(&self, password: &SecretString) -> ConfigResult<bool> {
        // They come from a file, so they could ask for all the memory or for hours of work.
        let cost = &self.kdf_params;
        if cost.m_cost > 256 * 1024 || cost.t_cost > 16 || cost.p_cost > 16 {
            return Err(invalid("implausible cost"));
        }
        let decode = |text: &str| {
            BASE64
                .decode(text.as_bytes())
                .map_err(|e| invalid(format!("damaged value: {e}")))
        };
        let (salt, verifier) = (decode(&self.salt)?, decode(&self.verifier)?);
        let key = derive_passphrase_key(password.expose_secret().as_bytes(), &salt, cost)
            .map_err(invalid)?;
        Ok(open_with_key(&key, VERIFIER_AAD, &verifier).is_ok())
    }
}

fn invalid(reason: impl Into<String>) -> ConfigError {
    ConfigError::Validation {
        field: "app_lock".to_string(),
        reason: reason.into(),
    }
}

impl ConfigManager {
    /// Where the lock is kept.
    #[must_use]
    pub fn app_lock_path(&self) -> PathBuf {
        self.config_dir().join(APP_LOCK_FILE)
    }

    /// The lock that was set, if any.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read, which must be treated as locked.
    pub fn load_app_lock(&self) -> ConfigResult<Option<AppLock>> {
        let path = self.app_lock_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text)
                .map(Some)
                .map_err(|e| ConfigError::Damaged {
                    path,
                    reason: e.message().to_string(),
                }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ConfigError::Damaged {
                path,
                reason: e.to_string(),
            }),
        }
    }

    /// Sets the lock.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be written.
    pub fn save_app_lock(&self, lock: &AppLock) -> ConfigResult<()> {
        self.save_toml_file(&self.app_lock_path(), lock)
    }

    /// Takes the lock away.
    ///
    /// # Errors
    ///
    /// Returns an error when the file is there and cannot be deleted.
    pub fn remove_app_lock(&self) -> ConfigResult<()> {
        match std::fs::remove_file(self.app_lock_path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(ConfigError::Write(e.to_string()))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(text: &str) -> SecretString {
        SecretString::from(text.to_string())
    }

    #[test]
    fn only_the_right_password_opens_the_lock() {
        let lock = AppLock::new(&secret("пароль 1"), 5).unwrap();
        assert!(lock.verify(&secret("пароль 1")).unwrap());
        assert!(!lock.verify(&secret("пароль 2")).unwrap());
        assert!(!lock.verify(&secret("")).unwrap());
        assert!(AppLock::new(&secret("пароль7"), 5).is_err());
    }

    #[test]
    fn a_damaged_lock_never_opens() {
        let lock = AppLock::new(&secret("password"), 0).unwrap();
        let damages: [fn(&mut AppLock); 5] = [
            |l| l.verifier = String::new(),
            |l| l.salt = "%".into(),
            |l| l.kdf_params.m_cost = u32::MAX,
            |l| l.kdf_params.t_cost = u32::MAX,
            |l| l.kdf_params.m_cost = 0,
        ];
        for damage in damages {
            let mut lock = lock.clone();
            damage(&mut lock);
            assert!(!lock.verify(&secret("password")).unwrap_or(false));
        }
    }

    #[test]
    fn the_lock_survives_the_disk_and_the_password_does_not_reach_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let manager = ConfigManager::with_config_dir(dir.path().to_path_buf());
        assert!(manager.load_app_lock().unwrap().is_none());
        let lock = AppLock::new(&secret("hunter2-secret"), 7).unwrap();
        manager.save_app_lock(&lock).unwrap();
        assert_eq!(manager.load_app_lock().unwrap(), Some(lock));

        let path = manager.app_lock_path();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("hunter2-secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        std::fs::write(&path, "salt = 3").unwrap();
        assert!(manager.load_app_lock().is_err());
        manager.remove_app_lock().unwrap();
        manager.remove_app_lock().unwrap();
        assert!(manager.load_app_lock().unwrap().is_none());
    }
}
