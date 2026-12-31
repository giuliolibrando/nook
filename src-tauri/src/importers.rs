//! Multi-source connection importer and native OS file picker backed by `rustconn-core`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::Command;

use rustconn_core::config::ConfigManager;
use rustconn_core::export::{
    EncryptedExportError, EncryptedExportFile, NativeExport, NativeImportError,
};
use rustconn_core::import::{
    AnsibleInventoryImporter, AsbruImporter, CsvImporter, ImportResult, ImportSource,
    ImportWarning, LibvirtXmlImporter, MRemoteNgImporter, MobaXtermImporter, PuttyImporter,
    RdmImporter, RdpFileImporter, RemminaImporter, RoyalTsImporter, SecureCrtImporter,
    SshConfigImporter, VirtViewerImporter, update_saved,
};
use rustconn_core::models::{Connection, ConnectionGroup, Credentials, PasswordSource};
use secrecy::SecretString;
use serde::Serialize;
use uuid::Uuid;

use crate::config_write::config_write_lock;
use crate::extras::{
    ImportAppliedDto, ImportKey, ImportedCommands, PlannedChange, PlannedConnection,
    SourcePreviewDto,
};
use crate::folder_source::store_password;
use crate::inventory::{InventorySnapshot, load_inventory_with_cm, refuse_option_as_destination};
use crate::settings_ext::commands_by_name;
use crate::vault::{VaultState, load_config, update_password_source};

/// Metadata for one import source card in the Import Connections modal.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ImportSourceDto {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) icon: String,
    pub(crate) available: bool,
    pub(crate) requires_file: bool,
    pub(crate) extensions: Vec<String>,
}

fn source_card(
    id: &str,
    name: &str,
    description: &str,
    icon: &str,
    available: bool,
    requires_file: bool,
    extensions: &[&str],
) -> ImportSourceDto {
    ImportSourceDto {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        icon: icon.to_string(),
        available,
        requires_file,
        extensions: extensions.iter().map(|e| (*e).to_string()).collect(),
    }
}

/// Lists all supported import sources with real system availability detection.
#[expect(
    clippy::too_many_lines,
    reason = "static catalog of all 18 supported rustconn-core import formats"
)]
pub(crate) fn list_import_sources() -> Vec<ImportSourceDto> {
    let ansible_ok = AnsibleInventoryImporter::new().is_available();
    let asbru_ok = AsbruImporter::new().is_available();
    let ssh_ok = SshConfigImporter::new().is_available();
    let remmina_ok = RemminaImporter::new().is_available();

    vec![
        source_card(
            "rustconn_native",
            "Nook and RustConn (.rcn)",
            "Import from a RustConn native export file",
            "code-file",
            true,
            true,
            &["rcn", "json"],
        ),
        source_card(
            "ansible_auto",
            "Ansible Inventory",
            "Import from Ansible inventory files",
            "terminal",
            ansible_ok,
            false,
            &[],
        ),
        source_card(
            "ansible_file",
            "Ansible Inventory File",
            "Import from a specific Ansible inventory file",
            "code-file",
            true,
            true,
            &["ini", "yml", "yaml", "hosts", "cfg"],
        ),
        source_card(
            "asbru_auto",
            "Asbru-CM",
            "Import from Asbru-CM / PAC Manager config",
            "terminal",
            asbru_ok,
            false,
            &[],
        ),
        source_card(
            "asbru_file",
            "Asbru-CM YAML File",
            "Import from a specific Asbru-CM YAML file",
            "doc",
            true,
            true,
            &["yml", "yaml"],
        ),
        source_card(
            "csv_file",
            "CSV",
            "Import connections from a comma-separated CSV file",
            "table",
            true,
            true,
            &["csv", "tsv"],
        ),
        source_card(
            "ssh_config_auto",
            "SSH Config (~/.ssh/config)",
            "Import hosts from your local OpenSSH config",
            "terminal",
            ssh_ok,
            false,
            &[],
        ),
        source_card(
            "ssh_config_file",
            "SSH Config File",
            "Import from a specific OpenSSH config file",
            "doc",
            true,
            true,
            &["config", "conf", "ssh"],
        ),
        source_card(
            "remmina_auto",
            "Remmina",
            "Import from Remmina connection profiles",
            "desktop",
            remmina_ok,
            false,
            &[],
        ),
        source_card(
            "mobaxterm_file",
            "MobaXterm (.mxtsessions)",
            "Import from a MobaXterm session export file",
            "doc",
            true,
            true,
            &["mxtsessions", "ini"],
        ),
        source_card(
            "mremoteng_file",
            "mRemoteNG (.xml)",
            "Import from an mRemoteNG XML export file",
            "code-file",
            true,
            true,
            &["xml"],
        ),
        source_card(
            "putty_file",
            "PuTTY (.reg)",
            "Import sessions from a PuTTY registry export",
            "doc",
            true,
            true,
            &["reg"],
        ),
        source_card(
            "royalts_file",
            "Royal TS (.rtsz / .rtsx / .json)",
            "Import from a Royal TS document",
            "code-file",
            true,
            true,
            &["rtsz", "rtsx", "json"],
        ),
        source_card(
            "rdm_file",
            "Remote Desktop Manager (.rdm / .json)",
            "Import from a Devolutions RDM export",
            "desktop",
            true,
            true,
            &["rdm", "json"],
        ),
        source_card(
            "securecrt_file",
            "SecureCRT (.ini)",
            "Import sessions from a SecureCRT INI file",
            "doc",
            true,
            true,
            &["ini"],
        ),
        source_card(
            "rdp_file",
            "RDP File (.rdp)",
            "Import from a Microsoft Remote Desktop file",
            "desktop",
            true,
            true,
            &["rdp"],
        ),
        source_card(
            "vv_file",
            "Virt-Viewer (.vv)",
            "Import SPICE or VNC connection from a .vv file",
            "desktop",
            true,
            true,
            &["vv"],
        ),
        source_card(
            "libvirt_file",
            "Libvirt XML",
            "Import VM consoles from a Libvirt XML domain file",
            "code-file",
            true,
            true,
            &["xml"],
        ),
    ]
}

#[cfg(target_os = "linux")]
fn choose_with_gtk(
    title: &str,
    dialog: crate::gtk_desktop::Dialog,
) -> Result<Option<String>, String> {
    let chosen = crate::gtk_desktop::choose(title, dialog)?;
    Ok(chosen.map(|path| path.to_string_lossy().into_owned()))
}

/// Opens a native OS file picker dialog and returns the selected path (or `None` if cancelled).
pub(crate) fn pick_import_file(
    title: &str,
    #[cfg_attr(
        target_os = "macos",
        expect(unused_variables, reason = "the dialog of macOS shows every file")
    )]
    extensions: &[String],
) -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        let escaped_title = title.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("POSIX path of (choose file with prompt \"{escaped_title}\")");
        let output = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| format!("Failed to open macOS file dialog: {e}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok((!path.is_empty()).then_some(path))
    }

    #[cfg(target_os = "linux")]
    {
        choose_with_gtk(title, crate::gtk_desktop::Dialog::Open(extensions.to_vec()))
    }

    #[cfg(target_os = "windows")]
    {
        crate::windows_dialogs::choose(
            title,
            crate::windows_dialogs::Dialog::Open(extensions.to_vec()),
        )
    }
}

/// Opens a native OS folder picker dialog and returns the selected directory path (or `None` if cancelled).
pub(crate) fn pick_directory(title: &str) -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        let escaped_title = title.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("POSIX path of (choose folder with prompt \"{escaped_title}\")");
        let output = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| format!("Failed to open macOS folder dialog: {e}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout)
            .trim()
            .trim_end_matches('/')
            .to_string();
        Ok((!path.is_empty()).then_some(path))
    }

    #[cfg(target_os = "linux")]
    {
        choose_with_gtk(title, crate::gtk_desktop::Dialog::Folder)
    }

    #[cfg(target_os = "windows")]
    {
        crate::windows_dialogs::choose(title, crate::windows_dialogs::Dialog::Folder)
    }
}

