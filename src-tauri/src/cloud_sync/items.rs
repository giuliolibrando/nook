//! What is synchronised: the parts of the configuration as fields, and back.
//!
//! Left out on purpose, because it belongs to one computer: window geometry and monitors, paths
//! of programs and sockets, log folders, fonts, the network's proxy and jump host, and every
//! choice that lowers a protection.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use rustconn_core::config::{AppSettings, ConfigManager, SecretBackendType, SecretSettings};
use rustconn_core::dynamic_folder::stable_subgroup_id;
use rustconn_core::models::{
    Connection, ConnectionGroup, PortForward, PortForwardDirection, ProtocolConfig, Snippet,
};
use rustconn_core::sync::device_sync::{Document, Entity, Fields, LocalEntity, Snapshot, Stamp};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::password_places::{
    Giver, Givers, Places, givers, types_a_variable, used_by_connection, used_by_group,
};
use crate::extras::{SaveScriptInput, delete_script_with_cm, save_script_with_cm};
use crate::inventory::refuse_option_as_destination;
use crate::settings_ext::{load_workspaces_json_with_cm, save_workspaces_json_with_cm};

/// Key of the one entity that holds the preferences.
const SETTINGS_KEY: &str = "settings/preferences";

/// Fields of a connection that are not sent.
const CONNECTION_LOCAL: &[&str] = &[
    "id",
    "updated_at",
    "protocol",
    "last_connected",
    "window_geometry",
    "window_mode",
    "remember_window_position",
    "log_config",
    "kdbx_path_override",
    "is_dynamic",
    "sync_origin_id",
];

/// Fields of a group that are not sent.
const GROUP_LOCAL: &[&str] = &[
    "id",
    "updated_at",
    "expanded",
    "kdbx_path_override",
    "ssh_agent_socket",
    "sync_mode",
    "sync_file",
    "last_synced_at",
    "sync_origin_id",
];

/// Options of a protocol that are not sent: programs, sockets and screens.
const PROTOCOL_LOCAL: &[&str] = &[
    "ssh_agent_socket",
    "monitor_ids",
    "freerdp_client_override",
    "vnc_viewer_override",
    "browser",
    "zoom_level",
];

/// Fields that hold the path of a file. One in the home folder is sent as `~/…`.
const PATHS: &[&str] = &[
    "key_path",
    "ssh_key_path",
    "ssh_key",
    "ca_cert_path",
    "ssh_public_key_file",
    "kubeconfig",
    "local_path",
    "unix_socket_path",
    "working_directory",
];

/// The preferences that are sent, as `section.name`. Anything new stays on its computer until it
/// is added here.
const SETTINGS: &[(&str, &[&str])] = &[
    (
        "ui",
        &[
            "color_scheme",
            "accent_color",
            "language",
            "compact_ui",
            "sidebar_row_margin",
            "sidebar_font_size",
            "environment_labels",
            "environment_colors",
            "tab_title_format",
            "window_title_shows_connection",
            "window_title_shows_path",
            "reveal_session_toolbar_on_hover",
            "session_toolbar_handle_position",
            "show_directional_tab_close",
            "confirm_close_connected_tab",
            "show_split_pane_labels",
            "hide_split_pane_hover_controls",
            "double_click_opens_new_session",
            "auto_hide_sidebar_on_connect",
            "show_welcome_on_startup",
            "workspace_show_monitoring_bar",
            "workspace_hide_sidebar_on_open",
            "screenshot_preview",
            "terminal_passthrough_ctrl",
            "keyboard_passthrough",
            "remote_desktop_auto_capture_shortcuts",
        ],
    ),
    (
        "terminal",
        &[
            "scrollback_lines",
            "color_theme",
            "cursor_shape",
            "cursor_blink",
            "scroll_on_output",
            "scroll_on_keystroke",
            "allow_hyperlinks",
            "mouse_autohide",
            "audible_bell",
            "copy_on_select",
            "disable_app_mouse_capture",
            "wheel_pages_on_alt_screen",
            "right_click_pastes",
            "right_click_menu_when_captured",
            "show_scrollbar",
            "keep_history_on_reconnect",
            "close_on_clean_exit",
        ],
    ),
    (
        "connection",
        &["pre_connect_port_check", "port_check_timeout_secs"],
    ),
    (
        "monitoring",
        &[
            "enabled",
            "interval_secs",
            "show_cpu",
            "show_memory",
            "show_disk",
            "show_network",
            "show_load",
            "show_system_info",
        ],
    ),
    (
        "activity_monitor",
        &["mode", "quiet_period_secs", "silence_timeout_secs"],
    ),
    ("keybindings", &["overrides"]),
];

/// The synchronised files of a configuration folder.
#[derive(Clone)]
pub(super) struct Local {
    pub(super) connections: Vec<Connection>,
    pub(super) groups: Vec<ConnectionGroup>,
    snippets: Vec<Snippet>,
    workspaces: Vec<Value>,
    scripts: BTreeMap<String, String>,
    pub(super) settings: AppSettings,
}

impl Local {
    /// Reads everything. A file that cannot be read is an error: treated as empty, it would look
    /// as if the user had deleted what is in it.
    pub(super) fn load(cm: &ConfigManager) -> Result<Self, String> {
        let workspaces = load_workspaces_json_with_cm(cm)?
            .map(|json| serde_json::from_str(&json))
            .transpose()
            .map_err(|e| format!("Workspaces could not be read: {e}"))?
            .unwrap_or_default();
        Ok(Self {
            connections: cm
                .load_connections()
                .map_err(|e| format!("Failed to load connections: {e}"))?,
            groups: cm
                .load_groups()
                .map_err(|e| format!("Failed to load groups: {e}"))?,
            snippets: cm
                .load_snippets()
                .map_err(|e| format!("Failed to load snippets: {e}"))?,
            workspaces,
            scripts: load_scripts(cm)?,
            settings: cm
                .load_settings()
                .map_err(|e| format!("Settings could not be read: {e}"))?,
        })
    }

    /// Writes the files that differ from `before`.
    pub(super) fn save(&self, cm: &ConfigManager, before: &Self) -> Result<(), String> {
        if self.groups != before.groups {
            cm.save_groups(&self.groups)
                .map_err(|e| format!("Failed to save groups: {e}"))?;
        }
        if self.connections != before.connections {
            cm.save_connections(&self.connections)
                .map_err(|e| format!("Failed to save connections: {e}"))?;
        }
        if self.snippets != before.snippets {
            cm.save_snippets(&self.snippets)
                .map_err(|e| format!("Failed to save snippets: {e}"))?;
        }
        if self.workspaces != before.workspaces {
            save_workspaces_json_with_cm(cm, &Value::from(self.workspaces.clone()).to_string())?;
        }
        for (name, content) in &self.scripts {
            if before.scripts.get(name) != Some(content) {
                let input = SaveScriptInput {
                    id: name.clone(),
                    content: content.clone(),
                    create: false,
                };
                save_script_with_cm(cm, input)?;
            }
        }
        for name in before.scripts.keys() {
            if !self.scripts.contains_key(name) {
                delete_script_with_cm(cm, name)?;
            }
        }
        if self.settings != before.settings {
            cm.save_settings(&self.settings)
                .map_err(|e| format!("Failed to save settings: {e}"))?;
        }
        Ok(())
    }

