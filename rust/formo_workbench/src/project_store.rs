//! Desktop-only recent files and unsaved IGZ copies.

use std::{
    collections::HashMap,
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::api::same_file;

const RECENT_LIMIT: usize = 10;
const RETIRED_LIMIT: usize = 20;

pub(crate) struct ProjectStore {
    folder: PathBuf,
    recent: Vec<PathBuf>,
    leases: HashMap<String, fs::File>,
}

pub(crate) struct Recovery {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) source_path: Option<PathBuf>,
    pub(crate) path: PathBuf,
    pub(crate) modified: SystemTime,
}

#[derive(Serialize, Deserialize)]
struct RecoveryMetadata {
    name: String,
    source_path: Option<PathBuf>,
}

impl ProjectStore {
    pub(crate) fn open() -> io::Result<Self> {
        Self::open_at(data_folder()?)
    }

    pub(crate) fn open_at(folder: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&folder)?;
        let recent = read_recent(&folder)?;
        Ok(Self {
            folder,
            recent,
            leases: HashMap::new(),
        })
    }

    pub(super) fn style_library_path(&self) -> PathBuf {
        self.folder.join("styles-v1.json")
    }

    pub(crate) fn recent(&self) -> &[PathBuf] {
        &self.recent
    }

    pub(crate) fn remember(&mut self, path: &Path) -> io::Result<()> {
        let path = std::path::absolute(path)?;
        let mut recent = read_recent(&self.folder)?;
        recent.retain(|other| !same_file(other, &path));
        recent.insert(0, path);
        recent.truncate(RECENT_LIMIT);
        write_json(&self.folder.join("recent.json"), &recent)?;
        self.recent = recent;
        Ok(())
    }

    pub(crate) fn recoveries(&self) -> io::Result<Vec<Recovery>> {
        let folder = self.folder.join("recovery");
        let mut recoveries = Vec::new();
        for (path, modified) in archive_files(&folder)? {
            let Some(key) = path
                .file_stem()
                .and_then(|v| v.to_str())
                .filter(|v| valid_key(v))
            else {
                continue;
            };
            if self.leases.contains_key(key) {
                continue;
            }
            // Listing is only a hint. Acquire again before accepting a choice.
            let _lease = match crate::api::lease(&path) {
                Ok(lease) => lease,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::AlreadyExists | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            };
            if !path.try_exists()? {
                continue;
            }
            let metadata = fs::read(path.with_extension("json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<RecoveryMetadata>(&bytes).ok());
            recoveries.push(Recovery {
                key: key.to_owned(),
                name: metadata
                    .as_ref()
                    .map_or_else(|| "Untitled.fm".into(), |metadata| metadata.name.clone()),
                source_path: metadata.and_then(|metadata| metadata.source_path),
                path,
                modified,
            });
        }
        recoveries.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.key.cmp(&b.key)));
        Ok(recoveries)
    }

    pub(crate) fn claim(&mut self, recovery: &Recovery) -> io::Result<()> {
        let path = self.recovery_path(&recovery.key)?;
        let lease = crate::api::lease(&path)?;
        if path != recovery.path || fs::metadata(&path)?.modified()? != recovery.modified {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Recovery changed",
            ));
        }
        self.leases.insert(recovery.key.clone(), lease);
        Ok(())
    }

    pub(crate) fn release(&mut self, key: &str) {
        self.leases.remove(key);
    }

    pub(crate) fn backup(
        &mut self,
        key: &str,
        name: &str,
        source_path: Option<&Path>,
        bytes: &[u8],
    ) -> io::Result<()> {
        let path = self.recovery_path(key)?;
        fs::create_dir_all(path.parent().expect("recovery folder"))?;
        let lease = if self.leases.contains_key(key) {
            None
        } else {
            let lease = crate::api::lease(&path)?;
            if path.try_exists()? {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Recovery is unclaimed",
                ));
            }
            Some(lease)
        };
        let metadata = RecoveryMetadata {
            name: name.to_owned(),
            source_path: source_path.map(Path::to_owned),
        };
        write_json(&path.with_extension("json"), &metadata)?;
        crate::api::write_model(&path, bytes)?;
        if let Some(lease) = lease {
            self.leases.insert(key.to_owned(), lease);
        }
        Ok(())
    }

    pub(crate) fn retire(&mut self, key: &str) -> io::Result<()> {
        let path = self.recovery_path(key)?;
        if !path.try_exists()? {
            self.release(key);
            return Ok(());
        }
        if !self.leases.contains_key(key) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Recovery is unclaimed",
            ));
        }
        let retired = self.folder.join("retired");
        fs::create_dir_all(&retired)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        fs::rename(&path, retired.join(format!("{key}-{stamp}.igz")))?;
        let _ = fs::remove_file(path.with_extension("json"));
        // A failed archive must remain writable by this editing session.
        self.release(key);
        if let Ok(mut files) = archive_files(&retired) {
            files.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
            for (file, _) in files.into_iter().skip(RETIRED_LIMIT) {
                let _ = fs::remove_file(file);
            }
        }
        Ok(())
    }

    fn recovery_path(&self, key: &str) -> io::Result<PathBuf> {
        if !valid_key(key) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid recovery identifier",
            ));
        }
        Ok(self.folder.join("recovery").join(format!("{key}.igz")))
    }
}

