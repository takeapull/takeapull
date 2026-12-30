//! Whether a ride could be recorded now.

use std::{fs, io, path::PathBuf};

use crate::{Store, new_session_id};

/// The files of a ride of some four hours, in bytes.
const LONG_RIDE: usize = 1 << 20;

impl Store {
    /// The store at `root`, whether it can be used or not. Nothing is made
    /// there: a session that is recorded makes what it needs.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// An error if a ride could not be recorded now: the folder cannot be
    /// made or written, or the disk is full. It writes a file as large as a
    /// long ride and removes it again, which takes some milliseconds. Two at
    /// a time do not disturb each other.
    pub fn check(&self) -> io::Result<()> {
        let dir = self.sessions_dir();
        fs::create_dir_all(&dir)?;
        let file = dir.join(format!(".check-{}", new_session_id()));
        let written = fs::write(&file, vec![0; LONG_RIDE]);
        let removed = fs::remove_file(&file);
        written.and(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_cannot_be_written_is_told_and_nothing_is_left_behind() {
        let root = std::env::temp_dir().join(format!("takeapull-check-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // Nothing is made before it is asked for.
        let store = Store::at(&root);
        assert!(!root.exists());
        store.check().unwrap();
        assert_eq!(fs::read_dir(store.sessions_dir()).unwrap().count(), 0);
        // A file is where its folder should be.
        fs::remove_dir(store.sessions_dir()).unwrap();
        fs::write(store.sessions_dir(), "").unwrap();
        assert!(store.check().is_err() && Store::open(&root).is_err());
        fs::remove_file(store.sessions_dir()).unwrap();
        store.check().unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn two_that_look_at_once_do_not_disturb_each_other() {
        let root = std::env::temp_dir().join(format!("takeapull-checks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::at(&root);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| (0..50).for_each(|_| store.check().unwrap()));
            }
        });
        assert_eq!(fs::read_dir(store.sessions_dir()).unwrap().count(), 0);
        fs::remove_dir_all(&root).unwrap();
    }
}
