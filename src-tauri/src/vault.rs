//! Secret backend & credential vault bridge backed by `rustconn-core`.
//!
//! Wires system keyring (macOS Keychain / Linux Secret Service), KeePass `.kdbx`,
//! Bitwarden, 1Password, `pass`, Passbolt, Proton Pass, and local encrypted stores
//! into Nook without ever sending raw passwords back to the WebView.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rustconn_core::config::{
    AppSettings, ConfigManager, SecretBackendProfile, SecretBackendType, SecretSettings,
};
use rustconn_core::models::{Connection, ConnectionGroup, Credentials, PasswordSource};
use rustconn_core::secret::{
    CredentialResolver, SecretManager, auto_unlock, clear_session_key_in, detect_password_managers,
    get_bw_cmd, has_session_key_in, lock_vault_in, resolve_kdbx_path_override,
    resolve_secret_backend, set_session_key_in, unlock_vault_in,
};
#[cfg(unix)]
use rustconn_core::secret::{
    get_kdbx_password_from_keyring_scoped, get_passphrase_from_keyring_scoped,
    get_portable_passphrase_from_keyring_scoped, get_token_from_keyring_scoped,
    store_kdbx_password_in_keyring_scoped, store_master_password_in_keyring_in,
    store_passphrase_in_keyring_scoped, store_portable_passphrase_in_keyring_scoped,
    store_token_in_keyring_scoped,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize, Serializer};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Runtime-unlocked master secrets held strictly in memory for the current Nook process,
/// keyed by backend profile ID (`None` = global default backend).
#[derive(Default)]
struct RuntimeSecrets {
    kdbx_passwords: HashMap<Option<Uuid>, SecretString>,
    onepassword_tokens: HashMap<Option<Uuid>, SecretString>,
    passbolt_passphrases: HashMap<Option<Uuid>, SecretString>,
    portable_passphrases: HashMap<Option<Uuid>, SecretString>,
}

/// Computes the default portable encrypted vault file path for a given config directory
/// and optional backend profile ID.
pub(crate) fn default_portable_file_path(config_dir: &Path, profile_id: Option<Uuid>) -> PathBuf {
    profile_id.map_or_else(
        || config_dir.join("portable-vault.enc"),
        |id| config_dir.join("vaults").join(format!("portable-{id}.enc")),
    )
}

/// Resolves the effective portable vault path, honoring Nook/RustConn config dir overrides
/// when no explicit path is configured.
fn resolve_portable_file_path(effective: &SecretSettings, profile_id: Option<Uuid>) -> PathBuf {
    if let Some(ref explicit) = effective.portable_file_path {
        return explicit.clone();
    }
    if let Some(dir) = rustconn_core::config::rustconn_config_dir() {
        return default_portable_file_path(&dir, profile_id);
    }
    rustconn_core::secret::PortableEncryptedFileBackend::new()
        .path()
        .to_path_buf()
}

/// Tauri-managed vault state storing in-memory unlock secrets.
pub(crate) struct VaultState {
    runtime: Mutex<RuntimeSecrets>,
}

impl Default for VaultState {
    fn default() -> Self {
        Self::new()
    }
}

/// Summary of an installed/detected system password manager.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DetectedManagerDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: Option<String>,
    pub(crate) installed: bool,
    pub(crate) running: bool,
    pub(crate) status_message: Option<String>,
}

/// Summary of a named credential backend profile configured in `config.toml`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct SecretBackendProfileDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) backend_type: String,
    pub(crate) backend_label: String,
    pub(crate) kdbx_path: Option<String>,
    pub(crate) bitwarden_server_url: Option<String>,
    pub(crate) pass_store_dir: Option<String>,
    pub(crate) portable_file_path: Option<String>,
    pub(crate) unlocked: bool,
}

/// Input payload to create or update a named secret backend profile.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SaveVaultProfileInput {
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) backend_type: String,
    pub(crate) kdbx_path: Option<String>,
    pub(crate) bitwarden_server_url: Option<String>,
    pub(crate) pass_store_dir: Option<String>,
    pub(crate) portable_file_path: Option<String>,
}

/// Non-secret snapshot of the current vault configuration and unlock status.
#[expect(
    clippy::struct_excessive_bools,
    reason = "IPC status DTO reports independent vault state flags"
)]
#[derive(Debug, Clone, Serialize)]
pub(crate) struct VaultStatusDto {
    pub(crate) preferred_backend: String,
    pub(crate) preferred_backend_label: String,
    pub(crate) enable_fallback: bool,
    pub(crate) kdbx_enabled: bool,
    pub(crate) kdbx_path: Option<String>,
    pub(crate) kdbx_unlocked: bool,
    pub(crate) bitwarden_unlocked: bool,
    pub(crate) bitwarden_server_url: Option<String>,
    pub(crate) onepassword_unlocked: bool,
    pub(crate) passbolt_unlocked: bool,
    pub(crate) portable_unlocked: bool,
    pub(crate) pass_store_dir: Option<String>,
    pub(crate) available_backends: Vec<String>,
    pub(crate) detected_managers: Vec<DetectedManagerDto>,
    pub(crate) backend_profiles: Vec<SecretBackendProfileDto>,
}

/// Input payload to update vault settings in `config.toml`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct SaveVaultSettingsInput {
    pub(crate) preferred_backend: String,
    pub(crate) enable_fallback: bool,
    pub(crate) kdbx_enabled: bool,
    pub(crate) kdbx_path: Option<String>,
    pub(crate) bitwarden_server_url: Option<String>,
    pub(crate) pass_store_dir: Option<String>,
}

/// Non-secret metadata indicating whether a connection has credentials stored in the vault.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ConnectionSecretInfoDto {
    pub(crate) has_password: bool,
    pub(crate) username: Option<String>,
    pub(crate) domain: Option<String>,
    pub(crate) password_source: String,
    pub(crate) backend_id: String,
    pub(crate) backend_label: String,
    pub(crate) profile_id: Option<String>,
    pub(crate) needs_unlock: bool,
    pub(crate) account_hint: Option<String>,
    pub(crate) keyring_label: String,
}

#[expect(
    clippy::ref_option,
    reason = "serde serialize_with passes &Option<T> by reference for Option<T> fields"
)]
fn serialize_opt_zeroizing<S>(
    value: &Option<Zeroizing<String>>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    match value {
        Some(secret) => serializer.serialize_some(secret.as_str()),
        None => serializer.serialize_none(),
    }
}

/// On-demand revealed secret response triggered explicitly by the user clicking the eye icon.
#[derive(Serialize)]
pub(crate) struct RevealedSecretDto {
    pub(crate) needs_unlock: bool,
    pub(crate) found: bool,
    #[serde(serialize_with = "serialize_opt_zeroizing")]
    pub(crate) password: Option<Zeroizing<String>>,
    pub(crate) backend_id: String,
    pub(crate) backend_label: String,
    pub(crate) account_hint: Option<String>,
}

