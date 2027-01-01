//! What an AI assistant may know of the saved connections, once the user has given it access to
//! all of them: how to find and open one, and never a password.

use rustconn_core::config::ConfigManager;
use rustconn_core::models::{
    Connection, ConnectionGroup, Environment, effective_group_environment,
};
use rustconn_core::terminal_share::OpenableConnection;
use uuid::Uuid;

use crate::environments::Protected;

/// The most connections in one answer: a longer one would fill what the assistant can read.
const MAX_LISTED: usize = 200;

/// Those without a terminal: the assistant could neither read them nor type into them.
const WITHOUT_TERMINAL: [&str; 5] = ["rdp", "vnc", "spice", "web", "sftp"];

/// The saved connections as they are now.
pub(crate) struct Saved {
    connections: Vec<Connection>,
    groups: Vec<ConnectionGroup>,
    protected: Protected,
}

impl Saved {
    pub(crate) fn load() -> Result<Self, String> {
        let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
        let unreadable = |e| format!("The connections could not be read: {e}");
        let settings = cm
            .load_settings()
            .map_err(|e| format!("Settings could not be read: {e}"))?;
        Ok(Self::new(
            cm.load_connections().map_err(unreadable)?,
            cm.load_groups().map_err(unreadable)?,
            Protected::new(&settings.ui.environments),
        ))
    }

    fn new(
        connections: Vec<Connection>,
        mut groups: Vec<ConnectionGroup>,
        protected: Protected,
    ) -> Self {
        // A cluster keeps its label with its own settings, and its pods take it from there.
        for group in groups.iter_mut().filter(|g| g.environment.is_inherit()) {
            let cluster = group.dynamic_folder.as_ref();
            let label = cluster
                .and_then(|folder| folder.kubernetes.as_ref()?.environment.as_deref())
                .map(Environment::from_label);
            if let Some(label) = label {
                group.environment = label;
            }
        }
        Self {
            connections,
            groups,
            protected,
        }
    }

    fn environment(&self, connection: &Connection) -> Environment {
        if !connection.environment.is_inherit() {
            return connection.environment.clone();
        }
        connection.group_id.map_or(Environment::Inherit, |id| {
            effective_group_environment(id, &self.groups)
        })
    }

    fn describe(&self, connection: &Connection) -> OpenableConnection {
        let mut path = Vec::new();
        let mut current = connection.group_id;
        // As many steps as there are groups, which also ends a circle in a damaged tree.
        for _ in &self.groups {
            let Some(group) = current.and_then(|id| self.groups.iter().find(|g| g.id == id)) else {
                break;
            };
            path.insert(0, group.name.as_str());
            current = group.parent_id;
        }
        OpenableConnection {
            id: connection.id.to_string(),
            name: connection.name.clone(),
            protocol: connection.protocol.as_str().to_string(),
            host: connection.host.clone(),
            port: connection.port,
            group: path.join("/"),
            environment: self.environment(connection).as_stored().to_string(),
        }
    }

    fn openable(&self) -> impl Iterator<Item = &Connection> {
        self.connections
            .iter()
            .filter(|c| !WITHOUT_TERMINAL.contains(&c.protocol.as_str()))
    }

