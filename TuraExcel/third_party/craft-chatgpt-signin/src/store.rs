//! The sign-in kept on this computer: one JSON file only its owner may read (`0600` on Unix; on
//! Windows the file sits in the person's own profile folder, whose permissions only they and the
//! system have), written atomically. It holds this computer's host id, the registrations (issued
//! client id, validated identity) and the active one's tokens. Nothing here is ever logged; the
//! `Debug` output leaves the tokens out.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::Error;

/// The file's name inside the app's folder.
pub const FILE: &str = "chatgpt-signin.json";
const LOCK: &str = "chatgpt-signin.lock";
/// A lock older than this was left by a process that died.
const STALE_LOCK: Duration = Duration::from_secs(60);

/// One registration: an issued client id and the account it was validated for, with its tokens
/// while signed in.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Record {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub issuer: String,
    #[serde(default)]
    pub subject: String,
    pub client_id: String,
    /// Kept for `id_token_hint`; cleared on sign-out.
    #[serde(default)]
    pub id_token: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub token_type: String,
    /// When the access token expires, in Unix seconds.
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub scopes: Vec<String>,
    /// When the last token answer came, in Unix seconds.
    #[serde(default)]
    pub saved_at: u64,
}

impl std::fmt::Debug for Record {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Record")
            .field("client_id", &self.client_id)
            .field("signed_in", &self.signed_in())
            .field("expires_at", &self.expires_at)
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}

impl Record {
    /// Tokens are present.
    pub fn signed_in(&self) -> bool {
        self.access_token.as_deref().is_some_and(|t| !t.is_empty())
    }

    /// The grant includes ChatGPT plan usage.
    pub fn plan_usage(&self) -> bool {
        self.scopes.iter().any(|s| s == crate::PLAN_SCOPE)
    }

    /// Forgets the tokens, keeping the registration (client id, identity) for a later sign-in.
    pub fn clear_tokens(&mut self) {
        self.id_token = None;
        self.access_token = None;
        self.refresh_token = None;
        self.expires_at = 0;
    }
}

/// The whole file.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Data {
    /// This computer's stable `ext_agent_host_id` (`urn:uuid:…`), made before the first sign-in.
    #[serde(default)]
    pub ext_agent_host_id: String,
    /// The client id of the registration in use.
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub accounts: Vec<Record>,
}

impl Data {
    /// The registration in use.
    pub fn active(&self) -> Option<&Record> {
        let id = self.active.as_deref()?;
        self.accounts.iter().find(|r| r.client_id == id)
    }

    /// The registration in use, to change.
    pub fn active_mut(&mut self) -> Option<&mut Record> {
        let id = self.active.clone()?;
        self.accounts.iter_mut().find(|r| r.client_id == id)
    }

    /// Puts `record` in place of the registration with its client id (or adds it) and makes it the
    /// one in use. Other registrations are left as they are.
    pub fn upsert_active(&mut self, record: Record) {
        self.active = Some(record.client_id.clone());
        match self.accounts.iter_mut().find(|r| r.client_id == record.client_id) {
            Some(r) => *r = record,
            None => self.accounts.push(record),
        }
    }
}

/// The file in an app's folder.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

fn io(e: std::io::Error) -> Error {
    Error::Storage(e.kind().to_string())
}