impl std::fmt::Debug for RevealedSecretDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RevealedSecretDto")
            .field("needs_unlock", &self.needs_unlock)
            .field("found", &self.found)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("backend_id", &self.backend_id)
            .field("backend_label", &self.backend_label)
            .field("account_hint", &self.account_hint)
            .finish()
    }
}

fn strip_ansi_sequences(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn format_bitwarden_unlock_error(raw: &str, account_hint: Option<&str>) -> String {
    let clean = strip_ansi_sequences(raw);
    let lower = clean.to_ascii_lowercase();
    let acct = account_hint.map_or_else(String::new, |h| format!(" ({h})"));

    if lower.contains("not logged in") || lower.contains("unauthenticated") {
        return format!("Bitwarden CLI is not logged in{acct}. Run `bw login` first.");
    }
    if lower.contains("the decryption operation failed")
        || lower.contains("invalid master password")
        || lower.contains("master_key")
    {
        return format!(
            "Invalid master password for Bitwarden{acct}. Verify you are using the password for this account (or check `bw status` in terminal)."
        );
    }
    if lower.contains("key type mismatch") {
        return format!(
            "Bitwarden local vault cache is corrupted{acct}. Run `bw logout` then `bw login`."
        );
    }

    let trimmed = clean
        .replace("? Master password: [input is hidden]", "")
        .replace("? Master password: [hidden]", "")
        .trim()
        .to_string();
    if trimmed.is_empty() {
        format!("Bitwarden unlock failed{acct}")
    } else {
        format!("Bitwarden unlock failed{acct}: {trimmed}")
    }
}

async fn probe_bitwarden_account_hint(
    profile_name: Option<&str>,
    effective: &SecretSettings,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = profile_name.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(name.to_string());
    }

    let bw_cmd = get_bw_cmd();
    let mut cmd = tokio::process::Command::new(bw_cmd);
    cmd.env("PATH", rustconn_core::cli_download::get_extended_path());
    if let Some(ref dir) = effective.bitwarden_data_dir {
        cmd.env("BITWARDENCLI_APPDATA_DIR", dir);
    }
    cmd.arg("status");
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());

    if let Ok(Ok(output)) =
        tokio::time::timeout(std::time::Duration::from_secs(5), cmd.output()).await
        && output.status.success()
        && let Ok(val) = serde_json::from_slice::<serde_json::Value>(&output.stdout)
    {
        let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("");
        let email = val
            .get("userEmail")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        let server = val
            .get("serverUrl")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or(effective.bitwarden_server_url.as_deref());

        if status == "unauthenticated" {
            parts.push("not logged in".to_string());
        } else {
            if let Some(e) = email {
                parts.push(e.to_string());
            }
            if let Some(s) = server {
                let host_only = s
                    .strip_prefix("https://")
                    .or_else(|| s.strip_prefix("http://"))
                    .unwrap_or(s)
                    .trim_end_matches('/');
                parts.push(host_only.to_string());
            }
        }
    } else if let Some(ref server) = effective.bitwarden_server_url {
        let host_only = server
            .strip_prefix("https://")
            .or_else(|| server.strip_prefix("http://"))
            .unwrap_or(server)
            .trim_end_matches('/');
        parts.push(host_only.to_string());
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

fn backend_needs_unlock(effective: &SecretSettings) -> bool {
    match effective.preferred_backend {
        SecretBackendType::Bitwarden => {
            !has_session_key_in(effective.bitwarden_data_dir.as_deref())
                && effective.bitwarden_password.is_none()
                && !effective.bitwarden_save_to_keyring
        }
        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
            effective.kdbx_password.is_none()
                && !effective.kdbx_use_key_file
                && !effective.kdbx_save_to_keyring
        }
        SecretBackendType::OnePassword => {
            effective.onepassword_service_account_token.is_none()
                && !effective.onepassword_save_to_keyring
        }
        SecretBackendType::Passbolt => {
            effective.passbolt_passphrase.is_none() && !effective.passbolt_save_to_keyring
        }
        SecretBackendType::PortableEncryptedFile => {
            effective.portable_passphrase.is_none() && !effective.portable_save_to_keyring
        }
        _ => false,
    }
}

/// Human-readable name of the platform's native credential store used for
/// optional "Remember in …" vault unlock persistence.
#[must_use]
pub(crate) const fn system_keyring_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS Keychain"
    } else if cfg!(target_os = "windows") {
        "Windows Encrypted Storage"
    } else {
        "System Keyring"
    }
}

/// Persists a vault unlock secret into the platform credential store (macOS Keychain /
/// Linux Secret Service on Unix, authenticated encrypted settings on Windows) and enables
/// the corresponding `*_save_to_keyring` flag on `target`.
#[cfg(unix)]
async fn persist_unlock_secret_for_settings(
    target: &mut SecretSettings,
    secret: &SecretString,
) -> Result<(), String> {
    let scope = target.keyring_scope.as_deref();
    match target.preferred_backend {
        SecretBackendType::Bitwarden => {
            store_master_password_in_keyring_in(scope, secret)
                .await
                .map_err(|e| format!("Failed to save master password to keyring: {e}"))?;
            target.bitwarden_save_to_keyring = true;
        }
        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
            store_kdbx_password_in_keyring_scoped(scope, secret)
                .await
                .map_err(|e| format!("Failed to save KDBX password to keyring: {e}"))?;
            target.kdbx_save_to_keyring = true;
        }
        SecretBackendType::OnePassword => {
            store_token_in_keyring_scoped(scope, secret)
                .await
                .map_err(|e| format!("Failed to save 1Password token to keyring: {e}"))?;
            target.onepassword_save_to_keyring = true;
        }
        SecretBackendType::Passbolt => {
            store_passphrase_in_keyring_scoped(scope, secret)
                .await
                .map_err(|e| format!("Failed to save Passbolt passphrase to keyring: {e}"))?;
            target.passbolt_save_to_keyring = true;
        }
        SecretBackendType::PortableEncryptedFile => {
            store_portable_passphrase_in_keyring_scoped(scope, secret)
                .await
                .map_err(|e| format!("Failed to save passphrase to keyring: {e}"))?;
            target.portable_save_to_keyring = true;
        }
        _ => {}
    }
    Ok(())
}

#[cfg(not(unix))]
#[expect(
    clippy::unused_async,
    reason = "matches the Unix async signature for cross-platform unlock persistence"
)]
async fn persist_unlock_secret_for_settings(
    target: &mut SecretSettings,
    secret: &SecretString,
) -> Result<(), String> {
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
    Ok(())
}

