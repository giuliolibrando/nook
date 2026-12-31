//! Updating a saved connection from an import instead of adding a copy.

use serde_json::{Map, Value};
use uuid::Uuid;

use super::csv_import::default_protocol_config;
use crate::models::{Connection, ProtocolConfig, ProtocolType};

/// Settings that hold a command or options the user wrote, which may contain a
/// password in any form. Their values are never shown.
const HIDDEN_KEYS: [&str; 5] = [
    "custom_options",
    "startup_command",
    "proxy_command",
    "command_template",
    "remote_app_args",
];

/// Settings that are maps of named options, not structs. The import adds to them key by
/// key and keeps the saved options it does not name.
const MAP_KEYS: [&str; 1] = ["custom_options"];

/// What stands for a value that is not shown.
const MASK: &str = "****";

/// Settings that name a login. A stored password belongs to the saved one.
const LOGIN_KEYS: [&str; 3] = [
    "username",
    "socks_proxy_username",
    "socks_proxy_password_variable",
];

/// A saved connection with the settings of an import, and what changes in it.
#[derive(Debug, Clone)]
pub struct ConnectionUpdate {
    /// The connection to save in the place of the saved one.
    pub connection: Connection,
    /// What differs from the saved one; never empty.
    pub changes: Vec<FieldChange>,
}

/// One setting an import changes, for display.
///
/// The values are quoted where they are text, so that each fits on one line. A value
/// that is or may contain a password is masked, whole or in part. The two can then
/// look the same although the setting changes; see [`Self::is_hidden`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    /// Name of the setting, as in the saved file.
    pub field: String,
    /// Value before the import, `None` if it was not set.
    pub before: Option<String>,
    /// Value after the import.
    pub after: Option<String>,
}

impl FieldChange {
    /// Whether the change is only in what is masked, so that the values shown do not
    /// tell them apart.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.before == self.after
    }
}

/// Why an import leaves a saved connection as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotUpdated {
    /// Another login.
    #[error("it has another login")]
    OtherLogin,
    /// A protocol that keeps the address in its settings.
    #[error("it may be another connection")]
    NoAddress,
    /// The settings of one protocol mean nothing to another.
    #[error("the saved one uses another protocol")]
    OtherProtocol,
    /// A dynamic folder or Group Sync supplies the saved connection, and would undo
    /// the change.
    #[error("a dynamic folder or Group Sync manages the saved one")]
    Managed,
    /// The saved connection already has these settings.
    #[error("nothing differs")]
    Unchanged,
    /// The settings cannot be combined.
    #[error("the settings cannot be combined")]
    Incompatible,
}

/// Returns `saved` with the settings that `imported`, the same connection in a source, brings.
///
/// Updated are the description and the protocol settings. A setting at its default in the
/// import replaces nothing, and the tags are added to the saved ones. Everything else is kept,
/// the address and the login always, because a stored password belongs to them.
///
/// `jump_host` gives the saved id for the jump host id of the import; the saved jump host stays
/// if there is none.
///
/// # Errors
///
/// Returns why `saved` stays as it is.
pub fn update_saved(
    saved: &Connection,
    imported: &Connection,
    jump_host: impl Fn(Uuid) -> Option<Uuid>,
) -> Result<ConnectionUpdate, NotUpdated> {
    if saved.protocol != imported.protocol {
        return Err(NotUpdated::OtherProtocol);
    }
    if saved.is_dynamic || saved.sync_origin_id.is_some() {
        return Err(NotUpdated::Managed);
    }
    let login = |c: &Connection| c.username.clone().filter(|name| !name.is_empty());
    if !has_address(saved) {
        return Err(NotUpdated::NoAddress);
    }
    if login(imported).is_some_and(|name| Some(name) != login(saved)) {
        return Err(NotUpdated::OtherLogin);
    }

    // Every field is named, so that one added to `Connection` does not compile
    // until it is put on one of the two lists.
    let Connection {
        // Updated.
        protocol_config,
        description,
        tags,
        // Kept.
        host: _,
        port: _,
        id: _,
        name: _,
        protocol: _,
        username: _,
        group_id: _,
        environment: _,
        created_at: _,
        updated_at: _,
        automation: _,
        sort_order: _,
        last_connected: _,
        password_source: _,
        kdbx_path_override: _,
        secret_backend: _,
        secret_backend_off: _,
        vault_entry: _,
        vault_entry_off: _,
        network_mode: _,
        fallback_jump_host_ids: _,
        offer_as_jump_host: _,
        domain: _,
        custom_properties: _,
        pre_connect_task: _,
        post_disconnect_task: _,
        wol_config: _,
        local_variables: _,
        log_config: _,
        key_sequence: _,
        window_mode: _,
        remember_window_position: _,
        window_geometry: _,
        skip_port_check: _,
        is_pinned: _,
        pin_order: _,
        icon: _,
        monitoring_config: _,
        activity_monitor_config: _,
        theme_override: _,
        session_recording_enabled: _,
        highlight_rules: _,
        is_dynamic: _,
        retry_config: _,
        knock_sequence: _,
        spa_config: _,
        postpend: _,
        sync_origin_id: _,
    } = imported;

    let mut updated = saved.clone();
    if description.as_ref().is_some_and(|text| !text.is_empty()) {
        updated.description.clone_from(description);
    }
    for tag in tags {
        // The Remmina importer hands the group over as a tag.
        if !tag.starts_with("remmina:") && !updated.tags.contains(tag) {
            updated.tags.push(tag.clone());
        }
    }
    updated.protocol_config =
        merge_protocol(&saved.protocol_config, protocol_config, saved.protocol)
            .ok_or(NotUpdated::Incompatible)?;
    if let Some(id) = imported.jump_host_id().and_then(jump_host) {
        updated.set_jump_host_id(id);
    }

    let changes = changes(saved, &updated).ok_or(NotUpdated::Incompatible)?;
    if changes.is_empty() {
        return Err(NotUpdated::Unchanged);
    }
    updated.touch();
    Ok(ConnectionUpdate {
        connection: updated,
        changes,
    })
}
/// Whether the host and port say where `saved` connects to. For the other protocols
/// the protocol settings do, so two with the same name can have different targets.
fn has_address(saved: &Connection) -> bool {
    !saved.host.is_empty()
        && !matches!(
            saved.protocol,
            ProtocolType::ZeroTrust | ProtocolType::Kubernetes | ProtocolType::Serial
        )
}