impl Store {
    /// The store in `dir` (made when first written).
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    /// The file's path.
    pub fn path(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    /// What is saved; empty when nothing is.
    pub fn load(&self) -> Result<Data, Error> {
        match fs::read_to_string(self.path()) {
            Ok(s) => serde_json::from_str(&s).map_err(|_| Error::Storage("the saved ChatGPT sign-in is damaged".into())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Data::default()),
            Err(e) => Err(io(e)),
        }
    }

    /// Saves `data`: to a new owner-only file beside the old one, then renamed over it.
    pub fn save(&self, data: &Data) -> Result<(), Error> {
        make_private_dir(&self.dir)?;
        let json = serde_json::to_vec_pretty(data).map_err(|_| Error::Storage("can't write the sign-in".into()))?;
        let tmp = self.dir.join(format!("{FILE}.{}.tmp", crate::pkce::random_token(6)?));
        let written = write_private(&tmp, &json).and_then(|()| fs::rename(&tmp, self.path()).map_err(io));
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }

    /// This computer's host id, made and saved the first time.
    pub fn host_id(&self) -> Result<String, Error> {
        let mut data = self.load()?;
        if data.ext_agent_host_id.is_empty() {
            data.ext_agent_host_id = format!("urn:uuid:{}", crate::pkce::uuid_v4()?);
            self.save(&data)?;
        }
        Ok(data.ext_agent_host_id)
    }

    /// Takes the cross-process lock that serialises refreshes and sign-ins (waits up to `wait`).
    pub fn lock(&self, wait: Duration) -> Result<Lock, Error> {
        make_private_dir(&self.dir)?;
        let path = self.dir.join(LOCK);
        let end = Instant::now() + wait;
        loop {
            match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Lock { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| SystemTime::now().duration_since(t).is_ok_and(|age| age > STALE_LOCK));
                    if stale {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    if Instant::now() >= end {
                        return Err(Error::Storage("another window is updating the ChatGPT sign-in".into()));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(io(e)),
            }
        }
    }
}

/// Held while the file is read, refreshed and written; removed when dropped.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
fn make_private_dir(dir: &Path) -> Result<(), Error> {
    use std::os::unix::fs::DirBuilderExt;
    if dir.is_dir() {
        return Ok(());
    }
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(io)
}

#[cfg(not(unix))]
fn make_private_dir(dir: &Path) -> Result<(), Error> {
    fs::create_dir_all(dir).map_err(io)
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(io)?;
    // The process's umask can only take bits away; set them exactly anyway.
    f.set_permissions(fs::Permissions::from_mode(0o600)).map_err(io)?;
    f.write_all(bytes).map_err(io)?;
    f.sync_all().map_err(io)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(io)?;
    f.write_all(bytes).map_err(io)?;
    f.sync_all().map_err(io)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh folder under the system's temporary folder.
    pub fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("craft-chatgpt-signin-{name}-{}", crate::pkce::random_token(6).unwrap()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    fn record(id: &str) -> Record {
        Record {
            client_id: id.into(),
            subject: "s".into(),
            access_token: Some("at-secret".into()),
            refresh_token: Some("rt".into()),
            scopes: vec![crate::PLAN_SCOPE.into()],
            ..Record::default()
        }
    }

    #[test]
    fn saving_round_trips_and_keeps_the_host_id() {
        let dir = temp_dir("roundtrip");
        let s = Store::new(&dir);
        assert_eq!(s.load().unwrap(), Data::default());
        let host = s.host_id().unwrap();
        assert!(host.starts_with("urn:uuid:"));
        assert_eq!(s.host_id().unwrap(), host);
        let mut d = s.load().unwrap();
        d.upsert_active(record("oaiapp_1"));
        s.save(&d).unwrap();
        let back = s.load().unwrap();
        assert_eq!(back.ext_agent_host_id, host);
        assert_eq!(back.active().map(|r| r.client_id.as_str()), Some("oaiapp_1"));
        // No temporary file is left behind.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_and_folder_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perms");
        let s = Store::new(&dir);
        s.save(&Data::default()).unwrap();
        assert_eq!(fs::metadata(s.path()).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o077, 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn signing_out_keeps_the_registration_and_debug_hides_tokens() {
        let mut r = record("oaiapp_1");
        assert!(!format!("{r:?}").contains("at-secret"));
        r.clear_tokens();
        assert!(!r.signed_in());
        assert_eq!(r.client_id, "oaiapp_1");
    }

    #[test]
    fn upserting_replaces_only_its_own_registration() {
        let mut d = Data::default();
        d.upsert_active(record("a"));
        d.upsert_active(record("b"));
        let mut a2 = record("a");
        a2.email = "new@x.example".into();
        d.upsert_active(a2);
        assert_eq!(d.accounts.len(), 2);
        assert_eq!(d.active().map(|r| r.email.as_str()), Some("new@x.example"));
        assert!(d.accounts.iter().any(|r| r.client_id == "b"));
    }

    #[test]
    fn the_lock_is_exclusive_until_dropped() {
        let dir = temp_dir("lock");
        let s = Store::new(&dir);
        let l = s.lock(Duration::from_millis(10)).unwrap();
        assert!(s.lock(Duration::from_millis(60)).is_err());
        drop(l);
        assert!(s.lock(Duration::from_millis(10)).is_ok());
        let _ = fs::remove_dir_all(dir);
    }
}
