//! Which saved password goes to which server, so that something that arrives from outside cannot
//! send one to a server it has never gone to without a question.
//!
//! Vaults find a password by the id or by the name of a connection, or by the group or the variable
//! it takes it from. Each of these is a key here, with the servers that got its password so far.
//! Nothing is read from the vaults.

use std::collections::{BTreeMap, BTreeSet};

use rustconn_core::config::AppSettings;
use rustconn_core::models::{Connection, ConnectionGroup, PasswordSource};
use rustconn_core::sync::device_sync::Fields;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::items::{AutomaticCommand, destination, fields_of, folder_servers, no_names};

/// The servers of each password that is, or was, saved on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Places(BTreeMap<String, BTreeSet<String>>);

/// The passwords that something would use.
#[derive(Debug, Clone, Default)]
pub(super) struct Used {
    keys: BTreeSet<String>,
    /// Whose the first of them is, for the user.
    owner: Option<String>,
}

impl Used {
    fn add(&mut self, keys: impl IntoIterator<Item = String>, owner: &str) {
        self.keys.extend(keys);
        self.owner.get_or_insert_with(|| owner.to_string());
    }
}

/// What decides the password that a group gives.
#[derive(Clone)]
pub(super) struct Giver {
    name: String,
    parent: Option<String>,
    source: Option<PasswordSource>,
}

pub(super) type Givers = BTreeMap<String, Giver>;

fn text(fields: &Fields, name: &str) -> Option<String> {
    fields.get(name)?.as_str().map(ToString::to_string)
}

fn source_of(fields: &Fields) -> Option<PasswordSource> {
    // As it is read later, with the names of older versions.
    serde_json::from_value(fields.get("password_source")?.clone()).ok()
}

impl Giver {
    pub(super) fn new(fields: &Fields) -> Self {
        Self {
            name: text(fields, "name").unwrap_or_default(),
            parent: text(fields, "parent_id"),
            source: source_of(fields),
        }
    }
}

pub(super) fn givers(groups: &[ConnectionGroup]) -> Givers {
    let giver = |g: &ConnectionGroup| Giver {
        name: g.name.clone(),
        parent: g.parent_id.map(|id| id.to_string()),
        source: g.password_source.clone(),
    };
    groups
        .iter()
        .map(|g| (g.id.to_string(), giver(g)))
        .collect()
}

/// A key by name. Some vaults write a name in another way, or ignore the case.
fn named(kind: &str, name: &str) -> String {
    format!("{kind}:{}", name.trim().replace('/', "-").to_lowercase())
}

/// The passwords of the group `id` and of those around it, up to one where the user types it.
pub(super) fn used_by_group(id: Option<&str>, groups: &Givers) -> Used {
    let mut used = Used::default();
    let mut seen = BTreeSet::new();
    let mut next = id;
    while let Some((id, group)) = next.and_then(|id| groups.get_key_value(id)) {
        if !seen.insert(id) {
            break;
        }
        match &group.source {
            // Without a password in the vault, the group around it is asked.
            Some(PasswordSource::Vault | PasswordSource::Script(_)) => {
                let keys = [format!("group:{id}"), named("group-name", &group.name)];
                used.add(keys, &group.name);
            }
            Some(PasswordSource::Variable(name)) => used.add([named("variable", name)], name),
            Some(PasswordSource::Prompt) => break,
            Some(PasswordSource::Inherit | PasswordSource::None) | None => {}
        }
        next = group.parent.as_deref();
    }
    used
}

/// The passwords that the connection `id` would use.
pub(super) fn used_by_connection(id: &str, fields: &Fields, groups: &Givers) -> Used {
    let mut used = Used::default();
    match source_of(fields).unwrap_or_default() {
        // With `None` the vault is searched all the same.
        PasswordSource::Vault | PasswordSource::None => {
            let name = text(fields, "name").unwrap_or_default();
            used.add([format!("id:{id}"), named("name", &name)], &name);
        }
        PasswordSource::Variable(name) => used.add([named("variable", &name)], &name),
        PasswordSource::Inherit => {
            return used_by_group(text(fields, "group_id").as_deref(), groups);
        }
        // The user is asked about the command of a script.
        PasswordSource::Prompt | PasswordSource::Script(_) => {}
    }
    used
}