fn non_empty_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Returns the native OS system keyring backend (`macOS Keychain` on macOS,
/// `EncryptedFile` on Windows, `libsecret` on Linux/BSD).
#[must_use]
pub(crate) const fn native_system_keyring_backend() -> SecretBackendType {
    if cfg!(target_os = "macos") {
        SecretBackendType::MacOsKeychain
    } else if cfg!(target_os = "windows") {
        SecretBackendType::EncryptedFile
    } else {
        SecretBackendType::LibSecret
    }
}

/// Ensures a named profile exists for `backend` and returns its UUID, so a connection can
/// explicitly override an ancestor group's or global secret backend.
pub(crate) fn ensure_backend_profile(
    cm: &ConfigManager,
    backend: SecretBackendType,
) -> Result<Uuid, String> {
    let mut settings = cm
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());
    if let Some(existing) = settings
        .secrets
        .backend_profiles
        .iter()
        .find(|p| p.settings.preferred_backend == backend)
    {
        return Ok(existing.id);
    }
    let mut profile =
        SecretBackendProfile::new(backend.display_name().to_string(), backend, cm.config_dir());
    match backend {
        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
            profile.settings.kdbx_enabled = settings.secrets.kdbx_enabled;
            profile
                .settings
                .kdbx_path
                .clone_from(&settings.secrets.kdbx_path);
            profile
                .settings
                .kdbx_key_file
                .clone_from(&settings.secrets.kdbx_key_file);
            profile.settings.kdbx_use_key_file = settings.secrets.kdbx_use_key_file;
        }
        SecretBackendType::Bitwarden => {
            profile
                .settings
                .bitwarden_server_url
                .clone_from(&settings.secrets.bitwarden_server_url);
            profile
                .settings
                .bitwarden_data_dir
                .clone_from(&settings.secrets.bitwarden_data_dir);
        }
        SecretBackendType::Pass => {
            profile
                .settings
                .pass_store_dir
                .clone_from(&settings.secrets.pass_store_dir);
        }
        _ => {}
    }
    let id = profile.id;
    settings.secrets.backend_profiles.push(profile);
    cm.save_settings(&settings)
        .map_err(|e| format!("Failed to save secret backend profile: {e}"))?;
    Ok(id)
}

/// Maps `SecretBackendType` to a stable snake_case identifier for the frontend.
#[must_use]
pub(crate) const fn backend_type_to_id(backend: SecretBackendType) -> &'static str {
    match backend {
        SecretBackendType::MacOsKeychain => "macos_keychain",
        SecretBackendType::LibSecret => "libsecret",
        SecretBackendType::EncryptedFile => "encrypted_file",
        SecretBackendType::PortableEncryptedFile => "portable_encrypted_file",
        SecretBackendType::KdbxFile => "kdbx_file",
        SecretBackendType::KeePassXc => "keepassxc",
        SecretBackendType::Bitwarden => "bitwarden",
        SecretBackendType::OnePassword => "onepassword",
        SecretBackendType::Pass => "pass",
        SecretBackendType::Passbolt => "passbolt",
        SecretBackendType::ProtonPass => "proton_pass",
    }
}

/// Parses a frontend backend identifier into `SecretBackendType`.
#[must_use]
pub(crate) fn parse_backend_type(raw: &str) -> SecretBackendType {
    match raw.trim().to_ascii_lowercase().as_str() {
        "macos_keychain" => SecretBackendType::MacOsKeychain,
        "libsecret" => SecretBackendType::LibSecret,
        "encrypted_file" => SecretBackendType::EncryptedFile,
        "portable_encrypted_file" => SecretBackendType::PortableEncryptedFile,
        "kdbx_file" => SecretBackendType::KdbxFile,
        "keepassxc" => SecretBackendType::KeePassXc,
        "bitwarden" => SecretBackendType::Bitwarden,
        "onepassword" => SecretBackendType::OnePassword,
        "pass" => SecretBackendType::Pass,
        "passbolt" => SecretBackendType::Passbolt,
        "proton_pass" => SecretBackendType::ProtonPass,
        _ => {
            if cfg!(target_os = "macos") {
                SecretBackendType::MacOsKeychain
            } else {
                SecretBackendType::LibSecret
            }
        }
    }
}

/// Formats `PasswordSource` into a short identifier for frontend DTOs.
#[must_use]
pub(crate) const fn password_source_to_str(source: &PasswordSource) -> &'static str {
    match source {
        PasswordSource::None => "none",
        PasswordSource::Vault => "vault",
        PasswordSource::Prompt => "prompt",
        PasswordSource::Inherit => "inherit",
        PasswordSource::Variable(_) => "variable",
        PasswordSource::Script(_) => "script",
    }
}

/// Parses a frontend `password_source` string into `PasswordSource` (preserving existing
/// `Variable`/`Script` variants if unchanged).
#[must_use]
pub(crate) fn parse_password_source(raw: &str, existing: &PasswordSource) -> PasswordSource {
    match raw.trim().to_ascii_lowercase().as_str() {
        "vault" => PasswordSource::Vault,
        "prompt" => PasswordSource::Prompt,
        "inherit" => PasswordSource::Inherit,
        "variable" => match existing {
            PasswordSource::Variable(_) => existing.clone(),
            _ => PasswordSource::None,
        },
        "script" => match existing {
            PasswordSource::Script(_) => existing.clone(),
            _ => PasswordSource::None,
        },
        _ => PasswordSource::None,
    }
}