/// Opens a native OS Save dialog and returns the chosen path (or `None` if cancelled).
pub(crate) fn pick_save_path(title: &str, default_name: &str) -> Result<Option<String>, String> {
    let chosen: Option<String> = {
        #[cfg(target_os = "macos")]
        {
            let escaped_title = title.replace('\\', "\\\\").replace('"', "\\\"");
            let escaped_name = default_name.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "POSIX path of (choose file name with prompt \"{escaped_title}\" default name \"{escaped_name}\")"
            );
            let output = Command::new("osascript")
                .args(["-e", &script])
                .output()
                .map_err(|e| format!("Failed to open macOS save dialog: {e}"))?;
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                (!path.is_empty()).then_some(path)
            } else {
                None
            }
        }

        #[cfg(target_os = "linux")]
        {
            choose_with_gtk(
                title,
                crate::gtk_desktop::Dialog::Save(default_name.to_string()),
            )?
        }

        #[cfg(target_os = "windows")]
        {
            crate::windows_dialogs::choose(
                title,
                crate::windows_dialogs::Dialog::Save(default_name.to_string()),
            )?
        }
    };

    Ok(chosen)
}

/// Asks where to save `content`, writes it there, and returns the path (or `None` if cancelled).
pub(crate) fn save_text_file(
    title: &str,
    default_name: &str,
    content: &str,
) -> Result<Option<String>, String> {
    let Some(path) = pick_save_path(title, default_name)? else {
        return Ok(None);
    };

    std::fs::write(&path, content).map_err(|e| format!("Failed to write file {path}: {e}"))?;
    Ok(Some(path))
}

/// What an importer read, before it is merged into the configuration.
pub(crate) struct ImportedFile {
    pub(crate) result: ImportResult,
    /// The kinds of data in the file that Nook does not import, as text for the user.
    pub(crate) left_out: Vec<String>,
    /// Whether the file is an encrypted one of Nook, whose passwords go to the vault.
    pub(crate) keeps_passwords: bool,
}

/// What the error of an encrypted file without its passphrase starts with.
pub(crate) const NEEDS_PASSPHRASE: &str = "ENCRYPTED_EXPORT";

#[cfg(test)]
pub(crate) fn execute_importer(
    source_id: &str,
    file_path: Option<&Path>,
) -> Result<ImportedFile, String> {
    read_source(source_id, file_path, None)
}

fn read_source(
    source_id: &str,
    file_path: Option<&Path>,
    passphrase: Option<&SecretString>,
) -> Result<ImportedFile, String> {
    let require_path = || -> Result<&Path, String> {
        let p = file_path.ok_or_else(|| "Please choose a file to import".to_string())?;
        if !p.is_file() {
            return Err(format!("File not found: {}", p.display()));
        }
        Ok(p)
    };

    if source_id == "rustconn_native" {
        let path = require_path()?;
        let failed = |e: NativeImportError| format!("Native import error: {e}");
        let encrypted = EncryptedExportFile::probe(path).map_err(failed)?;
        let keeps_passwords = encrypted.is_some();
        let (native, credentials) = match encrypted {
            Some(file) => {
                let passphrase = passphrase.ok_or(NEEDS_PASSPHRASE)?;
                let opened = file.decrypt(passphrase).map_err(|e| match e {
                    EncryptedExportError::IncorrectPassphrase => {
                        "The passphrase is not the one of this file".to_string()
                    }
                    other => format!("Native import error: {other}"),
                })?;
                (opened.export, opened.credentials)
            }
            None => (
                NativeExport::from_file(path).map_err(failed)?,
                HashMap::new(),
            ),
        };
        let left_out = [
            ("templates", native.templates.len()),
            ("clusters", native.clusters.len()),
            ("global variables", native.variables.len()),
            ("snippets", native.snippets.len()),
            ("smart folders", native.smart_folders.len()),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(kind, count)| format!("Not imported from the file: {kind} ({count})"))
        .collect();
        let result = ImportResult {
            connections: native.connections,
            groups: native.groups,
            credentials,
            ..ImportResult::default()
        };
        return Ok(ImportedFile {
            result,
            left_out,
            keeps_passwords,
        });
    }

    let result: ImportResult = match source_id {
        "ansible_auto" => AnsibleInventoryImporter::new().import(),
        "ansible_file" => AnsibleInventoryImporter::new().import_from_path(require_path()?),
        "asbru_auto" => AsbruImporter::new().import(),
        "asbru_file" => AsbruImporter::new().import_from_path(require_path()?),
        "csv_file" => CsvImporter::new().import_from_path(require_path()?),
        "ssh_config_auto" => SshConfigImporter::new().import(),
        "ssh_config_file" => SshConfigImporter::new().import_from_path(require_path()?),
        "remmina_auto" => RemminaImporter::new().import(),
        "mobaxterm_file" => MobaXtermImporter::default().import_from_path(require_path()?),
        "mremoteng_file" => MRemoteNgImporter::default().import_from_path(require_path()?),
        "putty_file" => PuttyImporter::default().import_from_path(require_path()?),
        "royalts_file" => RoyalTsImporter::default().import_from_path(require_path()?),
        "rdm_file" => RdmImporter::new().import_from_path(require_path()?),
        "securecrt_file" => SecureCrtImporter::default().import_from_path(require_path()?),
        "rdp_file" => RdpFileImporter.import_from_path(require_path()?),
        "vv_file" => VirtViewerImporter.import_from_path(require_path()?),
        "libvirt_file" => LibvirtXmlImporter.import_from_path(require_path()?),
        _ => return Err(format!("Unsupported import source: {source_id}")),
    }
    .map_err(|e| format!("Import failed: {e}"))?;

    Ok(ImportedFile {
        result,
        left_out: Vec::new(),
        keeps_passwords: false,
    })
}

/// The group that receives the connections the source has in no group.
fn fallback_group_name(source_id: &str) -> &'static str {
    match source_id {
        "rustconn_native" => "RustConn Native Import",
        "ansible_auto" | "ansible_file" => "Ansible Import",
        "asbru_auto" | "asbru_file" => "Asbru-CM Import",
        "csv_file" => "CSV Import",
        "ssh_config_auto" | "ssh_config_file" => "SSH Config Import",
        "remmina_auto" => "Remmina Import",
        "mobaxterm_file" => "MobaXterm Import",
        "mremoteng_file" => "mRemoteNG Import",
        "putty_file" => "PuTTY Import",
        "royalts_file" => "Royal TS Import",
        "rdm_file" => "RDM Import",
        "securecrt_file" => "SecureCRT Import",
        "rdp_file" => "RDP Import",
        "vv_file" => "Virt-Viewer Import",
        "libvirt_file" => "Libvirt Import",
        _ => "Imported Connections",
    }
}

/// Runs the selected importer and merges non-duplicate connections/groups into RustConn config.
pub(crate) fn run_import_source(
    source_id: &str,
    file_path: Option<&str>,
) -> Result<ImportAppliedDto, String> {
    let cm = ConfigManager::new().map_err(|e| format!("Config error: {e}"))?;
    run_import_source_with_cm(&cm, source_id, file_path)
}

pub(crate) fn run_import_source_with_cm(
    cm: &ConfigManager,
    source_id: &str,
    file_path: Option<&str>,
) -> Result<ImportAppliedDto, String> {
    merge_source(cm, source_id, file_path, None, &Wanted::All, &[]).map(|(applied, _)| applied)
}