/// The server of a connection, or those of a folder, in a form that stays the same.
pub(super) fn server_of(fields: &Fields) -> String {
    if fields.contains_key("dynamic_folder") {
        folder_servers(fields, &no_names)
    } else {
        destination(fields, &no_names)
    }
}

pub(super) fn is_another_server(old: &Connection, new: &Connection) -> bool {
    server_of(&fields_of(old, &[])) != server_of(&fields_of(new, &[]))
}

impl Places {
    /// Adds what `connections` and `groups`, those of this computer, do now. `with_unsure` counts
    /// the connections without a password too: there may be one in the vault.
    pub(super) fn note(
        &mut self,
        connections: &[Connection],
        groups: &[ConnectionGroup],
        settings: &AppSettings,
        with_unsure: bool,
    ) {
        for variable in settings.global_variables.iter().filter(|v| v.is_secret) {
            self.0.entry(named("variable", &variable.name)).or_default();
        }
        let givers = givers(groups);
        for group in groups {
            let has_own = matches!(
                group.password_source,
                Some(PasswordSource::Vault | PasswordSource::Script(_))
            );
            let own = has_own.then(|| used_by_group(Some(&group.id.to_string()), &givers));
            for key in own.into_iter().flat_map(|own| own.keys) {
                self.0.entry(key).or_default();
            }
        }
        for connection in connections {
            let fields = fields_of(connection, &[]);
            let used = used_by_connection(&connection.id.to_string(), &fields, &givers);
            let is_saved = match connection.password_source {
                PasswordSource::Vault => true,
                PasswordSource::None => with_unsure,
                _ => false,
            };
            self.add(&used, &server_of(&fields), is_saved);
        }
        for group in groups.iter().filter(|g| g.dynamic_folder.is_some()) {
            let used = used_by_group(Some(&group.id.to_string()), &givers);
            self.add(&used, &server_of(&fields_of(group, &[])), false);
        }
    }

    fn add(&mut self, used: &Used, server: &str, is_saved: bool) {
        for key in &used.keys {
            if is_saved || self.0.contains_key(key) {
                let servers = self.0.entry(key.clone()).or_default();
                servers.insert(server.to_string());
            }
        }
    }

    /// Notes that the vault has a password for a connection that is set to use none.
    pub(super) fn add_found(&mut self, connection: &Connection) {
        let server = server_of(&fields_of(connection, &[]));
        let key = format!("id:{}", connection.id);
        self.0.entry(key).or_default().insert(server);
    }

    pub(super) fn has(&self, connection: &Connection) -> bool {
        self.0.contains_key(&format!("id:{}", connection.id))
    }

    fn sends_elsewhere(&self, used: &Used, server: &str) -> bool {
        let mut known = used.keys.iter().filter_map(|key| self.0.get(key));
        known.any(|servers| !servers.contains(server))
    }

    /// What to ask about a connection or a folder that would send a saved password to a server
    /// where it does not go now. `own` is the item as it is here, and `types_secret` whether its
    /// replies may type a secret of this computer.
    pub(super) fn question(
        &self,
        own: Option<(&Fields, &Used)>,
        arriving: (&Fields, &Used),
        types_secret: bool,
        name_of: &dyn Fn(&str) -> Option<String>,
    ) -> Option<AutomaticCommand> {
        let (fields, used) = arriving;
        let server = server_of(fields);
        if server.is_empty() {
            return None;
        }
        let moves = own.is_some_and(|(own, _)| server_of(own) != server);
        let is_same = own.is_some_and(|(_, before)| !moves && used.keys.is_subset(&before.keys));
        // The login of a folder may come from the one around it, and a script gives any password.
        let gives_one = |fields: &Fields| {
            let source = source_of(fields).unwrap_or_default();
            fields.contains_key("dynamic_folder")
                || !matches!(source, PasswordSource::None | PasswordSource::Prompt)
        };
        let takes_it_along = moves
            && (types_secret || gives_one(fields) || own.is_some_and(|(own, _)| gives_one(own)));
        if is_same || !(takes_it_along || self.sends_elsewhere(used, &server)) {
            return None;
        }
        let shown = |fields: &Fields| {
            if fields.contains_key("dynamic_folder") {
                folder_servers(fields, name_of)
            } else {
                destination(fields, name_of)
            }
        };
        let from = match own.filter(|_| moves) {
            Some((own, _)) => shown(own),
            None => used.owner.clone().unwrap_or_default(),
        };
        Some(goes(&from, &shown(fields)))
    }