impl VaultState {
    /// Creates an empty runtime secret store.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            runtime: Mutex::new(RuntimeSecrets::default()),
        }
    }

    /// Clones `SecretSettings`, decrypts persisted machine-key fields, and overlays
    /// any runtime-unlocked master secrets from this session for the given profile.
    fn hydrate_settings(&self, raw: &SecretSettings, profile_id: Option<Uuid>) -> SecretSettings {
        let mut settings = raw.clone();
        settings.decrypt_password();
        settings.decrypt_bitwarden_password();
        settings.decrypt_bitwarden_api_credentials();
        settings.decrypt_onepassword_token();
        settings.decrypt_passbolt_passphrase();
        settings.decrypt_portable_passphrase();
        settings.decrypt_profile_secrets();

        if settings.preferred_backend == SecretBackendType::PortableEncryptedFile
            && settings.portable_file_path.is_none()
        {
            settings.portable_file_path = Some(resolve_portable_file_path(&settings, profile_id));
        }

        if let Ok(rt) = self.runtime.lock() {
            if let Some(pw) = rt.kdbx_passwords.get(&profile_id) {
                settings.kdbx_password = Some(pw.clone());
            }
            if let Some(tok) = rt.onepassword_tokens.get(&profile_id) {
                settings.onepassword_service_account_token = Some(tok.clone());
            }
            if let Some(pp) = rt.passbolt_passphrases.get(&profile_id) {
                settings.passbolt_passphrase = Some(pp.clone());
            }
            if let Some(port) = rt.portable_passphrases.get(&profile_id) {
                settings.portable_passphrase = Some(port.clone());
            }
        }
        settings
    }

    /// Builds a `CredentialResolver` scoped to a specific connection and its group hierarchy.
    fn resolver_for_connection(
        &self,
        connection: &Connection,
        groups: &[ConnectionGroup],
        app_settings: &AppSettings,
    ) -> (CredentialResolver, SecretSettings, Option<Uuid>) {
        let profile_id = resolve_secret_backend(connection, groups);
        let base_secrets = app_settings.secrets.for_profile(profile_id);
        let mut effective = self.hydrate_settings(base_secrets, profile_id);
        if let Some(override_kdbx) = resolve_kdbx_path_override(connection, groups) {
            effective.kdbx_path = Some(override_kdbx);
            effective.kdbx_enabled = true;
        }
        let manager = Arc::new(SecretManager::build_from_settings(&effective));
        let resolver = CredentialResolver::new(manager, effective.clone());
        (resolver, effective, profile_id)
    }

    /// Loads any saved unlock secret from the OS keyring into `effective` (and caches it
    /// in runtime memory for the session) for non-Bitwarden backends.
    #[cfg(unix)]
    async fn hydrate_from_keyring(&self, effective: &mut SecretSettings, profile_id: Option<Uuid>) {
        let scope = effective.keyring_scope.as_deref();
        match effective.preferred_backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc
                if effective.kdbx_password.is_none() && effective.kdbx_save_to_keyring =>
            {
                if let Ok(Some(pw)) = get_kdbx_password_from_keyring_scoped(scope).await {
                    if let Ok(mut rt) = self.runtime.lock() {
                        rt.kdbx_passwords.insert(profile_id, pw.clone());
                    }
                    effective.kdbx_password = Some(pw);
                }
            }
            SecretBackendType::OnePassword
                if effective.onepassword_service_account_token.is_none()
                    && effective.onepassword_save_to_keyring =>
            {
                if let Ok(Some(tok)) = get_token_from_keyring_scoped(scope).await {
                    if let Ok(mut rt) = self.runtime.lock() {
                        rt.onepassword_tokens.insert(profile_id, tok.clone());
                    }
                    effective.onepassword_service_account_token = Some(tok);
                }
            }
            SecretBackendType::Passbolt
                if effective.passbolt_passphrase.is_none()
                    && effective.passbolt_save_to_keyring =>
            {
                if let Ok(Some(pp)) = get_passphrase_from_keyring_scoped(scope).await {
                    if let Ok(mut rt) = self.runtime.lock() {
                        rt.passbolt_passphrases.insert(profile_id, pp.clone());
                    }
                    effective.passbolt_passphrase = Some(pp);
                }
            }
            SecretBackendType::PortableEncryptedFile
                if effective.portable_passphrase.is_none()
                    && effective.portable_save_to_keyring =>
            {
                if let Ok(Some(port)) = get_portable_passphrase_from_keyring_scoped(scope).await {
                    if let Ok(mut rt) = self.runtime.lock() {
                        rt.portable_passphrases.insert(profile_id, port.clone());
                    }
                    effective.portable_passphrase = Some(port);
                }
            }
            _ => {}
        }
    }

    #[cfg(not(unix))]
    #[expect(
        clippy::unused_async,
        reason = "matches the Unix async signature for cross-platform keyring hydration"
    )]
    async fn hydrate_from_keyring(
        &self,
        _effective: &mut SecretSettings,
        _profile_id: Option<Uuid>,
    ) {
    }

    /// Resolves stored credentials for a connection using `rustconn-core`'s hierarchy chain.
    pub(crate) async fn resolve_for_connection(
        &self,
        connection: &Connection,
        groups: &[ConnectionGroup],
        app_settings: &AppSettings,
    ) -> Result<Option<Credentials>, String> {
        let (_, mut effective, profile_id) =
            self.resolver_for_connection(connection, groups, app_settings);
        self.hydrate_from_keyring(&mut effective, profile_id).await;
        let manager = Arc::new(SecretManager::build_from_settings(&effective));
        let resolver = CredentialResolver::new(manager, effective.clone());

        // If Bitwarden is selected and has no active session key yet, attempt rustconn-core's
        // full auto-unlock chain (already unlocked, API key login, OS keyring password, or
        // encrypted config password).
        if effective.preferred_backend == SecretBackendType::Bitwarden
            && !has_session_key_in(effective.bitwarden_data_dir.as_deref())
        {
            let _ = auto_unlock(&effective).await;
        }

        resolver
            .resolve_with_hierarchy(connection, groups)
            .await
            .map_err(|e| format!("Vault lookup failed: {e}"))
    }

    /// Stores a password into the connection's configured vault backend and updates
    /// `password_source` to `Vault` if it was `None` or `Prompt`.
    pub(crate) async fn store_for_connection(
        &self,
        connection_id: &str,
        username: Option<String>,
        password: SecretString,
        domain: Option<String>,
    ) -> Result<String, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.store_for_connection_with_cm(&cm, connection_id, username, password, domain)
            .await
    }

    pub(crate) async fn store_for_connection_with_cm(
        &self,
        cm: &ConfigManager,
        connection_id: &str,
        username: Option<String>,
        password: SecretString,
        domain: Option<String>,
    ) -> Result<String, String> {
        if password.expose_secret().is_empty() {
            return Err("Password cannot be empty".to_string());
        }

        let target_id =
            Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let mut connections = cm
            .load_connections()
            .map_err(|e| format!("Failed to load connections: {e}"))?;
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?;

        let conn_idx = connections
            .iter()
            .position(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

        let connection = connections[conn_idx].clone();
        let (resolver, effective, _profile_id) =
            self.resolver_for_connection(&connection, &groups, &settings);

        let creds = Credentials {
            username: non_empty_opt(username).or_else(|| connection.username.clone()),
            password: Some(password),
            domain: non_empty_opt(domain).or_else(|| connection.domain.clone()),
        };

        resolver
            .store_unified(&connection, &creds)
            .await
            .map_err(|e| format!("Failed to store credential in vault: {e}"))?;

        if matches!(
            connections[conn_idx].password_source,
            PasswordSource::None | PasswordSource::Prompt
        ) {
            connections[conn_idx].password_source = PasswordSource::Vault;
            let _ = cm.save_connections(&connections);
        }

        Ok(effective.preferred_backend.display_name().to_string())
    }

    /// Deletes stored credentials for a connection from the active vault backend.
    pub(crate) async fn delete_for_connection(&self, connection_id: &str) -> Result<(), String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.delete_for_connection_with_cm(&cm, connection_id).await
    }

    pub(crate) async fn delete_for_connection_with_cm(
        &self,
        cm: &ConfigManager,
        connection_id: &str,
    ) -> Result<(), String> {
        let target_id =
            Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let mut connections = cm
            .load_connections()
            .map_err(|e| format!("Failed to load connections: {e}"))?;
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?;

        let conn_idx = connections
            .iter()
            .position(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

        let connection = connections[conn_idx].clone();
        let profile_id = resolve_secret_backend(&connection, &groups);
        let effective = self.hydrate_settings(settings.secrets.for_profile(profile_id), profile_id);
        let manager = SecretManager::build_from_settings(&effective);

        let keys = [
            CredentialResolver::generate_lookup_key(&connection),
            CredentialResolver::generate_keyring_key(&connection),
            CredentialResolver::generate_keyring_key_with_hierarchy(&connection, &groups),
        ];
        for key in keys {
            let _ = manager.delete(&key).await;
        }

        if matches!(connections[conn_idx].password_source, PasswordSource::Vault) {
            connections[conn_idx].password_source = PasswordSource::None;
            let _ = cm.save_connections(&connections);
        }

        Ok(())
    }

    /// Checks whether a connection resolves a stored password in the vault without ever
    /// exposing the password string to the frontend.
    pub(crate) async fn check_connection_secret(
        &self,
        connection_id: &str,
    ) -> Result<ConnectionSecretInfoDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.check_connection_secret_with_cm(&cm, connection_id)
            .await
    }

    pub(crate) async fn check_connection_secret_with_cm(
        &self,
        cm: &ConfigManager,
        connection_id: &str,
    ) -> Result<ConnectionSecretInfoDto, String> {
        let target_id =
            Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let connections = cm
            .load_connections()
            .map_err(|e| format!("Failed to load connections: {e}"))?;
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm
            .load_settings()
            .unwrap_or_else(|_| AppSettings::default());

        let connection = connections
            .into_iter()
            .find(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

        let profile_id = resolve_secret_backend(&connection, &groups);
        let profile_name = profile_id.and_then(|id| {
            settings
                .secrets
                .backend_profiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.as_str())
        });
        let effective = self.hydrate_settings(settings.secrets.for_profile(profile_id), profile_id);
        let backend_id = backend_type_to_id(effective.preferred_backend).to_string();
        let backend_label = profile_name.map_or_else(
            || effective.preferred_backend.display_name().to_string(),
            |name| format!("{} · {name}", effective.preferred_backend.display_name()),
        );
        let password_source = password_source_to_str(&connection.password_source).to_string();
        let needs_unlock = backend_needs_unlock(&effective);

        if needs_unlock {
            let account_hint = if effective.preferred_backend == SecretBackendType::Bitwarden {
                probe_bitwarden_account_hint(profile_name, &effective).await
            } else {
                None
            };
            return Ok(ConnectionSecretInfoDto {
                has_password: false,
                username: None,
                domain: None,
                password_source,
                backend_id,
                backend_label,
                profile_id: profile_id.map(|id| id.to_string()),
                needs_unlock: true,
                account_hint,
                keyring_label: system_keyring_label().to_string(),
            });
        }

        let resolved = self
            .resolve_for_connection(&connection, &groups, &settings)
            .await
            .ok()
            .flatten();

        let still_locked = effective.preferred_backend == SecretBackendType::Bitwarden
            && !has_session_key_in(effective.bitwarden_data_dir.as_deref())
            && resolved.is_none();
        let account_hint = if still_locked {
            probe_bitwarden_account_hint(profile_name, &effective).await
        } else {
            None
        };

        Ok(ConnectionSecretInfoDto {
            has_password: resolved.as_ref().is_some_and(Credentials::has_password),
            username: resolved.as_ref().and_then(|c| c.username.clone()),
            domain: resolved.as_ref().and_then(|c| c.domain.clone()),
            password_source,
            backend_id,
            backend_label,
            profile_id: profile_id.map(|id| id.to_string()),
            needs_unlock: still_locked,
            account_hint,
            keyring_label: system_keyring_label().to_string(),
        })
    }

    /// Explicitly reveals a connection's stored vault password on user demand,
    /// unlocking the connection's effective backend (e.g. Bitwarden profile) first if needed.
    pub(crate) async fn reveal_connection_secret(
        &self,
        connection_id: &str,
        unlock_secret: Option<SecretString>,
    ) -> Result<RevealedSecretDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.reveal_connection_secret_with_cm(&cm, connection_id, unlock_secret)
            .await
    }

    async fn verify_non_bitwarden_secret(
        effective: &SecretSettings,
        secret: &SecretString,
    ) -> Result<(), String> {
        let mut probe_settings = effective.clone();
        match effective.preferred_backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                let Some(ref path) = effective.kdbx_path else {
                    return Ok(());
                };
                if !path.is_file() {
                    return Ok(());
                }
                probe_settings.kdbx_password = Some(secret.clone());
                probe_settings.kdbx_enabled = true;
                let manager = SecretManager::build_from_settings(&probe_settings);
                manager
                    .retrieve("__nook_unlock_probe__")
                    .await
                    .map(|_| ())
                    .map_err(|e| {
                        format!("Wrong passphrase or failed to open KeePass database: {e}")
                    })
            }
            SecretBackendType::PortableEncryptedFile => {
                let store_path = resolve_portable_file_path(effective, None);
                if !store_path.is_file() {
                    return Ok(());
                }
                let backend =
                    rustconn_core::secret::PortableEncryptedFileBackend::with_path(store_path);
                backend.set_passphrase(secret.clone());
                backend
                    .verify_passphrase()
                    .await
                    .map_err(|e| format!("Wrong passphrase: {e}"))
            }
            SecretBackendType::OnePassword => {
                probe_settings.onepassword_service_account_token = Some(secret.clone());
                let manager = SecretManager::build_from_settings(&probe_settings);
                manager
                    .retrieve("__nook_unlock_probe__")
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("1Password authentication failed: {e}"))
            }
            SecretBackendType::Passbolt => {
                probe_settings.passbolt_passphrase = Some(secret.clone());
                let manager = SecretManager::build_from_settings(&probe_settings);
                manager
                    .retrieve("__nook_unlock_probe__")
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("Passbolt unlock failed: {e}"))
            }
            _ => Ok(()),
        }
    }

    async fn unlock_effective_backend(
        &self,
        profile_id: Option<Uuid>,
        profile_name: Option<&str>,
        effective: &SecretSettings,
        secret: SecretString,
    ) -> Result<(), String> {
        match effective.preferred_backend {
            SecretBackendType::Bitwarden => {
                let dir = effective.bitwarden_data_dir.as_deref();
                match unlock_vault_in(dir, &secret).await {
                    Ok(session_key) => set_session_key_in(dir, session_key),
                    Err(e) => {
                        let hint = probe_bitwarden_account_hint(profile_name, effective).await;
                        return Err(format_bitwarden_unlock_error(
                            &e.to_string(),
                            hint.as_deref(),
                        ));
                    }
                }
            }
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                Self::verify_non_bitwarden_secret(effective, &secret).await?;
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.kdbx_passwords.insert(profile_id, secret);
                }
            }
            SecretBackendType::OnePassword => {
                Self::verify_non_bitwarden_secret(effective, &secret).await?;
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.onepassword_tokens.insert(profile_id, secret);
                }
            }
            SecretBackendType::Passbolt => {
                Self::verify_non_bitwarden_secret(effective, &secret).await?;
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.passbolt_passphrases.insert(profile_id, secret);
                }
            }
            SecretBackendType::PortableEncryptedFile => {
                Self::verify_non_bitwarden_secret(effective, &secret).await?;
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.portable_passphrases.insert(profile_id, secret);
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) async fn reveal_connection_secret_with_cm(
        &self,
        cm: &ConfigManager,
        connection_id: &str,
        unlock_secret: Option<SecretString>,
    ) -> Result<RevealedSecretDto, String> {
        let target_id =
            Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let connections = cm
            .load_connections()
            .map_err(|e| format!("Failed to load connections: {e}"))?;
        let groups = cm.load_groups().unwrap_or_default();
        let settings = cm
            .load_settings()
            .unwrap_or_else(|_| AppSettings::default());

        let connection = connections
            .into_iter()
            .find(|c| c.id == target_id)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?;

        let profile_id = resolve_secret_backend(&connection, &groups);
        let profile_name = profile_id.and_then(|id| {
            settings
                .secrets
                .backend_profiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.as_str())
        });
        let effective = self.hydrate_settings(settings.secrets.for_profile(profile_id), profile_id);
        let backend_id = backend_type_to_id(effective.preferred_backend).to_string();
        let backend_label = profile_name.map_or_else(
            || effective.preferred_backend.display_name().to_string(),
            |name| format!("{} · {name}", effective.preferred_backend.display_name()),
        );

        if let Some(secret) = unlock_secret.filter(|s| !s.expose_secret().is_empty()) {
            self.unlock_effective_backend(profile_id, profile_name, &effective, secret)
                .await?;
        } else if effective.preferred_backend == SecretBackendType::Bitwarden {
            // Try rustconn-core's full auto_unlock chain first (session key, OS keyring, saved pw, API key).
            if !has_session_key_in(effective.bitwarden_data_dir.as_deref())
                && auto_unlock(&effective).await.is_err()
            {
                let hint = probe_bitwarden_account_hint(profile_name, &effective).await;
                return Ok(RevealedSecretDto {
                    needs_unlock: true,
                    found: false,
                    password: None,
                    backend_id,
                    backend_label,
                    account_hint: hint,
                });
            }
        } else if backend_needs_unlock(&effective) {
            return Ok(RevealedSecretDto {
                needs_unlock: true,
                found: false,
                password: None,
                backend_id,
                backend_label,
                account_hint: None,
            });
        }

        let resolved = self
            .resolve_for_connection(&connection, &groups, &settings)
            .await?;

        let password = resolved
            .as_ref()
            .and_then(|c| c.expose_password())
            .filter(|pw| !pw.is_empty())
            .map(|pw| Zeroizing::new(pw.to_string()));

        Ok(RevealedSecretDto {
            needs_unlock: false,
            found: password.is_some(),
            password,
            backend_id,
            backend_label,
            account_hint: None,
        })
    }

    /// Returns the current vault backend configuration, unlock states, and detected system managers.
    pub(crate) async fn get_status(&self) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        Ok(self.get_status_with_cm(&cm).await)
    }

    pub(crate) async fn get_status_with_cm(&self, cm: &ConfigManager) -> VaultStatusDto {
        let (effective, backend_profiles) = {
            let settings = cm
                .load_settings()
                .unwrap_or_else(|_| AppSettings::default());
            let effective = self.hydrate_settings(&settings.secrets, None);
            let backend_profiles = settings
                .secrets
                .backend_profiles
                .iter()
                .map(|p| {
                    let eff = self.hydrate_settings(&p.settings, Some(p.id));
                    let unlocked = match eff.preferred_backend {
                        SecretBackendType::Bitwarden => {
                            has_session_key_in(eff.bitwarden_data_dir.as_deref())
                        }
                        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                            eff.kdbx_password.is_some() || eff.kdbx_use_key_file
                        }
                        SecretBackendType::OnePassword => {
                            eff.onepassword_service_account_token.is_some()
                        }
                        SecretBackendType::Passbolt => eff.passbolt_passphrase.is_some(),
                        SecretBackendType::PortableEncryptedFile => {
                            eff.portable_passphrase.is_some()
                        }
                        _ => true,
                    };
                    SecretBackendProfileDto {
                        id: p.id.to_string(),
                        name: p.name.clone(),
                        backend_type: backend_type_to_id(p.settings.preferred_backend).to_string(),
                        backend_label: p.settings.preferred_backend.display_name().to_string(),
                        kdbx_path: p
                            .settings
                            .kdbx_path
                            .as_ref()
                            .map(|x| x.display().to_string()),
                        bitwarden_server_url: p.settings.bitwarden_server_url.clone(),
                        pass_store_dir: p
                            .settings
                            .pass_store_dir
                            .as_ref()
                            .map(|x| x.display().to_string()),
                        portable_file_path: p
                            .settings
                            .portable_file_path
                            .as_ref()
                            .map(|x| x.display().to_string()),
                        unlocked,
                    }
                })
                .collect();
            (effective, backend_profiles)
        };

        let available_backends = {
            let manager = SecretManager::build_from_settings(&effective);
            Box::pin(manager.available_backends())
                .await
                .into_iter()
                .map(str::to_string)
                .collect()
        };

        let detected_managers = Box::pin(detect_password_managers())
            .await
            .into_iter()
            .map(|m| DetectedManagerDto {
                id: m.id.to_string(),
                name: m.name.to_string(),
                version: m.version,
                installed: m.installed,
                running: m.running,
                status_message: m.status_message,
            })
            .collect();

        let (kdbx_unlocked, onepassword_unlocked, passbolt_unlocked, portable_unlocked) = (
            effective.kdbx_password.is_some() || effective.kdbx_use_key_file,
            effective.onepassword_service_account_token.is_some(),
            effective.passbolt_passphrase.is_some(),
            effective.portable_passphrase.is_some(),
        );

        let bitwarden_unlocked = has_session_key_in(effective.bitwarden_data_dir.as_deref());

        VaultStatusDto {
            preferred_backend: backend_type_to_id(effective.preferred_backend).to_string(),
            preferred_backend_label: effective.preferred_backend.display_name().to_string(),
            enable_fallback: effective.enable_fallback,
            kdbx_enabled: effective.kdbx_enabled,
            kdbx_path: effective.kdbx_path.map(|p| p.display().to_string()),
            kdbx_unlocked,
            bitwarden_unlocked,
            bitwarden_server_url: effective.bitwarden_server_url,
            onepassword_unlocked,
            passbolt_unlocked,
            portable_unlocked,
            pass_store_dir: effective.pass_store_dir.map(|p| p.display().to_string()),
            available_backends,
            detected_managers,
            backend_profiles,
        }
    }

    /// Saves updated secret backend settings into `config.toml`.
    pub(crate) async fn save_settings(
        &self,
        input: SaveVaultSettingsInput,
    ) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.save_settings_with_cm(&cm, input).await
    }

    pub(crate) async fn save_settings_with_cm(
        &self,
        cm: &ConfigManager,
        input: SaveVaultSettingsInput,
    ) -> Result<VaultStatusDto, String> {
        {
            let mut settings = cm
                .load_settings()
                .map_err(|e| format!("Settings could not be read: {e}"))?;

            let backend = parse_backend_type(&input.preferred_backend);
            settings.secrets.preferred_backend = backend;
            settings.secrets.enable_fallback = input.enable_fallback;
            settings.secrets.kdbx_enabled = input.kdbx_enabled
                || matches!(
                    backend,
                    SecretBackendType::KdbxFile | SecretBackendType::KeePassXc
                );
            settings.secrets.kdbx_path = non_empty_opt(input.kdbx_path).map(PathBuf::from);
            settings.secrets.bitwarden_server_url = non_empty_opt(input.bitwarden_server_url);
            settings.secrets.pass_store_dir =
                non_empty_opt(input.pass_store_dir).map(PathBuf::from);

            cm.save_settings(&settings)
                .map_err(|e| format!("Failed to save vault settings: {e}"))?;
        }

        Ok(self.get_status_with_cm(cm).await)
    }

    /// Unlocks a vault backend for the current session (Bitwarden CLI, KeePass `.kdbx`,
    /// 1Password token, Passbolt passphrase, or Portable Encrypted File).
    pub(crate) async fn unlock_backend(
        &self,
        backend: &str,
        secret: SecretString,
        remember: bool,
    ) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.unlock_backend_with_cm(&cm, backend, secret, remember)
            .await
    }

    pub(crate) async fn unlock_backend_with_cm(
        &self,
        cm: &ConfigManager,
        backend: &str,
        secret: SecretString,
        remember: bool,
    ) -> Result<VaultStatusDto, String> {
        if secret.expose_secret().is_empty() {
            return Err("Unlock secret cannot be empty".to_string());
        }

        let mut app_settings = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?;

        let parsed_backend = match backend.trim().to_ascii_lowercase().as_str() {
            "bitwarden" => SecretBackendType::Bitwarden,
            "kdbx_file" | "keepassxc" => SecretBackendType::KdbxFile,
            "onepassword" => SecretBackendType::OnePassword,
            "passbolt" => SecretBackendType::Passbolt,
            "portable_encrypted_file" => SecretBackendType::PortableEncryptedFile,
            other => {
                return Err(format!(
                    "Backend '{other}' does not require manual unlocking"
                ));
            }
        };

        let mut effective = self.hydrate_settings(&app_settings.secrets, None);
        effective.preferred_backend = parsed_backend;
        Box::pin(self.unlock_effective_backend(None, None, &effective, secret.clone())).await?;

        if remember {
            app_settings.secrets.preferred_backend = parse_backend_type(backend);
            persist_unlock_secret_for_settings(&mut app_settings.secrets, &secret).await?;
            cm.save_settings(&app_settings)
                .map_err(|e| format!("Failed to save vault settings: {e}"))?;
        }

        Ok(self.get_status_with_cm(cm).await)
    }

    /// Locks a vault backend and clears its in-memory runtime credentials.
    pub(crate) async fn lock_backend(&self, backend: &str) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        Ok(self.lock_backend_with_cm(&cm, backend).await)
    }

    pub(crate) async fn lock_backend_with_cm(
        &self,
        cm: &ConfigManager,
        backend: &str,
    ) -> VaultStatusDto {
        let bitwarden_data_dir = cm
            .load_settings()
            .unwrap_or_else(|_| AppSettings::default())
            .secrets
            .bitwarden_data_dir;

        match backend.trim().to_ascii_lowercase().as_str() {
            "bitwarden" => {
                let dir = bitwarden_data_dir.as_deref();
                clear_session_key_in(dir);
                let _ = Box::pin(lock_vault_in(dir)).await;
            }
            "kdbx_file" | "keepassxc" => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.kdbx_passwords.remove(&None);
                }
            }
            "onepassword" => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.onepassword_tokens.remove(&None);
                }
            }
            "passbolt" => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.passbolt_passphrases.remove(&None);
                }
            }
            "portable_encrypted_file" => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.portable_passphrases.remove(&None);
                }
            }
            _ => {}
        }

        self.get_status_with_cm(cm).await
    }

    /// Creates or updates a named secret backend profile (e.g. a second Bitwarden/Vaultwarden server or KDBX).
    pub(crate) async fn save_profile(
        &self,
        input: SaveVaultProfileInput,
    ) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.save_profile_with_cm(&cm, input).await
    }

    pub(crate) async fn save_profile_with_cm(
        &self,
        cm: &ConfigManager,
        input: SaveVaultProfileInput,
    ) -> Result<VaultStatusDto, String> {
        let clean_name = input.name.trim().to_string();
        if clean_name.is_empty() {
            return Err("Profile name cannot be empty".to_string());
        }
        let backend = parse_backend_type(&input.backend_type);

        {
            let mut settings = cm
                .load_settings()
                .map_err(|e| format!("Settings could not be read: {e}"))?;

            if let Some(raw_id) = input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let target_id =
                    Uuid::parse_str(raw_id).map_err(|e| format!("Invalid profile ID: {e}"))?;
                let profile = settings
                    .secrets
                    .backend_profiles
                    .iter_mut()
                    .find(|p| p.id == target_id)
                    .ok_or_else(|| format!("Backend profile not found: {raw_id}"))?;
                profile.name = clean_name;
                profile.settings.preferred_backend = backend;
                profile.settings.kdbx_enabled = matches!(
                    backend,
                    SecretBackendType::KdbxFile | SecretBackendType::KeePassXc
                );
                profile.settings.kdbx_path = non_empty_opt(input.kdbx_path).map(PathBuf::from);
                profile.settings.bitwarden_server_url = non_empty_opt(input.bitwarden_server_url);
                profile.settings.pass_store_dir =
                    non_empty_opt(input.pass_store_dir).map(PathBuf::from);
                profile.settings.portable_file_path = non_empty_opt(input.portable_file_path)
                    .map(PathBuf::from)
                    .or_else(|| {
                        (backend == SecretBackendType::PortableEncryptedFile)
                            .then(|| default_portable_file_path(cm.config_dir(), Some(target_id)))
                    });
            } else {
                let mut profile = SecretBackendProfile::new(clean_name, backend, cm.config_dir());
                profile.settings.kdbx_enabled = matches!(
                    backend,
                    SecretBackendType::KdbxFile | SecretBackendType::KeePassXc
                );
                profile.settings.kdbx_path = non_empty_opt(input.kdbx_path).map(PathBuf::from);
                profile.settings.bitwarden_server_url = non_empty_opt(input.bitwarden_server_url);
                profile.settings.pass_store_dir =
                    non_empty_opt(input.pass_store_dir).map(PathBuf::from);
                profile.settings.portable_file_path = non_empty_opt(input.portable_file_path)
                    .map(PathBuf::from)
                    .or_else(|| {
                        (backend == SecretBackendType::PortableEncryptedFile)
                            .then(|| default_portable_file_path(cm.config_dir(), Some(profile.id)))
                    });
                settings.secrets.backend_profiles.push(profile);
            }

            cm.save_settings(&settings)
                .map_err(|e| format!("Failed to save backend profile: {e}"))?;
        }

        Ok(self.get_status_with_cm(cm).await)
    }

    /// Removes a named secret backend profile by ID.
    pub(crate) async fn delete_profile(&self, profile_id: &str) -> Result<VaultStatusDto, String> {
        let target_id =
            Uuid::parse_str(profile_id).map_err(|e| format!("Invalid profile ID: {e}"))?;
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        {
            let mut settings = cm
                .load_settings()
                .map_err(|e| format!("Settings could not be read: {e}"))?;
            let before = settings.secrets.backend_profiles.len();
            settings
                .secrets
                .backend_profiles
                .retain(|p| p.id != target_id);
            if settings.secrets.backend_profiles.len() == before {
                return Err(format!("Backend profile not found: {profile_id}"));
            }
            cm.save_settings(&settings)
                .map_err(|e| format!("Failed to delete backend profile: {e}"))?;
        }
        if let Ok(mut rt) = self.runtime.lock() {
            rt.kdbx_passwords.remove(&Some(target_id));
            rt.onepassword_tokens.remove(&Some(target_id));
            rt.passbolt_passphrases.remove(&Some(target_id));
            rt.portable_passphrases.remove(&Some(target_id));
        }
        Ok(self.get_status_with_cm(&cm).await)
    }

    /// Unlocks a specific named backend profile (e.g. a Bitwarden/Vaultwarden profile).
    pub(crate) async fn unlock_profile(
        &self,
        profile_id: &str,
        secret: SecretString,
        remember: bool,
    ) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.unlock_profile_with_cm(&cm, profile_id, secret, remember)
            .await
    }

    pub(crate) async fn unlock_profile_with_cm(
        &self,
        cm: &ConfigManager,
        profile_id: &str,
        secret: SecretString,
        remember: bool,
    ) -> Result<VaultStatusDto, String> {
        if secret.expose_secret().is_empty() {
            return Err("Unlock secret cannot be empty".to_string());
        }
        let target_id =
            Uuid::parse_str(profile_id).map_err(|e| format!("Invalid profile ID: {e}"))?;
        let mut settings = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?;
        let (profile_name, effective) = {
            let profile = settings
                .secrets
                .backend_profiles
                .iter()
                .find(|p| p.id == target_id)
                .ok_or_else(|| format!("Backend profile not found: {profile_id}"))?;
            (
                profile.name.clone(),
                self.hydrate_settings(&profile.settings, Some(target_id)),
            )
        };
        Box::pin(self.unlock_effective_backend(
            Some(target_id),
            Some(&profile_name),
            &effective,
            secret.clone(),
        ))
        .await?;
        if remember {
            if let Some(profile) = settings
                .secrets
                .backend_profiles
                .iter_mut()
                .find(|p| p.id == target_id)
            {
                if profile.settings.keyring_scope.is_none() {
                    profile.settings.keyring_scope = Some(target_id.to_string());
                }
                persist_unlock_secret_for_settings(&mut profile.settings, &secret).await?;
            }
            cm.save_settings(&settings)
                .map_err(|e| format!("Failed to save vault profile settings: {e}"))?;
        }
        Ok(self.get_status_with_cm(cm).await)
    }

    /// Locks a specific named backend profile.
    pub(crate) async fn lock_profile(&self, profile_id: &str) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.lock_profile_with_cm(&cm, profile_id).await
    }

    pub(crate) async fn lock_profile_with_cm(
        &self,
        cm: &ConfigManager,
        profile_id: &str,
    ) -> Result<VaultStatusDto, String> {
        let target_id =
            Uuid::parse_str(profile_id).map_err(|e| format!("Invalid profile ID: {e}"))?;
        let (backend_type, bw_dir) = {
            let settings = cm
                .load_settings()
                .map_err(|e| format!("Settings could not be read: {e}"))?;
            let profile = settings
                .secrets
                .backend_profiles
                .iter()
                .find(|p| p.id == target_id)
                .ok_or_else(|| format!("Backend profile not found: {profile_id}"))?;
            (
                profile.settings.preferred_backend,
                profile.settings.bitwarden_data_dir.clone(),
            )
        };
        match backend_type {
            SecretBackendType::Bitwarden => {
                let dir = bw_dir.as_deref();
                clear_session_key_in(dir);
                let _ = Box::pin(lock_vault_in(dir)).await;
            }
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.kdbx_passwords.remove(&Some(target_id));
                }
            }
            SecretBackendType::OnePassword => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.onepassword_tokens.remove(&Some(target_id));
                }
            }
            SecretBackendType::Passbolt => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.passbolt_passphrases.remove(&Some(target_id));
                }
            }
            SecretBackendType::PortableEncryptedFile => {
                if let Ok(mut rt) = self.runtime.lock() {
                    rt.portable_passphrases.remove(&Some(target_id));
                }
            }
            _ => {}
        }
        Ok(self.get_status_with_cm(cm).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_type_round_trip() {
        for backend in [
            SecretBackendType::MacOsKeychain,
            SecretBackendType::LibSecret,
            SecretBackendType::EncryptedFile,
            SecretBackendType::PortableEncryptedFile,
            SecretBackendType::KdbxFile,
            SecretBackendType::KeePassXc,
            SecretBackendType::Bitwarden,
            SecretBackendType::OnePassword,
            SecretBackendType::Pass,
            SecretBackendType::Passbolt,
            SecretBackendType::ProtonPass,
        ] {
            let id = backend_type_to_id(backend);
            assert_eq!(parse_backend_type(id), backend);
        }
    }

    #[test]
    fn password_source_round_trip() {
        assert_eq!(password_source_to_str(&PasswordSource::Vault), "vault");
        assert_eq!(
            parse_password_source("vault", &PasswordSource::None),
            PasswordSource::Vault
        );
        let var = PasswordSource::Variable("MY_SECRET".to_string());
        assert_eq!(parse_password_source("variable", &var), var);
    }

    #[tokio::test]
    async fn two_portable_profiles_use_distinct_paths_and_passphrases() {
        let dir = std::env::temp_dir().join(format!("nook-p1-22-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let cm = ConfigManager::with_config_dir(dir.clone());
        let vault = VaultState::new();
        let is_unlocked = |status: &VaultStatusDto, id: &str| {
            status
                .backend_profiles
                .iter()
                .find(|p| p.id == id)
                .expect("profile present")
                .unlocked
        };

        let make_input = |name: &str, file: &str| SaveVaultProfileInput {
            id: None,
            name: name.to_string(),
            backend_type: "portable_encrypted_file".to_string(),
            kdbx_path: None,
            bitwarden_server_url: None,
            pass_store_dir: None,
            portable_file_path: Some(dir.join(file).display().to_string()),
        };

        let status = vault
            .save_profile_with_cm(&cm, make_input("Vault A", "vault-a.enc"))
            .await
            .expect("save profile A");
        let id_a = status.backend_profiles[0].id.clone();

        let status = vault
            .save_profile_with_cm(&cm, make_input("Vault B", "vault-b.enc"))
            .await
            .expect("save profile B");
        let id_b = status
            .backend_profiles
            .iter()
            .find(|p| p.name == "Vault B")
            .expect("profile B")
            .id
            .clone();

        let status = vault
            .unlock_profile_with_cm(&cm, &id_a, SecretString::from("pass-alpha"), false)
            .await
            .expect("unlock A");
        assert!(is_unlocked(&status, &id_a));
        assert!(!is_unlocked(&status, &id_b));

        let status = vault
            .unlock_profile_with_cm(&cm, &id_b, SecretString::from("pass-beta"), false)
            .await
            .expect("unlock B");
        assert!(is_unlocked(&status, &id_a));
        assert!(is_unlocked(&status, &id_b));

        let status = vault
            .lock_profile_with_cm(&cm, &id_a)
            .await
            .expect("lock A");
        assert!(!is_unlocked(&status, &id_a));
        assert!(is_unlocked(&status, &id_b));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