    /// Replaces ids everywhere they are used, given as they are now and as they should be.
    fn replace_ids(&mut self, ids: &[(Uuid, Uuid)]) -> Result<(), String> {
        fn replaced<T: Serialize + DeserializeOwned>(
            list: &[T],
            ids: &[(Uuid, Uuid)],
        ) -> Result<Vec<T>, String> {
            let failed = |e: serde_json::Error| format!("Connections could not be matched: {e}");
            let mut text = serde_json::to_string(list).map_err(failed)?;
            for (old, new) in ids {
                text = text.replace(&old.to_string(), &new.to_string());
            }
            serde_json::from_str(&text).map_err(failed)
        }
        if !ids.is_empty() {
            self.connections = replaced(&self.connections, ids)?;
            self.groups = replaced(&self.groups, ids)?;
            self.workspaces = replaced(&self.workspaces, ids)?;
        }
        Ok(())
    }
}

/// The scripts by file name, without those Nook does not list.
fn load_scripts(cm: &ConfigManager) -> Result<BTreeMap<String, String>, String> {
    let dir = cm.config_dir().join("scripts");
    crate::extras::load_scripts_with_cm(cm)
        .into_iter()
        .map(|script| {
            std::fs::read_to_string(dir.join(&script.id))
                .map(|content| (script.id.clone(), content))
                .map_err(|e| format!("The script {} could not be read: {e}", script.id))
        })
        .collect()
}

/// Whether passwords in this kind of vault stay on the computer unless Nook sends them.
pub(super) const fn is_machine_vault(backend: SecretBackendType) -> bool {
    matches!(
        backend,
        SecretBackendType::LibSecret
            | SecretBackendType::MacOsKeychain
            | SecretBackendType::EncryptedFile
            | SecretBackendType::PortableEncryptedFile
    )
}

fn stamp_of(time: DateTime<Utc>) -> Stamp {
    time.timestamp_micros()
}

fn time_of(stamp: Stamp) -> DateTime<Utc> {
    DateTime::from_timestamp_micros(stamp).unwrap_or_else(Utc::now)
}

pub(super) fn fields_of<T: Serialize>(item: &T, left_out: &[&str]) -> Fields {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(item) else {
        return Fields::new();
    };
    fields.retain(|name, value| !value.is_null() && !left_out.contains(&name.as_str()));
    fields
}

