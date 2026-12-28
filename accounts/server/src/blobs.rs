//! The bytes of shared documents' versions: one folder per document under
//! `TURAOFFICE_DOCUMENTS_DIR`, one file per version (a restored version shares the file it copies),
//! or memory in tests.
//!
//! An upload is written to a hidden temporary file in the document's folder while it arrives, then
//! flushed to disk and renamed to its final name, so a version's file is always whole. Document ids
//! and file names are checked before they become a path: nothing outside the folder can be named.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use axum::body::Body;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt as _;

use crate::crypto;

/// A folder of a document nothing refers to is removed once it is this old (an upload may still
/// be arriving into a newer one).
const ORPHAN_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// What temporary files start with.
const TMP_PREFIX: &str = ".tmp-";

/// Where versions are kept.
pub enum Blobs {
    /// Files under this folder.
    Disk(PathBuf),
    /// Memory (tests): `<id>/<file>` → bytes.
    Memory(Mutex<HashMap<String, Arc<Vec<u8>>>>),
}

/// Whether `name` can be a version's file name: what [`Blobs::new_name`] makes.
pub fn valid_blob(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "not a document id or file name")
}

/// An upload arriving: where its bytes go, how many so far and their hash.
pub struct Upload {
    sink: Sink,
    hasher: Sha256,
    size: u64,
    id: String,
}

enum Sink {
    File { file: tokio::fs::File, tmp: PathBuf },
    Memory(Vec<u8>),
}

impl Upload {
    /// Adds a chunk.
    pub async fn write(&mut self, chunk: &[u8]) -> io::Result<()> {
        self.hasher.update(chunk);
        self.size = self.size.saturating_add(chunk.len() as u64);
        match &mut self.sink {
            Sink::File { file, .. } => file.write_all(chunk).await,
            Sink::Memory(v) => {
                v.extend_from_slice(chunk);
                Ok(())
            }
        }
    }

    /// The bytes so far.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The SHA-256 of the bytes so far.
    pub fn sha256(&self) -> [u8; 32] {
        self.hasher.clone().finalize().into()
    }
}

impl Blobs {
    pub fn memory() -> Blobs {
        Blobs::Memory(Mutex::new(HashMap::new()))
    }

    /// Files under `root`, which is made (only its owner may enter it) when missing; `Err` when it
    /// can't be made or written.
    pub async fn disk(root: &Path) -> Result<Blobs, String> {
        let mut b = tokio::fs::DirBuilder::new();
        b.recursive(true);
        #[cfg(unix)]
        b.mode(0o700);
        b.create(root).await.map_err(|e| format!("can't make the documents folder {}: {e}", root.display()))?;
        let probe = root.join(format!("{TMP_PREFIX}probe-{}", std::process::id()));
        tokio::fs::write(&probe, b"").await.map_err(|e| format!("can't write in the documents folder {}: {e}", root.display()))?;
        let _ = tokio::fs::remove_file(&probe).await;
        Ok(Blobs::Disk(root.to_path_buf()))
    }

    /// A new file name for a version of a document: the version number and random hex.
    pub fn new_name(version: i32) -> Result<String, String> {
        Ok(format!("{version}-{}", crypto::random_hex::<8>()?))
    }

    fn folder(root: &Path, id: &str) -> io::Result<PathBuf> {
        if crypto::valid_document_id(id) { Ok(root.join(id)) } else { Err(invalid()) }
    }

    fn file(root: &Path, id: &str, blob: &str) -> io::Result<PathBuf> {
        if valid_blob(blob) { Ok(Blobs::folder(root, id)?.join(blob)) } else { Err(invalid()) }
    }

