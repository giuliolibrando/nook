//! Writes connections to a file for another computer or another program.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rustconn_core::config::ConfigManager;
use rustconn_core::connection::ssh_inheritance::resolve_ssh_key_path;
use rustconn_core::dynamic_folder::descendant_group_ids;
use rustconn_core::export::{
    AnsibleExporter, AsbruExporter, CsvExporter, ExportFormat, ExportOptions, ExportResult,
    ExportTarget, MobaXtermExporter, NativeExport, RdpFileExporter, RemminaExporter,
    RoyalTsExporter, SecureCrtExporter, SshConfigExporter, write_encrypted_export,
};
use rustconn_core::models::{
    Connection, ConnectionGroup, Credentials, PasswordSource, ProtocolConfig,
};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::folder_source::is_given;
use crate::importers::{keep_used_groups, pick_directory, pick_save_path};
use crate::inventory::{resolve_domain, resolve_username};
use crate::vault::{VaultState, load_config};

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ExportRequest {
    pub(crate) format: ExportFormat,
    /// Only this group and the ones in it.
    pub(crate) group_id: Option<Uuid>,
    /// Only these connections.
    pub(crate) connection_ids: Option<Vec<Uuid>>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ExportedDto {
    pub(crate) path: String,
    pub(crate) exported: usize,
    /// Connections of a kind the format does not have.
    pub(crate) skipped: usize,
    pub(crate) issues: Vec<String>,
}

/// The connections and groups that `request` is about.
fn choose(
    request: &ExportRequest,
    mut connections: Vec<Connection>,
    mut groups: Vec<ConnectionGroup>,
) -> (Vec<Connection>, Vec<ConnectionGroup>) {
    // Those of a dynamic folder come back when it is refreshed.
    if request.format == ExportFormat::Native {
        connections.retain(|c| !c.is_dynamic);
    }
    if let Some(ids) = &request.connection_ids {
        connections.retain(|c| ids.contains(&c.id));
        keep_used_groups(&mut groups, &connections);
    } else if let Some(id) = request.group_id {
        let inside = descendant_group_ids(id, &groups);
        groups.retain(|g| g.id == id || inside.contains(&g.id));
        for group in &mut groups {
            if group.id == id {
                group.parent_id = None;
            }
        }
        connections.retain(|c| c.group_id.is_some_and(|g| groups.iter().any(|x| x.id == g)));
    }
    (connections, groups)
}

/// `connection` with the login it inherits, for the programs whose groups have none.
fn with_inherited_login(connection: &Connection, groups: &[ConnectionGroup]) -> Connection {
    let mut own = connection.clone();
    own.username = resolve_username(connection, groups);
    own.domain = resolve_domain(connection, groups);
    let key = resolve_ssh_key_path(connection, groups);
    if let ProtocolConfig::Ssh(ssh) | ProtocolConfig::Sftp(ssh) = &mut own.protocol_config
        && ssh.key_path.is_none()
    {
        ssh.key_path = key;
    }
    own
}

/// Reads the passwords of `connections` and `groups` from their vaults. The second value says
/// which could not be read.
async fn passwords(
    vault: &VaultState,
    cm: &ConfigManager,
    connections: &[Connection],
    groups: &[ConnectionGroup],
) -> Result<(HashMap<Uuid, Credentials>, Vec<String>), String> {
    let (_, all_groups, settings) = load_config(cm)?;
    let of_groups = groups
        .iter()
        .filter(|g| g.password_source == Some(PasswordSource::Vault))
        .map(|g| {
            // What a connection in the group inherits is the password of the group.
            let mut probe = crate::conn_detail::blank_session();
            probe.id = g.id;
            probe.name.clone_from(&g.name);
            probe.group_id = Some(g.id);
            probe.password_source = PasswordSource::Inherit;
            probe
        });
    let owners = connections
        .iter()
        .filter(|c| c.password_source == PasswordSource::Vault)
        .cloned()
        .chain(of_groups);
    let (mut found, mut problems) = (HashMap::new(), Vec::new());
    for owner in owners {
        match vault
            .resolve_for_connection(&owner, &all_groups, &settings)
            .await
        {
            Ok(Some(credentials)) if is_given(credentials.password.as_ref()) => {
                found.insert(owner.id, credentials);
            }
            Ok(_) => problems.push(format!("No password found for \"{}\"", owner.name)),
            Err(e) => problems.push(format!(
                "The password of \"{}\" is missing: {e}",
                owner.name
            )),
        }
    }
    Ok((found, problems))
}

fn exporter(format: ExportFormat) -> Option<Box<dyn ExportTarget>> {
    Some(match format {
        ExportFormat::Native => return None,
        ExportFormat::Ansible => Box::new(AnsibleExporter::new()),
        ExportFormat::SshConfig => Box::new(SshConfigExporter::new()),
        ExportFormat::Remmina => Box::new(RemminaExporter::new()),
        ExportFormat::Asbru => Box::new(AsbruExporter::new()),
        ExportFormat::RoyalTs => Box::new(RoyalTsExporter::new()),
        ExportFormat::MobaXterm => Box::new(MobaXtermExporter::new()),
        ExportFormat::Csv => Box::new(CsvExporter::new()),
        ExportFormat::SecureCrt => Box::new(SecureCrtExporter::new()),
        ExportFormat::RdpFile => Box::new(RdpFileExporter::new()),
    })
}

/// Writes what `request` asks for to `path`. With a passphrase the file is encrypted and has
/// the passwords in it.
pub(crate) async fn export_to(
    vault: &VaultState,
    cm: &ConfigManager,
    request: &ExportRequest,
    passphrase: Option<SecretString>,
    path: PathBuf,
) -> Result<ExportedDto, String> {
    let (all_connections, all_groups, _) = load_config(cm)?;
    let (connections, groups) = choose(request, all_connections, all_groups.clone());
    if connections.is_empty() && (request.format != ExportFormat::Native || groups.is_empty()) {
        return Err("There is nothing to export here".to_string());
    }

    let failed = |e: rustconn_core::export::ExportError| format!("Could not export: {e}");
    let Some(exporter) = exporter(request.format) else {
        let exported = connections.len();
        let passphrase = passphrase.filter(|p| is_given(Some(p)));
        let (credentials, issues) = match passphrase {
            Some(_) => passwords(vault, cm, &connections, &groups).await?,
            None => Default::default(),
        };
        let file = NativeExport::with_data(
            connections,
            groups,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let target = path.clone();
        tokio::task::spawn_blocking(move || match passphrase {
            Some(passphrase) => write_encrypted_export(&target, &file, &credentials, &passphrase),
            None => file.to_file(&target),
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(failed)?;
        return Ok(ExportedDto {
            path: path.display().to_string(),
            exported,
            skipped: 0,
            issues,
        });
    };

    let connections: Vec<_> = connections
        .iter()
        .map(|c| with_inherited_login(c, &all_groups))
        .collect();
    if !connections
        .iter()
        .any(|c| exporter.supports_protocol(&c.protocol))
    {
        return Err("None of these connections can be written in this format".to_string());
    }
    let chosen = connections.len();
    let options = ExportOptions::new(request.format, path.clone());
    let ExportResult {
        exported_count,
        warnings,
        ..
    } = tokio::task::spawn_blocking(move || exporter.export(&connections, &groups, &options))
        .await
        .map_err(|e| e.to_string())?
        .map_err(failed)?;
    Ok(ExportedDto {
        path: path.display().to_string(),
        exported: exported_count,
        // Not every exporter counts the ones it leaves out.
        skipped: chosen.saturating_sub(exported_count),
        issues: warnings,
    })
}

/// A folder in `parent` that does not exist yet, so that no file in it is replaced.
fn new_folder(parent: &Path, name: &str) -> PathBuf {
    let mut path = parent.join(name);
    let mut number = 2;
    while path.exists() {
        path = parent.join(format!("{name}-{number}"));
        number += 1;
    }
    path
}

/// Asks where to write, and exports there. `None` when the user cancelled.
pub(crate) async fn export(
    vault: &VaultState,
    cm: &ConfigManager,
    request: ExportRequest,
    passphrase: Option<SecretString>,
    title: String,
) -> Result<Option<ExportedDto>, String> {
    let format = request.format;
    let chosen = tokio::task::spawn_blocking(move || {
        if format.exports_to_directory() {
            let parent = pick_directory(&title)?;
            Ok(parent.map(|p| new_folder(Path::new(&p), "nook-connections")))
        } else {
            let name = format!("nook-connections.{}", format.file_extension());
            Ok::<_, String>(pick_save_path(&title, &name)?.map(PathBuf::from))
        }
    })
    .await
    .map_err(|e| format!("Save file dialog failed: {e}"))??;
    match chosen {
        Some(path) => export_to(vault, cm, &request, passphrase, path)
            .await
            .map(Some),
        None => Ok(None),
    }
}