/// Applies `change` to every path in `value`, however deep.
fn change_paths(value: &mut Value, change: &impl Fn(&str) -> Option<String>) {
    match value {
        Value::Object(map) => {
            for (name, inner) in map {
                match inner {
                    Value::String(path) if PATHS.contains(&name.as_str()) => {
                        if let Some(changed) = change(path) {
                            *path = changed;
                        }
                    }
                    // Its paths are on the server that `kubectl` runs on.
                    _ if name == "kubernetes" && inner["host"].is_string() => {}
                    _ => change_paths(inner, change),
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|v| change_paths(v, change)),
        _ => {}
    }
}

pub(super) fn shorten_home(path: &str) -> Option<String> {
    let rest = Path::new(path).strip_prefix(dirs::home_dir()?).ok()?;
    (!rest.as_os_str().is_empty()).then(|| format!("~/{}", rest.display()).replace('\\', "/"))
}

fn expand_home(path: &str) -> Option<String> {
    // Another computer may have written it, so both separators count here.
    let rest = path
        .strip_prefix("~/")
        .or_else(|| path.strip_prefix("~\\"))?;
    Some(dirs::home_dir()?.join(rest).to_string_lossy().into_owned())
}

/// Whether a reply types, as plain text, what a prompt for a password asks for.
fn replies_with_a_password(rules: Option<&Value>) -> bool {
    let text = |rule: &Value, name: &str| {
        let text = rule.get(name).and_then(Value::as_str);
        text.unwrap_or_default().to_lowercase()
    };
    rules.and_then(Value::as_array).is_some_and(|rules| {
        rules.iter().any(|rule| {
            // Without the first letter, which a pattern often has as `[Pp]`.
            let asks = [
                "assw",
                "assphrase",
                "asscode",
                "ecret",
                "oken",
                "pin",
                "ennwort",
                "ontrase",
            ];
            let (pattern, reply) = (text(rule, "pattern"), text(rule, "response"));
            let typed = reply.replace("\\n", "").replace("\\r", "");
            asks.iter().any(|word| pattern.contains(word))
                && !reply.contains("${")
                && !matches!(typed.trim(), "" | "y" | "n" | "yes" | "no")
        })
    })
}

/// Empties the values marked as secret in `list`, by the field that marks them.
fn empty_secrets(list: &mut Value, is_secret: impl Fn(&Value) -> bool) {
    let items: Box<dyn Iterator<Item = &mut Value>> = match list {
        Value::Object(map) => Box::new(map.values_mut()),
        Value::Array(items) => Box::new(items.iter_mut()),
        _ => return,
    };
    for item in items {
        if is_secret(item)
            && let Some(value) = item.get_mut("value")
        {
            *value = json!("");
        }
    }
}

fn is_secret_variable(item: &Value) -> bool {
    item["is_secret"] == json!(true)
}

fn is_secret_property(item: &Value) -> bool {
    item["property_type"] == json!("protected")
}

/// Puts the secret values of this computer back into `incoming`.
fn fill_secrets(incoming: &mut Value, own: &Value, is_secret: impl Fn(&Value) -> bool) {
    let own: BTreeMap<&str, &Value> = match own {
        Value::Object(map) => map.values().collect::<Vec<_>>(),
        Value::Array(items) => items.iter().collect(),
        _ => return,
    }
    .into_iter()
    .filter_map(|item| Some((item["name"].as_str()?, item.get("value")?)))
    .collect();
    let items: Box<dyn Iterator<Item = &mut Value>> = match incoming {
        Value::Object(map) => Box::new(map.values_mut()),
        Value::Array(items) => Box::new(items.iter_mut()),
        _ => return,
    };
    for item in items {
        if is_secret(item)
            && let Some(value) = item["name"].as_str().and_then(|name| own.get(name))
        {
            item["value"] = (*value).clone();
        }
    }
}

/// What a dynamic folder keeps for this computer only.
const FOLDER_LOCAL: &[&str] = &[
    "last_refreshed_at",
    "last_error",
    "applied_variables",
    "applied_devices",
];

/// The settings that a dynamic folder has for the sessions of its connections.
fn sessions_in(folder: &mut Fields) -> impl Iterator<Item = &mut Value> {
    folder
        .iter_mut()
        .filter(|(name, _)| matches!(name.as_str(), "kubernetes" | "proxmox" | "docker" | "mesh"))
        .filter_map(|(_, source)| source.get_mut("session"))
        .filter(|session| session.is_object())
}

/// Puts what this computer keeps of a dynamic folder back into `incoming`.
fn fill_folder(incoming: &mut Value, own: &Value) {
    let (Value::Object(incoming), Value::Object(mut own)) = (incoming, own.clone()) else {
        return;
    };
    for name in FOLDER_LOCAL {
        match own.get(*name) {
            Some(value) => incoming.insert((*name).to_string(), value.clone()),
            None => incoming.remove(*name),
        };
    }
    for (session, own) in sessions_in(incoming).zip(sessions_in(&mut own)) {
        if let Some(variables) = session.get_mut("local_variables") {
            fill_secrets(variables, &own["local_variables"], is_secret_variable);
        }
        if let Some(properties) = session.get_mut("custom_properties") {
            fill_secrets(properties, &own["custom_properties"], is_secret_property);
        }
        // It is always there, unless the other computer kept it for a password in it.
        if session.get("automation").is_none()
            && let Some(automation) = own.get("automation")
        {
            session["automation"] = automation.clone();
        }
    }
}

/// Turns what this computer keeps in a connection or a group into what is sent.
fn prepare(fields: &mut Fields, secrets: &SecretSettings) -> BTreeSet<String> {
    let mut kept = BTreeSet::new();
    // The choice of a vault that the other computers cannot have.
    let machine_vault = fields
        .get("secret_backend")
        .and_then(|id| serde_json::from_value::<Uuid>(id.clone()).ok())
        .and_then(|id| secrets.backend_profiles.iter().find(|p| p.id == id))
        .is_some_and(|p| is_machine_vault(p.settings.preferred_backend));
    if machine_vault {
        kept.insert("secret_backend".to_string());
        kept.insert("secret_backend_off".to_string());
    }
    let automation = fields.get("automation").and_then(|a| a.get("expect_rules"));
    if replies_with_a_password(automation) {
        kept.insert("automation".to_string());
    }
    if replies_with_a_password(fields.get("expect_rules")) {
        kept.insert("expect_rules".to_string());
    }
    let has_key =
        |spa: &Value| spa.get("rijndael_key_ref").is_some() || spa.get("hmac_key_ref").is_some();
    if fields.get("spa_config").is_some_and(has_key) {
        kept.insert("spa_config".to_string());
    }
    fields.retain(|name, _| !kept.contains(name));

    if let Some(variables) = fields.get_mut("local_variables") {
        empty_secrets(variables, is_secret_variable);
    }
    if let Some(properties) = fields.get_mut("custom_properties") {
        empty_secrets(properties, is_secret_property);
    }
    if let Some(Value::Object(protocol)) = fields.get_mut("protocol_config") {
        protocol.retain(|name, _| !PROTOCOL_LOCAL.contains(&name.as_str()));
    }
    if let Some(Value::Object(folder)) = fields.get_mut("dynamic_folder") {
        folder.retain(|name, _| !FOLDER_LOCAL.contains(&name.as_str()));
        for session in sessions_in(folder) {
            if let Some(variables) = session.get_mut("local_variables") {
                empty_secrets(variables, is_secret_variable);
            }
            if let Some(properties) = session.get_mut("custom_properties") {
                empty_secrets(properties, is_secret_property);
            }
            if replies_with_a_password(session.pointer("/automation/expect_rules"))
                && let Value::Object(session) = session
            {
                session.remove("automation");
            }
        }
    }
    let mut all = Value::Object(std::mem::take(fields));
    change_paths(&mut all, &shorten_home);
    if let Value::Object(shortened) = all {
        *fields = shortened;
    }
    kept
}

/// Whether a refresh made the group. Every computer makes its own.
fn is_refreshed(group: &ConnectionGroup) -> bool {
    group
        .parent_id
        .is_some_and(|parent| stable_subgroup_id(parent, &group.name) == group.id)
}

/// `id`, or the nearest group around it that is sent.
fn sent_group(mut id: Option<Uuid>, groups: &[ConnectionGroup]) -> Option<Uuid> {
    let mut seen = HashSet::new();
    while let Some(group) = id
        .filter(|id| seen.insert(*id))
        .and_then(|id| groups.iter().find(|g| g.id == id))
        .filter(|g| is_refreshed(g))
    {
        id = group.parent_id;
    }
    id
}

fn connection_entity(connection: &Connection, local: &Local) -> LocalEntity {
    let mut data = fields_of(connection, CONNECTION_LOCAL);
    match sent_group(connection.group_id, &local.groups) {
        Some(id) => data.insert("group_id".into(), json!(id)),
        None => data.remove("group_id"),
    };
    let kept = prepare(&mut data, &local.settings.secrets);
    LocalEntity {
        data,
        kept,
        updated_at: Some(stamp_of(connection.updated_at)),
    }
}

fn group_entity(group: &ConnectionGroup, local: &Local) -> LocalEntity {
    let mut data = fields_of(group, GROUP_LOCAL);
    match sent_group(group.parent_id, &local.groups) {
        Some(id) => data.insert("parent_id".into(), json!(id)),
        None => data.remove("parent_id"),
    };
    let kept = prepare(&mut data, &local.settings.secrets);
    LocalEntity {
        data,
        kept,
        updated_at: Some(stamp_of(group.updated_at)),
    }
}

fn snippet_entity(snippet: &Snippet) -> LocalEntity {
    LocalEntity {
        data: fields_of(snippet, &["id", "updated_at"]),
        updated_at: Some(stamp_of(snippet.updated_at)),
        ..LocalEntity::default()
    }
}

fn settings_fields(settings: &AppSettings) -> Fields {
    let mut fields = Fields::new();
    let Ok(all) = serde_json::to_value(settings) else {
        return fields;
    };
    for (section, names) in SETTINGS {
        for name in *names {
            if let Some(value) = all[section].get(name).filter(|v| !v.is_null()) {
                fields.insert(format!("{section}.{name}"), value.clone());
            }
        }
    }
    fields.insert("highlight_rules".into(), json!(settings.highlight_rules));
    fields.insert(
        "highlight_builtin_defaults_disabled".into(),
        json!(settings.highlight_builtin_defaults_disabled),
    );
    fields
}

/// `settings` with the preferences of `entity`.
fn settings_with(settings: &AppSettings, entity: &Entity) -> Result<AppSettings, String> {
    fn change<T: Serialize + DeserializeOwned>(
        target: &mut T,
        section: &str,
        names: &[&str],
        entity: &Entity,
    ) -> Result<(), serde_json::Error> {
        let mut value = serde_json::to_value(&*target)?;
        for name in names {
            let key = format!("{section}.{name}");
            // Only what some computer had an opinion on.
            if entity.names().any(|n| *n == key) {
                value[*name] = entity.get(&key).cloned().unwrap_or(Value::Null);
            }
        }
        *target = serde_json::from_value(value)?;
        Ok(())
    }
    let mut new = settings.clone();
    let mut apply = || -> Result<(), serde_json::Error> {
        for (section, names) in SETTINGS {
            match *section {
                "ui" => change(&mut new.ui, section, names, entity)?,
                "terminal" => change(&mut new.terminal, section, names, entity)?,
                "connection" => change(&mut new.connection, section, names, entity)?,
                "monitoring" => change(&mut new.monitoring, section, names, entity)?,
                "activity_monitor" => {
                    change(&mut new.activity_monitor, section, names, entity)?;
                }
                _ => change(&mut new.keybindings, section, names, entity)?,
            }
        }
        if let Some(rules) = entity.get("highlight_rules") {
            new.highlight_rules = serde_json::from_value(rules.clone())?;
        }
        if let Some(disabled) = entity.get("highlight_builtin_defaults_disabled") {
            new.highlight_builtin_defaults_disabled = serde_json::from_value(disabled.clone())?;
        }
        Ok(())
    };
    apply().map_err(|e| e.to_string())?;
    Ok(new)
}

pub(super) fn is_settings(key: &str) -> bool {
    key == SETTINGS_KEY
}

/// Everything of `local` that is sent.
pub(super) fn snapshot(local: &Local, with_settings: bool) -> Snapshot {
    let mut all = Snapshot::new();
    for connection in local.connections.iter().filter(|c| !c.is_dynamic) {
        let entity = connection_entity(connection, local);
        all.insert(format!("connection/{}", connection.id), entity);
    }
    for group in local.groups.iter().filter(|g| !is_refreshed(g)) {
        all.insert(format!("group/{}", group.id), group_entity(group, local));
    }
    for snippet in &local.snippets {
        all.insert(format!("snippet/{}", snippet.id), snippet_entity(snippet));
    }
    for workspace in &local.workspaces {
        if let Some(id) = workspace["id"].as_str() {
            let data = fields_of(workspace, &["id"]);
            let entity = LocalEntity {
                data,
                ..LocalEntity::default()
            };
            all.insert(format!("workspace/{id}"), entity);
        }
    }
    for (name, content) in &local.scripts {
        let data = Fields::from_iter([("content".to_string(), json!(content))]);
        let entity = LocalEntity {
            data,
            ..LocalEntity::default()
        };
        all.insert(format!("script/{name}"), entity);
    }
    if with_settings {
        let entity = LocalEntity {
            data: settings_fields(&local.settings),
            ..LocalEntity::default()
        };
        all.insert(SETTINGS_KEY.to_string(), entity);
    }
    all
}

/// Something a connection or a folder does by itself, here or on the server, or a part of this
/// computer it opens to the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AutomaticCommand {
    /// When it runs; the page has a text for each.
    pub(crate) when: String,
    pub(crate) command: String,
}

/// The options of `ssh` that cannot make it run a program, read another file, go to another server,
/// trust one it does not know, or give away something of this computer.
const HARMLESS_SSH_OPTIONS: &[&str] = &[
    "addressfamily",
    "batchmode",
    "casignaturealgorithms",
    "ciphers",
    "compression",
    "connectionattempts",
    "connecttimeout",
    "escapechar",
    "exitonforwardfailure",
    "fingerprinthash",
    "gssapiauthentication",
    "identitiesonly",
    "ipqos",
    "kbdinteractiveauthentication",
    "kexalgorithms",
    "loglevel",
    "macs",
    "numberofpasswordprompts",
    "passwordauthentication",
    "preferredauthentications",
    "pubkeyacceptedalgorithms",
    "pubkeyacceptedkeytypes",
    "pubkeyauthentication",
    "rekeylimit",
    "requesttty",
    "serveralivecountmax",
    "serveraliveinterval",
    "tcpkeepalive",
    "visualhostkey",
];

/// Whether the user has to see an option of `ssh`, which is so for any that is not known here.
fn is_risky_ssh_option(name: &str, value: &str) -> bool {
    !HARMLESS_SSH_OPTIONS.contains(&name.to_lowercase().as_str())
        || value.contains(char::is_control)
}

/// The value that the options of `ssh` in `protocol` give to `wanted`, however it is written.
fn ssh_option(protocol: Option<&Value>, wanted: &str) -> Option<String> {
    let options = protocol?.get("custom_options")?.as_object()?;
    let values = options.iter().filter_map(|(name, value)| {
        let line = format!("{name}={}", value.as_str().unwrap_or_default());
        let (name, value) = line
            .trim_start()
            .split_once(|c: char| c == '=' || c.is_whitespace())?;
        let value = value.trim_matches(|c: char| c == '=' || c == '"' || c.is_whitespace());
        (name.eq_ignore_ascii_case(wanted) && !value.is_empty()).then(|| value.to_string())
    });
    // `ssh` uses the first of several, which here have no order.
    let values: BTreeSet<String> = values.collect();
    (!values.is_empty()).then(|| Vec::from_iter(values).join(", "))
}

/// What a connection or a folder runs without being asked.
pub(crate) fn commands_of<T: Serialize>(item: &T) -> Vec<AutomaticCommand> {
    automatic_commands(&fields_of(item, &[]))
}

/// What the entity runs without being asked, and what decides how that runs.
fn automatic_commands(fields: &Fields) -> Vec<AutomaticCommand> {
    let mut found = listed_commands(fields);
    let gets_variables =
        |c: &AutomaticCommand| matches!(c.when.as_str(), "before_connect" | "after_disconnect");
    let client = fields.get("protocol_config").map(|p| &p["type"]);
    let is_run_with_them =
        client.is_some_and(|t| *t == json!("Kubernetes") || *t == json!("ZeroTrust"));
    let mut more = Vec::new();
    if is_run_with_them || found.iter().any(gets_variables) {
        let variables = plain_variables(fields.get("local_variables"));
        more.extend(variables.into_iter().map(|v| ("variables", v)));
    }
    let log = fields
        .get("log_config")
        .and_then(|l| l["path_template"].as_str());
    if let Some(path) = log.filter(|path| crate::leaves_log_folder(path)) {
        more.push(("log", path.to_string()));
    }
    for (when, command) in more {
        found.push(AutomaticCommand {
            when: when.to_string(),
            command,
        });
    }
    found
}

/// The variables of a session as `name=value`, without the secret values.
fn plain_variables(variables: Option<&Value>) -> Vec<String> {
    let variables = variables.and_then(Value::as_object);
    let text = |variable: &Value| {
        let name = variable["name"].as_str().unwrap_or_default();
        let value = variable["value"].as_str();
        let value = value.filter(|_| !is_secret_variable(variable));
        format!("{name}={}", value.unwrap_or("•••"))
    };
    variables
        .into_iter()
        .flat_map(|v| v.values())
        .map(text)
        .collect()
}

/// The commands in the fields of the entity.
fn listed_commands(fields: &Fields) -> Vec<AutomaticCommand> {
    let mut found = Vec::new();
    let mut in_sessions = Vec::new();
    let mut add = |when: &str, command: Option<&Value>| {
        let command = match command {
            None | Some(Value::Null) => return,
            Some(Value::String(text)) => text.clone(),
            Some(Value::Array(list)) if list.is_empty() => return,
            Some(Value::Array(list)) => list
                .iter()
                .map(|v| {
                    v.as_str()
                        .map_or_else(|| v.to_string(), ToString::to_string)
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Some(other) => other.to_string(),
        };
        if !command.trim().is_empty() {
            found.push(AutomaticCommand {
                when: when.to_string(),
                command,
            });
        }
    };
    let task = |name: &str| fields.get(name).and_then(|t| t.get("command"));
    add("before_connect", task("pre_connect_task"));
    add("after_disconnect", task("post_disconnect_task"));
    add(
        "password",
        fields.get("password_source").and_then(|s| s.get("script")),
    );
    if let Some(folder) = fields.get("dynamic_folder") {
        add("folder", folder.get("script"));
        let kubernetes = folder.get("kubernetes");
        // A kubeconfig may name a program that gives the login.
        for name in ["kubectl", "kubeconfig", "environment"] {
            add("folder", kubernetes.and_then(|k| k.get(name)));
        }
        let session = kubernetes.and_then(|k| k.get("session"));
        // `kubectl` runs with them, and one like `PATH` decides which programs it finds.
        for variable in plain_variables(session.and_then(|s| s.get("local_variables"))) {
            add("folder", Some(&json!(variable)));
        }
        let others = ["proxmox", "docker", "mesh"]
            .map(|kind| folder.get(kind).and_then(|source| source.get("session")));
        let sessions = others.into_iter().chain([session]).flatten();
        in_sessions.extend(
            sessions
                .filter_map(Value::as_object)
                .flat_map(automatic_commands),
        );
    }
    if let Some(protocol) = fields.get("protocol_config") {
        add("connect", protocol.get("proxy_command"));
        add("connect", protocol.get("custom_args"));
        add("connect", protocol.get("pkcs11_provider"));
        add("connect", protocol.get("kubeconfig"));
        add("share", protocol.get("shared_folders"));
        for (name, option) in [
            ("agent_forwarding", "ForwardAgent yes"),
            ("x11_forwarding", "ForwardX11 yes"),
        ] {
            if protocol[name] == json!(true) {
                add("share", Some(&json!(option)));
            }
        }
        for forward in protocol["port_forwards"].as_array().into_iter().flatten() {
            let forward = serde_json::from_value::<PortForward>(forward.clone());
            if let Ok(forward) = forward
                && forward.direction == PortForwardDirection::Remote
            {
                let option = forward.to_ssh_arg().join(" ");
                add("share", Some(&json!(option)));
            }
        }
        // Of a custom command: the settings of a provider are beside those of the protocol.
        add("connect", protocol.get("command_template"));
        add("login", protocol.get("startup_command"));
        if let Some(Value::Object(options)) = protocol.get("custom_options") {
            for (name, value) in options {
                let value = value.as_str().unwrap_or_default();
                // Without a value it is not used.
                if !value.is_empty() && is_risky_ssh_option(name, value) {
                    add("connect", Some(&json!(format!("{name} {value}"))));
                }
            }
        }
    }
    let automation = fields.get("automation");
    for source in [automation, Some(&Value::Object(fields.clone()))] {
        let get = |name: &str| source.and_then(|s| s.get(name));
        add("login", get("post_login_scripts"));
        add("login", get("auto_scripts"));
        if let Some(Value::Array(rules)) = get("expect_rules") {
            for rule in rules {
                add("reply", rule.get("response"));
            }
        }
    }
    add("login", fields.get("key_sequence"));
    add("login", fields.get("postpend"));
    // The variables of a cluster are there already.
    in_sessions.retain(|c| c.when != "variables" || !found.iter().any(|f| f.command == c.command));
    found.extend(in_sessions);
    found
}

/// For [`destination`] and [`folder_servers`] when the jump host needs no name.
pub(super) const fn no_names(_: &str) -> Option<String> {
    None
}

/// Where a connection leads, for the user: its protocol, address and jump host, which `name_of`
/// finds by its id.
pub(super) fn destination(fields: &Fields, name_of: &dyn Fn(&str) -> Option<String>) -> String {
    let text = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let protocol = fields.get("protocol_config");
    let of_protocol = |name: &str| text(protocol.and_then(|p| p.get(name)));
    // `ssh` goes where its options say, whatever the address is.
    let part = |option: &str, own: &str| {
        ssh_option(protocol, option).unwrap_or_else(|| text(fields.get(own)))
    };
    let mut shown = format!(
        "{} {}:{}",
        of_protocol("type").to_uppercase(),
        part("hostname", "host"),
        part("port", "port")
    );
    let jump = of_protocol("jump_host_id");
    let jump = name_of(&jump).unwrap_or(jump);
    for jump in [jump, of_protocol("proxy_jump")] {
        if !jump.is_empty() {
            shown.push_str(" via ");
            shown.push_str(&jump);
        }
    }
    shown
}

/// The servers that a folder logs in to for its list, or the private network whose devices get its
/// login.
pub(super) fn folder_servers(fields: &Fields, name_of: &dyn Fn(&str) -> Option<String>) -> String {
    let folder = fields.get("dynamic_folder");
    let servers = ["proxmox", "docker", "kubernetes"]
        .into_iter()
        .filter_map(|kind| {
            let server = folder?.get(kind)?;
            let host = server.get("host")?.as_str()?;
            let port = server.get("port").and_then(Value::as_u64).unwrap_or(22);
            Some(format!("{} {host}:{port}", kind.to_uppercase()))
        });
    let network = folder
        .and_then(|f| f.pointer("/mesh/network")?.as_str())
        .map(str::to_uppercase);
    let mut shown = servers.chain(network).collect::<Vec<_>>().join(", ");
    let jump = fields.get("ssh_jump_host_id").and_then(Value::as_str);
    if let Some(jump) = jump.filter(|_| !shown.is_empty()) {
        shown.push_str(" via ");
        shown.push_str(&name_of(jump).unwrap_or_else(|| jump.to_string()));
    }
    shown
}

/// Whether the replies of an item type something that this computer does not send: a password
/// written in them, or the value of a variable. `own` is the item with all its fields.
fn types_a_secret(own: &Fields, sent: &LocalEntity) -> bool {
    let is_kept = ["automation", "expect_rules"]
        .iter()
        .any(|name| sent.kept.contains(*name));
    let rules = own.get("automation").and_then(|a| a.get("expect_rules"));
    is_kept || types_a_variable(rules) || types_a_variable(own.get("expect_rules"))
}

/// What is asked about the saved passwords that an item of the list would use when it arrives.
struct PasswordCheck<'a> {
    places: &'a Places,
    doc: &'a Document,
    /// The groups as they were, as they are now, and as `doc` has them.
    before: Givers,
    now: Givers,
    arriving: Givers,
}

impl<'a> PasswordCheck<'a> {
    fn new(places: &'a Places, doc: &'a Document, local: &Local, now: &[ConnectionGroup]) -> Self {
        let id_of = |key: &str| key.trim_start_matches("group/").to_string();
        Self {
            places,
            doc,
            before: givers(&local.groups),
            now: givers(now),
            arriving: entities(doc, "group")
                .map(|(key, entity)| (id_of(key), Giver::new(&all_fields(entity))))
                .collect(),
        }
    }

    fn name_of(&self, id: &str) -> Option<String> {
        let entity = self.doc.entities.get(&format!("connection/{id}"))?;
        Some(entity.get("name")?.as_str()?.to_string())
    }

    fn connection(
        &self,
        id: &str,
        own: Option<&Fields>,
        arriving: &Fields,
        types_secret: bool,
    ) -> Option<AutomaticCommand> {
        let used = used_by_connection(id, arriving, &self.now);
        let own = own.map(|own| (own, used_by_connection(id, own, &self.before)));
        let own = own.as_ref().map(|(own, used)| (*own, used));
        let name_of = |id: &str| self.name_of(id);
        self.places
            .question(own, (arriving, &used), types_secret, &name_of)
    }

    /// The groups are not all there yet, so both those of now and those that arrive count.
    fn group(
        &self,
        id: &str,
        own: Option<&Fields>,
        arriving: &Fields,
        types_secret: bool,
    ) -> Vec<AutomaticCommand> {
        let changes = own.is_some_and(|own| {
            ["parent_id", "password_source"]
                .iter()
                .any(|field| own.get(*field) != arriving.get(*field))
        });
        if !changes && !arriving.contains_key("dynamic_folder") {
            return Vec::new();
        }
        let used = |groups: &Givers| {
            let mut around = groups.clone();
            around.insert(id.to_string(), Giver::new(arriving));
            used_by_group(Some(id), &around)
        };
        let before = used_by_group(Some(id), &self.before);
        let name = arriving.get("name").and_then(Value::as_str);
        let name_of = |id: &str| self.name_of(id);
        let mut found: Vec<AutomaticCommand> = Vec::new();
        for groups in [&self.now, &self.arriving] {
            let used = used(groups);
            let of_members = changes
                .then(|| {
                    self.places
                        .question_of_group(name.unwrap_or(id), &before, &used)
                })
                .flatten();
            let of_folder = arriving.contains_key("dynamic_folder").then(|| {
                let own = own.map(|own| (own, &before));
                self.places
                    .question(own, (arriving, &used), types_secret, &name_of)
            });
            for asked in of_members.into_iter().chain(of_folder.flatten()) {
                if !found.contains(&asked) {
                    found.push(asked);
                }
            }
        }
        found
    }
}

fn all_fields(entity: &Entity) -> Fields {
    entity
        .fields()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// An entity that waits until the user has seen what it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Waiting {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) commands: Vec<AutomaticCommand>,
}

/// The names of what a merge changed on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Changes {
    pub(crate) added: Vec<String>,
    pub(crate) updated: Vec<String>,
    pub(crate) deleted: Vec<String>,
}

impl Changes {
    pub(super) const fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.deleted.is_empty()
    }
}

