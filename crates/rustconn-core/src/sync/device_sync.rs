//! Synchronisation of one person's computers through a shared folder.
//!
//! Every computer writes one file of its own and reads those of the others, so
//! no file ever has two writers: the program that syncs the folder has nothing
//! to resolve, and two computers saving at the same moment lose nothing.
//!
//! A file holds a whole [`Document`]: entities made of fields, each with the
//! time of its last edit, and the time each deleted entity was deleted. Merging
//! takes the newest version of every field, whatever the order and however
//! often it is done, so all computers end up with the same document.
//!
//! What an entity means is up to the caller. This module neither interprets a
//! field nor drops one it does not know, so an older version passes on what a
//! newer one wrote.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

/// Version of the file format. Raised only when an older version could not
/// merge the new files correctly.
pub const DEVICE_SYNC_VERSION: u32 = 1;

/// Value of `sync_type` in the files.
const SYNC_TYPE: &str = "device";

/// Names of the files in the folder: `nook-<device id>.json`.
const FILE_PREFIX: &str = "nook-";

/// Largest file that is read: anyone who can write to the folder chooses it.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// How long a deletion is remembered at least, in microseconds: a year.
const DELETION_MEMORY: i64 = 365 * 24 * 60 * 60 * 1_000_000;

/// How far ahead the clock of another computer may be, in microseconds: a day.
///
/// A later edit wins, so a file with times from the future would win over everything that is
/// changed until then.
const CLOCK_TOLERANCE: i64 = 24 * 60 * 60 * 1_000_000;

/// The first of December 2026. A clock that says less was never set, and judges no other.
const EARLIEST_CLOCK: i64 = 1_796_083_200_000_000;

/// A time, in microseconds since 1970. Later edits always have a greater one,
/// also when the clock of the computer is behind the others.
pub type Stamp = i64;

/// The fields of an entity as plain JSON.
pub type Fields = Map<String, Value>;

/// Something that is synchronised as a set of fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entity {
    /// Time of every field that has none in `stamps`, also of the absent ones.
    at: Stamp,
    data: Fields,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stamps: BTreeMap<String, Stamp>,
}

impl Entity {
    /// An entity whose fields were all last changed at `at`.
    #[must_use]
    pub const fn new(data: Fields, at: Stamp) -> Self {
        Self {
            at,
            data,
            stamps: BTreeMap::new(),
        }
    }

    /// The value of `field`, unless it is absent or was removed.
    #[must_use]
    pub fn get(&self, field: &str) -> Option<&Value> {
        self.data.get(field).filter(|v| !v.is_null())
    }

    /// The fields that have a value.
    pub fn fields(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.data.iter().filter(|(_, v)| !v.is_null())
    }

    /// Every field that has or had a value.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.data.keys()
    }

    fn stamp(&self, field: &str) -> Stamp {
        self.stamps.get(field).copied().unwrap_or(self.at)
    }

    /// Time of the last change.
    #[must_use]
    pub fn latest(&self) -> Stamp {
        self.stamps.values().copied().fold(self.at, Stamp::max)
    }

    /// Dates at `clock` what claims to be from later than `limit`.
    fn pull_back(&mut self, limit: Stamp, clock: Stamp) {
        for at in self.stamps.values_mut().chain([&mut self.at]) {
            if *at > limit {
                *at = clock;
            }
        }
    }

    fn set(&mut self, field: &str, value: Value, at: Stamp) {
        self.data.insert(field.to_string(), value);
        if at == self.at {
            self.stamps.remove(field);
        } else {
            self.stamps.insert(field.to_string(), at);
        }
    }

    /// Records what changed between `before` and `now` on this computer. The
    /// fields in `ignored` are not compared.
    pub fn record_edits(
        &mut self,
        before: &Fields,
        now: &Fields,
        ignored: &BTreeSet<String>,
        clock: Stamp,
    ) {
        let names: BTreeSet<&String> = before.keys().chain(now.keys()).collect();
        for name in names {
            if ignored.contains(name) || before.get(name) == now.get(name) {
                continue;
            }
            let at = clock.max(self.stamp(name).saturating_add(1));
            self.set(name, now.get(name).cloned().unwrap_or(Value::Null), at);
        }
    }

    /// Takes every field of `other` that is newer than here.
    pub fn merge(&mut self, other: &Self) {
        let mut merged = Self::new(Fields::new(), self.at.max(other.at));
        let names: BTreeSet<&String> = self.data.keys().chain(other.data.keys()).collect();
        for name in names {
            let mine = (self.stamp(name), self.data.get(name));
            let theirs = (other.stamp(name), other.data.get(name));
            let (at, value) = if wins(theirs, mine) { theirs } else { mine };
            merged.set(name, value.cloned().unwrap_or(Value::Null), at);
        }
        *self = merged;
    }
}

