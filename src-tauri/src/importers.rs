//! Multi-source connection importer and native OS file picker backed by `rustconn-core`.

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use rustconn_core::config::ConfigManager;
use rustconn_core::export::NativeExport;
use rustconn_core::import::{
    AnsibleInventoryImporter, AsbruImporter, CsvImporter, ImportResult, ImportSource,
    LibvirtXmlImporter, MRemoteNgImporter, MobaXtermImporter, PuttyImporter, RdmImporter,
    RdpFileImporter, RemminaImporter, RoyalTsImporter, SecureCrtImporter, SshConfigImporter,
    VirtViewerImporter,
};
use rustconn_core::models::{Connection, ConnectionGroup};
use serde::Serialize;

use crate::extras::ImportAppliedDto;
use crate::inventory::load_inventory_with_cm;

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
            "RustConn Native (.rcn)",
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

/// Opens a native OS file picker dialog and returns the selected path (or `None` if cancelled).
pub(crate) fn pick_import_file(
    title: &str,
    _extensions: &[String],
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
        if let Ok(output) = Command::new("zenity")
            .args(["--file-selection", "--title", title])
            .output()
            && output.status.success()
        {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok((!path.is_empty()).then_some(path));
        }
        if let Ok(output) = Command::new("kdialog")
            .args(["--getopenfilename", ".", "--title", title])
            .output()
            && output.status.success()
        {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok((!path.is_empty()).then_some(path));
        }
        Ok(None)
    }

    #[cfg(target_os = "windows")]
    {
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.OpenFileDialog; \
             $d.Title = '{}'; \
             if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.FileName }}",
            title.replace('\'', "''")
        );
        let output = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output()
            .map_err(|e| format!("Failed to open Windows file dialog: {e}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok((!path.is_empty()).then_some(path))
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
        if let Ok(output) = Command::new("zenity")
            .args(["--file-selection", "--directory", "--title", title])
            .output()
            && output.status.success()
        {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok((!path.is_empty()).then_some(path));
        }
        if let Ok(output) = Command::new("kdialog")
            .args(["--getexistingdirectory", ".", "--title", title])
            .output()
            && output.status.success()
        {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok((!path.is_empty()).then_some(path));
        }
        Ok(None)
    }

    #[cfg(target_os = "windows")]
    {
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
             $d.Description = '{}'; \
             if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.SelectedPath }}",
            title.replace('\'', "''")
        );
        let output = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .output()
            .map_err(|e| format!("Failed to open Windows folder dialog: {e}"))?;
        if !output.status.success() {
            return Ok(None);
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok((!path.is_empty()).then_some(path))
    }
}

/// Opens a native OS Save dialog, writes `content` to the chosen path, and returns the saved path
/// (or `None` if cancelled).
pub(crate) fn save_text_file(
    title: &str,
    default_name: &str,
    content: &str,
) -> Result<Option<String>, String> {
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
            if let Ok(output) = Command::new("zenity")
                .args([
                    "--file-selection",
                    "--save",
                    "--confirm-overwrite",
                    "--title",
                    title,
                    "--filename",
                    default_name,
                ])
                .output()
                && output.status.success()
            {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                (!path.is_empty()).then_some(path)
            } else if let Ok(output) = Command::new("kdialog")
                .args(["--getsavefilename", default_name, "--title", title])
                .output()
                && output.status.success()
            {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                (!path.is_empty()).then_some(path)
            } else {
                None
            }
        }

        #[cfg(target_os = "windows")]
        {
            let ps = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $d = New-Object System.Windows.Forms.SaveFileDialog; \
                 $d.Title = '{}'; \
                 $d.FileName = '{}'; \
                 $d.Filter = 'JSON files (*.json)|*.json|All files (*.*)|*.*'; \
                 if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.FileName }}",
                title.replace('\'', "''"),
                default_name.replace('\'', "''"),
            );
            let output = Command::new("powershell")
                .args(["-NoProfile", "-Command", &ps])
                .output()
                .map_err(|e| format!("Failed to open Windows save dialog: {e}"))?;
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                (!path.is_empty()).then_some(path)
            } else {
                None
            }
        }
    };

    let Some(path) = chosen else {
        return Ok(None);
    };

    std::fs::write(&path, content).map_err(|e| format!("Failed to write file {path}: {e}"))?;
    Ok(Some(path))
}