/// The content of scripts by name. The case of a name is ignored, as many file systems do.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct KnownScripts(BTreeMap<String, String>);

impl KnownScripts {
    /// Adds the scripts of this computer.
    pub(super) fn note(&mut self, local: &Local) {
        let scripts = local.scripts.iter();
        self.0
            .extend(scripts.map(|(name, content)| (name.to_lowercase(), content.clone())));
    }

    fn get(&self, name: &str) -> Option<&String> {
        self.0.get(&name.to_lowercase())
    }
}

/// Which automatic commands are allowed, and where the saved passwords go already.
pub(super) struct Trust<'a> {
    pub(super) all: bool,
    pub(super) approved: &'a BTreeMap<String, Vec<AutomaticCommand>>,
    pub(super) places: &'a Places,
    pub(super) scripts: &'a KnownScripts,
}

/// What [`apply`] did.
pub(super) struct Applied {
    pub(super) local: Local,
    pub(super) changes: Changes,
    pub(super) waiting: Vec<Waiting>,
    /// Entities this version of Nook does not understand.
    pub(super) refused: Vec<String>,
}

impl Applied {
    pub(super) fn nothing(local: Local) -> Self {
        Self {
            local,
            changes: Changes::default(),
            waiting: Vec::new(),
            refused: Vec::new(),
        }
    }
}

