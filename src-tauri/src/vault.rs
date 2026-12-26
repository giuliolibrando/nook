//! Secret backend & credential vault bridge backed by `rustconn-core`.
//!
//! Wires system keyring (macOS Keychain / Linux Secret Service), KeePass `.kdbx`,
//! Bitwarden, 1Password, `pass`, Passbolt, Proton Pass, and local encrypted stores
//! into Nook without ever sending raw passwords back to the WebView.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rustconn_core::config::{
    AppSettings, ConfigManager, SecretBackendProfile, SecretBackendType, SecretSettings,
};
use rustconn_core::models::{Connection, ConnectionGroup, Credentials, PasswordSource};
use rustconn_core::secret::{
    ConnectionStore, CredentialResolver, KeePassStatus, KeysInUse, OnePasswordBackend,
    PassboltBackend, SecretManager, StoreOutcome, auto_unlock, clear_session_key_in,
    detect_password_managers, get_bw_cmd, has_session_key_in, lock_vault_in,
    resolve_kdbx_path_override, resolve_secret_backend, set_session_key_in, unlock_vault_in,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize, Serializer};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::config_write::config_write_lock;
use crate::vault_remember;

/// Runtime-unlocked master secrets held strictly in memory for the current Nook process,
/// keyed by backend profile ID (`None` = global default backend).
#[derive(Default)]
struct RuntimeSecrets {
    kdbx_passwords: HashMap<Option<Uuid>, SecretString>,
    onepassword_tokens: HashMap<Option<Uuid>, SecretString>,
    passbolt_passphrases: HashMap<Option<Uuid>, SecretString>,
    portable_passphrases: HashMap<Option<Uuid>, SecretString>,
    /// Vaults the user locked. A remembered secret does not open them again until the
    /// user unlocks them, or the app is restarted.
    locked: HashSet<(&'static str, Option<Uuid>)>,
}

impl RuntimeSecrets {
    fn secrets_of(
        &mut self,
        backend: SecretBackendType,
    ) -> Option<&mut HashMap<Option<Uuid>, SecretString>> {
        match backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                Some(&mut self.kdbx_passwords)
            }
            SecretBackendType::OnePassword => Some(&mut self.onepassword_tokens),
            SecretBackendType::Passbolt => Some(&mut self.passbolt_passphrases),
            SecretBackendType::PortableEncryptedFile => Some(&mut self.portable_passphrases),
            _ => None,
        }
    }
}

/// Every backend that needs an unlock secret; both KeePass types are one vault.
const UNLOCKABLE: [SecretBackendType; 5] = [
    SecretBackendType::Bitwarden,
    SecretBackendType::KdbxFile,
    SecretBackendType::OnePassword,
    SecretBackendType::Passbolt,
    SecretBackendType::PortableEncryptedFile,
];