    fn mem(m: &Mutex<HashMap<String, Arc<Vec<u8>>>>) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Vec<u8>>>> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts an upload for document `id`.
    pub async fn begin(&self, id: &str) -> io::Result<Upload> {
        if !crypto::valid_document_id(id) {
            return Err(invalid());
        }
        let sink = match self {
            Blobs::Disk(root) => {
                let folder = Blobs::folder(root, id)?;
                let mut b = tokio::fs::DirBuilder::new();
                b.recursive(true);
                #[cfg(unix)]
                b.mode(0o700);
                b.create(&folder).await?;
                let tmp = folder.join(format!("{TMP_PREFIX}{}", crypto::random_hex::<8>().map_err(io::Error::other)?));
                let mut o = tokio::fs::OpenOptions::new();
                o.write(true).create_new(true);
                #[cfg(unix)]
                o.mode(0o600);
                Sink::File { file: o.open(&tmp).await?, tmp }
            }
            Blobs::Memory(_) => Sink::Memory(Vec::new()),
        };
        Ok(Upload { sink, hasher: Sha256::new(), size: 0, id: id.to_string() })
    }

    /// Keeps an upload as the file `blob` of its document.
    pub async fn keep(&self, up: Upload, blob: &str) -> io::Result<()> {
        match (self, up.sink) {
            (Blobs::Disk(root), Sink::File { mut file, tmp }) => {
                let done = async {
                    let path = Blobs::file(root, &up.id, blob)?;
                    file.flush().await?;
                    file.sync_all().await?;
                    drop(file);
                    tokio::fs::rename(&tmp, &path).await
                }
                .await;
                if done.is_err() {
                    let _ = tokio::fs::remove_file(&tmp).await;
                }
                done
            }
            (Blobs::Memory(m), Sink::Memory(bytes)) => {
                if !crypto::valid_document_id(&up.id) || !valid_blob(blob) {
                    return Err(invalid());
                }
                Blobs::mem(m).insert(format!("{}/{blob}", up.id), Arc::new(bytes));
                Ok(())
            }
            _ => Err(io::Error::other("an upload kept in the wrong store")),
        }
    }

