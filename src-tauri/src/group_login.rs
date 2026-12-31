//! The login of a group, which the connections in it inherit where they have none of their own.

use std::path::PathBuf;

use rustconn_core::config::ConfigManager;
use rustconn_core::models::{ConnectionGroup, PasswordSource};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::folder_source::{forget_password, is_given, non_empty, parse_id, store_password};
use crate::inventory::{
    InventorySnapshot, add_group, new_group, refuse_option_as_destination, theme_from,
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
    pub(crate) fn apply(&self, group: &mut ConnectionGroup) -> Result<(), String> {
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

/// Whether there is a password to save. Refuses a login that needs one and has none.
fn has_new_password(
    login: &GroupLoginDto,
    had_password: bool,
    password: Option<&SecretString>,
) -> Result<bool, String> {
    let given = login.has_password && is_given(password);
    if login.has_password && !given && !had_password {
        return Err("Enter the password for the connections of the group".to_string());
    }
    Ok(given)
}

/// Changes the login of `group`, a new one, to `login` and saves a new password in the vault.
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
    if !has_new_password(login, had_password, password.as_ref())? {
        return Ok(());
    }
    let (_, mut groups, settings) = load_config(cm)?;
    groups.push(group.clone());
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
    let mut group = new_group(
        &input.name,
        input.parent_id,
        input.description,
        input.icon,
        input.environment.as_ref(),
    )?;
    group.theme_override = theme_from(input.theme)?;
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
    let id = Uuid::parse_str(group_id).map_err(|e| format!("Invalid group ID: {e}"))?;
    let deleted = || format!("Group not found: {group_id}");
    let had_password = has_password(
        cm.load_groups()
            .map_err(|e| format!("Failed to load groups: {e}"))?
            .iter()
            .find(|g| g.id == id)
            .ok_or_else(deleted)?,
    );
    let given = has_new_password(login, had_password, password.as_ref())?;
    // Refused before anything is written to the vault.
    login.apply(&mut ConnectionGroup::new(String::new()))?;
    theme_from(input.theme.clone())?;
    let password = password.filter(|_| given);
    let mut edited = Box::pin(vault_move::update_group(
        vault, cm, group_id, input, login, password, force,
    ))
    .await?;

    if had_password && !login.has_password {
        let (_, groups, settings) = load_config(cm)?;
        // As it was, or its password would not be looked for.
        let mut before = groups
            .iter()
            .find(|g| g.id == id)
            .ok_or_else(deleted)?
            .clone();
        before.password_source = Some(PasswordSource::Vault);
        if let Some(warning) = forget_password(vault, &before, &groups, &settings).await {
            let old = edited.vault_warning.into_iter();
            edited.vault_warning = Some(old.chain([warning]).collect::<Vec<_>>().join("\n"));
        }
    }
    Ok(edited)
}