/// Whether version `a` of a field replaces version `b`. Every computer decides
/// the same, also in the odd case of two edits at the same microsecond.
fn wins(a: (Stamp, Option<&Value>), b: (Stamp, Option<&Value>)) -> bool {
    match a.0.cmp(&b.0) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => {
            let text = |v: Option<&Value>| v.map(ToString::to_string).unwrap_or_default();
            a.1 != b.1 && text(a.1) > text(b.1)
        }
    }
}

/// An entity as it is on this computer.
#[derive(Debug, Clone, Default)]
pub struct LocalEntity {
    /// The fields as they are sent.
    pub data: Fields,
    /// Fields whose value stays on this computer and must not reach the others.
    pub kept: BTreeSet<String>,
    /// When it was last changed, if the application records it.
    pub updated_at: Option<Stamp>,
}

/// Everything on this computer that is synchronised, by key.
pub type Snapshot = BTreeMap<String, LocalEntity>;

/// What a computer knows: its own data and that of the computers it has read.
///
/// The keys are `<kind>/<id>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// The entities that exist.
    #[serde(default)]
    pub entities: BTreeMap<String, Entity>,
    /// When each deleted entity was deleted.
    #[serde(default)]
    pub deleted: BTreeMap<String, Stamp>,
}

impl Document {
    /// Records the edits and deletions made on this computer since `before`.
    pub fn record_edits(
        &mut self,
        before: &BTreeMap<String, Fields>,
        now: &Snapshot,
        clock: Stamp,
    ) {
        for (key, old) in before {
            let Some(new) = now.get(key) else {
                if let Some(entity) = self.entities.remove(key) {
                    let at = clock.max(entity.latest().saturating_add(1));
                    self.deleted.insert(key.clone(), at);
                }
                continue;
            };
            if let Some(entity) = self.entities.get_mut(key) {
                entity.record_edits(old, &new.data, &new.kept, clock);
            }
        }
    }

    /// Records what is on this computer and not in `before`: entities made here
    /// or, when `joining`, all those it had before it took part.
    ///
    /// Call it after the merge. While joining, an entity the others have too is
    /// compared by the time it was changed, and theirs wins if that is unknown.
    pub fn record_new(
        &mut self,
        before: &BTreeMap<String, Fields>,
        now: &Snapshot,
        joining: bool,
        clock: Stamp,
    ) {
        for (key, local) in now.iter().filter(|(key, _)| !before.contains_key(*key)) {
            if let Some(entity) = self.entities.get_mut(key) {
                let at = local.updated_at.filter(|_| joining).unwrap_or(0);
                let mut mine = Entity::new(local.data.clone(), at);
                for name in &local.kept {
                    mine.set(name, Value::Null, 0);
                }
                entity.merge(&mine);
                continue;
            }
            let deleted = self.deleted.get(key).copied();
            let at = match (joining, local.updated_at, deleted) {
                (true, Some(at), Some(deleted)) if at <= deleted => continue,
                (true, Some(at), _) => at.min(clock),
                (_, _, deleted) => clock.max(deleted.unwrap_or(0).saturating_add(1)),
            };
            self.deleted.remove(key);
            self.entities
                .insert(key.clone(), Entity::new(local.data.clone(), at));
        }
    }

