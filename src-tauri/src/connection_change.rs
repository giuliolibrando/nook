//! The same change made to several connections, with a single write.

use std::collections::HashSet;

use chrono::Utc;
use rustconn_core::config::ConfigManager;
use rustconn_core::models::{Connection, ProtocolConfig};
use serde::Deserialize;

use crate::config_write::config_write_lock;
use crate::inventory::{
    InventorySnapshot, check_all_exist, load_inventory_with_cm, parse_connection_ids,
    refuse_option_as_destination,
};

/// What to change; the fields that are missing stay as they are.
///
/// None of them is part of the name under which a vault keeps the password.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct ConnectionChange {
    username: Option<String>,
    port: Option<u16>,
    add_tags: Vec<String>,
    remove_tags: Vec<String>,
    /// These are for SSH and SFTP only.
    ssh_agent_forwarding: Option<bool>,
    ssh_x11_forwarding: Option<bool>,
    ssh_compression: Option<bool>,
}

impl ConnectionChange {
    fn apply(&self, connection: &mut Connection) -> Result<(), String> {
        if let Some(username) = self.username.as_deref().map(str::trim)
            && !username.is_empty()
        {
            refuse_option_as_destination(&connection.host, Some(username))
                .map_err(|e| format!("{}: {e}", connection.name))?;
            connection.username = Some(username.to_string());
        }
        if let Some(port) = self.port {
            connection.port = port;
        }
        connection.tags.retain(|t| !self.remove_tags.contains(t));
        for tag in self.add_tags.iter().map(|t| t.trim()) {
            if !tag.is_empty() && !connection.tags.iter().any(|t| t == tag) {
                connection.tags.push(tag.to_string());
            }
        }
        if let ProtocolConfig::Ssh(ssh) | ProtocolConfig::Sftp(ssh) =
            &mut connection.protocol_config
        {
            ssh.agent_forwarding = self.ssh_agent_forwarding.unwrap_or(ssh.agent_forwarding);
            ssh.x11_forwarding = self.ssh_x11_forwarding.unwrap_or(ssh.x11_forwarding);
            ssh.compression = self.ssh_compression.unwrap_or(ssh.compression);
        }
        connection.updated_at = Utc::now();
        Ok(())
    }
}

/// Changes all the connections or, if one cannot be changed, none.
pub(crate) fn change_connections_with_cm(
    cm: &ConfigManager,
    connection_ids: &[String],
    change: &ConnectionChange,
) -> Result<InventorySnapshot, String> {
    let ids = parse_connection_ids(connection_ids)?;
    let _lock = config_write_lock();
    let mut connections = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;

    check_all_exist(&connections, &ids)?;
    let ids: HashSet<_> = ids.into_iter().collect();
    for connection in connections.iter_mut().filter(|c| ids.contains(&c.id)) {
        change.apply(connection)?;
    }

    cm.save_connections(&connections)
        .map_err(|e| format!("Failed to save connections: {e}"))?;

    load_inventory_with_cm(cm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::e2e_crud_tests::TempConfigDir;

    #[test]
    fn only_what_is_given_changes_and_only_where_it_belongs() {
        let tmp = TempConfigDir::new("change");
        let mut ssh = Connection::new_ssh("web".to_string(), "h".to_string(), 2222);
        ssh.username = Some("root".to_string());
        ssh.tags = vec!["old".to_string(), "kept".to_string()];
        if let ProtocolConfig::Ssh(cfg) = &mut ssh.protocol_config {
            cfg.compression = true;
        }
        let rdp = Connection::new_rdp("desk".to_string(), "h".to_string(), 3389);
        let other = Connection::new_ssh("other".to_string(), "h".to_string(), 22);
        tmp.cm
            .save_connections(&[ssh.clone(), rdp.clone(), other])
            .expect("save");
        let ids = [ssh.id.to_string(), rdp.id.to_string()];
        let change: ConnectionChange = serde_json::from_value(serde_json::json!({
            "username": " ada ", "port": null, "add_tags": ["new", "kept"],
            "remove_tags": ["old"], "ssh_x11_forwarding": true,
        }))
        .expect("change");
        change_connections_with_cm(&tmp.cm, &ids, &change).expect("changed");

        let saved = tmp.cm.load_connections().expect("load");
        assert_eq!(saved[0].username.as_deref(), Some("ada"));
        assert_eq!(saved[0].port, 2222);
        assert_eq!(saved[0].tags, ["kept", "new"]);
        let ProtocolConfig::Ssh(cfg) = &saved[0].protocol_config else {
            panic!("no longer SSH");
        };
        assert!(cfg.x11_forwarding && cfg.compression && !cfg.agent_forwarding);
        assert_eq!(saved[1].tags, ["new", "kept"]);
        assert_eq!(saved[1].protocol_config, rdp.protocol_config);
        assert_eq!(saved[2].username, None);
        assert!(saved[2].tags.is_empty());
    }

    #[test]
    fn a_change_that_is_refused_leaves_every_connection_as_it_was() {
        let tmp = TempConfigDir::new("change-refused");
        let ssh = Connection::new_ssh("web".to_string(), "h".to_string(), 22);
        tmp.cm
            .save_connections(std::slice::from_ref(&ssh))
            .expect("save");
        let id = ssh.id.to_string();
        let port = ConnectionChange {
            port: Some(2222),
            ..ConnectionChange::default()
        };
        let gone = uuid::Uuid::new_v4().to_string();
        assert!(change_connections_with_cm(&tmp.cm, &[id.clone(), gone], &port).is_err());
        let option = ConnectionChange {
            username: Some("-oProxyCommand=x".to_string()),
            port: Some(2222),
            ..ConnectionChange::default()
        };
        assert!(change_connections_with_cm(&tmp.cm, &[id], &option).is_err());
        assert_eq!(tmp.cm.load_connections().expect("load")[0].port, 22);
    }
}