/// Turns `entity` into an item. `own` is the item here with what it sends; its other fields stay.
fn build<T: DeserializeOwned>(
    entity: &Entity,
    own: Option<(Fields, &LocalEntity)>,
    fixed: &[(&str, Value)],
) -> Result<T, String> {
    let (mut fields, sent) =
        own.map_or_else(|| (Fields::new(), None), |(raw, sent)| (raw, Some(sent)));
    for name in entity.names() {
        let value = entity.get(name);
        if let Some(sent) = sent
            && (sent.kept.contains(name) || sent.data.get(name) == value)
        {
            continue;
        }
        let Some(value) = value else {
            fields.remove(name);
            continue;
        };
        let mut value = json!({ name.as_str(): value });
        change_paths(&mut value, &expand_home);
        let mut value = value[name.as_str()].take();
        if let Some(old) = fields.get(name) {
            match name.as_str() {
                "local_variables" => fill_secrets(&mut value, old, is_secret_variable),
                "custom_properties" => fill_secrets(&mut value, old, is_secret_property),
                "dynamic_folder" => fill_folder(&mut value, old),
                "protocol_config" if old["type"] == value["type"] => {
                    for name in PROTOCOL_LOCAL {
                        if let Some(own) = old.get(name) {
                            value[*name] = own.clone();
                        }
                    }
                }
                _ => {}
            }
        } else if name == "dynamic_folder" {
            fill_folder(&mut value, &json!({}));
        }
        fields.insert(name.clone(), value);
    }
    for (name, value) in fixed {
        fields.insert((*name).to_string(), value.clone());
    }
    if let Some(protocol) = fields.get("protocol_config") {
        let config: ProtocolConfig =
            serde_json::from_value(protocol.clone()).map_err(|e| e.to_string())?;
        fields.insert("protocol".into(), json!(config.protocol_type()));
    }
    serde_json::from_value(Value::Object(fields)).map_err(|e| e.to_string())
}