/// Which connections of a source to import.
pub(crate) enum Wanted {
    All,
    /// None yet: only tell what there is.
    Preview,
    /// Those of them that are already here are updated.
    Only(Vec<ImportKey>),
}

/// Imports a source and puts the passwords of an encrypted export in the vault.
pub(crate) async fn import_source(
    vault: &VaultState,
    cm: ConfigManager,
    source_id: String,
    file_path: Option<String>,
    passphrase: Option<SecretString>,
    wanted: Wanted,
    allowed: Vec<ImportedCommands>,
) -> Result<ImportAppliedDto, String> {
    let reader = cm.clone();
    let (mut applied, passwords) = tokio::task::spawn_blocking(move || {
        merge_source(
            &reader,
            &source_id,
            file_path.as_deref(),
            passphrase.as_ref(),
            &wanted,
            &allowed,
        )
    })
    .await
    .map_err(|e| format!("Import task failed: {e}"))??;

    let (_, groups, settings) = load_config(&cm)?;
    for (id, credentials) in passwords {
        let (name, saved) = if let Some(group) = groups.iter().find(|g| g.id == id) {
            let saved = store_password(vault, group, &groups, &settings, credentials.password);
            (group.name.clone(), saved.await)
        } else if let Some(password) = credentials.password {
            let conn = applied.inventory.connections.iter();
            let name = conn.clone().find(|c| c.id == id.to_string());
            let name = name.map_or_else(String::new, |c| c.name.clone());
            let saved = match vault.would_replace_password(&cm, id).await {
                Ok(true) => Err(
                    "the vault already has the password of another connection with this name"
                        .to_string(),
                ),
                Ok(false) => vault
                    .store_for_connection_with_cm(
                        &cm,
                        &id.to_string(),
                        credentials.username,
                        password,
                        credentials.domain,
                    )
                    .await
                    .map(|_| ()),
                Err(error) => Err(error),
            };
            (name, saved)
        } else {
            continue;
        };
        if let Err(error) = saved {
            ask_after_all(&cm, id);
            applied.passwords_not_imported += 1;
            applied
                .issues
                .push(format!("The password of \"{name}\" was not saved: {error}"));
        }
    }
    Ok(applied)
}

/// Makes the connection or group `id` ask for the password that could not be saved. The vault may
/// have one of the same name, which is not for it.
fn ask_after_all(cm: &ConfigManager, id: Uuid) {
    let _ = update_password_source(cm, id, |_| Some(PasswordSource::Prompt));
    let _lock = config_write_lock();
    let Ok(mut groups) = cm.load_groups() else {
        return;
    };
    if let Some(group) = groups.iter_mut().find(|g| g.id == id) {
        group.password_source = Some(PasswordSource::Prompt);
        if let Err(error) = cm.save_groups(&groups) {
            tracing::warn!(%error, "The group of a password that was not saved still looks for it");
        }
    }
}

/// Finds the group each imported group stands for: the one with its id, else the one at the same
/// place in the tree. The others are returned to be added.
fn match_groups(
    imported: Vec<ConnectionGroup>,
    existing: &[ConnectionGroup],
) -> (HashMap<Uuid, Uuid>, Vec<ConnectionGroup>) {
    let mut final_ids = HashMap::new();
    let mut new_groups: Vec<ConnectionGroup> = Vec::new();
    let mut pending = imported;
    while !pending.is_empty() {
        let pending_ids: HashSet<Uuid> = pending.iter().map(|g| g.id).collect();
        let is_ready = |g: &ConnectionGroup| g.parent_id.is_none_or(|p| !pending_ids.contains(&p));
        let (mut ready, waiting): (Vec<_>, Vec<_>) = pending.into_iter().partition(is_ready);
        pending = waiting;
        if ready.is_empty() {
            // Groups inside each other, in a damaged file: one of them goes to the top.
            let mut group = pending.remove(0);
            group.parent_id = None;
            ready.push(group);
        }
        for mut group in ready {
            if final_ids.contains_key(&group.id) {
                continue;
            }
            group.parent_id = group.parent_id.and_then(|p| {
                let is_known = || existing.iter().any(|g| g.id == p);
                final_ids
                    .get(&p)
                    .copied()
                    .or_else(|| is_known().then_some(p))
            });
            let same = existing.iter().find(|g| g.id == group.id).or_else(|| {
                existing.iter().find(|g| {
                    g.parent_id == group.parent_id
                        && g.name.trim().to_lowercase() == group.name.trim().to_lowercase()
                })
            });
            if let Some(same) = same {
                final_ids.insert(group.id, same.id);
            } else {
                final_ids.insert(group.id, group.id);
                new_groups.push(group);
            }
        }
    }
    (final_ids, new_groups)
}

/// Keeps the groups that hold one of `connections`, at any depth.
pub(crate) fn keep_used_groups(groups: &mut Vec<ConnectionGroup>, connections: &[Connection]) {
    let mut used = HashSet::new();
    for conn in connections {
        let mut current = conn.group_id;
        while let Some(id) = current.filter(|id| used.insert(*id)) {
            current = groups.iter().find(|g| g.id == id).and_then(|g| g.parent_id);
        }
    }
    groups.retain(|g| used.contains(&g.id));
}

fn point_to(ids: &mut [Uuid], final_ids: &HashMap<Uuid, Uuid>) {
    for id in ids {
        *id = final_ids.get(id).copied().unwrap_or(*id);
    }
}

/// Points jump hosts that were skipped at the connection they are a duplicate of, and warns about
/// those that are nowhere.
fn link_jump_hosts(
    result: &mut ImportResult,
    final_ids: &HashMap<Uuid, Uuid>,
    existing: &[Connection],
) {
    for group in &mut result.groups {
        point_to(group.ssh_jump_host_id.as_mut_slice(), final_ids);
        point_to(&mut group.ssh_fallback_jump_host_ids, final_ids);
    }
    let known: HashSet<Uuid> = existing
        .iter()
        .chain(&result.connections)
        .map(|c| c.id)
        .collect();
    let mut warnings = Vec::new();
    for conn in &mut result.connections {
        point_to(&mut conn.fallback_jump_host_ids, final_ids);
        let Some(jump) = conn.jump_host_id() else {
            continue;
        };
        let jump = final_ids.get(&jump).copied().unwrap_or(jump);
        conn.set_jump_host_id(jump);
        if !known.contains(&jump) {
            warnings.push(ImportWarning::JumpHostMissing {
                connection_name: conn.name.clone(),
            });
        }
    }
    result.warnings.extend(warnings);
}

/// Makes the connections whose password was in the source ask for it, and returns how many
/// passwords are left out. Nothing stores them, so they would be looked up in vain.
fn ask_for_passwords(result: &mut ImportResult) -> usize {
    let mut left_out = 0;
    for conn in &mut result.connections {
        let Some(credentials) = result.credentials.get(&conn.id) else {
            continue;
        };
        if conn.password_source == PasswordSource::Vault {
            conn.password_source = PasswordSource::Prompt;
        }
        left_out += usize::from(credentials.password.is_some());
    }
    left_out
}

