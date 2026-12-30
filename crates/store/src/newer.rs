//! What the desktop app remembers of its look for a newer version of itself.
//!
//! One small JSON file, `newer.json`, beside the settings. It is written by a
//! thread of its own and not with the settings, so that neither can undo what
//! the other has just written.

use std::fs;
use std::io;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::Store;
use crate::rewrite::{rewrite, unread};
use crate::write_atomic;

/// The file of the last look in the data directory.
pub const NEWER_FILE: &str = "newer.json";

/// When the app looked last, and what it knows since then.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Newer {
    /// When the last look began, whatever came of it.
    pub looked_at: Option<DateTime<Utc>>,
    /// The newest version that a look has found.
    pub version: Option<String>,
    /// The version that the rider has answered to, by reading of it or by
    /// skipping it. The app tells of it until then.
    pub told: Option<String>,
}

impl Store {
    pub fn newer_path(&self) -> PathBuf {
        self.root().join(NEWER_FILE)
    }

    /// What is known since the last look, or nothing before the first one.
    pub fn newer(&self) -> io::Result<Newer> {
        let path = self.newer_path();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| unread(&path, &e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Newer::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes it in one step. Unlike the settings, a file that cannot be read
    /// is replaced: nothing of the rider's is in it, and without a file that
    /// can be written the app would never look again.
    pub fn save_newer(&self, newer: &Newer) -> io::Result<()> {
        let path = self.newer_path();
        match rewrite(&path, newer, 1) {
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                let json = serde_json::to_vec_pretty(newer).map_err(io::Error::other)?;
                write_atomic(&path, &json)
            }
            done => done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_look_is_kept_and_a_broken_file_does_not_end_all_looks() {
        let dir = std::env::temp_dir().join(format!("takeapull-newer-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = Store::open(&dir).unwrap();
        assert_eq!(store.newer().unwrap(), Newer::default());
        let own = Newer {
            looked_at: DateTime::from_timestamp(1_798_000_000, 0),
            version: Some("0.2.0".into()),
            told: None,
        };
        store.save_newer(&own).unwrap();
        assert_eq!(store.newer().unwrap(), own);
        // what a later version has put there stays
        let more = r#"{ "looked_at": null, "of_later": 3 }"#;
        fs::write(store.newer_path(), more).unwrap();
        store.save_newer(&own).unwrap();
        let text = fs::read_to_string(store.newer_path()).unwrap();
        assert!(store.newer().unwrap() == own && text.contains("of_later"));
        fs::write(store.newer_path(), "{ half").unwrap();
        assert!(store.newer().is_err());
        store.save_newer(&own).unwrap();
        assert_eq!(store.newer().unwrap(), own);
        fs::remove_dir_all(&dir).unwrap();
    }
}