/// The kinds of entity that are a list of items with an id and the time of the last change.
trait Item: Serialize + DeserializeOwned + Clone + PartialEq {
    const KIND: &'static str;
    fn id(&self) -> Uuid;
    fn name(&self) -> &str;
    fn sent(&self, local: &Local) -> LocalEntity;
    fn updated_at(&mut self) -> &mut DateTime<Utc>;
    fn check(&self) -> Result<(), String>;
}

impl Item for Connection {
    const KIND: &'static str = "connection";
    fn id(&self) -> Uuid {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sent(&self, local: &Local) -> LocalEntity {
        connection_entity(self, local)
    }
    fn updated_at(&mut self) -> &mut DateTime<Utc> {
        &mut self.updated_at
    }
    fn check(&self) -> Result<(), String> {
        ConfigManager::validate_connection(self).map_err(|e| e.to_string())?;
        refuse_option_as_destination(&self.host, self.username.as_deref())
    }
}

impl Item for ConnectionGroup {
    const KIND: &'static str = "group";
    fn id(&self) -> Uuid {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sent(&self, local: &Local) -> LocalEntity {
        group_entity(self, local)
    }
    fn updated_at(&mut self) -> &mut DateTime<Utc> {
        &mut self.updated_at
    }
    fn check(&self) -> Result<(), String> {
        ConfigManager::validate_group(self).map_err(|e| e.to_string())
    }
}

impl Item for Snippet {
    const KIND: &'static str = "snippet";
    fn id(&self) -> Uuid {
        self.id
    }
    fn name(&self) -> &str {
        &self.name
    }
    fn sent(&self, _: &Local) -> LocalEntity {
        snippet_entity(self)
    }
    fn updated_at(&mut self) -> &mut DateTime<Utc> {
        &mut self.updated_at
    }
    fn check(&self) -> Result<(), String> {
        ConfigManager::validate_snippet(self).map_err(|e| e.to_string())
    }
}

/// Brings one list to what `doc` says.
fn apply_list<T: Item>(
    list: &mut Vec<T>,
    doc: &Document,
    local: &Local,
    trust: &Trust,
    out: &mut Applied,
) {
    let key_of = |item: &T| format!("{}/{}", T::KIND, item.id());
    list.retain(|item| !doc.deleted.contains_key(&key_of(item)));
    // Those of the groups have been taken out for this, and are as they were.
    let now = if T::KIND == "connection" {
        &out.local.groups
    } else {
        &local.groups
    };
    let check = PasswordCheck::new(trust.places, doc, local, now);
    for (key, entity) in entities(doc, T::KIND) {
        let name = entity.get("name").and_then(Value::as_str);
        let name = name.unwrap_or(key).to_string();
        let position = list.iter().position(|item| key_of(item) == *key);
        let sent = position.map(|i| list[i].sent(local));

        let known = sent.as_ref().map(|s| automatic_commands(&s.data));
        let known = known.unwrap_or_default();
        let approved = trust.approved.get(key);
        let mut arriving = all_fields(entity);
        if let Some(sent) = &sent {
            arriving.retain(|name, _| !sent.kept.contains(name));
        }
        let mut commands = automatic_commands(&arriving);
        let raw = position.map(|i| fields_of(&list[i], &[]));
        let own = raw.as_ref().zip(sent.as_ref());
        let types_secret = own.is_some_and(|(raw, sent)| types_a_secret(raw, sent));
        let before = sent.as_ref().map(|s| &s.data);
        let id = key.split_once('/').map_or("", |(_, id)| id);
        match T::KIND {
            "connection" => commands.extend(check.connection(id, before, &arriving, types_secret)),
            "group" => commands.extend(check.group(id, before, &arriving, types_secret)),
            _ => {}
        }
        let allowed = |c: &AutomaticCommand| {
            known.contains(c) || approved.is_some_and(|list| list.contains(c))
        };
        if !trust.all && !commands.iter().all(allowed) {
            out.waiting.push(Waiting {
                key: key.clone(),
                name,
                commands,
            });
            continue;
        }

        let own = raw.zip(sent.as_ref());
        let time = json!(time_of(entity.latest()));
        let mut fixed = vec![("id", json!(id))];
        if position.is_none() {
            fixed.push(("updated_at", time));
        }
        let built = build::<T>(entity, own, &fixed).and_then(|item| {
            item.check()?;
            Ok(item)
        });
        match (built, position) {
            (Err(_), _) => out.refused.push(name),
            (Ok(item), Some(i)) => list[i] = item,
            (Ok(item), None) => list.push(item),
        }
    }
}

/// Lists what differs between `old` and `new`, and dates what was changed.
fn compare<T: Item>(old: &[T], new: &mut [T], doc: &Document, changes: &mut Changes) {
    for item in &mut *new {
        match old.iter().find(|o| o.id() == item.id()) {
            None => changes.added.push(item.name().to_string()),
            Some(old) if old != item => {
                changes.updated.push(item.name().to_string());
                if let Some(entity) = doc.entities.get(&format!("{}/{}", T::KIND, item.id())) {
                    *item.updated_at() = time_of(entity.latest());
                }
            }
            Some(_) => {}
        }
    }
    let kept: HashSet<Uuid> = new.iter().map(Item::id).collect();
    let gone = old.iter().filter(|o| !kept.contains(&o.id()));
    changes.deleted.extend(gone.map(|o| o.name().to_string()));
}

fn entities<'a>(
    doc: &'a Document,
    kind: &'a str,
) -> impl Iterator<Item = (&'a String, &'a Entity)> {
    doc.entities
        .iter()
        .filter(move |(key, _)| key.split_once('/').is_some_and(|(k, _)| k == kind))
}

/// Puts what refers to a missing group at the top level, and opens loops of groups. This is only
/// for this computer: it is not an edit, and the group may still arrive.
fn repair_tree(local: &mut Local) {
    let mut ids: HashSet<Uuid> = local.groups.iter().map(|g| g.id).collect();
    // What a refresh had put in a folder goes with the folder.
    loop {
        let before = ids.len();
        local
            .groups
            .retain(|g| !is_refreshed(g) || g.parent_id.is_some_and(|id| ids.contains(&id)));
        ids = local.groups.iter().map(|g| g.id).collect();
        if ids.len() == before {
            break;
        }
    }
    local
        .connections
        .retain(|c| !c.is_dynamic || c.group_id.is_some_and(|id| ids.contains(&id)));
    for group in &mut local.groups {
        group.parent_id = group.parent_id.filter(|id| ids.contains(id));
    }
    for connection in &mut local.connections {
        connection.group_id = connection.group_id.filter(|id| ids.contains(id));
    }
    let parents: BTreeMap<Uuid, Option<Uuid>> =
        local.groups.iter().map(|g| (g.id, g.parent_id)).collect();
    for group in &mut local.groups {
        let mut ring = vec![group.id];
        let mut next = group.parent_id;
        while let Some(id) = next.filter(|id| !ring.contains(id)) {
            ring.push(id);
            next = parents.get(&id).copied().flatten();
        }
        // One group of the loop goes to the top; every computer picks the same.
        if next == Some(group.id) && ring.iter().min() == Some(&group.id) {
            group.parent_id = None;
        }
    }
}

/// Brings `local` to what `doc` says.
pub(super) fn apply(doc: &Document, local: &Local, with_settings: bool, trust: &Trust) -> Applied {
    let mut out = Applied::nothing(local.clone());
    let mut groups = std::mem::take(&mut out.local.groups);
    apply_list(&mut groups, doc, local, trust, &mut out);
    out.local.groups = groups;
    let mut connections = std::mem::take(&mut out.local.connections);
    apply_list(&mut connections, doc, local, trust, &mut out);
    out.local.connections = connections;
    let mut snippets = std::mem::take(&mut out.local.snippets);
    apply_list(&mut snippets, doc, local, trust, &mut out);
    out.local.snippets = snippets;
    repair_tree(&mut out.local);
    let (new, changes) = (&mut out.local, &mut out.changes);
    compare(&local.groups, &mut new.groups, doc, changes);
    compare(&local.connections, &mut new.connections, doc, changes);
    compare(&local.snippets, &mut new.snippets, doc, changes);

    let name_of = |w: &Value| w["name"].as_str().unwrap_or_default().to_string();
    let key_of = |w: &Value| format!("workspace/{}", w["id"].as_str().unwrap_or_default());
    out.local.workspaces.retain(|workspace| {
        let deleted = doc.deleted.contains_key(&key_of(workspace));
        if deleted {
            out.changes.deleted.push(name_of(workspace));
        }
        !deleted
    });
    for (key, entity) in entities(doc, "workspace") {
        let mut workspace = Fields::from_iter(entity.fields().map(|(k, v)| (k.clone(), v.clone())));
        workspace.insert("id".into(), json!(key.split_once('/').map(|(_, id)| id)));
        let workspace = Value::Object(workspace);
        let list = &mut out.local.workspaces;
        match list.iter_mut().find(|w| key_of(w) == *key) {
            Some(own) if *own == workspace => {}
            Some(own) => {
                out.changes.updated.push(name_of(&workspace));
                *own = workspace;
            }
            None => {
                out.changes.added.push(name_of(&workspace));
                list.push(workspace);
            }
        }
    }

    out.local.scripts.retain(|name, _| {
        let deleted = doc.deleted.contains_key(&format!("script/{name}"));
        if deleted {
            out.changes.deleted.push(name.clone());
        }
        !deleted
    });
    for (key, entity) in entities(doc, "script") {
        let name = key.trim_start_matches("script/").to_string();
        let content = entity.get("content").and_then(Value::as_str);
        let valid = crate::extras::validate_script_filename(&name).is_ok_and(|n| n == name);
        let (true, Some(content)) = (valid, content) else {
            out.refused.push(name);
            continue;
        };
        let command = AutomaticCommand {
            when: "script".to_string(),
            command: content.to_string(),
        };
        // It is run by its name, so another content would go unnoticed, also when the script was
        // deleted in between.
        let own = out.local.scripts.get(&name);
        let own = own.or_else(|| trust.scripts.get(&name));
        let is_another = own.is_some_and(|own| own != content);
        let allowed = trust.approved.get(key);
        if is_another && !trust.all && !allowed.is_some_and(|list| list.contains(&command)) {
            out.waiting.push(Waiting {
                key: key.clone(),
                name,
                commands: vec![command],
            });
            continue;
        }
        match out.local.scripts.insert(name.clone(), content.to_string()) {
            None => out.changes.added.push(name),
            Some(old) if old != content => out.changes.updated.push(name),
            Some(_) => {}
        }
    }

    if let Some(entity) = doc.entities.get(SETTINGS_KEY).filter(|_| with_settings) {
        match settings_with(&out.local.settings, entity) {
            Ok(settings) if settings != out.local.settings => {
                out.local.settings = settings;
                out.changes.updated.push(PREFERENCES.to_string());
            }
            Ok(_) => {}
            Err(_) => out.refused.push(PREFERENCES.to_string()),
        }
    }
    out
}

/// Stands for the preferences among the names of [`Changes`]; the page has a text for it.
const PREFERENCES: &str = "*preferences*";

/// Gives the groups and connections of a computer that joins the ids of the same ones in `doc`,
/// so that what the user had made on both computers does not appear twice.
pub(super) fn adopt_ids(local: &mut Local, doc: &Document) -> Result<(), String> {
    let id_of = |key: &str| Uuid::parse_str(key.split_once('/')?.1).ok();
    let mut ids: Vec<(Uuid, Uuid)> = Vec::new();
    let mut taken: HashSet<Uuid> = HashSet::new();
    let mut matches =
        |ids: &mut Vec<(Uuid, Uuid)>, own: Uuid, kind: &str, same: &dyn Fn(&Entity) -> bool| {
            if doc.entities.contains_key(&format!("{kind}/{own}")) {
                return;
            }
            let found = entities(doc, kind)
                .filter(|(_, e)| same(e))
                .filter_map(|(key, _)| id_of(key))
                .find(|id| !taken.contains(id));
            if let Some(id) = found {
                taken.insert(id);
                ids.push((own, id));
            }
        };
    let in_doc = |ids: &[(Uuid, Uuid)], id: Option<Uuid>| {
        id.map(|id| {
            ids.iter()
                .find(|(own, _)| *own == id)
                .map_or(id, |(_, d)| *d)
        })
    };
    let text =
        |e: &Entity, name: &str| e.get(name).and_then(Value::as_str).map(ToString::to_string);

    // Parents first, since a group is the same when its parent is.
    let mut left: Vec<&ConnectionGroup> = local.groups.iter().collect();
    let mut placed: HashSet<Uuid> = HashSet::new();
    loop {
        let (ready, rest): (Vec<_>, Vec<_>) = left
            .into_iter()
            .partition(|g| g.parent_id.is_none_or(|p| placed.contains(&p)));
        if ready.is_empty() {
            break;
        }
        for group in ready {
            placed.insert(group.id);
            let parent = in_doc(&ids, group.parent_id).map(|id| id.to_string());
            // Its password is stored under its id.
            if group.password_source.is_none() && !is_refreshed(group) {
                matches(&mut ids, group.id, "group", &|e| {
                    text(e, "name").as_ref() == Some(&group.name) && text(e, "parent_id") == parent
                });
            }
        }
        left = rest;
    }
    for connection in local.connections.iter().filter(|c| !c.is_dynamic) {
        let sent = connection_entity(connection, local).data;
        let group = in_doc(&ids, sent_group(connection.group_id, &local.groups));
        let group = group.map(|id| id.to_string());
        matches(&mut ids, connection.id, "connection", &|e| {
            ["name", "host", "port", "username"]
                .iter()
                .all(|name| e.get(name) == sent.get(*name))
                && e.get("protocol_config").map(|p| &p["type"])
                    == sent.get("protocol_config").map(|p| &p["type"])
                && text(e, "group_id") == group
        });
    }
    local.replace_ids(&ids)
}