/// Returns `saved` with every setting of `file` that is not at its default, except
/// the logins and the jump host.
fn merge_protocol(
    saved: &ProtocolConfig,
    file: &ProtocolConfig,
    protocol: ProtocolType,
) -> Option<ProtocolConfig> {
    let mut merged = object(saved)?;
    let unset = object(&default_protocol_config(protocol))?;
    let file = object(file)?;
    // An SSH config is always read as "public key": without a key that says nothing.
    let brings_key = file.get("key_path").is_some_and(|path| !path.is_null());
    for (key, mut value) in file {
        if key == "auth_method" && value == "public_key" && !brings_key {
            continue;
        }
        if unset.get(&key) == Some(&value)
            || key == "jump_host_id"
            || LOGIN_KEYS.contains(&key.as_str())
        {
            continue;
        }
        if MAP_KEYS.contains(&key.as_str()) {
            if let (Value::Object(file), Some(Value::Object(own))) = (&value, merged.get(&key)) {
                let mut both = own.clone();
                both.extend(file.clone());
                value = Value::Object(both);
            }
        // Any other nested object is one setting: half of each would make no sense.
        } else if let Value::Object(value) = &mut value {
            for login in LOGIN_KEYS {
                match merged.get(&key).and_then(|saved| saved.get(login)) {
                    Some(own) => value.insert(login.to_owned(), own.clone()),
                    None => value.remove(login),
                };
            }
        }
        merged.insert(key, value);
    }
    serde_json::from_value(Value::Object(merged)).ok()
}

fn object(value: &impl serde::Serialize) -> Option<Map<String, Value>> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// The settings that differ, the protocol's own one by one.
fn changes(before: &Connection, after: &Connection) -> Option<Vec<FieldChange>> {
    let flat = |connection: &Connection| {
        let mut fields = object(connection)?;
        if let Some(Value::Object(protocol)) = fields.remove("protocol_config") {
            fields.extend(protocol);
        }
        Some(fields)
    };
    let (before, after) = (flat(before)?, flat(after)?);
    let added = after.keys().filter(|key| !before.contains_key(*key));
    Some(
        before
            .keys()
            .chain(added)
            .filter(|key| before.get(*key) != after.get(*key))
            .map(|key| FieldChange {
                field: key.clone(),
                before: shown(key, before.get(key)),
                after: shown(key, after.get(key)),
            })
            .collect(),
    )
}

/// `value` of the setting `key` as text, with passwords masked; `None` if not set.
fn shown(key: &str, value: Option<&Value>) -> Option<String> {
    value
        .filter(|value| !value.is_null())
        .map(|value| masked(key, value).to_string())
}

