//! The unlock secrets "Remember" keeps: in the OS keyring on Unix, encrypted in
//! `config.toml` elsewhere.

use rustconn_core::config::{SecretBackendType, SecretSettings};

pub(crate) use store::{forget, load, save};

/// Records in `target` that its unlock secret is remembered.
#[cfg(unix)]
pub(crate) fn mark_remembered(target: &mut SecretSettings, _secret: &secrecy::SecretString) {
    match target.preferred_backend {
        SecretBackendType::Bitwarden => target.bitwarden_save_to_keyring = true,
        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
            target.kdbx_save_to_keyring = true;
        }
        SecretBackendType::OnePassword => target.onepassword_save_to_keyring = true,
        SecretBackendType::Passbolt => target.passbolt_save_to_keyring = true,
        SecretBackendType::PortableEncryptedFile => target.portable_save_to_keyring = true,
        _ => {}
    }
}

/// Records in `target` that its unlock secret is remembered.
#[cfg(not(unix))]
pub(crate) fn mark_remembered(target: &mut SecretSettings, secret: &secrecy::SecretString) {
    match target.preferred_backend {
        SecretBackendType::Bitwarden => {
            target.bitwarden_password = Some(secret.clone());
            target.encrypt_bitwarden_password();
        }
        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
            target.kdbx_password = Some(secret.clone());
            target.encrypt_password();
        }
        SecretBackendType::OnePassword => {
            target.onepassword_service_account_token = Some(secret.clone());
            target.encrypt_onepassword_token();
        }
        SecretBackendType::Passbolt => {
            target.passbolt_passphrase = Some(secret.clone());
            target.encrypt_passbolt_passphrase();
        }
        SecretBackendType::PortableEncryptedFile => {
            target.portable_passphrase = Some(secret.clone());
            target.encrypt_portable_passphrase();
        }
        _ => {}
    }
}

/// The backends whose unlock secret `settings` says is in the keyring.
pub(crate) fn remembered_backends(settings: &SecretSettings) -> Vec<SecretBackendType> {
    [
        (
            settings.bitwarden_save_to_keyring,
            SecretBackendType::Bitwarden,
        ),
        (settings.kdbx_save_to_keyring, SecretBackendType::KdbxFile),
        (
            settings.onepassword_save_to_keyring,
            SecretBackendType::OnePassword,
        ),
        (
            settings.passbolt_save_to_keyring,
            SecretBackendType::Passbolt,
        ),
        (
            settings.portable_save_to_keyring,
            SecretBackendType::PortableEncryptedFile,
        ),
    ]
    .into_iter()
    .filter_map(|(remembered, backend)| remembered.then_some(backend))
    .collect()
}

#[cfg(all(unix, not(test)))]
mod store {
    use rustconn_core::config::SecretBackendType;
    use rustconn_core::secret::{
        delete_kdbx_password_from_keyring_scoped, delete_master_password_from_keyring_in,
        delete_passphrase_from_keyring_scoped, delete_portable_passphrase_from_keyring_scoped,
        delete_token_from_keyring_scoped, get_kdbx_password_from_keyring_scoped,
        get_passphrase_from_keyring_scoped, get_portable_passphrase_from_keyring_scoped,
        get_token_from_keyring_scoped, store_kdbx_password_in_keyring_scoped,
        store_master_password_in_keyring_in, store_passphrase_in_keyring_scoped,
        store_portable_passphrase_in_keyring_scoped, store_token_in_keyring_scoped,
    };
    use secrecy::SecretString;