    /// What to ask about a group that is here already, when the connections in it would get a saved
    /// password they do not get now.
    pub(super) fn question_of_group(
        &self,
        name: &str,
        before: &Used,
        after: &Used,
    ) -> Option<AutomaticCommand> {
        let mut new = after.keys.difference(&before.keys);
        new.any(|key| self.0.contains_key(key))
            .then(|| goes(after.owner.as_deref().unwrap_or_default(), name))
    }
}

/// The question whether a password may go from one place to another.
pub(super) fn goes(from: &str, to: &str) -> AutomaticCommand {
    AutomaticCommand {
        when: "host".to_string(),
        command: format!("{from}\n→ {to}"),
    }
}

/// What restoring `new` over `own` has to ask about saved passwords, with the name of each item.
pub(crate) fn passwords_moved_by(
    new: (&[Connection], &[ConnectionGroup]),
    own: (&[Connection], &[ConnectionGroup]),
    settings: &AppSettings,
) -> Vec<(String, AutomaticCommand)> {
    let mut places = Places::default();
    places.note(own.0, own.1, settings, settings.secrets.enable_fallback);
    let (before, after) = (givers(own.1), givers(new.1));
    let jump = |id: &str| {
        let found = new.0.iter().chain(own.0).find(|c| c.id.to_string() == id);
        found.map(|c| c.name.clone())
    };
    let connections = new.0.iter().filter_map(|connection| {
        let id = connection.id.to_string();
        let old = own.0.iter().find(|c| c.id == connection.id);
        let old = old.map(|c| fields_of(c, &[]));
        let old_used = old.as_ref().map(|f| used_by_connection(&id, f, &before));
        let fields = fields_of(connection, &[]);
        let used = used_by_connection(&id, &fields, &after);
        let old = old.as_ref().zip(old_used.as_ref());
        let asked = places.question(old, (&fields, &used), false, &jump)?;
        Some((connection.name.clone(), asked))
    });
    let folders = new.1.iter().filter(|g| g.dynamic_folder.is_some());
    let folders = folders.filter_map(|group| {
        let id = group.id.to_string();
        let old = own.1.iter().find(|g| g.id == group.id);
        let old = old.map(|g| fields_of(g, &[]));
        let old_used = used_by_group(Some(&id), &before);
        let fields = fields_of(group, &[]);
        let used = used_by_group(Some(&id), &after);
        let old = old.as_ref().map(|f| (f, &old_used));
        let asked = places.question(old, (&fields, &used), false, &jump)?;
        Some((group.name.clone(), asked))
    });
    folders.chain(connections).collect()
}

/// Whether a reply types a variable, whose value may be a secret of this computer.
pub(super) fn types_a_variable(rules: Option<&Value>) -> bool {
    const PLAIN: [&str; 5] = ["name", "host", "port", "username", "password"];
    let rules = rules.and_then(Value::as_array).into_iter().flatten();
    rules
        .filter_map(|rule| rule.get("response")?.as_str())
        .flat_map(|reply| reply.split("${").skip(1))
        .filter_map(|rest| rest.split_once('}'))
        .any(|(name, _)| !PLAIN.contains(&name))
}