    /// Takes everything from `other` that is newer than here.
    pub fn merge(&mut self, other: &Self) {
        for (key, theirs) in &other.entities {
            self.entities
                .entry(key.clone())
                .and_modify(|mine| mine.merge(theirs))
                .or_insert_with(|| theirs.clone());
        }
        for (key, at) in &other.deleted {
            let mine = self.deleted.entry(key.clone()).or_insert(*at);
            *mine = (*mine).max(*at);
        }
        let entities = &mut self.entities;
        // An entity edited after it was deleted elsewhere stays.
        self.deleted.retain(|key, at| {
            let deleted = entities.get(key).is_none_or(|e| e.latest() <= *at);
            if deleted {
                entities.remove(key);
            }
            deleted
        });
    }

    /// Time of the last edit or deletion.
    fn latest(&self) -> Stamp {
        let edits = self.entities.values().map(Entity::latest);
        edits
            .chain(self.deleted.values().copied())
            .max()
            .unwrap_or(0)
    }

    /// Corrects times that a wrong clock left in the document: nothing could be edited after them.
    pub fn pull_back(&mut self, clock: Stamp) {
        if clock < EARLIEST_CLOCK {
            return;
        }
        let limit = clock.saturating_add(CLOCK_TOLERANCE);
        for entity in self.entities.values_mut() {
            entity.pull_back(limit, clock);
        }
        for at in self.deleted.values_mut().filter(|at| **at > limit) {
            *at = clock;
        }
    }

    /// Forgets deletions older than a year that no computer has still to learn
    /// about. `others` must be the documents of all of them.
    pub fn forget_old_deletions(&mut self, others: &[&Self], clock: Stamp) {
        self.deleted.retain(|key, at| {
            clock.saturating_sub(*at) < DELETION_MEMORY
                || others.iter().any(|d| d.entities.contains_key(key))
        });
    }
}

/// The encrypted passwords of a computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedVault {
    /// The vault file without its entries: how the key is derived from the passphrase.
    pub header: Value,
    /// The encrypted entries by name.
    pub entries: Entity,
}

/// The file of one computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceFile {
    /// [`DEVICE_SYNC_VERSION`] of the version that wrote it.
    pub sync_version: u32,
    /// Tells it from the other files of this module.
    pub sync_type: String,
    /// Version of the application that wrote it.
    pub app_version: String,
    /// The computer, for as long as it takes part.
    pub device_id: Uuid,
    /// Its name for the user.
    pub device_name: String,
    /// Changes with every write, so that a computer recognises its own.
    pub revision: Uuid,
    /// When it was written.
    pub written_at: Stamp,
    /// Everything the computer knows.
    pub document: Document,
    /// The passwords, if the user chose to send them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault: Option<SealedVault>,
    /// Vaults this computer uses that sync by themselves, for the caller to describe.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vaults: Vec<Value>,
}

impl DeviceFile {
    /// A file ready to be written.
    #[must_use]
    pub fn new(device_id: Uuid, device_name: String, written_at: Stamp) -> Self {
        Self {
            sync_version: DEVICE_SYNC_VERSION,
            sync_type: SYNC_TYPE.to_string(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            device_id,
            device_name,
            revision: Uuid::new_v4(),
            written_at,
            document: Document::default(),
            vault: None,
            vaults: Vec::new(),
        }
    }

    /// Whether `other` says the same, whenever each was written.
    #[must_use]
    pub fn same_content(&self, other: &Self) -> bool {
        self.app_version == other.app_version
            && self.device_id == other.device_id
            && self.device_name == other.device_name
            && self.document == other.document
            && self.vault == other.vault
            && self.vaults == other.vaults
    }

    /// Whether something in it was changed later than `clock` allows.
    fn is_ahead_of(&self, clock: Stamp) -> bool {
        let vault = self.vault.as_ref().map_or(0, |v| v.entries.latest());
        self.document.latest().max(vault) > clock.saturating_add(CLOCK_TOLERANCE)
    }

    /// Name of the file of `device_id`.
    #[must_use]
    pub fn file_name(device_id: Uuid) -> String {
        format!("{FILE_PREFIX}{device_id}.json")
    }

    /// Writes the file into `folder`; a reader sees the old or the new one, never a part.
    ///
    /// # Errors
    /// The reason why it could not be written.
    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        crate::fs_atomic::atomic_write(
            &folder.join(Self::file_name(self.device_id)),
            &serde_json::to_vec(self)?,
            crate::fs_atomic::MODE_PRIVATE,
        )
    }
}