const fn lock_key(
    backend: SecretBackendType,
    profile_id: Option<Uuid>,
) -> (&'static str, Option<Uuid>) {
    let backend = match backend {
        SecretBackendType::KeePassXc => SecretBackendType::KdbxFile,
        other => other,
    };
    (backend_type_to_id(backend), profile_id)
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
    /// Stands in for the system keyring, which no test may reach.
    #[cfg(test)]
    test_keyring: Option<Arc<dyn rustconn_core::secret::SecretBackend>>,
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

/// Runs `bw` for the vault of `effective` and returns what it prints.
async fn run_bw(effective: &SecretSettings, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = tokio::process::Command::new(get_bw_cmd());
    cmd.env("PATH", rustconn_core::cli_download::get_extended_path());
    if let Some(ref dir) = effective.bitwarden_data_dir {
        cmd.env("BITWARDENCLI_APPDATA_DIR", dir);
    }
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| "The Bitwarden CLI does not answer".to_string())?
        .map_err(|e| format!("The Bitwarden CLI (bw) does not start: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        Err(strip_ansi_sequences(error.trim()))
    }
}

/// The sign-in of the Bitwarden CLI for the default vault or for a profile.
///
/// It runs in a terminal, so that every second factor works as `bw` asks for it and Nook sees
/// neither the password nor the code. `bw` ends by printing the key of the session: that goes
/// nowhere, and the vault is unlocked as usual afterwards.
pub(crate) async fn bitwarden_login(
    cm: &ConfigManager,
    profile_id: Option<&str>,
) -> Result<crate::pty::PtyCommand, String> {
    let settings = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?
        .secrets;
    let effective = match profile_id {
        None => settings,
        Some(id) => settings
            .backend_profiles
            .iter()
            .find(|p| p.id.to_string() == id)
            .map(|p| p.settings.clone())
            .ok_or_else(|| format!("Backend profile not found: {id}"))?,
    };
    let status = run_bw(&effective, &["status"]).await?;
    let status = serde_json::from_slice::<serde_json::Value>(&status).unwrap_or_default();
    let current = status["serverUrl"].as_str().unwrap_or("bitwarden.com");
    if status["status"]
        .as_str()
        .is_some_and(|s| s != "unauthenticated")
    {
        return Err(format!(
            "Bitwarden is signed in already, on {current}. Enter the master password"
        ));
    }
    // `bw` changes the server only before the sign-in. One set outside Nook stays.
    let server = effective.bitwarden_server_url.as_deref().map(str::trim);
    let server = server.filter(|s| !s.is_empty());
    if let Some(server) = server {
        if server.starts_with('-') {
            return Err("The address of the Bitwarden server is not valid".to_string());
        }
        run_bw(&effective, &["config", "server", server]).await?;
    }
    let server = server.unwrap_or(current);

    let mut env = crate::cloud::tool_path();
    if let Some(dir) = &effective.bitwarden_data_dir {
        env.insert(
            "BITWARDENCLI_APPDATA_DIR".to_string(),
            dir.display().to_string(),
        );
    }
    let bw = get_bw_cmd();
    let (program, args) = if cfg!(windows) {
        (
            "cmd",
            vec!["/C".to_string(), format!("{bw} login --raw >NUL")],
        )
    } else {
        let script = "exec \"$0\" login --raw >/dev/null".to_string();
        ("/bin/sh", vec!["-c".to_string(), script, bw])
    };
    Ok(crate::pty::PtyCommand {
        // So that the user sees who gets the password.
        title: format!("bw login · {}", server.trim_start_matches("https://")),
        program: program.to_string(),
        args,
        env,
        ..crate::pty::PtyCommand::default()
    })
}

/// Whether `effective` lacks the secret its backend needs. Judge it after
/// [`VaultState::hydrate_from_keyring`]: "remembered" alone does not mean the keyring
/// still has it. Bitwarden is asked for its remembered password only when it unlocks.
fn backend_needs_unlock(effective: &SecretSettings) -> bool {
    match effective.preferred_backend {
        SecretBackendType::Bitwarden => {
            !has_session_key_in(effective.bitwarden_data_dir.as_deref())
                && effective.bitwarden_password.is_none()
                && !effective.bitwarden_save_to_keyring
        }
        SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
            effective.kdbx_password.is_none() && !effective.kdbx_use_key_file
        }
        SecretBackendType::OnePassword => effective.onepassword_service_account_token.is_none(),
        SecretBackendType::Passbolt => effective.passbolt_passphrase.is_none(),
        SecretBackendType::PortableEncryptedFile => effective.portable_passphrase.is_none(),
        _ => false,
    }
}

fn locked_message(label: &str) -> String {
    format!("{label} is locked. Unlock it first.")
}