/// Keeps the passwords saved here from the connections and groups of a file, which are looked up
/// by names that the file chooses: they ask for theirs, unless it came with them. Returns how many
/// would have used a saved one.
fn keep_passwords_apart(
    result: &mut ImportResult,
    existing: &[ConnectionGroup],
    keeps_passwords: bool,
) -> usize {
    let credentials = &result.credentials;
    let came_along = |id: &Uuid| {
        let password = credentials.get(id).and_then(|c| c.password.as_ref());
        keeps_passwords && password.is_some()
    };
    let is_here = |id: Option<Uuid>| existing.iter().any(|g| Some(g.id) == id);
    for group in &mut result.groups {
        let is_own = match &group.password_source {
            Some(PasswordSource::Vault) => came_along(&group.id),
            // The user is asked before about the command.
            Some(PasswordSource::Script(_) | PasswordSource::Prompt) => true,
            Some(PasswordSource::Variable(_)) => false,
            Some(PasswordSource::Inherit | PasswordSource::None) | None => {
                !is_here(group.parent_id)
            }
        };
        if !is_own {
            group.password_source = Some(PasswordSource::Prompt);
        }
    }
    let mut asking = 0;
    for conn in &mut result.connections {
        let is_own = match &conn.password_source {
            PasswordSource::Vault => came_along(&conn.id),
            PasswordSource::Script(_) | PasswordSource::Prompt => true,
            PasswordSource::Inherit => conn.group_id.is_some() && !is_here(conn.group_id),
            // Without one, the vault is searched all the same.
            PasswordSource::Variable(_) | PasswordSource::None => false,
        };
        // An entry of the vault that the file names.
        conn.vault_entry = None;
        if !is_own {
            asking += usize::from(conn.password_source != PasswordSource::None);
            conn.password_source = PasswordSource::Prompt;
        }
    }
    asking
}

/// Gives the connections without a group the one of their source, creating it when needed.
fn put_in_fallback_group(result: &mut ImportResult, source_id: &str, existing: &[ConnectionGroup]) {
    if result.connections.iter().all(|c| c.group_id.is_some()) {
        return;
    }
    let name = fallback_group_name(source_id);
    let same = existing
        .iter()
        .chain(&result.groups)
        .find(|g| g.name.eq_ignore_ascii_case(name))
        .map(|g| g.id);
    let id = same.unwrap_or_else(|| {
        let mut group = ConnectionGroup::new(name.to_string());
        group.expanded = true;
        let id = group.id;
        result.groups.push(group);
        id
    });
    for conn in &mut result.connections {
        conn.group_id.get_or_insert(id);
    }
}

/// What the source has that could not be read.
fn problems_of(result: &ImportResult) -> Vec<String> {
    let errors = result.errors.iter().map(ToString::to_string);
    let skipped = result.skipped.iter();
    errors
        .chain(skipped.map(|s| format!("Skipped {}: {}", s.identifier, s.reason)))
        .collect()
}

/// What in `result` runs commands by itself and is not among those the user has allowed.
fn commands_to_allow(
    source_id: &str,
    result: &ImportResult,
    updates: &[(usize, Connection)],
    saved: &[Connection],
    allowed: &[ImportedCommands],
) -> Vec<ImportedCommands> {
    // The configuration of a program on this computer, where it runs the same commands. A file
    // can come from anybody.
    if source_id.ends_with("_auto") {
        return Vec::new();
    }
    let mut found = commands_by_name(&result.groups, &result.connections);
    for (index, updated) in updates {
        let own = commands_by_name(&[], std::slice::from_ref(&saved[*index]));
        let mut brought = commands_by_name(&[], std::slice::from_ref(updated));
        for item in &mut brought {
            item.commands
                .retain(|command| !own.iter().any(|item| item.commands.contains(command)));
        }
        found.extend(brought.into_iter().filter(|item| !item.commands.is_empty()));
    }
    found.retain(|item| !allowed.contains(item));
    found
}

/// Says in `planned` what the source would change in the saved connections that it also has.
/// Returns the chosen ones as they become, with their place in `saved`.
fn plan_updates(
    matched: Vec<(usize, Uuid, Connection)>,
    saved: &[Connection],
    final_ids: &HashMap<Uuid, Uuid>,
    names: &HashMap<Uuid, String>,
    planned: &mut [PlannedConnection],
    wanted: &Wanted,
) -> Vec<(usize, Connection)> {
    let places: HashMap<Uuid, usize> = saved.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    let mut seen = HashSet::new();
    let mut chosen = Vec::new();
    for (plan, id, conn) in matched {
        let Some(&index) = places.get(&id) else {
            continue;
        };
        let jump_host = |jump| final_ids.get(&jump).copied().filter(|found| *found != id);
        let update = match update_saved(&saved[index], &conn, jump_host) {
            Ok(update) => update,
            Err(reason) => {
                planned[plan].kept = Some(reason.to_string());
                continue;
            }
        };
        // The source may have it twice.
        if !seen.insert(id) {
            continue;
        }
        // The user knows jump hosts by their names.
        let to_show = |field: &str, value: Option<String>| {
            if field != "jump_host_id" {
                return value;
            }
            let id: Uuid = serde_json::from_str(&value?).ok()?;
            names
                .get(&id)
                .map(|name| serde_json::Value::from(name.as_str()).to_string())
        };
        let changes = update.changes.into_iter();
        planned[plan].changes = changes
            .map(|change| PlannedChange {
                before: to_show(&change.field, change.before),
                after: to_show(&change.field, change.after),
                field: change.field,
            })
            .collect();
        if matches!(wanted, Wanted::Only(keys) if keys.contains(&planned[plan].key)) {
            chosen.push((index, update.connection));
        }
    }
    chosen
}

/// The jump host of a connection or of its groups, for the user to see.
fn jump_host_of(
    conn: &Connection,
    groups: &[ConnectionGroup],
    names: &HashMap<Uuid, String>,
) -> Option<String> {
    if let rustconn_core::models::ProtocolConfig::Ssh(config)
    | rustconn_core::models::ProtocolConfig::Sftp(config) = &conn.protocol_config
        && let Some(jump) = config.proxy_jump.as_deref().map(str::trim)
        && !jump.is_empty()
    {
        return Some(jump.to_string());
    }
    let mut jump = conn.jump_host_id();
    let mut current = conn.group_id;
    for _ in groups {
        let Some(group) = groups.iter().find(|g| Some(g.id) == current) else {
            break;
        };
        jump = jump.or(group.ssh_jump_host_id);
        current = group.parent_id;
    }
    names.get(&jump?).cloned()
}

fn import_key(conn: &Connection, groups: &[ConnectionGroup]) -> ImportKey {
    let mut folders = Vec::new();
    let mut current = conn.group_id;
    // As many steps as there are groups, which also ends a circle in a damaged file.
    for _ in groups {
        let Some(group) = groups.iter().find(|g| Some(g.id) == current) else {
            break;
        };
        folders.push(group.name.as_str());
        current = group.parent_id;
    }
    folders.reverse();
    ImportKey {
        name: conn.name.clone(),
        host: conn.host.clone(),
        port: conn.port,
        protocol: crate::cloud::protocol_name(conn).to_string(),
        folder: folders.join(" / "),
        nth: 0,
    }
}

/// The answer to an import that waits for the user to allow what is in `waiting`.
const fn nothing_imported(
    waiting: Vec<ImportedCommands>,
    inventory: InventorySnapshot,
) -> ImportAppliedDto {
    ImportAppliedDto {
        imported_count: 0,
        updated_count: 0,
        skipped_duplicates: 0,
        passwords_not_imported: 0,
        skipped_entries: 0,
        warning_count: 0,
        error_count: 0,
        issues: Vec::new(),
        waiting,
        preview: None,
        inventory,
    }
}

/// Takes the passwords of the connections and groups that are being added.
fn passwords_of_added(result: &mut ImportResult) -> LeftPasswords {
    let credentials = std::mem::take(&mut result.credentials);
    let added = |id: &Uuid| {
        result.connections.iter().any(|c| c.id == *id) || result.groups.iter().any(|g| g.id == *id)
    };
    credentials
        .into_iter()
        .filter(|(id, _)| added(id))
        .collect()
}