/// Why a file of the folder was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    /// Still in the cloud, or only a part of it has arrived.
    Incomplete,
    /// Written by a version with a newer format.
    Newer,
    /// It has edits from the future, which would win over all others.
    Ahead,
    /// The system does not let us read it.
    Io(String),
}

/// What is in the folder.
#[derive(Debug, Default)]
pub struct FolderContents {
    /// The files that could be read, with their paths. A copy that the sync
    /// program made of a file in conflict is one of them: merging it is harmless.
    pub files: Vec<(PathBuf, DeviceFile)>,
    /// The names of the others, with the reason.
    pub unreadable: Vec<(String, Unreadable)>,
}

impl FolderContents {
    /// Reads every file of a computer in `folder`. `clock` is the time now.
    ///
    /// # Errors
    /// When the folder itself cannot be read.
    pub fn read(folder: &Path, clock: Stamp) -> std::io::Result<Self> {
        let mut contents = Self::default();
        let mut names: Vec<String> = std::fs::read_dir(folder)?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        names.sort();
        for name in names {
            // What older iCloud versions leave in place of a file not downloaded.
            let placeholder = name
                .strip_prefix('.')
                .and_then(|n| n.strip_suffix(".icloud"))
                .filter(|n| is_device_file(n));
            if let Some(real) = placeholder {
                let real = real.to_string();
                contents.unreadable.push((real, Unreadable::Incomplete));
            } else if is_device_file(&name) {
                let path = folder.join(&name);
                match read_file(&path) {
                    Ok(file) if file.is_ahead_of(clock) => {
                        contents.unreadable.push((name, Unreadable::Ahead));
                    }
                    Ok(file) => contents.files.push((path, file)),
                    Err(reason) => contents.unreadable.push((name, reason)),
                }
            }
        }
        Ok(contents)
    }
}

fn is_device_file(name: &str) -> bool {
    let json = Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    json && name.starts_with(FILE_PREFIX)
}