/// The name of the vault `effective` belongs to, with its profile's.
pub(crate) fn vault_label(
    app_settings: &AppSettings,
    effective: &SecretSettings,
    profile_id: Option<Uuid>,
) -> String {
    let backend = effective.preferred_backend.display_name();
    app_settings
        .secrets
        .backend_profiles
        .iter()
        .find(|p| Some(p.id) == profile_id)
        .map_or_else(
            || backend.to_string(),
            |p| format!("{backend} · {}", p.name),
        )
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

/// Replaces `~` at the start of a path the user typed.
fn expand_path(path: &mut Option<PathBuf>) {
    if let Some(path) = path {
        *path = crate::expand_home(&path.to_string_lossy());
    }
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
///
/// Changes the settings without taking `config_write_lock`, which its caller may hold.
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

type LoadedConfig = (Vec<Connection>, Vec<ConnectionGroup>, AppSettings);

/// Loads what a change to the vault depends on. Unlike for a lookup, groups that cannot be
/// read are an error: without them every key would be the wrong one.
pub(crate) fn load_config(cm: &ConfigManager) -> Result<LoadedConfig, String> {
    let connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;
    let settings = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?;
    Ok((connections, groups, settings))
}

pub(crate) fn find_connection(connections: &[Connection], id: Uuid) -> Result<&Connection, String> {
    connections
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("Connection not found: {id}"))
}

/// Applies `change` to the password source of a connection as it is on disk now: the vault
/// may have taken seconds, and other edits may have been saved meanwhile.
pub(crate) fn update_password_source(
    cm: &ConfigManager,
    id: Uuid,
    change: impl FnOnce(&PasswordSource) -> Option<PasswordSource>,
) -> Result<(), String> {
    let _lock = config_write_lock();
    let mut connections = cm.load_connections().map_err(|e| e.to_string())?;
    let connection = connections
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| "it no longer exists".to_string())?;
    if let Some(source) = change(&connection.password_source) {
        connection.password_source = source;
        cm.save_connections(&connections)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Loads the settings, applies `change` and saves them, as one step.
pub(crate) fn update_settings<T>(
    cm: &ConfigManager,
    change: impl FnOnce(&mut AppSettings) -> Result<T, String>,
) -> Result<T, String> {
    let _lock = config_write_lock();
    let mut settings = cm
        .load_settings()
        .map_err(|e| format!("Settings could not be read: {e}"))?;
    let result = change(&mut settings)?;
    cm.save_settings(&settings)
        .map_err(|e| format!("Failed to save vault settings: {e}"))?;
    Ok(result)
}

impl VaultState {
    /// Creates an empty runtime secret store.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            runtime: Mutex::new(RuntimeSecrets::default()),
            #[cfg(test)]
            test_keyring: None,
        }
    }

    /// A vault whose system keyring is `keyring`.
    #[cfg(test)]
    pub(crate) fn with_test_keyring(
        keyring: Arc<dyn rustconn_core::secret::SecretBackend>,
    ) -> Self {
        Self {
            test_keyring: Some(keyring),
            ..Self::new()
        }
    }

    #[cfg(not(test))]
    #[expect(
        clippy::unused_self,
        reason = "the test build takes its keyring from self"
    )]
    fn manager_for(&self, effective: &SecretSettings) -> SecretManager {
        SecretManager::build_from_settings(effective)
    }

    #[cfg(test)]
    fn manager_for(&self, effective: &SecretSettings) -> SecretManager {
        if matches!(
            effective.preferred_backend,
            SecretBackendType::LibSecret
                | SecretBackendType::MacOsKeychain
                | SecretBackendType::EncryptedFile
                | SecretBackendType::KdbxFile
                | SecretBackendType::KeePassXc
        ) {
            return SecretManager::new(self.test_keyring.iter().cloned().collect());
        }
        // The fallback is the user's real `credentials.enc`, wherever the test's folder is.
        let mut effective = effective.clone();
        effective.enable_fallback = false;
        SecretManager::build_from_settings(&effective)
    }

    /// Whether the user locked this vault and has not unlocked it since.
    fn is_user_locked(&self, backend: SecretBackendType, profile_id: Option<Uuid>) -> bool {
        self.runtime
            .lock()
            .is_ok_and(|rt| rt.locked.contains(&lock_key(backend, profile_id)))
    }

    /// Keeps a verified unlock secret for this run of the app and ends a user's lock.
    pub(crate) fn set_unlocked(
        &self,
        backend: SecretBackendType,
        profile_id: Option<Uuid>,
        secret: SecretString,
    ) {
        if let Ok(mut rt) = self.runtime.lock() {
            rt.locked.remove(&lock_key(backend, profile_id));
            if let Some(secrets) = rt.secrets_of(backend) {
                secrets.insert(profile_id, secret);
            }
        }
    }

    /// Forgets the unlock secret and stays locked until [`Self::set_unlocked`].
    async fn lock_effective_backend(&self, profile_id: Option<Uuid>, effective: &SecretSettings) {
        let backend = effective.preferred_backend;
        if lock_key(backend, None).0 == lock_key(SecretBackendType::KdbxFile, None).0
            && effective.kdbx_use_key_file
            && effective.kdbx_password.is_none()
            && !effective.kdbx_save_to_keyring
        {
            // Opened by its key file alone: there is nothing to forget, and no
            // passphrase the user could unlock it with again.
            return;
        }
        if let Ok(mut rt) = self.runtime.lock() {
            if let Some(secrets) = rt.secrets_of(backend) {
                secrets.remove(&profile_id);
            }
            rt.locked.insert(lock_key(backend, profile_id));
        }
        if backend == SecretBackendType::Bitwarden {
            let dir = effective.bitwarden_data_dir.as_deref();
            clear_session_key_in(dir);
            let _ = Box::pin(lock_vault_in(dir)).await;
        }
    }

    /// Whether a status should show `backend` as unlocked.
    fn is_unlocked(
        &self,
        backend: SecretBackendType,
        effective: &SecretSettings,
        profile_id: Option<Uuid>,
    ) -> bool {
        if self.is_user_locked(backend, profile_id) {
            return false;
        }
        match backend {
            SecretBackendType::Bitwarden => {
                has_session_key_in(effective.bitwarden_data_dir.as_deref())
            }
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                effective.kdbx_password.is_some() || effective.kdbx_use_key_file
            }
            SecretBackendType::OnePassword => effective.onepassword_service_account_token.is_some(),
            SecretBackendType::Passbolt => effective.passbolt_passphrase.is_some(),
            SecretBackendType::PortableEncryptedFile => effective.portable_passphrase.is_some(),
            _ => true,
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
        for path in [
            &mut settings.kdbx_path,
            &mut settings.kdbx_key_file,
            &mut settings.pass_store_dir,
            &mut settings.portable_file_path,
        ] {
            expand_path(path);
        }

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
        for backend in UNLOCKABLE {
            if !self.is_user_locked(backend, profile_id) {
                continue;
            }
            match backend {
                SecretBackendType::Bitwarden => {
                    settings.bitwarden_password = None;
                    settings.bitwarden_save_to_keyring = false;
                }
                SecretBackendType::KdbxFile => {
                    settings.kdbx_password = None;
                    settings.kdbx_save_to_keyring = false;
                }
                SecretBackendType::OnePassword => {
                    settings.onepassword_service_account_token = None;
                    settings.onepassword_save_to_keyring = false;
                }
                SecretBackendType::Passbolt => {
                    settings.passbolt_passphrase = None;
                    settings.passbolt_save_to_keyring = false;
                }
                _ => {
                    settings.portable_passphrase = None;
                    settings.portable_save_to_keyring = false;
                }
            }
        }
        settings
    }

    /// The settings of the vault a connection uses, with its own or its group's KeePass
    /// database if one is set.
    fn effective_for_connection(
        &self,
        connection: &Connection,
        groups: &[ConnectionGroup],
        app_settings: &AppSettings,
    ) -> (SecretSettings, Option<Uuid>) {
        let profile_id = resolve_secret_backend(connection, groups);
        let kdbx = resolve_kdbx_path_override(connection, groups);
        (
            self.effective_for(profile_id, kdbx, app_settings),
            profile_id,
        )
    }

    pub(crate) fn effective_for(
        &self,
        profile_id: Option<Uuid>,
        kdbx_override: Option<PathBuf>,
        app_settings: &AppSettings,
    ) -> SecretSettings {
        let base = app_settings.secrets.for_profile(profile_id);
        let mut effective = self.hydrate_settings(base, profile_id);
        if kdbx_override.is_some() {
            effective.kdbx_path = kdbx_override;
            expand_path(&mut effective.kdbx_path);
            effective.kdbx_enabled = true;
        }
        effective
    }

    /// A store to ask for keys only.
    pub(crate) fn unopened_store(&self, effective: &SecretSettings) -> ConnectionStore {
        ConnectionStore::new(self.manager_for(effective), effective)
    }

    /// Opens a vault to save a password in, if the rules of an administrator allow it.
    pub(crate) async fn open_store_to_save(
        &self,
        profile_id: Option<Uuid>,
        kdbx_override: Option<PathBuf>,
        app_settings: &AppSettings,
    ) -> Result<(ConnectionStore, String), String> {
        let policy = crate::policy::current();
        let effective = self.effective_for(profile_id, kdbx_override.clone(), app_settings);
        policy.check_saving(effective.preferred_backend)?;
        if policy.allows_vault(SecretBackendType::EncryptedFile) {
            return self
                .open_store(profile_id, kdbx_override, app_settings)
                .await;
        }
        // The encrypted file is where a password goes when its vault does not answer.
        let mut settings = app_settings.clone();
        settings.secrets.enable_fallback = false;
        for profile in &mut settings.secrets.backend_profiles {
            profile.settings.enable_fallback = false;
        }
        self.open_store(profile_id, kdbx_override, &settings).await
    }

    /// Opens a vault for writing: with its remembered secret if there is one, otherwise it
    /// has to be unlocked. Returns its label as well.
    ///
    /// Unlike a lookup, which treats a locked vault as one without a password, this fails:
    /// a password must not be reported as saved, moved or deleted when it was not.
    pub(crate) async fn open_store(
        &self,
        profile_id: Option<Uuid>,
        kdbx_override: Option<PathBuf>,
        app_settings: &AppSettings,
    ) -> Result<(ConnectionStore, String), String> {
        let mut effective = self.effective_for(profile_id, kdbx_override, app_settings);
        let label = vault_label(app_settings, &effective, profile_id);
        let backend = effective.preferred_backend;
        if self.is_user_locked(backend, profile_id) {
            return Err(locked_message(&label));
        }
        self.hydrate_from_keyring(&mut effective, profile_id).await;
        match backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                if effective.kdbx_path.is_none() {
                    return Err("No KeePass database file is configured".to_string());
                }
                effective.kdbx_enabled = true;
                if backend_needs_unlock(&effective) {
                    return Err(locked_message(&label));
                }
            }
            SecretBackendType::PortableEncryptedFile if backend_needs_unlock(&effective) => {
                return Err(locked_message(&label));
            }
            SecretBackendType::Bitwarden
                if !has_session_key_in(effective.bitwarden_data_dir.as_deref())
                    && Box::pin(auto_unlock(&effective)).await.is_err() =>
            {
                return Err(locked_message(&label));
            }
            _ => {}
        }
        let store = ConnectionStore::new(self.manager_for(&effective), &effective);
        Ok((store, label))
    }

    /// Loads any saved unlock secret from the OS keyring into `effective` (and caches it
    /// in runtime memory for the session) for non-Bitwarden backends.
    async fn hydrate_from_keyring(&self, effective: &mut SecretSettings, profile_id: Option<Uuid>) {
        let backend = effective.preferred_backend;
        let (current, remembered) = match backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                (&mut effective.kdbx_password, effective.kdbx_save_to_keyring)
            }
            SecretBackendType::OnePassword => (
                &mut effective.onepassword_service_account_token,
                effective.onepassword_save_to_keyring,
            ),
            SecretBackendType::Passbolt => (
                &mut effective.passbolt_passphrase,
                effective.passbolt_save_to_keyring,
            ),
            SecretBackendType::PortableEncryptedFile => (
                &mut effective.portable_passphrase,
                effective.portable_save_to_keyring,
            ),
            _ => return,
        };
        if current.is_some() || !remembered {
            return;
        }
        let scope = effective.keyring_scope.as_deref();
        let Some(secret) = vault_remember::load(backend, scope).await else {
            return;
        };
        if let Ok(mut rt) = self.runtime.lock() {
            // Locked by the user while the keyring was being read.
            if rt.locked.contains(&lock_key(backend, profile_id)) {
                return;
            }
            if let Some(secrets) = rt.secrets_of(backend) {
                secrets.insert(profile_id, secret.clone());
            }
        }
        *current = Some(secret);
    }

    /// Resolves stored credentials for a connection using `rustconn-core`'s hierarchy chain.
    pub(crate) async fn resolve_for_connection(
        &self,
        connection: &Connection,
        groups: &[ConnectionGroup],
        app_settings: &AppSettings,
    ) -> Result<Option<Credentials>, String> {
        let (mut effective, profile_id) =
            self.effective_for_connection(connection, groups, app_settings);
        let locked = self.is_user_locked(effective.preferred_backend, profile_id);
        if locked
            && matches!(
                connection.password_source,
                PasswordSource::Vault | PasswordSource::Inherit
            )
        {
            return Ok(None);
        }
        self.hydrate_from_keyring(&mut effective, profile_id).await;
        let manager = Arc::new(self.manager_for(&effective));
        let resolver = CredentialResolver::new(manager, effective.clone());

        // If Bitwarden is selected and has no active session key yet, attempt rustconn-core's
        // full auto-unlock chain (already unlocked, API key login, OS keyring password, or
        // encrypted config password).
        if effective.preferred_backend == SecretBackendType::Bitwarden
            && !locked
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
        let (connections, groups, settings) = load_config(cm)?;
        let connection = find_connection(&connections, target_id)?;
        let (store, _) = self
            .open_store_to_save(
                resolve_secret_backend(connection, &groups),
                resolve_kdbx_path_override(connection, &groups),
                &settings,
            )
            .await?;

        let creds = Credentials {
            username: non_empty_opt(username).or_else(|| connection.username.clone()),
            password: Some(password),
            domain: non_empty_opt(domain).or_else(|| connection.domain.clone()),
        };
        let in_use = KeysInUse::by_others(&connections, &groups, &[target_id]);
        let outcome = store
            .save(connection, &groups, &creds, &in_use)
            .await
            .map_err(|e| format!("Failed to store credential in vault: {e}"))?;

        update_password_source(cm, target_id, |source| {
            matches!(source, PasswordSource::None | PasswordSource::Prompt)
                .then_some(PasswordSource::Vault)
        })
        .map_err(|e| format!("The password was stored, but the connection was not updated: {e}"))?;

        Ok(match outcome {
            StoreOutcome::Primary => {
                let profile_id = resolve_secret_backend(connection, &groups);
                let effective = settings.secrets.for_profile(profile_id);
                effective.preferred_backend.display_name().to_string()
            }
            StoreOutcome::Fallback { .. } => {
                SecretBackendType::EncryptedFile.display_name().to_string()
            }
        })
    }

    /// Whether saving a password for the connection `id` would replace the one of another
    /// connection: many vaults tell connections apart by their name alone.
    pub(crate) async fn would_replace_password(
        &self,
        cm: &ConfigManager,
        id: Uuid,
    ) -> Result<bool, String> {
        let (connections, groups, settings) = load_config(cm)?;
        let connection = find_connection(&connections, id)?;
        let vault_of = |c: &Connection| {
            (
                resolve_secret_backend(c, &groups),
                resolve_kdbx_path_override(c, &groups),
            )
        };
        let (backend, kdbx) = vault_of(connection);
        let (store, _) = self.open_store_to_save(backend, kdbx, &settings).await?;
        let key = store.key(connection, &groups);
        Ok(connections.iter().any(|c| {
            c.id != id
                && !matches!(c.password_source, PasswordSource::Prompt)
                && store.key(c, &groups) == key
                && vault_of(c) == vault_of(connection)
        }))
    }

    /// Deletes stored credentials for a connection from the active vault backend. Returns a
    /// note for the user when the entry had to stay because another connection uses it.
    pub(crate) async fn delete_for_connection(
        &self,
        connection_id: &str,
    ) -> Result<Option<String>, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.delete_for_connection_with_cm(&cm, connection_id).await
    }

    pub(crate) async fn delete_for_connection_with_cm(
        &self,
        cm: &ConfigManager,
        connection_id: &str,
    ) -> Result<Option<String>, String> {
        let target_id =
            Uuid::parse_str(connection_id).map_err(|e| format!("Invalid connection ID: {e}"))?;
        let (connections, groups, settings) = load_config(cm)?;
        let connection = find_connection(&connections, target_id)?;
        let (store, label) = self
            .open_store(
                resolve_secret_backend(connection, &groups),
                resolve_kdbx_path_override(connection, &groups),
                &settings,
            )
            .await?;

        let failed = |e| format!("The password could not be deleted from {label}: {e}");
        store
            .split_shared(connection, &connections, &groups)
            .await
            .map_err(failed)?;
        let in_use = KeysInUse::by_others(&connections, &groups, &[target_id]);
        let kept = store
            .remove(&store.keys(connection, &groups), &in_use)
            .await
            .map_err(failed)?;

        update_password_source(cm, target_id, |source| {
            matches!(source, PasswordSource::Vault).then_some(PasswordSource::None)
        })
        .map_err(|e| {
            format!("The password was deleted, but the connection was not updated: {e}")
        })?;

        Ok(kept.then(|| {
            format!(
                "The password stays in {label}: another connection named \"{}\" uses the same entry",
                connection.name
            )
        }))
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

        let connection = crate::kubernetes::find_target(target_id, &connections, &groups)
            .ok_or_else(|| format!("Connection not found: {connection_id}"))?;
        self.check_secret_of(&connection, &groups, &settings).await
    }

    /// Checks the vault that a new password of a group goes to: one that is saved, with its
    /// parent as the form has it, or a new one.
    pub(crate) async fn check_group_vault(
        &self,
        cm: &ConfigManager,
        group_id: Option<&str>,
        parent_id: Option<&str>,
    ) -> Result<ConnectionSecretInfoDto, String> {
        let parse = |id: Option<&str>| {
            id.map(Uuid::parse_str)
                .transpose()
                .map_err(|e| format!("Invalid group ID: {e}"))
        };
        let (group, parent) = (parse(group_id)?, parse(parent_id)?);
        let (_, mut groups, settings) = load_config(cm)?;
        if let Some(saved) = groups.iter_mut().find(|g| Some(g.id) == group) {
            saved.parent_id = parent;
        }
        let mut member = Connection::new_ssh(String::new(), String::new(), 22);
        member.group_id = group.or(parent);
        member.password_source = PasswordSource::Inherit;
        self.check_secret_of(&member, &groups, &settings).await
    }

    async fn check_secret_of(
        &self,
        connection: &Connection,
        groups: &[ConnectionGroup],
        settings: &AppSettings,
    ) -> Result<ConnectionSecretInfoDto, String> {
        let profile_id = resolve_secret_backend(connection, groups);
        let profile_name = profile_id.and_then(|id| {
            settings
                .secrets
                .backend_profiles
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.name.as_str())
        });
        let (mut effective, _) = self.effective_for_connection(connection, groups, settings);
        self.hydrate_from_keyring(&mut effective, profile_id).await;
        let backend_id = backend_type_to_id(effective.preferred_backend).to_string();
        let backend_label = profile_name.map_or_else(
            || effective.preferred_backend.display_name().to_string(),
            |name| format!("{} · {name}", effective.preferred_backend.display_name()),
        );
        let password_source = password_source_to_str(&connection.password_source).to_string();
        let needs_unlock = self.is_user_locked(effective.preferred_backend, profile_id)
            || backend_needs_unlock(&effective);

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
            .resolve_for_connection(connection, groups, settings)
            .await
            .ok()
            .flatten();

        let still_locked = resolved.is_none()
            && match effective.preferred_backend {
                SecretBackendType::Bitwarden => {
                    !has_session_key_in(effective.bitwarden_data_dir.as_deref())
                }
                // A remembered passphrase that was changed since looks like "no password".
                SecretBackendType::KdbxFile => match effective.kdbx_password.clone() {
                    Some(pw) => Self::verify_unlock_secret(&effective, pw).await.is_err(),
                    None => false,
                },
                SecretBackendType::PortableEncryptedFile => {
                    match effective.portable_passphrase.clone() {
                        Some(pw) => Self::verify_unlock_secret(&effective, pw).await.is_err(),
                        None => false,
                    }
                }
                _ => false,
            };
        let account_hint =
            if still_locked && effective.preferred_backend == SecretBackendType::Bitwarden {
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

    /// Checks an unlock secret against the vault itself, not just that a lookup did not
    /// fail: `SecretManager::retrieve` answers "nothing found" for a wrong one as well.
    async fn verify_unlock_secret(
        effective: &SecretSettings,
        secret: SecretString,
    ) -> Result<(), String> {
        match effective.preferred_backend {
            SecretBackendType::KdbxFile | SecretBackendType::KeePassXc => {
                let Some(path) = effective.kdbx_path.clone() else {
                    return Err("No KeePass database file is configured".to_string());
                };
                let key_file = effective.kdbx_key_file.clone();
                let yubikey = effective.kdbx_yubikey_slot.clone();
                tokio::task::spawn_blocking(move || {
                    KeePassStatus::verify_kdbx_credentials(
                        &path,
                        Some(&secret),
                        key_file.as_deref(),
                        yubikey.as_deref(),
                    )
                })
                .await
                .map_err(|e| format!("Could not check the KeePass database: {e}"))?
                .map_err(|e| format!("Wrong passphrase or failed to open KeePass database: {e}"))
            }
            SecretBackendType::PortableEncryptedFile => {
                let store_path = resolve_portable_file_path(effective, None);
                if !store_path.is_file() {
                    // The first unlock chooses the passphrase; the first save creates the file.
                    return Ok(());
                }
                let backend =
                    rustconn_core::secret::PortableEncryptedFileBackend::with_path(store_path);
                backend.set_passphrase(secret);
                backend
                    .verify_passphrase()
                    .await
                    .map_err(|e| format!("Wrong passphrase: {e}"))
            }
            SecretBackendType::OnePassword => {
                let mut probe = effective.clone();
                probe.onepassword_service_account_token = Some(secret);
                OnePasswordBackend::from_secret_settings(&probe)
                    .whoami()
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("1Password authentication failed: {e}"))
            }
            SecretBackendType::Passbolt => {
                let mut probe = effective.clone();
                probe.passbolt_passphrase = Some(secret);
                if PassboltBackend::from_secret_settings(&probe)
                    .is_configured()
                    .await
                {
                    Ok(())
                } else {
                    Err(
                        "Passbolt unlock failed: wrong passphrase, or the passbolt CLI is not \
                         configured or cannot reach the server"
                            .to_string(),
                    )
                }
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
        let backend = effective.preferred_backend;
        if backend == SecretBackendType::Bitwarden {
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
        } else {
            Self::verify_unlock_secret(effective, secret.clone()).await?;
        }
        self.set_unlocked(backend, profile_id, secret);
        Ok(())
    }

    /// Remembers a verified unlock secret: first the secret, then the setting that says so.
    pub(crate) async fn remember_unlock_secret(
        cm: &ConfigManager,
        profile_id: Option<Uuid>,
        backend: SecretBackendType,
        secret: &SecretString,
    ) -> Result<(), String> {
        crate::policy::current().check_saving(backend)?;
        // A profile's scope is its id; the default vault has the scope in its settings.
        let scope = match profile_id {
            Some(id) => Some(id.to_string()),
            None => {
                cm.load_settings()
                    .map_err(|e| format!("Settings could not be read: {e}"))?
                    .secrets
                    .keyring_scope
            }
        };
        vault_remember::save(backend, scope.as_deref(), secret).await?;
        update_settings(cm, |settings| {
            let target = match profile_id {
                Some(id) => {
                    &mut settings
                        .secrets
                        .backend_profiles
                        .iter_mut()
                        .find(|p| p.id == id)
                        .ok_or_else(|| format!("Backend profile not found: {id}"))?
                        .settings
                }
                None => &mut settings.secrets,
            };
            target.keyring_scope.clone_from(&scope);
            target.preferred_backend = backend;
            vault_remember::mark_remembered(target, secret);
            Ok(())
        })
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
        let (mut effective, _) = self.effective_for_connection(&connection, &groups, &settings);
        self.hydrate_from_keyring(&mut effective, profile_id).await;
        let backend_id = backend_type_to_id(effective.preferred_backend).to_string();
        let backend_label = profile_name.map_or_else(
            || effective.preferred_backend.display_name().to_string(),
            |name| format!("{} · {name}", effective.preferred_backend.display_name()),
        );

        if let Some(secret) = unlock_secret.filter(|s| !s.expose_secret().is_empty()) {
            self.unlock_effective_backend(profile_id, profile_name, &effective, secret)
                .await?;
        } else if self.is_user_locked(effective.preferred_backend, profile_id) {
            let account_hint = if effective.preferred_backend == SecretBackendType::Bitwarden {
                probe_bitwarden_account_hint(profile_name, &effective).await
            } else {
                None
            };
            return Ok(RevealedSecretDto {
                needs_unlock: true,
                found: false,
                password: None,
                backend_id,
                backend_label,
                account_hint,
            });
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
                    let unlocked = self.is_unlocked(eff.preferred_backend, &eff, Some(p.id));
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
            let manager = self.manager_for(&effective);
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

        let [
            bitwarden_unlocked,
            kdbx_unlocked,
            onepassword_unlocked,
            passbolt_unlocked,
            portable_unlocked,
        ] = UNLOCKABLE.map(|backend| self.is_unlocked(backend, &effective, None));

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
        update_settings(cm, |settings| {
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
            Ok(())
        })?;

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

        let app_settings = cm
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
            Self::remember_unlock_secret(cm, None, parse_backend_type(backend), &secret).await?;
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
        let settings = cm
            .load_settings()
            .unwrap_or_else(|_| AppSettings::default());
        let mut effective = self.hydrate_settings(&settings.secrets, None);
        effective.preferred_backend = parse_backend_type(backend);
        if UNLOCKABLE
            .map(|b| lock_key(b, None))
            .contains(&lock_key(effective.preferred_backend, None))
        {
            self.lock_effective_backend(None, &effective).await;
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

        update_settings(cm, |settings| {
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
            Ok(())
        })?;

        Ok(self.get_status_with_cm(cm).await)
    }

    /// Removes a named secret backend profile by ID.
    pub(crate) async fn delete_profile(&self, profile_id: &str) -> Result<VaultStatusDto, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        self.delete_profile_with_cm(&cm, profile_id).await
    }

    pub(crate) async fn delete_profile_with_cm(
        &self,
        cm: &ConfigManager,
        profile_id: &str,
    ) -> Result<VaultStatusDto, String> {
        let target_id =
            Uuid::parse_str(profile_id).map_err(|e| format!("Invalid profile ID: {e}"))?;
        let not_found = || format!("Backend profile not found: {profile_id}");
        let profile = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?
            .secrets
            .backend_profiles
            .into_iter()
            .find(|p| p.id == target_id)
            .ok_or_else(not_found)?;

        // While the profile still exists: afterwards nothing would know about the entry.
        // Without a scope of its own the entry would be the default vault's.
        if let Some(scope) = profile.settings.keyring_scope.as_deref() {
            for backend in vault_remember::remembered_backends(&profile.settings) {
                vault_remember::forget(backend, Some(scope)).await?;
            }
        }
        update_settings(cm, |settings| {
            let profiles = &mut settings.secrets.backend_profiles;
            let before = profiles.len();
            profiles.retain(|p| p.id != target_id);
            if profiles.len() == before {
                return Err(not_found());
            }
            Ok(())
        })?;
        if let Ok(mut rt) = self.runtime.lock() {
            for backend in UNLOCKABLE {
                if let Some(secrets) = rt.secrets_of(backend) {
                    secrets.remove(&Some(target_id));
                }
                rt.locked.remove(&lock_key(backend, Some(target_id)));
            }
        }
        Ok(self.get_status_with_cm(cm).await)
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
        let settings = cm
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
            Self::remember_unlock_secret(cm, Some(target_id), effective.preferred_backend, &secret)
                .await?;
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
        let effective = {
            let settings = cm
                .load_settings()
                .map_err(|e| format!("Settings could not be read: {e}"))?;
            let profile = settings
                .secrets
                .backend_profiles
                .iter()
                .find(|p| p.id == target_id)
                .ok_or_else(|| format!("Backend profile not found: {profile_id}"))?;
            self.hydrate_settings(&profile.settings, Some(target_id))
        };
        if UNLOCKABLE
            .map(|b| lock_key(b, None))
            .contains(&lock_key(effective.preferred_backend, None))
        {
            self.lock_effective_backend(Some(target_id), &effective)
                .await;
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
    fn vault_paths_may_start_at_the_home_folder() {
        let home = dirs::home_dir().expect("home folder");
        let base = SecretSettings {
            kdbx_path: Some("~/Vault/a.kdbx".into()),
            pass_store_dir: Some("~/.password-store".into()),
            portable_file_path: Some("~/Sync/vault.enc".into()),
            ..SecretSettings::default()
        };
        let used = VaultState::new().hydrate_settings(&base, None);
        assert_eq!(used.kdbx_path, Some(home.join("Vault/a.kdbx")));
        assert_eq!(used.pass_store_dir, Some(home.join(".password-store")));
        assert_eq!(used.portable_file_path, Some(home.join("Sync/vault.enc")));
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
