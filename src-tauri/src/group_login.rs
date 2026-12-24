//! The login of a group, which the connections in it inherit where they have none of their own.

use std::path::PathBuf;

use rustconn_core::config::ConfigManager;
use rustconn_core::models::{ConnectionGroup, PasswordSource};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config_write::config_write_lock;
use crate::folder_source::{forget_password, is_given, non_empty, parse_id, store_password};
use crate::inventory::{
    InventorySnapshot, add_group, load_inventory_with_cm, new_group, refuse_option_as_destination,
};
use crate::vault::{VaultState, load_config};
use crate::vault_move::{self, Edited, GroupEdit};

/// What the group editor shows and saves of the login.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct GroupLoginDto {
    pub(crate) username: Option<String>,
    pub(crate) domain: Option<String>,
    /// Whether the password is in the vault.
    pub(crate) has_password: bool,
    pub(crate) ssh_key_path: Option<String>,
    pub(crate) ssh_jump_host_id: Option<String>,
}

impl From<&ConnectionGroup> for GroupLoginDto {
    fn from(group: &ConnectionGroup) -> Self {
        Self {
            username: group.username.clone(),
            domain: group.domain.clone(),
            has_password: has_password(group),
            ssh_key_path: group.ssh_key_path.as_ref().map(|p| p.display().to_string()),
            ssh_jump_host_id: group.ssh_jump_host_id.map(|id| id.to_string()),
        }
    }
}

fn has_password(group: &ConnectionGroup) -> bool {
    group.password_source == Some(PasswordSource::Vault)
}

impl GroupLoginDto {
    fn apply(&self, group: &mut ConnectionGroup) -> Result<(), String> {
        let username = non_empty(self.username.as_deref());
        refuse_option_as_destination("", username.as_deref())?;
        group.username = username;
        group.domain = non_empty(self.domain.as_deref());
        group.ssh_key_path = non_empty(self.ssh_key_path.as_deref()).map(PathBuf::from);
        group.ssh_jump_host_id = parse_id(self.ssh_jump_host_id.as_deref(), "jump host")?;
        // Another source, such as a script, is not in the form and stays.
        if self.has_password {
            group.password_source = Some(PasswordSource::Vault);
        } else if has_password(group) {
            group.password_source = None;
        }
        Ok(())
    }
}

/// Changes the login of `group` to `login` and saves a new password in the vault.
///
/// This comes before the group is saved, so that a locked vault leaves everything as it was.
async fn prepare(
    vault: &VaultState,
    cm: &ConfigManager,
    group: &mut ConnectionGroup,
    login: &GroupLoginDto,
    password: Option<SecretString>,
) -> Result<(), String> {
    let had_password = has_password(group);
    login.apply(group)?;
    if !login.has_password {
        return Ok(());
    }
    if !is_given(password.as_ref()) {
        return if had_password {
            Ok(())
        } else {
            Err("Enter the password for the connections of the group".to_string())
        };
    }
    let (_, mut groups, settings) = load_config(cm)?;
    match groups.iter_mut().find(|g| g.id == group.id) {
        Some(current) => *current = group.clone(),
        None => groups.push(group.clone()),
    }
    store_password(vault, group, &groups, &settings, password)
        .await
        .map_err(|e| format!("The password could not be saved: {e}"))
}

pub(crate) async fn create_group(
    vault: &VaultState,
    cm: &ConfigManager,
    input: GroupEdit,
    login: &GroupLoginDto,
    password: Option<SecretString>,
) -> Result<InventorySnapshot, String> {
    let mut group = new_group(&input.name, input.parent_id, input.description, input.icon)?;
    prepare(vault, cm, &mut group, login, password).await?;
    add_group(cm, group)
}

pub(crate) async fn update_group(
    vault: &VaultState,
    cm: &ConfigManager,
    group_id: &str,
    input: GroupEdit,
    login: &GroupLoginDto,
    password: Option<SecretString>,
    force: bool,
) -> Result<Edited<InventorySnapshot>, String> {
    // Refused before the name changes, not after.
    login.apply(&mut ConnectionGroup::new(String::new()))?;
    let mut edited = Box::pin(vault_move::update_group(vault, cm, group_id, input, force)).await?;

    let id = Uuid::parse_str(group_id).map_err(|e| format!("Invalid group ID: {e}"))?;
    let deleted = || format!("Group not found: {group_id}");
    let (_, groups, settings) = load_config(cm)?;
    let before = groups.iter().find(|g| g.id == id).ok_or_else(deleted)?;
    let mut group = before.clone();
    prepare(vault, cm, &mut group, login, password).await?;
    {
        let _lock = config_write_lock();
        let mut groups = cm
            .load_groups()
            .map_err(|e| format!("Failed to load groups: {e}"))?;
        login.apply(groups.iter_mut().find(|g| g.id == id).ok_or_else(deleted)?)?;
        cm.save_groups(&groups)
            .map_err(|e| format!("Failed to save groups: {e}"))?;
    }
    if !login.has_password
        && let Some(warning) = forget_password(vault, before, &groups, &settings).await
    {
        let old = edited.vault_warning.into_iter();
        edited.vault_warning = Some(old.chain([warning]).collect::<Vec<_>>().join("\n"));
    }
    edited.result = load_inventory_with_cm(cm)?;
    Ok(edited)
}