fn read_file(path: &Path) -> Result<DeviceFile, Unreadable> {
    /// The part that every version of the format has.
    #[derive(Deserialize)]
    struct Head {
        sync_version: u32,
    }
    let io = |e: std::io::Error| Unreadable::Io(e.to_string());
    let file = std::fs::File::open(path).map_err(io)?;
    if !file.metadata().map_err(io)?.is_file() {
        return Err(Unreadable::Io("not a regular file".to_string()));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Unreadable::Io("the file is too large".to_string()));
    }
    let head: Head = serde_json::from_slice(&bytes).map_err(|_| Unreadable::Incomplete)?;
    if head.sync_version > DEVICE_SYNC_VERSION {
        return Err(Unreadable::Newer);
    }
    serde_json::from_slice(&bytes).map_err(|_| Unreadable::Incomplete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields(value: &Value) -> Fields {
        value.as_object().cloned().expect("an object")
    }

    fn local(value: &Value) -> LocalEntity {
        LocalEntity {
            data: fields(value),
            ..LocalEntity::default()
        }
    }

    fn doc(key: &str, value: &Value, at: Stamp) -> Document {
        let mut doc = Document::default();
        doc.entities
            .insert(key.into(), Entity::new(fields(value), at));
        doc
    }

    fn before(key: &str, value: &Value) -> BTreeMap<String, Fields> {
        BTreeMap::from([(key.to_string(), fields(value))])
    }

    fn merged(a: &Document, b: &Document) -> Document {
        let mut out = a.clone();
        out.merge(b);
        out
    }

    #[test]
    fn edits_of_different_fields_are_both_kept() {
        let start = json!({"name": "web", "host": "192.0.2.1"});
        let (mut a, mut b) = (doc("c/1", &start, 10), doc("c/1", &start, 10));
        let base = before("c/1", &start);
        let renamed = json!({"name": "www", "host": "192.0.2.1"});
        let moved = json!({"name": "web", "host": "192.0.2.2"});
        a.record_edits(
            &base,
            &Snapshot::from([("c/1".into(), local(&renamed))]),
            20,
        );
        b.record_edits(&base, &Snapshot::from([("c/1".into(), local(&moved))]), 30);
        let both = merged(&a, &b);
        assert_eq!(both, merged(&b, &a));
        assert_eq!(both.entities["c/1"].get("name"), Some(&json!("www")));
        assert_eq!(both.entities["c/1"].get("host"), Some(&json!("192.0.2.2")));
    }

    #[test]
    fn the_newest_edit_of_a_field_wins_everywhere() {
        let (a, b) = (
            doc("c/1", &json!({"name": "old"}), 10),
            doc("c/1", &json!({"name": "new"}), 11),
        );
        for both in [merged(&a, &b), merged(&b, &a)] {
            assert_eq!(both.entities["c/1"].get("name"), Some(&json!("new")));
        }
        // The same time on both sides still gives one result.
        let c = doc("c/1", &json!({"name": "other"}), 11);
        assert_eq!(merged(&b, &c), merged(&c, &b));
    }

    #[test]
    fn merging_does_not_depend_on_the_order() {
        // A field that two computers removed and a third one had not seen.
        let a = doc("c/1", &json!({"x": 1}), 100);
        let b = doc("c/1", &json!({"x": 1}), 50);
        let c = doc("c/1", &json!({"x": 1, "note": "gone"}), 75);
        let left = merged(&merged(&a, &b), &c);
        let right = merged(&a, &merged(&b, &c));
        assert_eq!(left.entities["c/1"].get("note"), None);
        assert_eq!(right.entities["c/1"].get("note"), None);
        assert_eq!(merged(&left, &c), left);
    }

    #[test]
    fn a_deletion_wins_over_older_edits_and_loses_to_newer_ones() {
        let start = json!({"name": "web"});
        let mut deleted = doc("c/1", &start, 10);
        deleted.record_edits(&before("c/1", &start), &Snapshot::new(), 20);
        assert!(
            merged(&doc("c/1", &start, 15), &deleted)
                .entities
                .is_empty()
        );

        let mut edited = doc("c/1", &start, 10);
        let now = Snapshot::from([("c/1".into(), local(&json!({"name": "www"})))]);
        edited.record_edits(&before("c/1", &start), &now, 30);
        for both in [merged(&edited, &deleted), merged(&deleted, &edited)] {
            assert!(both.entities.contains_key("c/1"));
            assert!(both.deleted.is_empty());
        }
    }

    #[test]
    fn an_edit_wins_over_what_it_was_made_on_with_a_clock_that_is_behind() {
        let start = json!({"name": "web"});
        let mut mine = doc("c/1", &start, 1_000);
        let now = Snapshot::from([("c/1".into(), local(&json!({"name": "www"})))]);
        mine.record_edits(&before("c/1", &start), &now, 5);
        let both = merged(&doc("c/1", &start, 1_000), &mine);
        assert_eq!(both.entities["c/1"].get("name"), Some(&json!("www")));
    }

    #[test]
    fn a_kept_field_is_neither_sent_nor_deleted_for_the_others() {
        let start = json!({"name": "web", "vault": "a"});
        let mut mine = doc("c/1", &start, 10);
        let mut now = local(&json!({"name": "web"}));
        now.kept.insert("vault".into());
        mine.record_edits(
            &before("c/1", &start),
            &Snapshot::from([("c/1".into(), now)]),
            20,
        );
        assert_eq!(mine.entities["c/1"].get("vault"), Some(&json!("a")));
    }

    #[test]
    fn joining_compares_by_time_and_prefers_the_others_when_unknown() {
        let mut shared = doc("c/1", &json!({"name": "theirs"}), 100);
        shared.merge(&doc("settings/all", &json!({"theme": "dark"}), 100));
        shared.deleted.insert("c/2".into(), 100);
        let mut newer = local(&json!({"name": "mine"}));
        newer.updated_at = Some(200);
        let mut gone = local(&json!({"name": "gone"}));
        gone.updated_at = Some(50);
        let now = Snapshot::from([
            ("c/1".into(), newer),
            ("c/2".into(), gone),
            ("settings/all".into(), local(&json!({"theme": "light"}))),
        ]);
        shared.record_new(&BTreeMap::new(), &now, true, 300);
        assert_eq!(shared.entities["c/1"].get("name"), Some(&json!("mine")));
        assert!(!shared.entities.contains_key("c/2"));
        let theme = shared.entities["settings/all"].get("theme");
        assert_eq!(theme, Some(&json!("dark")));

        // Made again after joining, it is not the one that was deleted.
        let again = Snapshot::from([("c/2".into(), local(&json!({"name": "again"})))]);
        shared.record_new(&BTreeMap::new(), &again, false, 90);
        assert!(shared.entities["c/2"].latest() > 100);
    }

    #[test]
    fn a_deletion_is_remembered_while_a_computer_still_has_the_entity() {
        let mut mine = Document::default();
        mine.deleted.insert("c/1".into(), 1);
        let clock = DELETION_MEMORY * 2;
        let behind = doc("c/1", &json!({"name": "web"}), 0);
        mine.forget_old_deletions(&[&behind], clock);
        assert!(mine.deleted.contains_key("c/1"));
        mine.forget_old_deletions(&[], clock);
        assert!(mine.deleted.is_empty());
    }

    #[test]
    fn times_from_the_future_are_left_out_or_corrected() {
        let clock = EARLIEST_CLOCK + 1;
        let dir = tempfile::tempdir().expect("tempdir");
        for (name, at) in [("ok", clock + CLOCK_TOLERANCE), ("ahead", i64::MAX)] {
            let mut file = DeviceFile::new(Uuid::new_v4(), name.into(), clock);
            file.document.deleted.insert("connection/a".into(), at);
            file.write(dir.path()).expect("write");
        }
        let found = FolderContents::read(dir.path(), clock).expect("read");
        assert_eq!(found.files.len(), 1);
        assert_eq!(found.files[0].1.device_name, "ok");
        assert_eq!(found.unreadable[0].1, Unreadable::Ahead);

        // What an earlier version took over can be edited again.
        let mut document = Document::default();
        document.deleted.insert("connection/a".into(), i64::MAX);
        let mut entity = Entity::default();
        entity.set("host", serde_json::json!("old"), i64::MAX);
        document.entities.insert("connection/b".into(), entity);
        document.pull_back(1);
        assert_eq!(document.latest(), i64::MAX, "a clock that was never set");
        document.pull_back(clock);
        assert_eq!(document.latest(), clock);
    }

    #[test]
    fn incomplete_newer_and_foreign_files_are_told_apart() {
        let dir = tempfile::tempdir().expect("tempdir");
        let id = Uuid::new_v4();
        let mut file = DeviceFile::new(id, "laptop".into(), 1);
        file.document = doc("c/1", &json!({"name": "web"}), 1);
        file.write(dir.path()).expect("write");
        let name = DeviceFile::file_name(id);
        let whole = std::fs::read(dir.path().join(&name)).expect("read");
        let put = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.path().join(name), bytes).expect("write");
        };
        put("nook-1 (conflicted copy).json", &whole);
        put("nook-2.json", &whole[..whole.len() / 2]);
        put("nook-3.json", b"");
        put(
            "nook-4.json",
            br#"{"sync_version": 99, "shape": "unknown"}"#,
        );
        put(".nook-5.json.icloud", b"bplist");
        put("holiday.json", b"{}");

        let found = FolderContents::read(dir.path(), 0).expect("read");
        assert_eq!(found.files.len(), 2);
        assert!(found.files.iter().all(|(_, f)| f.same_content(&file)));
        assert_eq!(
            found.unreadable,
            [
                ("nook-5.json".to_string(), Unreadable::Incomplete),
                ("nook-2.json".to_string(), Unreadable::Incomplete),
                ("nook-3.json".to_string(), Unreadable::Incomplete),
                ("nook-4.json".to_string(), Unreadable::Newer),
            ]
        );
    }
}
