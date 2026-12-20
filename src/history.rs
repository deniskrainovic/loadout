//! A recovery journal outside the scanned trees. A file deletion is a move.
//! A settings edit swaps a new file with the old one, so the exact original
//! (including its permissions) is the backup. No shell, trash command or
//! recursive traversal of a skill directory is involved.
mod moves;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::{
    Harness, Item, Kind, Locations, Scope, SkillRemoval,
    access::{AccessControl, Mode},
    model::Change,
    settings,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub time_ms: i64,
    #[serde(default)]
    submillis_ns: u32,
    // Keep the original fields at the top level for existing history files.
    #[serde(flatten)]
    pub primary: Original,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional: Vec<Original>,
    pub kind: Kind,
    pub property: Option<String>,
    /// Set only for a skill availability preference, never a deletion.
    #[serde(default)]
    pub availability: Option<Mode>,
    #[serde(default)]
    pub skill: Option<PathBuf>,
    #[serde(default)]
    pub created: bool,
    #[serde(default)]
    created_parent: bool,
    after: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Original {
    pub title: String,
    pub harness: Harness,
    pub scope: Scope,
    pub target: PathBuf,
    pub link: bool,
    #[serde(default)]
    link_hash: Option<String>,
    before: String,
    // Older single-item records did not store the target type.
    #[serde(default)]
    folder: Option<bool>,
}

impl Entry {
    pub fn originals(&self) -> impl Iterator<Item = &Original> {
        std::iter::once(&self.primary).chain(&self.additional)
    }

    pub fn is_group(&self) -> bool {
        !self.additional.is_empty()
    }

