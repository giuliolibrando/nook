//! The list of environments that connections and groups can have, and the change of one of them
//! wherever it is used.

use std::collections::HashSet;

use chrono::Utc;
use rustconn_core::config::{ConfigManager, EnvironmentEntry};
use rustconn_core::models::Environment;

use crate::config_write::config_write_lock;
use crate::extras::is_valid_hex_color;
use crate::inventory::{InventorySnapshot, load_inventory_with_cm};

const MOST: usize = 100;
const LONGEST_SHORT_NAME: usize = 8;

fn entry(environment: &Environment) -> EnvironmentEntry {
    EnvironmentEntry {
        name: environment.as_stored().to_string(),
        short: None,
        color: None,
    }
}

fn usual() -> Vec<EnvironmentEntry> {
    [
        Environment::Production,
        Environment::Staging,
        Environment::Development,
    ]
    .iter()
    .map(entry)
    .collect()
}

/// The environments to show. What is stored may come from another computer, or from an edited file.
///
/// Production is always there: the questions before risky actions depend on it.
pub(crate) fn listed(stored: &[EnvironmentEntry]) -> Vec<EnvironmentEntry> {
    if stored.is_empty() {
        return usual();
    }
    let mut seen = HashSet::new();
    let mut list: Vec<_> = stored
        .iter()
        .filter_map(|e| {
            // Without the characters that are not seen, as a connection stores it.
            let environment = Environment::from_label(&e.name);
            let is_new = seen.insert(environment.as_stored().to_lowercase());
            (is_new && !environment.is_inherit()).then(|| EnvironmentEntry {
                short: e.short.as_deref().and_then(|short| {
                    let clean = Environment::from_label(short);
                    let text: String = if let Environment::Other(text) = clean {
                        text
                    } else {
                        // One that Nook knows, such as "live", stays as it was written.
                        short.chars().filter(|c| c.is_alphanumeric()).collect()
                    };
                    let text: String = text.chars().take(LONGEST_SHORT_NAME).collect();
                    (!text.is_empty()).then_some(text)
                }),
                color: e
                    .color
                    .as_ref()
                    .map(|color| color.trim().to_lowercase())
                    .filter(|color| is_valid_hex_color(color)),
                ..entry(&environment)
            })
        })
        .take(MOST)
        .collect();
    let production = entry(&Environment::Production);
    if !list.iter().any(|e| e.name == production.name) {
        list.insert(0, production);
    }
    list
}

/// What to keep of the list of the user: nothing while it is the usual one.
pub(crate) fn to_store(list: &[EnvironmentEntry]) -> Vec<EnvironmentEntry> {
    let list = listed(list);
    if list == usual() { Vec::new() } else { list }
}

/// Gives the environment `to` to all the connections and groups that have `from`, or none.
pub(crate) fn replace_with_cm(
    cm: &ConfigManager,
    from: &str,
    to: Option<&str>,
) -> Result<InventorySnapshot, String> {
    let from = Environment::from_label(from);
    let to = to.map_or(Environment::Inherit, Environment::from_label);
    if from == Environment::Production {
        return Err("Production cannot be renamed or deleted".to_string());
    }
    let is_from = |e: &Environment| {
        !e.is_inherit() && e.as_stored().to_lowercase() == from.as_stored().to_lowercase()
    };

    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let mut groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;

    let mut changed = false;
    for connection in connections.iter_mut().filter(|c| is_from(&c.environment)) {
        connection.environment = to.clone();
        connection.updated_at = Utc::now();
        changed = true;
    }
    if changed {
        cm.save_connections(&connections)
            .map_err(|e| format!("Failed to save connections: {e}"))?;
    }

    let mut changed = false;
    for group in &mut groups {
        if is_from(&group.environment) {
            group.environment = to.clone();
            changed = true;
        }
        let cluster = group
            .dynamic_folder
            .as_mut()
            .and_then(|folder| folder.kubernetes.as_mut());
        if let Some(own) = cluster.map(|source| &mut source.environment)
            && own
                .as_deref()
                .is_some_and(|label| is_from(&Environment::from_label(label)))
        {
            *own = (!to.is_inherit()).then(|| to.as_stored().to_string());
            changed = true;
        }
    }
    if changed {
        cm.save_groups(&groups)
            .map_err(|e| format!("Failed to save groups: {e}"))?;
    }
    load_inventory_with_cm(cm)
}

#[cfg(test)]
mod tests {
    use rustconn_core::models::{Connection, ConnectionGroup};

    use super::*;
    use crate::e2e_crud_tests::TempConfigDir;

    fn given(name: &str, short: &str, color: &str) -> EnvironmentEntry {
        EnvironmentEntry {
            name: name.into(),
            short: Some(short.into()),
            color: Some(color.into()),
        }
    }

    #[test]
    fn the_list_is_clean_and_always_has_production() {
        let list = listed(&[
            given("QA\u{202e} Lab", " QA ", "#AABBCC"),
            given("qa lab", "x", "#000000"),
            given("stage", "", "url(https://example.com)"),
            given("inherit", "x", "red"),
        ]);
        let names: Vec<_> = list.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["production", "QA Lab", "staging"]);
        assert_eq!(list[1].short.as_deref(), Some("QA"));
        assert_eq!(list[1].color.as_deref(), Some("#aabbcc"));
        assert_eq!((&list[2].short, &list[2].color), (&None, &None));
        // A short name that is also a name of Nook stays as it was written.
        assert_eq!(
            listed(&[given("production", "Live", "")])[0].short,
            Some("Live".into())
        );
        assert_eq!(listed(&[]), usual());
        assert!(to_store(&usual()).is_empty());
        assert_eq!(to_store(&list), list);
    }

    #[test]
    fn a_new_name_reaches_what_has_the_old_one() {
        let tmp = TempConfigDir::new("environments");
        let mut lab = Connection::new_ssh("a".into(), "h".into(), 22);
        lab.environment = Environment::from_label("Lab");
        let mut live = Connection::new_ssh("b".into(), "h".into(), 22);
        live.environment = Environment::Production;
        let mut group = ConnectionGroup::new("g".into());
        group.environment = Environment::from_label("lab");
        tmp.cm.save_connections(&[lab, live]).expect("saved");
        tmp.cm.save_groups(&[group]).expect("saved");
        let found = || {
            let connections = tmp.cm.load_connections().expect("connections");
            let groups = tmp.cm.load_groups().expect("groups");
            [
                connections[0].environment.as_stored().to_string(),
                connections[1].environment.as_stored().to_string(),
                groups[0].environment.as_stored().to_string(),
            ]
        };

        replace_with_cm(&tmp.cm, "LAB", Some("Tests")).expect("renamed");
        assert_eq!(found(), ["Tests", "production", "Tests"]);
        replace_with_cm(&tmp.cm, "Tests", None).expect("deleted");
        assert_eq!(found(), ["", "production", ""]);
        // Nothing is not an environment to replace.
        replace_with_cm(&tmp.cm, "", Some("Tests")).expect("nothing");
        assert_eq!(found(), ["", "production", ""]);
        replace_with_cm(&tmp.cm, "prod", None).expect_err("production stays");
    }
}