    /// The remembered secret of `backend`; `None` as well when the keyring did not
    /// answer, since the user can unlock by hand either way. Bitwarden reads its own.
    pub(crate) async fn load(
        backend: SecretBackendType,
        scope: Option<&str>,
    ) -> Option<SecretString> {
        let found = match backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                get_kdbx_password_from_keyring_scoped(scope).await
            }
            SecretBackendType::OnePassword => get_token_from_keyring_scoped(scope).await,
            SecretBackendType::Passbolt => get_passphrase_from_keyring_scoped(scope).await,
            SecretBackendType::PortableEncryptedFile => {
                get_portable_passphrase_from_keyring_scoped(scope).await
            }
            _ => return None,
        };
        found.unwrap_or_else(|err| {
            tracing::warn!(%err, "Could not read the remembered vault secret");
            None
        })
    }

    pub(crate) async fn save(
        backend: SecretBackendType,
        scope: Option<&str>,
        secret: &SecretString,
    ) -> Result<(), String> {
        match backend {
            SecretBackendType::Bitwarden => {
                store_master_password_in_keyring_in(scope, secret).await
            }
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                store_kdbx_password_in_keyring_scoped(scope, secret).await
            }
            SecretBackendType::OnePassword => store_token_in_keyring_scoped(scope, secret).await,
            SecretBackendType::Passbolt => store_passphrase_in_keyring_scoped(scope, secret).await,
            SecretBackendType::PortableEncryptedFile => {
                store_portable_passphrase_in_keyring_scoped(scope, secret).await
            }
            _ => Ok(()),
        }
        .map_err(|e| format!("Failed to save the unlock secret to the keyring: {e}"))
    }

    pub(crate) async fn forget(
        backend: SecretBackendType,
        scope: Option<&str>,
    ) -> Result<(), String> {
        match backend {
            SecretBackendType::Bitwarden => delete_master_password_from_keyring_in(scope).await,
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                delete_kdbx_password_from_keyring_scoped(scope).await
            }
            SecretBackendType::OnePassword => delete_token_from_keyring_scoped(scope).await,
            SecretBackendType::Passbolt => delete_passphrase_from_keyring_scoped(scope).await,
            SecretBackendType::PortableEncryptedFile => {
                delete_portable_passphrase_from_keyring_scoped(scope).await
            }
            _ => Ok(()),
        }
        .map_err(|e| format!("Failed to remove the unlock secret from the keyring: {e}"))
    }
}

/// `config.toml` holds the secret there, so there is no separate entry.
#[cfg(all(not(unix), not(test)))]
mod store {
    use rustconn_core::config::SecretBackendType;
    use secrecy::SecretString;

    pub(crate) async fn load(
        _backend: SecretBackendType,
        _scope: Option<&str>,
    ) -> Option<SecretString> {
        None
    }

    pub(crate) async fn save(
        _backend: SecretBackendType,
        _scope: Option<&str>,
        _secret: &SecretString,
    ) -> Result<(), String> {
        Ok(())
    }

    pub(crate) async fn forget(
        _backend: SecretBackendType,
        _scope: Option<&str>,
    ) -> Result<(), String> {
        Ok(())
    }
}

/// In memory, so that no test reaches the real keyring.
#[cfg(test)]
mod store {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};

    use rustconn_core::config::SecretBackendType;
    use secrecy::SecretString;

    type Entries = HashMap<(&'static str, Option<String>), SecretString>;
    static ENTRIES: LazyLock<Mutex<Entries>> = LazyLock::new(Mutex::default);

    fn key(backend: SecretBackendType, scope: Option<&str>) -> (&'static str, Option<String>) {
        (
            crate::vault::backend_type_to_id(backend),
            scope.map(str::to_string),
        )
    }

    pub(crate) async fn load(
        backend: SecretBackendType,
        scope: Option<&str>,
    ) -> Option<SecretString> {
        ENTRIES
            .lock()
            .expect("entries")
            .get(&key(backend, scope))
            .cloned()
    }

    pub(crate) async fn save(
        backend: SecretBackendType,
        scope: Option<&str>,
        secret: &SecretString,
    ) -> Result<(), String> {
        ENTRIES
            .lock()
            .expect("entries")
            .insert(key(backend, scope), secret.clone());
        Ok(())
    }

    pub(crate) async fn forget(
        backend: SecretBackendType,
        scope: Option<&str>,
    ) -> Result<(), String> {
        ENTRIES
            .lock()
            .expect("entries")
            .remove(&key(backend, scope));
        Ok(())
    }
}