    fn removal(primary: Original, item: &Item) -> Self {
        Self {
            id: String::new(),
            time_ms: 0,
            submillis_ns: 0,
            primary,
            additional: Vec::new(),
            kind: item.kind,
            property: item.property(),
            after: None,
            availability: None,
            skill: None,
            created: false,
            created_parent: false,
        }
    }
}

fn is_record_name(id: &str) -> bool {
    (id.starts_with("change-") || id.starts_with("group-"))
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[derive(Clone, Debug)]
pub struct History {
    root: PathBuf,
    previous: Option<PathBuf>,
}

// Namespace the old journal's IDs in memory. Neither its directory names nor
// its manifests change, even if both versions happen to use the same ID.
const PREVIOUS: &str = "previous-";

impl History {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { root: path.into(), previous: None }
    }

    pub fn for_app(paths: &Locations) -> Self {
        Self {
            root: paths.history.clone(),
            previous: (paths.history != paths.previous_history).then(|| paths.previous_history.clone()),
        }
    }

    pub fn location(&self) -> &Path {
        &self.root
    }

    pub fn location_for(&self, id: &str) -> &Path {
        match &self.previous {
            Some(root) if id.starts_with(PREVIOUS) => root,
            _ => &self.root,
        }
    }

    // Read or restore an older record with both recovery trees still protected.
    fn previous_journal(&self) -> Option<Self> {
        Some(Self { root: self.previous.clone()?, previous: Some(self.root.clone()) })
    }

    fn outside_history(&self, path: &Path) -> bool {
        std::iter::once(&self.root)
            .chain(&self.previous)
            .all(|root| !path.starts_with(root) && !root.starts_with(path))
    }

    fn lock(&self) -> Result<File> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&self.root).context("Cannot create the recovery folder")?;
        ensure!(self.root.canonicalize()? == self.root, "Refusing to use a linked recovery folder");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700))?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.root.join(".lock"))?;
        lock.try_lock().context("Another change is in progress. Try again.")?;
        Ok(lock)
    }

    fn record(&self, id: &str) -> Result<Entry> {
        ensure!(is_record_name(id), "Invalid history identifier");
        let dir = self.root.join(id);
        ensure!(dir.canonicalize()? == dir, "The recovery folder moved");
        let manifest = dir.join("entry.json");
        ensure!(
            !manifest.is_symlink() && manifest.is_file() && manifest.metadata()?.len() < 1024 * 1024,
            "Invalid recovery record"
        );
        let entry: Entry = serde_json::from_slice(&fs::read(manifest)?)?;
        ensure!(
            entry.id == id
                && entry.originals().all(|o| o.target.is_absolute() && self.outside_history(&o.target)),
            "Invalid recovery path"
        );
        ensure!(entry.is_group() == id.starts_with("group-"), "Invalid recovery group");
        if entry.is_group() {
            entry.validate_skill_group()?;
        }
        if entry.created {
            let filename = entry.primary.target.file_name().and_then(|s| s.to_str());
            ensure!(
                entry.availability.is_some()
                    && entry.after.is_some()
                    && entry.primary.before.is_empty()
                    && matches!(
                        (entry.primary.harness, filename),
                        (Harness::Codex, Some("config.toml"))
                            | (Harness::Claude, Some("settings.json" | "settings.local.json"))
                    ),
                "Invalid recovery record for a new file"
            );
        }
        Ok(entry)
    }

    pub fn entries(&self) -> Result<Vec<Entry>> {
        self.entries_with_warnings(&mut Vec::new())
    }

    pub fn entries_with_warnings(&self, warnings: &mut Vec<String>) -> Result<Vec<Entry>> {
        let mut entries = if let Some(old) = self.previous_journal() {
            // A problem in one store must not hide valid backups in the other.
            let mut read = |store: &Self| {
                store.read_entries(warnings).unwrap_or_else(|e| {
                    warnings
                        .push(format!("Cannot read the recovery folder at {}. {e}", store.root.display()));
                    Vec::new()
                })
            };
            let mut entries = read(self);
            let mut older = read(&old);
            for entry in &mut older {
                entry.id.insert_str(0, PREVIOUS);
            }
            entries.extend(older);
            entries
        } else {
            self.read_entries(warnings)?
        };
        entries.sort_by(|a, b| {
            b.time_ms
                .cmp(&a.time_ms)
                .then_with(|| b.submillis_ns.cmp(&a.submillis_ns))
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(entries)
    }

    fn read_entries(&self, warnings: &mut Vec<String>) -> Result<Vec<Entry>> {
        let dirs = match fs::read_dir(&self.root) {
            Ok(dirs) => dirs,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut entries = Vec::new();
        for dir in dirs {
            let dir = dir?;
            if !dir.file_type()?.is_dir() || !is_record_name(&dir.file_name().to_string_lossy()) {
                continue;
            }
            let backup = dir.path().join("original");
            if !dir.path().join("entry.json").is_file() {
                continue;
            }
            let id = dir.file_name().to_string_lossy().to_string();
            let entry = match self.record(&id) {
                Ok(entry) => entry,
                Err(error) => {
                    warnings
                        .push(format!("Unreadable recovery entry {id}. Its folder is untouched. {error}"));
                    continue;
                }
            };
            if entry.is_group() {
                let saved = entry
                    .originals()
                    .enumerate()
                    .filter(|(i, _)| !missing(&moves::payload(&dir.path(), *i)))
                    .count();
                if saved == 0 {
                    continue;
                }
                if saved < 1 + entry.additional.len() {
                    warnings.push(format!("Interrupted recovery group {id}. Undo checks all locations before restoring the remaining items."));
                }
                entries.push(entry);
                continue;
            }
            // After a successful create the staged file has become the target.
            // Every other transaction must leave the original in recovery.
            let has_backup = fs::symlink_metadata(&backup).is_ok();
            if has_backup == entry.created {
                warnings.push(format!("Incomplete recovery entry {id}. Inspect the recovery folder."));
                continue;
            }
            if !entry.created && entry.after.is_some() && !matches_hash(&backup, &entry.primary.before) {
                // Incomplete preparation, or a completed restore whose staging
                // file was left behind. Never mistake it for a live backup.
                warnings.push(format!(
                    "The saved copy for {id} differs from its record. Inspect the recovery folder."
                ));
                continue;
            }
            entries.push(entry);
        }
        Ok(entries)
    }

    fn check_removal(&self, item: &Item) -> Result<(Original, fs::Metadata)> {
        let action = item.action.as_ref().context("This source is read-only.")?;
        let path = item.target();
        ensure!(self.outside_history(path), "Cannot move the recovery folder");
        check_parent(path)?;
        ensure!(path.read_link().ok() == action.link_to, "The link changed. Refresh and review it again.");
        if item.source.exists() || action.link_to.is_none() {
            ensure!(
                item.source.canonicalize()? == item.canonical
                    && file_hash(&item.source)? == action.source_hash,
                "This source changed since it was scanned. Refresh and review it again."
            );
        } else {
            ensure!(
                item.status == crate::Status::Invalid && item.source == path,
                "The source disappeared. Refresh and try again."
            );
        }
        let target_info = fs::symlink_metadata(path)?;
        ensure!(
            target_info.is_file() || target_info.is_dir() || target_info.is_symlink(),
            "Unsupported file type"
        );
        if target_info.is_dir() {
            ensure!(
                item.kind == Kind::Skill
                    && item.source.parent() == Some(path)
                    && item.source.file_name().is_some_and(|n| n == "SKILL.md"),
                "Only a single skill folder can be moved"
            );
        }
        let original = Original {
            target: path.to_owned(),
            title: item.name.clone(),
            harness: item.harness,
            scope: item.scope,
            link: item.deletes_link(),
            link_hash: action.link_to.as_deref().map(link_hash),
            before: action.source_hash.to_hex().to_string(),
            folder: Some(target_info.is_dir()),
        };
        Ok((original, target_info))
    }

    pub fn delete(&self, item: &Item) -> Result<Entry> {
        let _lock = self.lock()?;
        let (original, target_info) = self.check_removal(item)?;
        let entry = Entry::removal(original, item);
        let action = item.action.as_ref().context("This source is read-only.")?;
        let path = item.target();
        let edit = match &action.change {
            Change::Property(keys) => {
                ensure!(target_info.is_file(), "A linked settings file cannot be edited.");
                let original = fs::read_to_string(path)?;
                ensure!(
                    blake3::hash(original.as_bytes()) == action.source_hash,
                    "The configuration changed."
                );
                Some(settings::without(path, &original, keys)?)
            }
            Change::Move(_) => None,
        };
        self.commit(entry, edit, Some(target_info.permissions()))
    }

    /// Validate every source under one lock before moving the first one.
    pub fn delete_skill_for_all(&self, plan: &SkillRemoval<'_>) -> Result<Entry> {
        let _lock = self.lock()?;
        let (first, rest) = plan.items().split_first().context("No skill selected")?;
        let mut entry = Entry::removal(self.check_removal(first)?.0, first);
        for item in rest {
            entry.additional.push(self.check_removal(item)?.0);
        }
        entry.validate_skill_group()?;
        self.commit(entry, None, None)
    }

    /// Write one skill preference, using the same atomic journal as removals.
    /// Both the skill and the destination must still match the user's scan.
    pub fn set_access(&self, control: &AccessControl, mode: Mode) -> Result<Entry> {
        let _lock = self.lock()?;
        let path = control.path();
        ensure!(self.outside_history(path) && path.is_absolute(), "Invalid settings location");
        ensure!(
            control.source.canonicalize()? == control.canonical
                && file_hash(&control.source)? == control.skill_hash,
            "The skill changed. Refresh and review it again."
        );
        let (original, permissions) = if let Some(expected) = control.original {
            check_parent(path)?;
            ensure!(
                matches_hash(path, &expected.to_hex()),
                "The settings file changed. Refresh and review it again."
            );
            let text = fs::read_to_string(path)?;
            ensure!(blake3::hash(text.as_bytes()) == expected, "The settings file changed.");
            (Some(text), Some(fs::metadata(path)?.permissions()))
        } else {
            ensure!(missing(path), "A settings file appeared after the scan. Refresh and review it again.");
            (None, None)
        };
        let (text, key) = control.render(mode, original.as_deref())?;
        let parent = path.parent().context("No settings directory")?;
        let created_parent = missing(parent);
        if created_parent {
            // At most the single harness-specific directory may be created.
            check_parent(parent)?;
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(parent).context("Cannot create the settings directory")?;
        }
        check_parent(path)?;
        let entry = Entry {
            id: String::new(),
            time_ms: 0,
            submillis_ns: 0,
            primary: Original {
                harness: control.harness,
                title: control.name.clone(),
                scope: control.scope,
                target: path.to_owned(),
                link: false,
                link_hash: None,
                before: control.original.map(|h| h.to_hex().to_string()).unwrap_or_default(),
                folder: Some(false),
            },
            additional: Vec::new(),
            kind: Kind::Skill,
            property: Some(key),
            skill: Some(control.source.clone()),
            availability: Some(mode),
            created: original.is_none(),
            created_parent,
            after: None,
        };
        let result = self.commit(entry, Some(text), permissions);
        if result.is_err() && created_parent {
            let _ = fs::remove_dir(parent);
        }
        result
    }

    fn commit(
        &self,
        mut entry: Entry,
        edit: Option<String>,
        permissions: Option<fs::Permissions>,
    ) -> Result<Entry> {
        // Older versions only understand change- records. A separate prefix
        // prevents them from treating the first member as the entire backup.
        let prefix = if entry.is_group() { "group-" } else { "change-" };
        let dir = tempfile::Builder::new().prefix(prefix).rand_bytes(14).tempdir_in(&self.root)?;
        let payload = dir.path().join("original");
        let timestamp = chrono::Utc::now();
        entry.id = dir.path().file_name().unwrap().to_string_lossy().into_owned();
        entry.time_ms = timestamp.timestamp_millis();
        entry.submillis_ns = timestamp.timestamp_subsec_nanos() % 1_000_000;
        entry.after = edit.as_ref().map(|s| blake3::hash(s.as_bytes()).to_hex().to_string());
        // Stage data before the manifest. An interrupted create with a stage
        // still in place cannot be confused with a committed creation.
        if let Some(text) = &edit {
            write_new(&payload, text.as_bytes(), permissions)?;
        }
        let manifest = serde_json::to_vec(&entry)?;
        ensure!(manifest.len() < 1024 * 1024, "This change is too large for the recovery journal.");
        write_new(&dir.path().join("entry.json"), &manifest, None)?;
        let dir = dir.keep();
        if edit.is_none() {
            entry.move_to_history(&dir)?;
            return Ok(entry);
        }
        let change = if entry.created {
            move_exclusive(&payload, &entry.primary.target)
        } else {
            exchange_checked(&entry.primary.target, &payload, &entry.primary.before)
        };
        if let Err(e) = change {
            // Never remove recovery data on an uncertain or interrupted swap.
            if missing(&payload) || entry.after.as_ref().is_some_and(|h| matches_hash(&payload, h)) {
                let _ = fs::remove_file(&payload);
                cleanup(&dir);
            }
            if e.downcast_ref::<io::Error>()
                .is_some_and(|error| error.kind() == io::ErrorKind::CrossesDevices)
            {
                return Err(e).context(
                    "The recovery folder and this file are on different volumes. No changes were made.",
                );
            }
            return Err(e).context("Could not save this change");
        }
        Ok(entry)
    }

    pub fn undo(&self, id: &str) -> Result<Entry> {
        if let Some(raw) = id.strip_prefix(PREVIOUS) {
            let old = self.previous_journal().context("No previous recovery folder")?;
            ensure!(is_record_name(raw) && old.root.is_dir(), "Invalid previous recovery entry");
            let mut entry = old.restore_entry(raw)?;
            entry.id = id.to_owned();
            return Ok(entry);
        }
        self.restore_entry(id)
    }

    fn restore_entry(&self, id: &str) -> Result<Entry> {
        let _lock = self.lock()?;
        let entry = self.record(id)?;
        let dir = self.root.join(id);
        let payload = dir.join("original");
        let target = &entry.primary.target;
        check_parent(target)?;
        if entry.created {
            let hash = entry.after.as_deref().context("Invalid record for a new file")?;
            ensure!(
                entry.availability.is_some() && matches_hash(target, hash),
                "This new settings file changed. No files were removed."
            );
            move_exclusive(target, &payload)?;
            if !matches_hash(&payload, hash) {
                move_exclusive(&payload, target).context("A concurrent change was preserved in recovery.")?;
                bail!("A concurrent edit was detected. The change was rolled back.");
            }
            // Remove the manifest first. A crash during cleanup must never turn
            // this newly created file into a live restoration record again.
            fs::remove_file(dir.join("entry.json"))?;
            fs::remove_file(&payload)?;
            if entry.created_parent
                && let Some(parent) = target.parent()
            {
                let _ = fs::remove_dir(parent);
            }
        } else if let Some(expected) = &entry.after {
            ensure!(
                matches_hash(&payload, &entry.primary.before),
                "The recovery copy changed. The current file is untouched."
            );
            ensure!(
                matches_hash(target, expected),
                "This file changed. Undo newer changes to it first. Your backup is safe."
            );
            exchange_checked(target, &payload, expected)?;
            if matches_hash(&payload, expected) {
                fs::remove_file(&payload)?;
            }
        } else {
            entry.restore_moves(&dir)?;
        }
        cleanup(&dir);
        Ok(entry)
    }
}

fn link_hash(path: &Path) -> String {
    blake3::hash(path.as_os_str().as_encoded_bytes()).to_hex().to_string()
}

fn missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn cleanup(dir: &Path) {
    let _ = fs::remove_file(dir.join("entry.json"));
    let _ = fs::remove_dir(dir);
}

fn check_parent(target: &Path) -> Result<()> {
    let parent = target.parent().context("Cannot modify a filesystem root")?;
    ensure!(
        target.is_absolute()
            && parent.canonicalize().context("The original parent folder is missing")? == parent,
        "A parent folder was moved or linked. Nothing was changed."
    );
    Ok(())
}

fn file_hash(path: &Path) -> Result<blake3::Hash> {
    ensure!(path.metadata()?.is_file(), "Source must be a regular file");
    let mut bytes = Vec::new();
    File::open(path)?.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8 * 1024 * 1024, "File grew past the inspection limit");
    Ok(blake3::hash(&bytes))
}

fn matches_hash(path: &Path, expected: &str) -> bool {
    !path.is_symlink() && file_hash(path).is_ok_and(|hash| hash.to_hex().as_str() == expected)
}

fn write_new(path: &Path, data: &[u8], mode: Option<fs::Permissions>) -> Result<()> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(data)?;
    if let Some(mode) = mode {
        file.set_permissions(mode)?;
    }
    file.sync_all()?;
    Ok(())
}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn rename(a: &Path, b: &Path, swap: bool) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let flags = if swap { RenameFlags::EXCHANGE } else { RenameFlags::NOREPLACE };
    renameat_with(CWD, a, CWD, b, flags).map_err(io::Error::from)?;
    Ok(())
}

fn move_exclusive(from: &Path, to: &Path) -> Result<()> {
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        rename(from, to, false)
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        ensure!(
            fs::symlink_metadata(to).is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
            "Destination is occupied"
        );
        fs::rename(from, to)?;
        Ok(())
    }
}

fn exchange_checked(target: &Path, payload: &Path, expected: &str) -> Result<()> {
    ensure!(matches_hash(target, expected), "The file changed. Refresh and review this edit.");
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        rename(target, payload, true)?;
        if !matches_hash(payload, expected) {
            rename(target, payload, true)
                .context("Concurrent edit detected. The original remains in recovery.")?;
            bail!("A concurrent edit was detected. The change was rolled back.");
        }
        Ok(())
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        let backup = payload.with_extension("staging");
        move_exclusive(target, &backup)?;
        if let Err(error) = move_exclusive(payload, target) {
            move_exclusive(&backup, target)?;
            return Err(error);
        }
        move_exclusive(&backup, payload)
    }
}