fn masked(key: &str, value: &Value) -> Value {
    let hidden = HIDDEN_KEYS.contains(&key);
    match value {
        // Of the options, their names tell what changes.
        Value::Object(map) => map
            .iter()
            .map(|(name, value)| {
                let value = if hidden {
                    Value::from(MASK)
                } else {
                    masked(name, value)
                };
                (name.clone(), value)
            })
            .collect(),
        _ if hidden => Value::from(MASK),
        Value::Array(items) => items.iter().map(|item| masked(key, item)).collect(),
        // One of a few names, of which one is "password".
        Value::String(_) if key == "auth_method" => value.clone(),
        Value::String(text) if holds_login(text) => Value::from(MASK),
        _ => value.clone(),
    }
}

/// Whether `text` may have a password in it: in a URL (`http://user:password@proxy`), in an
/// option that is named after one, or right after a `-p`.
fn holds_login(text: &str) -> bool {
    let in_url = text.split_once("://").is_some_and(|(_, rest)| {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        authority.contains('@')
    });
    let lower = text.to_ascii_lowercase();
    in_url
        || [
            "pass",
            "pwd",
            "secret",
            "token",
            "/p:",
            "/gp:",
            "/assistance:",
        ]
        .iter()
        .any(|part| lower.contains(part))
        || text
            .split_whitespace()
            .any(|word| word.strip_prefix("-p").is_some_and(|rest| !rest.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Environment, PasswordSource, SshAuthMethod, SshConfig};

    fn ssh(name: &str) -> Connection {
        Connection::new_ssh(name.into(), "web.example.com".into(), 22)
    }

    fn config(conn: &mut Connection) -> &mut SshConfig {
        match &mut conn.protocol_config {
            ProtocolConfig::Ssh(config) => config,
            other => panic!("not SSH: {other:?}"),
        }
    }

    #[test]
    fn an_import_brings_only_what_it_holds() {
        let mut saved = ssh("Web");
        saved.username = Some("deploy".into());
        saved.description = Some("mine".into());
        saved.tags = vec!["prod".into()];
        saved.environment = Environment::Production;
        saved.password_source = PasswordSource::Vault;
        config(&mut saved).x11_forwarding = true;
        let mut file = ssh("web");
        file.tags = vec!["remmina:Servers".into(), "linux".into(), "prod".into()];
        config(&mut file).key_path = Some("/k".into());

        config(&mut file).auth_method = SshAuthMethod::PublicKey;

        let mut without = file.clone();
        config(&mut without).key_path = None;
        without.tags.clear();
        assert_eq!(
            update_saved(&saved, &without, |_| None).unwrap_err(),
            NotUpdated::Unchanged
        );

        let update = update_saved(&saved, &file, |_| None).unwrap();
        let mut fields: Vec<&str> = update.changes.iter().map(|c| c.field.as_str()).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["auth_method", "key_path", "tags"]);
        let mut same = update.connection;
        assert_eq!(same.tags, ["prod", "linux"]);
        assert!(config(&mut same).x11_forwarding);
        same.tags.clone_from(&saved.tags);
        same.protocol_config = saved.protocol_config.clone();
        same.updated_at = saved.updated_at;
        assert_eq!(same, saved);
        assert_eq!(
            update_saved(&saved, &ssh("web"), |_| None).unwrap_err(),
            NotUpdated::Unchanged
        );
    }

    #[test]
    fn another_login_protocol_or_owner_is_left_alone() {
        let mut saved = ssh("web");
        saved.username = Some("deploy".into());
        let mut file = saved.clone();
        config(&mut file).key_path = Some("/k".into());
        let refused = |saved: &Connection, file: &Connection| {
            update_saved(saved, file, |_| None).unwrap_err()
        };
        let mut other = file.clone();
        other.username = Some("root".into());
        assert_eq!(refused(&saved, &other), NotUpdated::OtherLogin);
        let rdp = Connection::new_rdp("web".into(), "web.example.com".into(), 22);
        assert_eq!(refused(&saved, &rdp), NotUpdated::OtherProtocol);
        saved.is_dynamic = true;
        assert_eq!(refused(&saved, &file), NotUpdated::Managed);
    }

    #[test]
    fn passwords_are_not_shown() {
        let saved = ssh("web");
        let mut file = saved.clone();
        config(&mut file).startup_command = Some("login hunter2".into());
        let update = update_saved(&saved, &file, |_| None).unwrap();
        assert!(!format!("{:?}", update.changes).contains("hunter2"));
        for text in ["http://me:x@proxy", "/p:x", "--password=x", "-px"] {
            assert!(holds_login(text), "{text}");
        }
        assert!(!holds_login("/home/me/.ssh/id_ed25519"));
        let method = Value::from("password");
        assert_eq!(masked("auth_method", &method), method);
    }
}
