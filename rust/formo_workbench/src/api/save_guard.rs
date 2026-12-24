//! Detect stale edits without keeping a second copy of the FM archive.
use super::{FileStamp, same_file};
use same_file::Handle;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
};

impl FileStamp {
    pub(crate) fn of(bytes: &[u8]) -> Self {
        Self {
            len: bytes.len() as u64,
            digest: Sha256::digest(bytes).into(),
        }
    }
}

pub(crate) struct SourceFile {
    pub(crate) path: PathBuf,
    pub(crate) stamp: Option<FileStamp>,
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        "原文件已被更改、移走或无法核对。未覆盖文件，请另存为新文件。",
    )
}

/// A previous-version copy is an implicit destination. Do not replace a
/// different project's binding, including a backup opened for recovery.
pub(super) fn check_backup(
    path: &Path,
    open: &[PathBuf],
    source: Option<&SourceFile>,
) -> io::Result<()> {
    if open.iter().any(|other| same_file(path, other))
        || source.is_some_and(|s| same_file(path, &s.path))
    {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The backup is open as a project. Choose a different file.",
        ));
    }
    let metadata = match path.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.is_symlink() || (metadata.is_file() && multiple_links(path, &metadata)?) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The backup is a linked file. Choose a different file.",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn multiple_links(path: &Path, _: &std::fs::Metadata) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let file = File::open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle through this call and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info.nNumberOfLinks > 1)
}

#[cfg(unix)]
fn multiple_links(_: &Path, metadata: &std::fs::Metadata) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(metadata.nlink() > 1)
}

// Recovery data and saved files are replaced atomically, so a lock on the
// old file alone cannot cover the hand-off. Use a stable, per-name lease.
pub(crate) fn lease(path: &Path) -> io::Result<File> {
    let name = path.file_name().ok_or_else(changed)?.to_string_lossy();
    let key = Sha256::digest(name.to_lowercase().as_bytes());
    let lock = path.with_file_name(format!(".formo-{key:x}.lock"));
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_TEMPORARY, FILE_FLAG_DELETE_ON_CLOSE,
        };
        // Only the handle which created the temporary lock can own it.
        // The OS releases it even after an abnormal exit. Never open an
        // existing path with delete-on-close.
        options
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_ATTRIBUTE_TEMPORARY)
            .open(lock)
    }
    #[cfg(not(windows))]
    {
        let file = options.create(true).truncate(false).open(lock)?;
        file.try_lock().map_err(io::Error::from)?;
        Ok(file)
    }
}

// Stage the new data before locking and verify the current path under
// the lease. The file handle is also used to copy the verified backup.
pub(super) fn current(source: Option<&SourceFile>, path: &Path) -> io::Result<Option<Handle>> {
    let Some(source) = source.filter(|s| same_file(&s.path, path)) else {
        return Ok(None);
    };
    let stamp = source.stamp.ok_or_else(changed)?;
    let mut file = File::open(path).map_err(|_| changed())?;
    file.try_lock().map_err(|_| {
        io::Error::new(
            io::ErrorKind::WouldBlock,
            "原文件正由其他程序使用或无法锁定。请稍后重试或另存为新文件。",
        )
    })?;
    if file.metadata()?.len() != stamp.len {
        return Err(changed());
    }
    let mut hash = Sha256::new();
    if io::copy(&mut (&mut file).take(stamp.len + 1), &mut hash)? != stamp.len
        || <[u8; 32]>::from(hash.finalize()) != stamp.digest
    {
        return Err(changed());
    }
    file.rewind()?;
    let handle = Handle::from_file(file)?;
    check_path(&handle, path)?;
    Ok(Some(handle))
}

pub(super) fn check_path(handle: &Handle, path: &Path) -> io::Result<()> {
    if *handle != Handle::from_path(path).map_err(|_| changed())? {
        return Err(changed());
    }
    Ok(())
}