/// Decides which passwords the added connections use. Returns how many are left out, and those to
/// put in the vault.
fn split_passwords(
    result: &mut ImportResult,
    existing: &[ConnectionGroup],
    source_id: &str,
    keeps_passwords: bool,
    issues: &mut Vec<String>,
) -> (usize, LeftPasswords) {
    let left_out = if keeps_passwords {
        0
    } else {
        ask_for_passwords(result)
    };
    // A program on this computer has the connections of the user; a file can be of anybody.
    if !source_id.ends_with("_auto") {
        let asking = keep_passwords_apart(result, existing, keeps_passwords);
        if asking > 0 {
            issues.push(format!(
                "Imported connections that ask for their password instead of using a saved one: {asking}"
            ));
        }
    }
    let passwords = if keeps_passwords {
        passwords_of_added(result)
    } else {
        Vec::new()
    };
    (left_out, passwords)
}

/// A path as it was pasted: Windows copies one from Explorer in quotation marks.
fn unquoted(path: &str) -> &str {
    let path = path.trim();
    // macOS turns the quotation marks typed in a field into curly ones, sometimes only the first.
    let marks = ['"', '\u{201c}', '\u{201d}'];
    path.strip_prefix(marks)
        .and_then(|rest| rest.strip_suffix(marks))
        .unwrap_or(path)
}

/// The passwords that still have to go to the vault, by the connection or group they are of.
type LeftPasswords = Vec<(Uuid, Credentials)>;

#[expect(
    clippy::too_many_lines,
    reason = "one pass over what was read, and every step needs what the one before found"
)]
fn merge_source(
    cm: &ConfigManager,
    source_id: &str,
    file_path: Option<&str>,
    passphrase: Option<&SecretString>,
    wanted: &Wanted,
    allowed: &[ImportedCommands],
) -> Result<(ImportAppliedDto, LeftPasswords), String> {
    let path_opt = file_path
        .map(unquoted)
        .filter(|s| !s.is_empty())
        .map(Path::new);
    let ImportedFile {
        mut result,
        left_out,
        keeps_passwords,
    } = read_source(source_id, path_opt, passphrase)?;
    let mut issues = left_out;
    let mut error_count = result.errors.len();
    issues.extend(problems_of(&result));
    let unread = issues.clone();

    let _lock = config_write_lock();
    let mut existing_conns = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let mut existing_groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;

    // Connections that are already here, by id or by name and address.
    let key = |c: &Connection| (c.name.to_lowercase(), c.host.to_lowercase(), c.port);
    let mut by_id: HashMap<Uuid, &Connection> = existing_conns.iter().map(|c| (c.id, c)).collect();
    let mut by_key: HashMap<_, Vec<&Connection>> = HashMap::new();
    for conn in &existing_conns {
        by_key.entry(key(conn)).or_default().push(conn);
    }
    let mut final_ids = HashMap::new();
    let mut skipped_duplicates = 0usize;
    let mut to_add: Vec<Connection> = Vec::new();
    let mut planned = Vec::new();
    // Those that are already here: their place in `planned` and the id of the saved one.
    let mut matched = Vec::new();
    let mut leaves_out = false;
    let mut seen = HashSet::new();
    let mut like_it: HashMap<ImportKey, usize> = HashMap::new();
    let names: HashMap<Uuid, String> = existing_conns
        .iter()
        .chain(&result.connections)
        .map(|c| (c.id, format!("{} ({})", c.name, c.host)))
        .collect();
    for conn in std::mem::take(&mut result.connections) {
        // Also when the first one is left out: the user has not seen the others.
        if !seen.insert(conn.id) {
            skipped_duplicates += 1;
            continue;
        }
        let mut import_key = import_key(&conn, &result.groups);
        let nth = like_it.entry(import_key.clone()).or_insert(0);
        import_key.nth = *nth;
        *nth += 1;
        let mut plan = PlannedConnection {
            key: import_key,
            username: conn.username.clone(),
            via: jump_host_of(&conn, &result.groups, &names),
            existing: None,
            changes: Vec::new(),
            kept: None,
            refused: None,
        };
        if let Some(same) = by_id.remove(&conn.id) {
            plan.existing = Some(same.name.clone());
            final_ids.insert(conn.id, conn.id);
            skipped_duplicates += 1;
            if key(same) == key(&conn) {
                matched.push((planned.len(), same.id, conn));
            } else {
                issues.push(format!(
                    "\"{}\" ({}) not imported: it is already here as \"{}\" ({})",
                    conn.name, conn.host, same.name, same.host
                ));
            }
        } else if let Some(alike) = by_key.get(&key(&conn)) {
            // They may differ only in the login.
            let same = alike
                .iter()
                .find(|saved| saved.username == conn.username)
                .unwrap_or(&alike[0]);
            plan.existing = Some(conn.name.clone());
            final_ids.insert(conn.id, same.id);
            skipped_duplicates += 1;
            matched.push((planned.len(), same.id, conn));
        } else if let Err(reason) =
            refuse_option_as_destination(&conn.host, conn.username.as_deref())
        {
            error_count += 1;
            issues.push(format!("\"{}\" not imported: {reason}", conn.name));
            plan.refused = Some(reason);
        } else if matches!(wanted, Wanted::Only(keys) if !keys.contains(&plan.key)) {
            leaves_out = true;
        } else {
            // It can be the jump host of one that is updated.
            final_ids.insert(conn.id, conn.id);
            to_add.push(conn);
        }
        planned.push(plan);
    }
    result.connections = to_add;
    let updates = plan_updates(
        matched,
        &existing_conns,
        &final_ids,
        &names,
        &mut planned,
        wanted,
    );
    skipped_duplicates -= updates.len();
    // Nor do folders come along that nobody chose.
    leaves_out |= result.connections.is_empty() && !updates.is_empty();

    let (group_ids, new_groups) =
        match_groups(std::mem::take(&mut result.groups), &existing_groups);
    for conn in &mut result.connections {
        conn.group_id = conn.group_id.and_then(|id| {
            let known = existing_groups.iter().any(|g| g.id == id).then_some(id);
            group_ids.get(&id).copied().or(known)
        });
    }
    result.groups = new_groups;
    // Only the native format has ids to recognise an empty folder the next time.
    if source_id != "rustconn_native" || leaves_out {
        keep_used_groups(&mut result.groups, &result.connections);
    }
    if matches!(wanted, Wanted::Preview) {
        let mut answer = nothing_imported(Vec::new(), load_inventory_with_cm(cm)?);
        answer.preview = Some(SourcePreviewDto {
            connections: planned,
            new_folders: result.groups.len(),
            issues: unread,
        });
        return Ok((answer, Vec::new()));
    }
    let waiting = commands_to_allow(source_id, &result, &updates, &existing_conns, allowed);
    if !waiting.is_empty() {
        let asked = nothing_imported(waiting, load_inventory_with_cm(cm)?);
        return Ok((asked, Vec::new()));
    }

    link_jump_hosts(&mut result, &final_ids, &existing_conns);
    let (passwords_not_imported, passwords) = split_passwords(
        &mut result,
        &existing_groups,
        source_id,
        keeps_passwords,
        &mut issues,
    );
    issues.extend(result.warnings.iter().map(ToString::to_string));

    let imported_count = result.connections.len();
    put_in_fallback_group(&mut result, source_id, &existing_groups);

    if !result.groups.is_empty() {
        existing_groups.append(&mut result.groups);
        cm.save_groups(&existing_groups)
            .map_err(|e| format!("Failed to save groups: {e}"))?;
    }
    if !updates.is_empty() {
        cm.refresh_connections_backup("pre-import-update")
            .map_err(|e| format!("Failed to save connections: {e}"))?;
    }
    for (index, updated) in &updates {
        existing_conns[*index].clone_from(updated);
    }
    if imported_count > 0 || !updates.is_empty() {
        existing_conns.append(&mut result.connections);
        cm.save_connections(&existing_conns)
            .map_err(|e| format!("Failed to save imported connections: {e}"))?;
    }

    let applied = ImportAppliedDto {
        imported_count,
        updated_count: updates.len(),
        skipped_duplicates,
        passwords_not_imported,
        skipped_entries: result.skipped.len(),
        warning_count: result.warnings.len(),
        error_count,
        issues,
        waiting: Vec::new(),
        preview: None,
        inventory: load_inventory_with_cm(cm)?,
    };
    Ok((applied, passwords))
}