pub(crate) fn execute_importer(
    source_id: &str,
    file_path: Option<&Path>,
) -> Result<(Vec<ConnectionGroup>, Vec<Connection>, &'static str), String> {
    let require_path = || -> Result<&Path, String> {
        let p = file_path.ok_or_else(|| "Please choose a file to import".to_string())?;
        if !p.is_file() {
            return Err(format!("File not found: {}", p.display()));
        }
        Ok(p)
    };

    if source_id == "rustconn_native" {
        let path = require_path()?;
        let native =
            NativeExport::from_file(path).map_err(|e| format!("Native import error: {e}"))?;
        return Ok((native.groups, native.connections, "RustConn Native Import"));
    }

    let res: ImportResult = match source_id {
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

    let fallback_group = match source_id {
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
    };

    Ok((res.groups, res.connections, fallback_group))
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
    let path_opt = file_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Path::new);
    let (imported_groups, imported_conns, fallback_group_name) =
        execute_importer(source_id, path_opt)?;

    let mut existing_conns = cm
        .load_connections()
        .map_err(|e| format!("Failed to load connections: {e}"))?;
    let mut existing_groups = cm
        .load_groups()
        .map_err(|e| format!("Failed to load groups: {e}"))?;

    let existing_group_ids: HashSet<_> = existing_groups.iter().map(|g| g.id).collect();
    let mut groups_changed = false;
    for g in imported_groups {
        if !existing_group_ids.contains(&g.id) {
            existing_groups.push(g);
            groups_changed = true;
        }
    }

    let existing_keys: HashSet<(String, String, u16)> = existing_conns
        .iter()
        .map(|c| (c.name.to_lowercase(), c.host.to_lowercase(), c.port))
        .collect();

    let mut to_add = Vec::new();
    let mut skipped_duplicates = 0usize;
    for conn in imported_conns {
        if existing_keys.contains(&(
            conn.name.to_lowercase(),
            conn.host.to_lowercase(),
            conn.port,
        )) {
            skipped_duplicates += 1;
        } else {
            to_add.push(conn);
        }
    }

    let imported_count = to_add.len();
    if imported_count > 0 {
        let needs_fallback = to_add.iter().any(|c| c.group_id.is_none());
        let fallback_id = if needs_fallback {
            if let Some(g) = existing_groups
                .iter()
                .find(|g| g.name.eq_ignore_ascii_case(fallback_group_name))
            {
                Some(g.id)
            } else {
                let mut g = ConnectionGroup::new(fallback_group_name.to_string());
                g.expanded = true;
                let id = g.id;
                existing_groups.push(g);
                groups_changed = true;
                Some(id)
            }
        } else {
            None
        };

        for mut conn in to_add {
            if conn.group_id.is_none() {
                conn.group_id = fallback_id;
            }
            existing_conns.push(conn);
        }

        if groups_changed {
            cm.save_groups(&existing_groups)
                .map_err(|e| format!("Failed to save groups: {e}"))?;
        }
        cm.save_connections(&existing_conns)
            .map_err(|e| format!("Failed to save imported connections: {e}"))?;
    } else if groups_changed {
        cm.save_groups(&existing_groups)
            .map_err(|e| format!("Failed to save groups: {e}"))?;
    }

    Ok(ImportAppliedDto {
        imported_count,
        skipped_duplicates,
        inventory: load_inventory_with_cm(cm)?,
    })
}
