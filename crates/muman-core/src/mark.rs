//! Marks that only this user on this machine makes, by a key kept in a
//! folder of the user's own.
//!
//! A home holds its song list and what muman records of it alike, so a
//! home handed over brings records as well as songs, and nothing in it
//! can tell one this user made from one written to look so: a plain
//! digest is anyone's to compute. A record that lets something happen
//! unasked, as the song list's commands trusted, is therefore kept as its
//! mark: the record digested under a key of 32 random bytes, kept outside
//! every home in [`crate::dirs::Dirs::own`]. A mark another key made, or
//! none, is no record.
//!
//! A mark says who made a record, not that it is the latest: a home given
//! back by someone who had it carries this user's marks still, so a mark
//! is made of the very content relied on.
//!
//! The key is made the first time a mark is, the file its owner's alone,
//! and never made again over one that is there, which would undo every
//! mark. One that cannot be made or read is an error for the caller to
//! go on without: what it marks is then asked about, or measured, again.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest as _, Sha256};

use crate::atomic::{self, Lock};

/// The key's file in its folder.
const FILE: &str = "user.key";

/// This user's key on this machine.
#[derive(Clone)]
pub struct Key([u8; 32]);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

impl Key {
    /// The key kept in `folder`; none where none was made yet.
    pub fn kept(folder: &Path) -> Result<Option<Self>> {
        let file = folder.join(FILE);
        match std::fs::symlink_metadata(&file) {
            Ok(m) if m.is_file() => {}
            Ok(_) => bail!("{} is no file", file.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
        }
        let bytes = crate::given::read(&file, 1024)?;
        let key = bytes.try_into().map_err(|_| {
            anyhow!(
                "{} is no key muman made; delete it, and muman makes another",
                file.display()
            )
        })?;
        Ok(Some(Self(key)))
    }

    /// The key kept in `folder`, made where there is none.
    pub fn made(folder: &Path) -> Result<Self> {
        if let Some(key) = Self::kept(folder)? {
            return Ok(key);
        }
        atomic::private_dir(folder)?;
        let _lock = Lock::folder(folder)?;
        if let Some(key) = Self::kept(folder)? {
            return Ok(key);
        }
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow!("asking the system for a key: {e}"))?;
        atomic::write_private(folder, &atomic::Name::new(FILE)?, &key)?;
        Ok(Self(key))
    }

    /// The mark of `text`, a record of the kind `what`, which only this
    /// key makes. Digested twice, as HMAC is, so no mark says anything of
    /// a longer text's.
    #[must_use]
    pub fn mark(&self, what: &str, text: &str) -> String {
        let keyed = |bytes: &[u8]| Sha256::new().chain_update(self.0).chain_update(bytes);
        let inner = keyed(what.as_bytes())
            .chain_update([0])
            .chain_update(text)
            .finalize();
        crate::hash::hex(&keyed(&inner).finalize()[..16])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_made_once_its_owner_s_alone_and_another_s_marks_are_none_of_its() {
        let dir = tempfile::tempdir().unwrap();
        let (own, other) = (dir.path().join("own"), dir.path().join("other"));
        assert!(Key::kept(&own).unwrap().is_none());
        assert!(!own.exists(), "asked for, not made");
        let mark = Key::made(&own).unwrap().mark("trust", "a");
        for key in [Key::made(&own).unwrap(), Key::kept(&own).unwrap().unwrap()] {
            assert_eq!(key.mark("trust", "a"), mark);
            assert_ne!(key.mark("trust", "b"), mark);
            assert_ne!(key.mark("trus", "ta"), mark);
        }
        assert_ne!(Key::made(&other).unwrap().mark("trust", "a"), mark);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&own), mode(&own.join(FILE))), (0o700, 0o600));
        }
    }

    #[test]
    fn a_file_that_is_no_key_is_refused_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "short").unwrap();
        let e = Key::made(dir.path()).unwrap_err();
        assert!(format!("{e:#}").contains("delete it"), "{e:#}");
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), b"short");
    }
}