fn valid_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn read_recent(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut recent: Vec<PathBuf> = match fs::read(folder.join("recent.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    recent.retain(|path| path.is_file());
    recent.truncate(RECENT_LIMIT);
    Ok(recent)
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    crate::api::write_model(path, &bytes)
}

fn archive_files(folder: &Path) -> io::Result<Vec<(PathBuf, SystemTime)>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let meta = entry.metadata().ok()?;
            (meta.is_file() && path.extension().is_some_and(|ext| ext == "igz"))
                .then(|| (path, meta.modified().unwrap_or(UNIX_EPOCH)))
        })
        .collect())
}

pub(super) fn data_folder() -> io::Result<PathBuf> {
    if let Some(folder) = env::var_os("FORMO_WORKBENCH_DATA_DIR").filter(|path| !path.is_empty()) {
        return std::path::absolute(folder);
    }
    let base = if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
    };
    base.map(|base| base.join("FORMO").join("workbench"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "User data directory unavailable"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_files_are_ordered_deduplicated_and_reopened() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = ProjectStore::open_at(folder.path().join("data"))?;
        let first = folder.path().join("first.igz");
        let second = folder.path().join("second.igz");
        fs::write(&first, b"first")?;
        fs::write(&second, b"second")?;
        store.remember(&first)?;
        store.remember(&second)?;
        store.remember(&folder.path().join(".").join("first.igz"))?;
        let reopened = ProjectStore::open_at(store.folder.clone())?;
        assert_eq!(reopened.recent(), &[first, second.clone()]);
        fs::remove_file(&second)?;
        assert_eq!(ProjectStore::open_at(store.folder)?.recent().len(), 1);
        Ok(())
    }

    #[test]
    fn save_as_cannot_replace_a_live_recovery_or_its_backup() -> io::Result<()> {
        use crate::api::{self, Event, SaveReply};
        use std::{sync::mpsc, time::Duration};

        let folder = tempfile::tempdir()?;
        let mut owner = ProjectStore::open_at(folder.path().join("data"))?;
        owner.backup("active", "design.fm", None, b"in progress")?;
        let path = owner.recovery_path("active")?;
        let backup = path.with_extension("igz.bak");
        fs::write(&backup, b"previous")?;
        let (tx, rx) = mpsc::channel();
        api::save_file(
            "other.fm".into(),
            Some(path.clone()),
            b"unrelated project".to_vec(),
            vec![],
            true,
            None,
            None,
            SaveReply {
                sequence: 1,
                tx,
                ctx: Default::default(),
            },
        );
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(reply, Event::Saved(1, Err(_), None)));
        assert_eq!(fs::read(&path)?, b"in progress");
        assert_eq!(fs::read(&backup)?, b"previous");
        owner.backup("active", "design.fm", None, b"next edit")?;
        assert_eq!(fs::read(path)?, b"next edit");
        Ok(())
    }

    #[test]
    fn live_backup_is_not_another_instances_recovery() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let mut owner = ProjectStore::open_at(folder.path().join("data"))?;
        owner.backup("active", "设计.fm", None, b"in progress")?;
        let mut other = ProjectStore::open_at(owner.folder.clone())?;
        assert!(
            other.recoveries()?.is_empty(),
            "another instance offered a live backup"
        );
        assert!(
            other
                .backup("active", "other.fm", None, b"overwrite")
                .is_err()
        );
        assert!(other.retire("active").is_err());
        drop(owner);
        let available = other.recoveries()?;
        assert_eq!(available.len(), 1);
        assert_eq!(fs::read(&available[0].path)?, b"in progress");
        let mut rival = ProjectStore::open_at(other.folder.clone())?;
        let stale = rival.recoveries()?.pop().unwrap();
        other.claim(&available[0])?;
        assert!(rival.claim(&stale).is_err());
        other.release("active"); // failed open releases the claim without retiring the file
        rival.claim(&stale)?;
        rival.backup("active", "设计.fm", None, b"recovered edits")?;
        assert!(other.recoveries()?.is_empty());
        rival.retire("active")?;
        assert!(other.claim(&stale).is_err());
        assert!(other.recoveries()?.is_empty());
        Ok(())
    }

    #[test]
    fn recovery_survives_reopen_updates_and_retires() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = ProjectStore::open_at(folder.path().join("data"))?;
        let source = folder.path().join("Courtyard.igz");
        store.backup("project-a", "Courtyard.igz", Some(&source), b"first")?;
        store.backup("project-a", "Courtyard.igz", Some(&source), b"updated")?;
        store.backup("project-b", "Untitled.igz", None, b"unsaved")?;
        let mut reopened = ProjectStore::open_at(store.folder.clone())?;
        drop(store);
        let recoveries = reopened.recoveries()?;
        assert_eq!(recoveries.len(), 2);
        let recovered = recoveries
            .iter()
            .find(|item| item.key == "project-a")
            .unwrap();
        assert_eq!(recovered.name, "Courtyard.igz");
        assert_eq!(recovered.source_path.as_ref(), Some(&source));
        assert_eq!(fs::read(&recovered.path)?, b"updated");
        reopened.claim(recovered)?;
        reopened.retire("project-a")?;
        assert_eq!(reopened.recoveries()?[0].key, "project-b");
        let retired = archive_files(&reopened.folder.join("retired"))?;
        assert_eq!(retired.len(), 1);
        assert_eq!(fs::read(&retired[0].0)?, b"updated");
        assert!(reopened.backup("../unsafe", "ignored", None, b"?").is_err());
        Ok(())
    }
}