    /// The connections in which every word of `search` is found, and how many more there are.
    pub(crate) fn list(&self, search: &str) -> (Vec<OpenableConnection>, usize) {
        let search = search.to_lowercase();
        let words: Vec<&str> = search.split_whitespace().collect();
        let mut found: Vec<_> = self
            .openable()
            .map(|c| self.describe(c))
            .filter(|c| {
                let text = format!("{} {} {} {}", c.name, c.host, c.group, c.environment);
                let text = text.to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .collect();
        let more = found.len().saturating_sub(MAX_LISTED);
        found.truncate(MAX_LISTED);
        (found, more)
    }

    /// The connection with this ID or, if only one has it, this name.
    pub(crate) fn find(&self, id_or_name: &str) -> Result<OpenableConnection, String> {
        let wanted = id_or_name.trim();
        if let Some(connection) = self.openable().find(|c| c.id.to_string() == wanted) {
            return Ok(self.describe(connection));
        }
        let lower = wanted.to_lowercase();
        let mut named = self.openable().filter(|c| c.name.to_lowercase() == lower);
        match (named.next(), named.next()) {
            (Some(connection), None) => Ok(self.describe(connection)),
            (None, _) => Err(format!("No connection with a terminal matches '{wanted}'")),
            _ => Err(format!(
                "More than one connection is named '{wanted}'; use its id"
            )),
        }
    }

    /// Whether the environment of the connection is protected. That of one not found may be.
    fn is_protected(&self, id: &str) -> bool {
        let id = Uuid::parse_str(id).ok();
        self.connections
            .iter()
            .find(|c| Some(c.id) == id)
            .is_none_or(|c| self.protected.has(&self.environment(c)))
    }
}

/// Whether the saved connection with this ID is in a protected environment. When that cannot be
/// told, it is taken for one that is.
pub(crate) fn is_protected(id: &str) -> bool {
    Saved::load().map_or(true, |saved| saved.is_protected(id))
}

#[cfg(test)]
mod tests {
    use rustconn_core::config::EnvironmentEntry;

    use super::*;

    fn saved() -> Saved {
        let mut root = ConnectionGroup::new("Shop".into());
        root.environment = Environment::Production;
        let web = ConnectionGroup::with_parent("Web".into(), root.id);
        let ssh = |name: &str, host: &str| Connection::new_ssh(name.into(), host.into(), 22);
        let mut one = ssh("web-01", "192.0.2.1");
        one.group_id = Some(web.id);
        one.username = Some("secret-user".into());
        let mut lab = ssh("lab", "192.0.2.2");
        lab.group_id = Some(web.id);
        lab.environment = Environment::Staging;
        let twins = [ssh("twin", "192.0.2.3"), ssh("Twin", "192.0.2.4")];
        let desktop = Connection::new_rdp("desk".into(), "192.0.2.5".into(), 3389);
        let mut connections = vec![one, lab, desktop];
        connections.extend(twins);
        Saved::new(connections, vec![root, web], Protected::new(&[]))
    }

    #[test]
    fn it_lists_what_has_a_terminal_by_words_in_any_order() {
        let saved = saved();
        let names = |search: &str| {
            let (found, more) = saved.list(search);
            assert_eq!(more, 0);
            found.into_iter().map(|c| c.name).collect::<Vec<_>>()
        };
        assert_eq!(names(""), ["web-01", "lab", "twin", "Twin"]);
        assert_eq!(names("192.0.2.1 SHOP"), ["web-01"]);
        assert_eq!(names("staging"), ["lab"]);
        assert!(names("desk").is_empty());
        let (found, _) = saved.list("web-01");
        assert_eq!(found[0].group, "Shop/Web");
        assert_eq!(found[0].environment, "production");
        // The login is not needed to choose one.
        assert!(!format!("{found:?}").contains("secret-user"));
    }

    #[test]
    fn a_long_list_says_how_many_are_left_out() {
        let connections = (0..MAX_LISTED + 7)
            .map(|n| Connection::new_ssh(format!("s{n}"), "192.0.2.1".into(), 22))
            .collect();
        let saved = Saved::new(connections, Vec::new(), Protected::new(&[]));
        let (found, more) = saved.list("");
        assert_eq!((found.len(), more), (MAX_LISTED, 7));
    }

    #[test]
    fn one_is_found_by_id_or_by_a_name_that_only_it_has() {
        let saved = saved();
        assert_eq!(saved.find("WEB-01").expect("found").name, "web-01");
        let id = saved.connections[4].id.to_string();
        assert_eq!(saved.find(&id).expect("found").host, "192.0.2.4");
        assert!(saved.find("twin").expect_err("two").contains("use its id"));
        assert!(saved.find("desk").is_err());
        assert!(saved.find("").is_err());
    }

    #[test]
    fn a_pod_is_in_production_when_its_cluster_is() {
        let mut cluster = ConnectionGroup::new("shop".into());
        cluster.dynamic_folder = serde_json::from_value(serde_json::json!({
            "script": "", "kubernetes": { "environment": "Production" },
        }))
        .expect("folder");
        let namespace = ConnectionGroup::with_parent("web".into(), cluster.id);
        let mut pod = Connection::new_ssh("pod-1".into(), String::new(), 22);
        pod.group_id = Some(namespace.id);
        let id = pod.id.to_string();
        let saved = Saved::new(vec![pod], vec![cluster, namespace], Protected::new(&[]));
        assert!(saved.is_protected(&id));
        assert_eq!(saved.find("pod-1").expect("pod").environment, "production");
    }

    #[test]
    fn a_protected_system_is_known_by_its_groups_and_so_is_what_is_not_found() {
        let mut saved = saved();
        let is = |saved: &Saved, n: usize| saved.is_protected(&saved.connections[n].id.to_string());
        assert!(is(&saved, 0));
        assert!(!is(&saved, 1));
        assert!(!is(&saved, 3));
        assert!(saved.is_protected(&Uuid::new_v4().to_string()));
        assert!(saved.is_protected("x"));

        let choice = |name: &str, protected: bool| EnvironmentEntry {
            name: name.into(),
            short: None,
            color: None,
            protected,
        };
        saved.protected = Protected::new(&[choice("production", false), choice("staging", true)]);
        assert!(!is(&saved, 0));
        assert!(is(&saved, 1));
    }
}