    /// Drops an upload that won't be kept.
    pub async fn discard(&self, up: Upload) {
        if let Sink::File { file, tmp } = up.sink {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp).await;
        }
    }

    /// Removes one file (a version that wasn't recorded after all).
    pub async fn remove(&self, id: &str, blob: &str) {
        match self {
            Blobs::Disk(root) => {
                if let Ok(path) = Blobs::file(root, id, blob) {
                    let _ = tokio::fs::remove_file(path).await;
                }
            }
            Blobs::Memory(m) => {
                Blobs::mem(m).remove(&format!("{id}/{blob}"));
            }
        }
    }

    /// The file `blob` of document `id`: a body that streams it, and its length.
    pub async fn open(&self, id: &str, blob: &str) -> io::Result<(Body, u64)> {
        match self {
            Blobs::Disk(root) => {
                let file = tokio::fs::File::open(Blobs::file(root, id, blob)?).await?;
                let len = file.metadata().await?.len();
                Ok((Body::from_stream(tokio_util::io::ReaderStream::new(file)), len))
            }
            Blobs::Memory(m) => {
                if !crypto::valid_document_id(id) || !valid_blob(blob) {
                    return Err(invalid());
                }
                let bytes = Blobs::mem(m).get(&format!("{id}/{blob}")).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                Ok((Body::from(bytes.as_ref().clone()), bytes.len() as u64))
            }
        }
    }

    /// The bytes of file `blob` of document `id`, when it is at most `max` bytes (`InvalidData`
    /// when larger).
    pub async fn read(&self, id: &str, blob: &str, max: u64) -> io::Result<Vec<u8>> {
        let too_large = || io::Error::new(io::ErrorKind::InvalidData, "the file is too large");
        match self {
            Blobs::Disk(root) => {
                let path = Blobs::file(root, id, blob)?;
                if tokio::fs::metadata(&path).await?.len() > max {
                    return Err(too_large());
                }
                tokio::fs::read(path).await
            }
            Blobs::Memory(m) => {
                if !crypto::valid_document_id(id) || !valid_blob(blob) {
                    return Err(invalid());
                }
                let bytes = Blobs::mem(m).get(&format!("{id}/{blob}")).cloned().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                if bytes.len() as u64 > max {
                    return Err(too_large());
                }
                Ok(bytes.as_ref().clone())
            }
        }
    }

    /// Removes every file of document `id`.
    pub async fn remove_document(&self, id: &str) -> io::Result<()> {
        match self {
            Blobs::Disk(root) => match tokio::fs::remove_dir_all(Blobs::folder(root, id)?).await {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            Blobs::Memory(m) => {
                let prefix = format!("{id}/");
                Blobs::mem(m).retain(|k, _| !k.starts_with(&prefix));
                Ok(())
            }
        }
    }

    /// Removes the folders of documents not in `known` (deleted with their owner's account, or
    /// left by a failed upload) once they are a day old, and temporary files a day old. Returns how
    /// many folders went.
    pub async fn sweep(&self, known: &HashSet<String>) -> usize {
        let Blobs::Disk(root) = self else {
            return 0;
        };
        let Ok(mut entries) = tokio::fs::read_dir(root).await else {
            return 0;
        };
        let old =
            |m: &std::fs::Metadata| m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age > ORPHAN_AGE);
        let mut gone = 0;
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(meta) = entry.metadata().await else {
                continue;
            };
            if !meta.is_dir() || !crypto::valid_document_id(&name) {
                continue;
            }
            if !known.contains(&name) {
                if old(&meta) && tokio::fs::remove_dir_all(entry.path()).await.is_ok() {
                    gone += 1;
                }
                continue;
            }
            let Ok(mut files) = tokio::fs::read_dir(entry.path()).await else {
                continue;
            };
            while let Ok(Some(f)) = files.next_entry().await {
                if f.file_name().to_string_lossy().starts_with(TMP_PREFIX)
                    && let Ok(m) = f.metadata().await
                    && old(&m)
                {
                    let _ = tokio::fs::remove_file(f.path()).await;
                }
            }
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_stay_in_the_folder() {
        assert!(valid_blob("3-0123456789abcdef"));
        for bad in ["", "..", "a/b", ".tmp-x", "a\\b", "a.b", &"a".repeat(65)] {
            assert!(!valid_blob(bad), "{bad:?}");
        }
        let root = Path::new("/srv/docs");
        assert!(Blobs::file(root, "../../../../etc/passwd", "1-aa").is_err());
        assert!(Blobs::file(root, "AAAAAAAAAAAAAAAAAAAAAA", "../x").is_err());
        assert_eq!(Blobs::file(root, "AAAAAAAAAAAAAAAAAAAAAA", "1-aa").unwrap(), root.join("AAAAAAAAAAAAAAAAAAAAAA").join("1-aa"));
        assert!(valid_blob(&Blobs::new_name(7).unwrap()));
    }

    #[test]
    fn versions_are_written_whole_and_read_back() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!("turaoffice-blobs-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for blobs in [Blobs::memory(), Blobs::disk(&dir).await.unwrap()] {
                let id = crypto::new_document_id().unwrap();
                let mut up = blobs.begin(&id).await.unwrap();
                up.write(b"hello ").await.unwrap();
                up.write(b"world").await.unwrap();
                assert_eq!(up.size(), 11);
                assert_eq!(crypto::hex(&up.sha256()), "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9");
                blobs.keep(up, "1-ab").await.unwrap();
                let (body, len) = blobs.open(&id, "1-ab").await.unwrap();
                assert_eq!(len, 11);
                let bytes = axum::body::to_bytes(body, 1024).await.unwrap();
                assert_eq!(&bytes[..], b"hello world");
                // A discarded upload leaves nothing behind.
                let mut up = blobs.begin(&id).await.unwrap();
                up.write(b"x").await.unwrap();
                blobs.discard(up).await;
                if let Blobs::Disk(root) = &blobs {
                    let names: Vec<String> =
                        std::fs::read_dir(root.join(&id)).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
                    assert_eq!(names, vec!["1-ab".to_string()]);
                }
                blobs.remove_document(&id).await.unwrap();
                assert!(blobs.open(&id, "1-ab").await.is_err());
                assert!(blobs.begin("../escape").await.is_err());
            }
            let _ = std::fs::remove_dir_all(&dir);
        });
    }
}
