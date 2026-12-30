//! One app at a time in a data directory.

use std::fs::{File, TryLockError};
use std::io;

use crate::Store;

/// Held locked by the app that uses the data directory. The file stays when
/// the app ends; the lock goes with the process, also after a crash.
pub const APP_LOCK_FILE: &str = "app.lock";

/// The data directory is this app's own for as long as this exists.
#[derive(Debug)]
pub struct Claim {
    /// `None` on a file system without locks, which guards nothing.
    _lock: Option<File>,
}

impl Store {
    /// Claims the data directory for this app. `None` when another one has
    /// it. Two at once would write over each other's settings and plans, and
    /// ask one trainer for two rides.
    pub fn claim(&self) -> io::Result<Option<Claim>> {
        let lock = File::create(self.root().join(APP_LOCK_FILE))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Claim { _lock: Some(lock) })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(_)) => Ok(Some(Claim { _lock: None })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_has_one_app_at_a_time() {
        let dir = std::env::temp_dir().join(format!("takeapull-claim-{}", std::process::id()));
        let store = Store::open(dir.join("one")).unwrap();
        let first = store.claim().unwrap();
        assert!(first.is_some());
        assert!(store.claim().unwrap().is_none());
        // another directory is another matter
        let other = Store::open(dir.join("other")).unwrap();
        assert!(other.claim().unwrap().is_some());
        drop(first);
        assert!(store.claim().unwrap().is_some());
        // the file that stays behind is no session and no ride
        assert!(store.session_dirs().unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
