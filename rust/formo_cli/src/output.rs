// SPDX-License-Identifier: GPL-3.0-or-later
//! Host-owned file publication. Model data always comes from formo_core.
use formo_core::model::Document;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;

fn publish<T>(path: &Path, write: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
    // Do not expose a partially written model at the destination. Even if
    // another writer wins the race, never replace the file they created.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    let value = write(staged.as_file_mut())?;
    staged.as_file().sync_all()?;
    staged.persist_noclobber(path)?;
    Ok(value)
}

pub fn message(error: io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::AlreadyExists => {
            "Cannot create output. Existing files are never overwritten."
        }
        io::ErrorKind::NotFound => "Cannot stage output in the destination directory.",
        _ => "Failed to write the new document.",
    }
}

pub fn write_new(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    publish(path, |file| file.write_all(bytes)).map_err(message)
}

// Enforce the limit on buffered blocks. A request over the native open
// limit must not first allocate the whole encoded file in memory.
struct LimitedFile<'a> {
    file: &'a mut File,
    limit: usize,
    written: usize,
}

impl Write for LimitedFile<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit - self.written {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let n = self.file.write(buf)?;
        self.written += n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

pub fn model(path: &Path, doc: &Document, limit: usize) -> io::Result<usize> {
    publish(path, |file| {
        let mut writer = BufWriter::with_capacity(
            128 * 1024,
            LimitedFile {
                file,
                limit,
                written: 0,
            },
        );
        doc.write_fm(&mut writer)?;
        writer.flush()?;
        Ok(writer.get_ref().written)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use formo_core::model::Access;

    #[test]
    fn refuse_before_publication_and_retry_at_the_exact_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("large.fm");
        let mut doc = Document::default();
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(doc.status().revision);
        request.steps =
            serde_json::from_str(r#"[{"op":"cylinder","radius":1,"height":2,"segments":2048}]"#)
                .unwrap();
        assert!(doc.execute(Access::OWNER, request).ok);
        let state = doc.status();
        let bytes = doc.export_fm();
        assert!(bytes.len() > 128 * 1024);
        for limit in [0, 1024, 128 * 1024, bytes.len() - 1] {
            assert_eq!(
                model(&path, &doc, limit).unwrap_err().kind(),
                io::ErrorKind::FileTooLarge
            );
            assert_eq!(dir.path().read_dir().unwrap().count(), 0);
            assert_eq!(doc.status(), state);
        }
        assert_eq!(model(&path, &doc, bytes.len()).unwrap(), bytes.len());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(model(&path, &Document::default(), bytes.len()).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