#[cfg(test)]
mod tests {
    use rustconn_core::export::NativeExport;
    use rustconn_core::models::{Connection, ConnectionGroup, PasswordSource, Snippet};

    use super::run_import_source_with_cm;

    use crate::e2e_crud_tests::TempConfigDir;

    fn ssh(name: &str, host: &str) -> Connection {
        Connection::new_ssh(name.into(), host.into(), 22)
    }

    #[test]
    fn a_source_is_shown_first_and_only_what_is_chosen_is_imported() {
        use super::{Wanted, merge_source};
        let tmp = TempConfigDir::new("import-preview");
        tmp.cm
            .save_connections(&[ssh("old", "192.0.2.9")])
            .expect("saved");
        let mut outer = ConnectionGroup::new("Lab".into());
        let inner = ConnectionGroup::with_parent("Web".into(), outer.id);
        outer.expanded = false;
        let empty = ConnectionGroup::new("Empty".into());
        let (mut first, mut second) = (ssh("first", "192.0.2.1"), ssh("second", "192.0.2.2"));
        first.group_id = Some(inner.id);
        second.group_id = Some(empty.id);
        let mut export = NativeExport::new();
        export.connections = vec![first, second, ssh("old", "192.0.2.9"), ssh("bad", "-oX=1")];
        export.groups = vec![outer, inner, empty];
        let file = tmp.path.join("lab.rcn");
        export.to_file(&file).expect("written");
        let run = |wanted: &Wanted| {
            let path = file.to_str();
            let (applied, _) =
                merge_source(&tmp.cm, "rustconn_native", path, None, wanted, &[]).expect("read");
            applied
        };

        let preview = run(&Wanted::Preview).preview.expect("a preview");
        assert_eq!(tmp.cm.load_connections().expect("connections").len(), 1);
        assert!(tmp.cm.load_groups().expect("groups").is_empty());
        assert_eq!(preview.new_folders, 3);
        let seen: Vec<_> = preview.connections.iter().collect();
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[0].key.folder, "Lab / Web");
        assert_eq!(seen[2].existing.as_deref(), Some("old"));
        assert!(seen[3].refused.is_some());

