//! What this computer remembers between two syncs, in `cloud-sync.json` of the configuration
//! folder. It is neither sent nor part of a backup.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rustconn_core::config::ConfigManager;
use rustconn_core::fs_atomic::{MODE_PRIVATE, atomic_write};
use rustconn_core::sync::device_sync::{Document, Fields, SealedVault, Snapshot, Stamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::items::{AutomaticCommand, Changes, KnownScripts};
use super::password_places::Places;

const STATE_FILE: &str = "cloud-sync.json";

/// The last sync that changed something on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LastChange {
    pub(crate) at: Stamp,
    pub(crate) changes: Changes,
    /// The archive with the files as they were before.
    pub(crate) backup: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of the settings page"
)]
pub(super) struct State {
    pub(super) folder: PathBuf,
    pub(super) device_id: Uuid,
    pub(super) device_name: String,
    pub(super) with_settings: bool,
    pub(super) trust_commands: bool,
    /// Whether changes are sent and received without the user asking.
    #[serde(default = "yes")]
    pub(super) automatic: bool,
    /// Whether the passwords of the encrypted vault are sent.
    pub(super) passwords: bool,
    /// The files this computer wrote last: the newest, and the one before in case the newest
    /// did not get there.
    #[serde(default)]
    pub(super) revisions: Vec<Uuid>,
    #[serde(default)]
    pub(super) document: Document,
    /// What was on this computer after the last sync, to find what the user changed since.
    #[serde(default)]
    pub(super) local: BTreeMap<String, Fields>,
    #[serde(default)]
    pub(super) approved: BTreeMap<String, Vec<AutomaticCommand>>,
    /// Where the passwords saved here have gone, also of what is deleted by now.
    #[serde(default)]
    pub(super) places: Places,
    /// The last content of every script that has been here, also of those deleted by now.
    #[serde(default)]
    pub(super) scripts: KnownScripts,
    #[serde(default)]
    pub(super) vault: Option<SealedVault>,
    /// The encrypted entries on this computer after the last sync.
    #[serde(default)]
    pub(super) vault_local: Fields,
    #[serde(default)]
    pub(super) last_change: Option<LastChange>,
    /// The version of Nook that wrote this.
    #[serde(default)]
    pub(super) app_version: String,
}

/// Before this could be chosen, every sync was automatic.
fn yes() -> bool {
    true
}

impl State {
    pub(super) fn new(
        folder: PathBuf,
        device_name: String,
        with_settings: bool,
        automatic: bool,
    ) -> Self {
        Self {
            folder,
            device_id: Uuid::new_v4(),
            device_name,
            with_settings,
            trust_commands: false,
            automatic,
            passwords: false,
            revisions: Vec::new(),
            document: Document::default(),
            local: BTreeMap::new(),
            approved: BTreeMap::new(),
            places: Places::default(),
            scripts: KnownScripts::default(),
            vault: None,
            vault_local: Fields::new(),
            last_change: None,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    pub(super) fn path(cm: &ConfigManager) -> PathBuf {
        cm.config_dir().join(STATE_FILE)
    }

    /// `None` when sync is off.
    pub(super) fn load(cm: &ConfigManager) -> Result<Option<Self>, String> {
        let bytes = match std::fs::read(Self::path(cm)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("The state of the sync could not be read: {e}")),
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("The state of the sync could not be read: {e}"))
    }

    /// `None` also when only the user starts a sync, or when the file cannot be read.
    pub(super) fn load_automatic(cm: &ConfigManager) -> Option<Self> {
        Self::load(cm).ok().flatten().filter(|s| s.automatic)
    }

    /// Writes the file, unless it says the same already.
    pub(super) fn save(&self, cm: &ConfigManager) -> Result<(), String> {
        if Self::load(cm).is_ok_and(|saved| saved.as_ref() == Some(self)) {
            return Ok(());
        }
        let failed =
            |e: &dyn std::fmt::Display| format!("The state of the sync could not be saved: {e}");
        let bytes = serde_json::to_vec(self).map_err(|e| failed(&e))?;
        atomic_write(&Self::path(cm), &bytes, MODE_PRIVATE).map_err(|e| failed(&e))
    }

    /// Whether this computer takes part already, or is about to.
    pub(super) fn is_joining(&self) -> bool {
        self.local.is_empty() && self.revisions.is_empty()
    }

    /// Makes `now` the state that later edits are compared with.
    pub(super) fn remember(&mut self, now: Snapshot) {
        self.local = now.into_iter().map(|(key, e)| (key, e.data)).collect();
    }
}

/// The folder for the files when the user chose `chosen`: itself if it has them or was made for
/// them, otherwise a folder in it.
pub(super) fn sync_folder(chosen: &Path) -> PathBuf {
    const NAME: &str = "Nook Sync";
    let has_files = std::fs::read_dir(chosen).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.trim_start_matches('.').starts_with("nook-") && name.contains(".json")
        })
    });
    if has_files || chosen.file_name().is_some_and(|name| name == NAME) {
        chosen.to_path_buf()
    } else {
        chosen.join(NAME)
    }
}
