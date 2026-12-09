//! The at-rest key (ADR-024): the raw SQLCipher key of the monitor database, and the
//! providers that hand it out.

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Error;

/// Length of the at-rest key in bytes.
pub const KEY_LEN: usize = 32;

/// The at-rest key. Wiped from memory when dropped; never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct DbKey([u8; KEY_LEN]);

impl DbKey {
    /// A key from its raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }

    /// A fresh random key.
    ///
    /// # Errors
    /// [`Error::Random`] when the operating system has no randomness to give.
    pub fn generate() -> Result<Self, Error> {
        let mut k = [0u8; KEY_LEN];
        getrandom::fill(&mut k).map_err(Error::Random)?;
        Ok(Self(k))
    }

    pub(crate) const fn bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
}

impl core::fmt::Debug for DbKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DbKey(..)")
    }
}

/// Where the at-rest key comes from (ADR-024).
pub trait KeyProvider {
    /// The key, created on first use where the provider can.
    ///
    /// # Errors
    /// Provider specific; see the implementation.
    fn key(&self) -> Result<DbKey, Error>;
}

/// The default provider for monitor mode: a random key in a file only its owner can read.
/// It does not protect against someone holding the storage medium (ADR-024).
#[derive(Debug, Clone)]
pub struct KeyfileProvider {
    path: PathBuf,
}

impl KeyfileProvider {
    /// A provider for the key file at `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The key file's path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn create(&self) -> Result<DbKey, Error> {
        let key = DbKey::generate()?;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut f = opts.open(&self.path).map_err(Error::KeyFile)?;
        f.write_all(key.bytes()).map_err(Error::KeyFile)?;
        f.sync_all().map_err(Error::KeyFile)?;
        Ok(key)
    }

    fn load(&self, mut f: File) -> Result<DbKey, Error> {
        let meta = f.metadata().map_err(Error::KeyFile)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(Error::KeyFileInsecure(self.path.clone()));
            }
        }
        if meta.len() != KEY_LEN as u64 {
            return Err(Error::KeyFileLength(self.path.clone()));
        }
        let mut k = [0u8; KEY_LEN];
        f.read_exact(&mut k).map_err(Error::KeyFile)?;
        let key = DbKey(k);
        k.zeroize();
        Ok(key)
    }
}

impl KeyProvider for KeyfileProvider {
    /// Reads the key file, or creates it with a fresh key (mode `0600`) when there is none.
    ///
    /// # Errors
    /// [`Error::KeyFileInsecure`] when group or others can access the file,
    /// [`Error::KeyFileLength`] when it does not hold exactly one key, [`Error::KeyFile`] on I/O.
    fn key(&self) -> Result<DbKey, Error> {
        match File::open(&self.path) {
            Ok(f) => self.load(f),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.create(),
            Err(e) => Err(Error::KeyFile(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn keyfile_is_created_once_and_reloaded() -> Result<(), Error> {
        let dir = tempfile::tempdir().map_err(Error::KeyFile)?;
        let p = KeyfileProvider::new(dir.path().join("key"));
        let a = p.key()?;
        let b = p.key()?;
        assert_eq!(a.bytes(), b.bytes());
        assert_eq!(format!("{a:?}"), "DbKey(..)");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(p.path())
                .map_err(Error::KeyFile)?
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn insecure_or_short_keyfile_is_refused() -> Result<(), Error> {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().map_err(Error::KeyFile)?;
        let path = dir.path().join("key");
        fs::write(&path, [0u8; KEY_LEN]).map_err(Error::KeyFile)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).map_err(Error::KeyFile)?;
        assert!(matches!(
            KeyfileProvider::new(&path).key(),
            Err(Error::KeyFileInsecure(_))
        ));
        fs::write(&path, [0u8; 5]).map_err(Error::KeyFile)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(Error::KeyFile)?;
        assert!(matches!(
            KeyfileProvider::new(&path).key(),
            Err(Error::KeyFileLength(_))
        ));
        Ok(())
    }
}