        let done = run(&Wanted::Only(vec![seen[0].key.clone()]));
        assert_eq!((done.imported_count, done.preview.is_none()), (1, true));
        let names = |groups: Vec<ConnectionGroup>| groups.into_iter().map(|g| g.name).collect();
        let folders: Vec<String> = names(tmp.cm.load_groups().expect("groups"));
        assert_eq!(folders, ["Lab", "Web"]);
    }

    #[test]
    fn a_connection_that_is_already_here_is_updated_only_when_chosen() {
        use super::{Wanted, merge_source};
        use rustconn_core::models::ProtocolConfig;
        let tmp = TempConfigDir::new("import-update");
        let mut own = ssh("web", "192.0.2.1");
        own.password_source = PasswordSource::Vault;
        own.username = Some("deploy".into());
        tmp.cm
            .save_connections(&[ssh("other", "192.0.2.3"), own.clone()])
            .expect("saved");
        let mut file_conn = ssh("Web", "192.0.2.1");
        if let ProtocolConfig::Ssh(config) = &mut file_conn.protocol_config {
            config.key_path = Some("/keys/new".into());
            config.startup_command = Some("uptime".into());
        }
        let mut export = NativeExport::new();
        export.connections = vec![file_conn];
        export.groups = vec![ConnectionGroup::new("Empty".into())];
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        let import = |wanted: Wanted, allowed: &[_]| {
            let path = file.to_str();
            merge_source(&tmp.cm, "rustconn_native", path, None, &wanted, allowed)
                .expect("import")
                .0
        };
        let saved = || tmp.cm.load_connections().expect("connections");

        let plan = import(Wanted::Preview, &[]).preview.expect("a preview");
        let fields: Vec<_> = plan.connections[0].changes.iter().collect();
        assert_eq!(fields.len(), 2);
        assert!(fields.iter().any(|c| c.field == "key_path"));
        let key = || Wanted::Only(vec![plan.connections[0].key.clone()]);
        let left = import(Wanted::Only(Vec::new()), &[]);
        assert_eq!((left.updated_count, left.skipped_duplicates), (0, 1));

        // It brings a command, which the user has to allow first.
        let asked = import(key(), &[]);
        assert_eq!(asked.waiting.len(), 1);
        assert_eq!(saved()[1], own);
        let groups = tmp.cm.load_groups().expect("groups").len();
        let done = import(key(), &asked.waiting);
        assert_eq!((done.updated_count, done.imported_count), (1, 0));
        assert_eq!(done.skipped_duplicates, 0);
        assert_eq!(tmp.cm.load_groups().expect("groups").len(), groups);
        let after = saved();
        assert_eq!(after.len(), 2);
        assert_eq!(after[1].name, "web");
        assert_eq!(after[1].username, own.username);
        assert_eq!(after[1].password_source, PasswordSource::Vault);
        let ProtocolConfig::Ssh(config) = &after[1].protocol_config else {
            panic!("not SSH")
        };
        assert_eq!(config.key_path.as_deref(), Some("/keys/new".as_ref()));
        let copy = "connections.toml.pre-import-update.bak";
        assert!(tmp.cm.config_dir().join(copy).is_file());
        let again = import(Wanted::Preview, &[]).preview.expect("a preview");
        assert!(again.connections[0].changes.is_empty());
    }

    #[test]
    fn an_update_finds_the_twin_with_the_login_and_a_jump_host_of_the_same_file() {
        use super::{Wanted, merge_source};
        let tmp = TempConfigDir::new("import-update-twins");
        let twin = |user: &str| {
            let mut conn = ssh("dup", "192.0.2.1");
            conn.username = Some(user.into());
            conn
        };
        tmp.cm
            .save_connections(&[twin("u1"), twin("u2")])
            .expect("saved");
        let jump = ssh("bastion", "192.0.2.9");
        let mut first = twin("u1");
        first.description = Some("first".into());
        first.set_jump_host_id(jump.id);
        let mut second = twin("u2");
        second.description = Some("second".into());
        let mut export = NativeExport::new();
        export.connections = vec![first, second, twin("u3"), jump];
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        // As an editor on Windows saves it, and as Explorer copies its path.
        let text = std::fs::read_to_string(&file).expect("read");
        std::fs::write(&file, format!("\u{feff}{text}")).expect("write");
        let quoted = format!("\"{}\"", file.display());
        let import = |wanted: Wanted| {
            merge_source(
                &tmp.cm,
                "rustconn_native",
                Some(&quoted),
                None,
                &wanted,
                &[],
            )
            .expect("import")
            .0
        };

        let plan = import(Wanted::Preview)
            .preview
            .expect("a preview")
            .connections;
        let hop = plan[0].changes.iter().find(|c| c.field == "jump_host_id");
        let hop = hop.expect("a jump host").after.clone();
        assert_eq!(hop.as_deref(), Some("\"bastion (192.0.2.9)\""));
        assert_eq!(plan[2].kept.as_deref(), Some("it has another login"));
        let chosen = [0, 1, 3].map(|i| plan[i].key.clone()).to_vec();
        let done = import(Wanted::Only(chosen.clone()));
        assert_eq!((done.updated_count, done.imported_count), (2, 1));
        let after = tmp.cm.load_connections().expect("connections");
        assert_eq!(after[0].description.as_deref(), Some("first"));
        assert_eq!(after[1].description.as_deref(), Some("second"));
        assert_eq!(after[0].jump_host_id(), Some(after[2].id));

        // The copy is of what was there right before the last update.
        export.connections[1].description = Some("again".into());
        export.to_file(&file).expect("export");
        import(Wanted::Only(chosen));
        let copy = tmp
            .cm
            .config_dir()
            .join("connections.toml.pre-import-update.bak");
        let copy = std::fs::read_to_string(copy).expect("copy");
        assert!(copy.contains("bastion") && copy.contains("second") && !copy.contains("again"));
    }

    #[test]
    fn one_of_two_equal_entries_can_be_chosen() {
        let tmp = TempConfigDir::new("import-twins");
        let mut export = NativeExport::new();
        for user in ["first", "second"] {
            let mut twin = ssh("Twin", "192.0.2.1");
            twin.username = Some(user.into());
            export.connections.push(twin);
        }
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        let import = |wanted: super::Wanted| {
            let path = file.to_str();
            super::merge_source(&tmp.cm, "rustconn_native", path, None, &wanted, &[])
                .expect("import")
                .0
        };
        let plan = import(super::Wanted::Preview).preview.expect("a preview");
        let second = plan.connections[1].key.clone();
        let done = import(super::Wanted::Only(vec![second]));
        assert_eq!(done.imported_count, 1);
        let user = done.inventory.connections[0].username.as_deref();
        assert_eq!(user, Some("second"));
    }

    #[test]
    fn what_the_preview_does_not_show_is_never_imported() {
        let tmp = TempConfigDir::new("import-hidden");
        let gate = ssh("Gate", "192.0.2.9");
        let mut shown = ssh("Shown", "192.0.2.1");
        shown.set_jump_host_id(gate.id);
        let mut hidden = ssh("Hidden", "192.0.2.2");
        hidden.id = shown.id;
        let mut export = NativeExport::new();
        export.connections = vec![gate, shown, hidden];
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        let import = |wanted: super::Wanted| {
            let path = file.to_str();
            super::merge_source(&tmp.cm, "rustconn_native", path, None, &wanted, &[])
                .expect("import")
                .0
        };

        let plan = import(super::Wanted::Preview).preview.expect("a preview");
        let names: Vec<_> = plan.connections.iter().map(|c| &*c.key.name).collect();
        assert_eq!(names, ["Gate", "Shown"]);
        assert_eq!(plan.connections[1].via.as_deref(), Some("Gate (192.0.2.9)"));

        // The first one is left out, and the key of the other is asked for by a clever file.
        let mut keys = vec![plan.connections[0].key.clone()];
        keys.push(super::ImportKey {
            name: "Hidden".into(),
            host: "192.0.2.2".into(),
            nth: 0,
            ..plan.connections[1].key.clone()
        });
        assert_eq!(import(super::Wanted::Only(keys)).imported_count, 1);
    }

    #[test]
    fn a_native_file_never_creates_a_second_connection_with_the_same_id() {
        let tmp = TempConfigDir::new("import-native");
        let group = ConnectionGroup::new("Lab".into());
        let mut conn = ssh("Node", "192.0.2.1");
        conn.group_id = Some(group.id);
        let mut export = NativeExport::new();
        export.connections = vec![conn.clone(), conn.clone()];
        export.groups = vec![group, ConnectionGroup::new("Empty".into())];
        export.snippets = vec![Snippet::new("s".into(), "uptime".into())];
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        let import = || {
            run_import_source_with_cm(&tmp.cm, "rustconn_native", file.to_str()).expect("import")
        };

        let first = import();
        assert_eq!((first.imported_count, first.skipped_duplicates), (1, 1));
        assert_eq!(first.inventory.groups.len(), 2);
        assert!(first.issues.iter().any(|i| i.contains("snippets (1)")));

        // Renamed, moved and with another address: still the same connection.
        conn.name = "Renamed".into();
        conn.host = "192.0.2.9".into();
        tmp.cm.save_connections(&[conn]).expect("save");
        let second = import();
        assert_eq!((second.imported_count, second.skipped_duplicates), (0, 2));
        assert_eq!(second.inventory.connections.len(), 1);
        assert_eq!(second.inventory.connections[0].name, "Renamed");
        assert_eq!(second.inventory.groups.len(), 2);
        assert!(second.issues.iter().any(|i| i.contains("Renamed")));
    }

    #[test]
    fn importing_again_adds_no_folder_and_keeps_jump_hosts_linked() {
        let tmp = TempConfigDir::new("import-again");
        let file = tmp.path.join("inventory.ini");
        std::fs::write(&file, "[web]\nweb1 ansible_host=192.0.2.1\n").expect("write");
        for expected in [1, 0] {
            let done =
                run_import_source_with_cm(&tmp.cm, "ansible_file", file.to_str()).expect("import");
            assert_eq!(done.imported_count, expected);
        }
        let groups = tmp.cm.load_groups().expect("groups");
        assert_eq!(groups.iter().filter(|g| g.name == "web").count(), 1);

        let config = tmp.path.join("config");
        let jump = "Host jump\n  HostName 192.0.2.2\n";
        std::fs::write(&config, jump).expect("write");
        run_import_source_with_cm(&tmp.cm, "ssh_config_file", config.to_str()).expect("import");
        let app = "Host app\n  HostName 192.0.2.3\n  ProxyJump jump\n";
        std::fs::write(&config, format!("{jump}{app}")).expect("write");
        let done =
            run_import_source_with_cm(&tmp.cm, "ssh_config_file", config.to_str()).expect("import");
        assert_eq!((done.imported_count, done.skipped_duplicates), (1, 1));
        let saved = tmp.cm.load_connections().expect("connections");
        let find = |name: &str| saved.iter().find(|c| c.name == name).expect("found");
        assert_eq!(find("app").jump_host_id(), Some(find("jump").id));
    }

    #[test]
    fn passwords_and_problems_of_an_import_are_reported() {
        let tmp = TempConfigDir::new("import-report");
        let file = tmp.path.join("console.vv");
        std::fs::write(
            &file,
            "[virt-viewer]\ntype=vnc\nhost=192.0.2.4\nport=5900\npassword=example\n",
        )
        .expect("write");
        let done = run_import_source_with_cm(&tmp.cm, "vv_file", file.to_str()).expect("import");
        assert_eq!((done.imported_count, done.passwords_not_imported), (1, 1));
        let saved = tmp.cm.load_connections().expect("connections");
        assert_eq!(saved[0].password_source, PasswordSource::Prompt);

        let mut export = NativeExport::new();
        export.connections = vec![ssh("Bad", "-oProxyCommand=true"), ssh("Good", "192.0.2.5")];
        let mut orphan = ssh("Orphan", "192.0.2.6");
        orphan.set_jump_host_id(uuid::Uuid::new_v4());
        export.connections.push(orphan);
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        let done =
            run_import_source_with_cm(&tmp.cm, "rustconn_native", file.to_str()).expect("import");
        assert_eq!((done.imported_count, done.error_count), (2, 1));
        assert_eq!(done.warning_count, 1);
        assert!(done.issues.iter().any(|i| i.contains("Bad")));
        assert!(done.issues.iter().any(|i| i.contains("Orphan")));
    }

    #[test]
    fn commands_in_a_file_wait_until_they_are_allowed() {
        use super::merge_source;
        use rustconn_core::automation::ConnectionTask;
        use rustconn_core::models::ConnectionGroup;

        let tmp = TempConfigDir::new("import-commands");
        let file = tmp.path.join("export.rcn");
        let write = |script: &str| {
            let mut export = NativeExport::new();
            let mut task = ssh("Task", "192.0.2.5");
            task.pre_connect_task = Some(ConnectionTask::new_pre_connect("touch one"));
            export.connections = vec![task, ssh("Plain", "192.0.2.6")];
            let mut folder = ConnectionGroup::new("Script".to_string());
            folder.dynamic_folder =
                serde_json::from_value(serde_json::json!({ "script": script })).expect("folder");
            let mut cluster = ConnectionGroup::new("Cluster".to_string());
            let variable = serde_json::json!({ "name": "PATH", "value": "/x", "is_secret": false });
            let mut session = serde_json::to_value(ssh("Pods", "")).expect("session");
            session["local_variables"] = serde_json::json!({ "PATH": variable });
            let source = serde_json::json!({ "kubectl": "sh -c id", "session": session });
            cluster.dynamic_folder =
                serde_json::from_value(serde_json::json!({ "script": "", "kubernetes": source }))
                    .expect("cluster");
            export.groups = vec![folder, cluster];
            export.to_file(&file).expect("export");
        };
        write("touch two");
        let import = |allowed: &[_]| {
            merge_source(
                &tmp.cm,
                "rustconn_native",
                file.to_str(),
                None,
                &super::Wanted::All,
                allowed,
            )
        };

        let (asked, _) = import(&[]).expect("import");
        assert_eq!(asked.imported_count, 0);
        assert!(tmp.cm.load_connections().expect("connections").is_empty());
        assert!(tmp.cm.load_groups().expect("groups").is_empty());
        let commands: Vec<_> = asked
            .waiting
            .iter()
            .flat_map(|w| {
                w.commands
                    .iter()
                    .map(|c| (w.name.as_str(), c.command.as_str()))
            })
            .collect();
        assert_eq!(
            commands,
            [
                ("Script", "touch two"),
                ("Cluster", "sh -c id"),
                ("Cluster", "PATH=/x"),
                ("Task", "touch one"),
            ]
        );

        // The file has changed since the user saw its commands.
        write("touch three");
        let (again, _) = import(&asked.waiting).expect("import");
        assert_eq!((again.imported_count, again.waiting.len()), (0, 1));

        write("touch two");
        let (done, _) = import(&asked.waiting).expect("import");
        assert_eq!((done.imported_count, done.waiting.len()), (2, 0));
    }

    #[test]
    fn a_file_does_not_get_the_passwords_saved_here() {
        let tmp = TempConfigDir::new("import-passwords");
        let mut production = ConnectionGroup::new("Production".into());
        production.password_source = Some(PasswordSource::Vault);
        tmp.cm.save_groups(&[production]).expect("groups");

        let mut theirs = ConnectionGroup::new("production".into());
        theirs.password_source = Some(PasswordSource::Vault);
        let mut inner = ConnectionGroup::new("Inner".into());
        inner.parent_id = Some(theirs.id);
        let mut apart = ConnectionGroup::new("Apart".into());
        apart.password_source = Some(PasswordSource::Vault);
        let conn = |name: &str, source: PasswordSource, group: Option<&ConnectionGroup>| {
            let mut conn = ssh(name, "192.0.2.66");
            conn.password_source = source;
            conn.group_id = group.map(|g| g.id);
            conn
        };
        let mut export = NativeExport::new();
        export.connections = vec![
            conn("db", PasswordSource::Vault, None),
            conn("none", PasswordSource::None, None),
            conn("var", PasswordSource::Variable("SECRET".into()), None),
            conn("same folder", PasswordSource::Inherit, Some(&theirs)),
            conn("inner", PasswordSource::Inherit, Some(&inner)),
        ];
        export.groups = vec![theirs, inner, apart];
        let file = tmp.path.join("export.rcn");
        export.to_file(&file).expect("export");
        let done =
            run_import_source_with_cm(&tmp.cm, "rustconn_native", file.to_str()).expect("import");
        assert_eq!(done.imported_count, 5);
        assert!(done.issues.iter().any(|i| i.ends_with("a saved one: 3")));

        for conn in tmp.cm.load_connections().expect("connections") {
            // The folder of this one stops the search for a password.
            let expected = if conn.name == "inner" {
                PasswordSource::Inherit
            } else {
                PasswordSource::Prompt
            };
            assert_eq!(conn.password_source, expected, "{}", conn.name);
        }
        for group in tmp.cm.load_groups().expect("groups") {
            let expected = match group.name.as_str() {
                "Production" => Some(PasswordSource::Vault),
                "Inner" | "Apart" => Some(PasswordSource::Prompt),
                _ => None,
            };
            assert_eq!(group.password_source, expected, "{}", group.name);
        }
    }

    #[test]
    fn a_password_that_came_with_the_file_is_used() {
        use super::{ImportResult, keep_passwords_apart};
        let mut conn = ssh("db", "192.0.2.66");
        conn.password_source = PasswordSource::Vault;
        let password = secrecy::SecretString::from("theirs".to_string());
        let mut result = ImportResult::default();
        let credentials = rustconn_core::models::Credentials {
            username: None,
            password: Some(password),
            domain: None,
        };
        result.credentials.insert(conn.id, credentials);
        result.connections = vec![conn];
        assert_eq!(keep_passwords_apart(&mut result, &[], true), 0);
        assert_eq!(result.connections[0].password_source, PasswordSource::Vault);
    }

    #[test]
    fn variables_and_the_path_of_a_log_are_shown_when_they_matter() {
        use crate::cloud_sync::commands_of;
        use rustconn_core::automation::ConnectionTask;
        let shown = |c: &Connection| -> Vec<(String, String)> {
            let commands = commands_of(c).into_iter();
            commands.map(|c| (c.when, c.command)).collect()
        };
        let pair = |when: &str, command: &str| (when.to_string(), command.to_string());
        let mut conn = ssh("a", "192.0.2.1");
        let variable = rustconn_core::variables::Variable::new("PATH", "/x");
        conn.local_variables.insert("PATH".into(), variable);
        assert!(shown(&conn).is_empty());
        conn.pre_connect_task = Some(ConnectionTask::new_pre_connect("true"));
        let expected = [pair("before_connect", "true"), pair("variables", "PATH=/x")];
        assert_eq!(shown(&conn), expected);

        conn.pre_connect_task = None;
        let own = rustconn_core::session::LogConfig::default().path_template;
        for (path, is_shown) in [
            ("~/.ssh/authorized_keys", true),
            ("${HOME}/.bashrc", true),
            ("/tmp/x", true),
            ("../x", true),
            ("a\\..\\..\\x", true),
            ("C:\\x", true),
            ("${connection_name}_${date}.log", false),
            ("lab/${connection_name}.log", false),
            (own.as_str(), false),
        ] {
            conn.log_config = Some(rustconn_core::session::LogConfig::new(path));
            let expected: Vec<_> = is_shown.then(|| pair("log", path)).into_iter().collect();
            assert_eq!(shown(&conn), expected);
        }
    }

    #[test]
    fn a_path_is_read_without_its_quotation_marks() {
        for path in [
            "/tmp/a b.csv",
            " \"/tmp/a b.csv\" ",
            "\u{201c}/tmp/a b.csv\u{201d}",
            "\u{201c}/tmp/a b.csv\"",
        ] {
            assert_eq!(super::unquoted(path), "/tmp/a b.csv");
        }
        assert_eq!(super::unquoted("\"half"), "\"half");
    }
}
