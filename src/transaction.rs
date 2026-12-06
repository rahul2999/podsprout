//! Local staging, write-ahead journal, verified backups, and rollback.
use crate::db::{ART, DB, safe_rel};
use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn unique_id() -> String {
    format!(
        "{:016x}-{:08x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        rand::random::<u32>()
    )
}
pub fn hash(path: &Path) -> Result<String> {
    let mut f = File::open(path).with_context(|| format!("Cannot read {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}
pub fn optional_hash(path: &Path) -> Result<Option<String>> {
    if path.exists() {
        Ok(Some(hash(path)?))
    } else {
        Ok(None)
    }
}
pub fn device_path(root: &Path, rel: &str) -> Result<PathBuf> {
    safe_rel(rel)?;
    let root = root
        .canonicalize()
        .with_context(|| format!("Device not connected: {}", root.display()))?;
    let mut node = root.clone();
    for part in rel.split('/') {
        node.push(part);
        if let Ok(m) = fs::symlink_metadata(&node) {
            ensure!(
                !m.file_type().is_symlink(),
                "Symlinked device paths are not supported: {rel}"
            );
        }
    }
    ensure!(node.starts_with(&root), "Device path escaped mount");
    Ok(node)
}
pub fn atomic_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".podsprout-{}.tmp", unique_id()));
    let result = (|| {
        let mut f = OpenOptions::new().create_new(true).write(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    let _ = fs::remove_file(tmp);
    result
}
pub fn atomic_json<T: Serialize>(path: &Path, data: &T) -> Result<()> {
    atomic_bytes(path, &serde_json::to_vec_pretty(data)?)
}
fn replace(source: &Path, target: &Path) -> Result<()> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".podsprout-{}.tmp", unique_id()));
    let result = (|| {
        fs::copy(source, &tmp)?;
        File::open(&tmp)?.sync_all()?;
        ensure!(hash(&tmp)? == hash(source)?, "Copy verification failed");
        fs::rename(&tmp, target)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    let _ = fs::remove_file(tmp);
    result
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanData {
    pub schema: u32,
    pub id: String,
    pub device: PathBuf,
    pub guid: String,
    pub description: String,
    pub status: String,
    pub changes: Vec<Change>,
    pub guards: BTreeMap<String, Option<String>>,
    pub notes: Vec<String>,
    pub details: Vec<serde_json::Value>,
    pub backup: Option<PathBuf>,
    pub labels: BTreeMap<String, String>,
}
pub struct Plan {
    pub folder: PathBuf,
    pub data: PlanData,
}
impl Plan {
    pub fn new(state: &Path, root: &Path, guid: &str, description: &str) -> Result<Self> {
        let id = unique_id();
        let folder = state.join("plans").join(&id);
        fs::create_dir_all(&folder)?;
        let mut guards = BTreeMap::new();
        for path in [DB, ART] {
            guards.insert(path.into(), optional_hash(&device_path(root, path)?)?);
        }
        let plan = Self {
            folder,
            data: PlanData {
                schema: 1,
                id,
                device: root.canonicalize()?,
                guid: guid.into(),
                description: description.into(),
                status: "draft".into(),
                changes: vec![],
                guards,
                notes: vec![],
                details: vec![],
                backup: None,
                labels: BTreeMap::new(),
            },
        };
        plan.save()?;
        Ok(plan)
    }
    pub fn load(folder: &Path) -> Result<Self> {
        let folder = folder.canonicalize()?;
        let data: PlanData = serde_json::from_reader(File::open(folder.join("plan.json"))?)?;
        ensure!(data.schema == 1, "Unsupported plan format");
        Ok(Self { folder, data })
    }
    pub fn save(&self) -> Result<()> {
        atomic_json(&self.folder.join("plan.json"), &self.data)
    }
    pub fn ready(&mut self) -> Result<()> {
        ensure!(self.data.status == "draft", "Plan already used");
        self.data.status = "prepared".into();
        self.save()
    }
    pub fn add(&mut self, root: &Path, rel: &str, source: Option<&Path>) -> Result<()> {
        safe_rel(rel)?;
        let live = device_path(root, rel)?;
        let previous = self.data.changes.iter().find(|c| c.path == rel).cloned();
        let before = if let Some(c) = previous {
            c.before
        } else {
            optional_hash(&live)?
        };
        let staged = self.folder.join("files").join(rel);
        let after = if let Some(source) = source {
            fs::create_dir_all(staged.parent().context("No staging parent")?)?;
            if source != staged {
                fs::copy(source, &staged)?;
            }
            Some(hash(&staged)?)
        } else {
            None
        };
        self.data.changes.retain(|c| c.path != rel);
        if before != after {
            self.data.changes.push(Change {
                path: rel.into(),
                before,
                after,
            });
        }
        self.save()
    }
    pub fn bytes(&mut self, root: &Path, rel: &str, data: &[u8]) -> Result<()> {
        safe_rel(rel)?;
        let file = self.folder.join("files").join(rel);
        atomic_bytes(&file, data)?;
        self.add(root, rel, Some(&file))
    }
    pub fn get(&self, root: &Path, rel: &str) -> Result<PathBuf> {
        safe_rel(rel)?;
        if let Some(c) = self.data.changes.iter().find(|c| c.path == rel) {
            if c.after.is_none() {
                let p = self.folder.join("absent").join(rel);
                ensure!(!p.exists(), "Invalid deletion staging area");
                Ok(p)
            } else {
                device_path(&self.folder.join("files"), rel)
            }
        } else {
            device_path(root, rel)
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub schema: u32,
    pub device: PathBuf,
    pub guid: String,
    pub description: String,
    pub status: String,
    pub changes: Vec<Change>,
    pub attempted: Vec<String>,
    pub errors: Vec<String>,
}
fn check(root: &Path, path: &str, expected: &Option<String>) -> Result<()> {
    ensure!(
        &optional_hash(&device_path(root, path)?)? == expected,
        "The iPod changed since this plan was prepared: {path}. Prepare a fresh plan."
    );
    Ok(())
}
fn journal_save(folder: &Path, j: &Journal) -> Result<()> {
    atomic_json(&folder.join("manifest.json"), j)
}
pub fn apply<F>(
    plan: &mut Plan,
    root: &Path,
    state: &Path,
    guid: &str,
    mut validate: F,
) -> Result<PathBuf>
where
    F: FnMut(Option<&Plan>) -> Result<()>,
{
    ensure!(
        plan.data.status == "prepared",
        "Only completed, unused plans can be applied"
    );
    ensure!(
        plan.data.guid == guid && plan.data.device == root.canonicalize()?,
        "Plan belongs to another device"
    );
    ensure!(!plan.data.changes.is_empty(), "No changes to apply");
    let lock_path = device_path(root, "iPod_Control/.podsprout.lock")?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)?;
    lock.try_lock_exclusive()
        .context("Another podsprout process is writing to this device")?;
    let mut unique = std::collections::HashSet::new();
    for c in &plan.data.changes {
        ensure!(unique.insert(&c.path), "Duplicate planned file path");
    }
    for (path, expected) in &plan.data.guards {
        check(root, path, expected)?;
    }
    let mut needed = 0u64;
    for c in &plan.data.changes {
        check(root, &c.path, &c.before)?;
        if c.after.is_some() {
            let path = device_path(&plan.folder.join("files"), &c.path)?;
            ensure!(optional_hash(&path)? == c.after, "Staged file changed");
            needed = needed
                .checked_add(path.metadata()?.len())
                .context("Size overflow")?;
        }
    }
    ensure!(
        fs2::available_space(root)? > needed + 10_000_000,
        "Not enough free space on the iPod"
    );
    validate(Some(plan))?;
    let backup = state.join("backups").join(&plan.data.id);
    ensure!(!backup.exists(), "Backup already exists");
    fs::create_dir_all(&backup)?;
    let mut j = Journal {
        schema: 1,
        device: root.canonicalize()?,
        guid: guid.into(),
        description: plan.data.description.clone(),
        status: "backing_up".into(),
        changes: plan.data.changes.clone(),
        attempted: vec![],
        errors: vec![],
    };
    journal_save(&backup, &j)?;
    for c in &j.changes {
        if c.before.is_some() {
            let dest = backup.join("files").join(&c.path);
            replace(&device_path(root, &c.path)?, &dest)?;
            ensure!(
                optional_hash(&dest)? == c.before,
                "Backup verification failed; no device files changed"
            );
        }
    }
    j.status = "applying".into();
    journal_save(&backup, &j)?;
    let mut ordered = j.changes.clone();
    ordered.sort_by_key(|c| {
        if c.path == DB {
            2
        } else if c.path == ART {
            1
        } else {
            0
        }
    });
    let operation: Result<()> = (|| {
        for c in &ordered {
            check(root, &c.path, &c.before)?;
            j.attempted.push(c.path.clone());
            journal_save(&backup, &j)?;
            let target = device_path(root, &c.path)?;
            if c.after.is_some() {
                replace(&device_path(&plan.folder.join("files"), &c.path)?, &target)?;
            } else {
                fs::remove_file(&target)?;
            }
            check(root, &c.path, &c.after)?;
        }
        validate(None)?;
        Ok(())
    })();
    if let Err(error) = operation {
        for c in ordered
            .iter()
            .rev()
            .filter(|c| j.attempted.contains(&c.path))
        {
            let rollback = (|| {
                let target = device_path(root, &c.path)?;
                let actual = optional_hash(&target)?;
                ensure!(
                    actual == c.before || actual == c.after,
                    "Concurrent edit detected; refusing to overwrite it during rollback"
                );
                if c.before.is_some() {
                    let source = device_path(&backup.join("files"), &c.path)?;
                    ensure!(optional_hash(&source)? == c.before, "Backup became corrupt");
                    replace(&source, &target)?;
                } else if target.exists() {
                    fs::remove_file(&target)?;
                }
                check(root, &c.path, &c.before)?;
                Ok::<(), anyhow::Error>(())
            })();
            if let Err(e) = rollback {
                j.errors.push(format!("{}: {e:#}", c.path));
            }
        }
        j.status = if j.errors.is_empty() {
            "rolled_back"
        } else {
            "recovery_required"
        }
        .into();
        journal_save(&backup, &j)?;
        plan.data.status = j.status.clone();
        plan.data.backup = Some(backup.clone());
        plan.save()?;
        bail!(
            "Update failed ({error:#}); {}. Recovery backup: {}",
            j.status,
            backup.display()
        );
    }
    j.status = "complete".into();
    plan.data.status = "applied".into();
    plan.data.backup = Some(backup.clone());
    if let Err(error) = journal_save(&backup, &j) {
        eprintln!(
            "Warning: iPod update applied, but the backup journal could not be finalized: {error:#}"
        );
    }
    if let Err(error) = plan.save() {
        eprintln!(
            "Warning: iPod update applied, but the saved plan could not be marked applied: {error:#}"
        );
    }
    drop(lock);
    Ok(backup)
}
pub fn restore(backup: &Path, root: &Path, state: &Path, guid: &str) -> Result<Plan> {
    let j: Journal = serde_json::from_reader(File::open(backup.join("manifest.json"))?)?;
    ensure!(
        j.schema == 1 && j.guid == guid,
        "Backup belongs to another device or version"
    );
    ensure!(
        ["complete", "applying", "recovery_required"].contains(&j.status.as_str()),
        "Backup has no changes to restore"
    );
    let mut plan = Plan::new(state, root, guid, "Restore backup")?;
    for c in &j.changes {
        let live = device_path(root, &c.path)?;
        let actual = optional_hash(&live)?;
        if actual == c.before {
            continue;
        }
        ensure!(
            actual == c.after,
            "Later edits would be overwritten: {}. Undo newer backups first.",
            c.path
        );
        if c.before.is_some() {
            let source = device_path(&backup.join("files"), &c.path)?;
            ensure!(optional_hash(&source)? == c.before, "Backup is corrupt");
            plan.add(root, &c.path, Some(&source))?;
        } else {
            plan.add(root, &c.path, None)?;
        }
    }
    plan.ready()?;
    Ok(plan)
}
