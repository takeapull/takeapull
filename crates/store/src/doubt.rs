//! `doubt.json`: the trainers that have not confirmed that they let go, and
//! those that have a load now.
//!
//! Such a trainer may still brake, and whatever program is opened next has to
//! know: the app, or a command that puts a load on a trainer. The file is there only
//! as long as there is a doubt or a load. It is local only: it is never donated,
//! and no session holds any of it. It has the time of a doubt, and of the trainer
//! the Bluetooth id, which the settings have too.
//!
//! A load is written down when it begins, because a program that is killed says
//! nothing any more. As long as the program lives it is nobody else's business:
//! another one that asked that trainer to let go would take the load out of a
//! ride. So whoever has a load locks [`HELD_LOCK_FILE`], and the lock goes with
//! the process, also after a crash. There is one lock for all of them: while one
//! program has a load, nobody hears of that of another one that was killed.

use std::collections::HashSet;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use takeapull_core::device::{Doubt, Doubts};

use crate::rewrite::unread;
use crate::{Store, sync_dir, write_atomic};

/// The file of the doubts in the data directory.
pub const DOUBT_FILE: &str = "doubt.json";

/// Held locked by every program that has a load on a trainer. The file stays.
pub const HELD_LOCK_FILE: &str = "doubt.lock";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    trainers: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    /// Of the simulator. Nobody with a real trainer hears of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    simulated: bool,
    since: DateTime<Utc>,
    ridden: DateTime<Utc>,
    /// It is no doubt but a load.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    held: bool,
}

/// The doubts about the trainers of one kind, real or simulated. Those of the
/// other kind can be in the same file, and are left alone.
#[derive(Debug)]
pub struct DoubtFile {
    store: Store,
    simulated: bool,
    /// The trainers with a load of this program.
    held: HashSet<String>,
    /// There as long as there is one of them. `None` as well on a file system
    /// without locks: to any other program the load then looks as if it was left.
    lock: Option<File>,
}

impl Store {
    pub fn doubt_path(&self) -> PathBuf {
        self.root().join(DOUBT_FILE)
    }

    pub fn doubts(&self, simulated: bool) -> DoubtFile {
        DoubtFile {
            store: self.clone(),
            simulated,
            held: HashSet::new(),
            lock: None,
        }
    }
}

impl DoubtFile {
    fn load(&self) -> io::Result<Known> {
        let path = self.store.doubt_path();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| unread(&path, &e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Known::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes the file in one step, with this in place of what it says of a
    /// trainer. One that cannot be read is replaced: its doubts are lost anyway,
    /// and the next one must not be.
    fn put(&self, trainer: &str, own: Option<Entry>) -> io::Result<()> {
        let path = self.store.doubt_path();
        let mut known = match self.load() {
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Known::default(),
            known => known?,
        };
        let is_other = |own: &Entry| own.id != trainer || own.simulated != self.simulated;
        known.trainers.retain(is_other);
        known.trainers.extend(own);
        if known.trainers.is_empty() {
            return match fs::remove_file(&path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => {
                    sync_dir(self.store.root());
                    Ok(())
                }
            };
        }
        // Somebody may have tested a trainer before anything else.
        fs::create_dir_all(self.store.root())?;
        let mut json = serde_json::to_vec_pretty(&known).map_err(io::Error::other)?;
        json.push(b'\n');
        write_atomic(&path, &json)
    }

    /// Before the load is in the file, so that nobody takes it for one that was
    /// left.
    fn hold(&mut self, trainer: &str) {
        self.held.insert(trainer.into());
        if self.lock.is_none() {
            let root = self.store.root();
            let file =
                fs::create_dir_all(root).and_then(|()| File::create(root.join(HELD_LOCK_FILE)));
            // Whoever reads has it for a moment.
            self.lock = file.ok().filter(|own| own.lock_shared().is_ok());
        }
    }

    /// Once the file says so.
    fn let_go(&mut self, trainer: &str) {
        self.held.remove(trainer);
        if self.held.is_empty() {
            self.lock = None;
        }
    }
}

impl Doubts for DoubtFile {
    fn read(&mut self) -> io::Result<Vec<Doubt>> {
        let mut known = self.load()?;
        let lock;
        if known.trainers.iter().any(|own| own.held) {
            lock = File::open(self.store.root().join(HELD_LOCK_FILE));
            match lock.as_ref().map(File::try_lock) {
                Ok(Err(TryLockError::WouldBlock)) => known.trainers.retain(|own| !own.held),
                // It may have let go just now. Nobody else gets a load meanwhile.
                _ => known = self.load()?,
            }
        }
        let own = known.trainers.into_iter();
        let own = own.filter(|own| own.simulated == self.simulated);
        let doubt = |own: Entry| Doubt {
            trainer: own.id,
            since: own.since.into(),
            ridden: own.ridden.into(),
            is_held: own.held,
        };
        Ok(own.map(doubt).collect())
    }

    fn keep(&mut self, doubt: &Doubt) -> io::Result<()> {
        let time = |own: SystemTime| DateTime::<Utc>::from(own);
        let entry = Entry {
            id: doubt.trainer.clone(),
            simulated: self.simulated,
            since: time(doubt.since),
            ridden: time(doubt.ridden),
            held: doubt.is_held,
        };
        if doubt.is_held {
            self.hold(&doubt.trainer);
        }
        self.put(&doubt.trainer, Some(entry))?;
        if !doubt.is_held {
            self.let_go(&doubt.trainer);
        }
        Ok(())
    }

    fn end(&mut self, trainer: &str) -> io::Result<()> {
        self.put(trainer, None)?;
        self.let_go(trainer);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn doubt(trainer: &str, ago_s: u64) -> Doubt {
        // Beyond microseconds not every system counts.
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000);
        Doubt {
            trainer: trainer.into(),
            since: now - Duration::from_secs(ago_s),
            ridden: now,
            is_held: false,
        }
    }

    fn store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("takeapull-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // Nobody has made it yet.
        Store::at(dir)
    }

    #[test]
    fn a_doubt_is_there_until_its_trainer_has_let_go() {
        let store = store("doubt");
        let mut file = store.doubts(false);
        assert!(file.read().unwrap().is_empty());
        file.end("one").unwrap();
        assert!(!store.root().exists());

        file.keep(&doubt("one", 60)).unwrap();
        file.keep(&doubt("two", 5)).unwrap();
        // The same one again, with another time.
        file.keep(&doubt("one", 30)).unwrap();
        // Whoever opens it next, and by whatever way.
        let mut next = Store::at(store.root()).doubts(false);
        assert_eq!(next.read().unwrap(), [doubt("two", 5), doubt("one", 30)]);
        next.end("two").unwrap();
        assert_eq!(file.read().unwrap(), [doubt("one", 30)]);
        file.end("one").unwrap();
        assert!(!store.doubt_path().exists());
        fs::remove_dir_all(store.root()).unwrap();
    }

    /// A program that lives has it under control, and one that was killed cannot
    /// say anything of it.
    #[test]
    fn a_load_is_heard_of_once_its_program_is_gone() {
        let store = store("held");
        let load = |trainer: &str| Doubt {
            is_held: true,
            ..doubt(trainer, 0)
        };
        let next = || store.doubts(false).read().unwrap();
        let mut rides = store.doubts(false);
        rides.keep(&load("one")).unwrap();
        rides.keep(&doubt("two", 5)).unwrap();
        assert!(store.doubt_path().exists());
        assert_eq!(next(), [doubt("two", 5)], "it rides on");
        // Another program beside it, with a load of its own.
        let mut checks = store.doubts(false);
        assert_eq!(checks.read().unwrap(), [doubt("two", 5)]);
        checks.keep(&load("three")).unwrap();
        checks.end("three").unwrap();
        assert_eq!(next(), [doubt("two", 5)]);

        // Killed: the lock goes with it.
        drop(rides);
        assert_eq!(next(), [load("one"), doubt("two", 5)]);
        let mut own = store.doubts(false);
        assert_eq!(own.read().unwrap().len(), 2);
        // It takes that for a doubt of its own, and rides.
        own.keep(&doubt("one", 0)).unwrap();
        assert_eq!(next(), [doubt("two", 5), doubt("one", 0)]);
        own.keep(&load("one")).unwrap();
        assert_eq!(next(), [doubt("two", 5)]);
        // Nobody knows any more, though the program lives.
        own.keep(&doubt("one", 0)).unwrap();
        assert_eq!(next().len(), 2);
        own.keep(&load("one")).unwrap();
        own.end("one").unwrap();
        own.end("two").unwrap();
        assert!(next().is_empty() && !store.doubt_path().exists());

        // The file has the word, and the lock is gone: a copy of the folder.
        own.keep(&load("one")).unwrap();
        drop(own);
        fs::remove_file(store.root().join(HELD_LOCK_FILE)).unwrap();
        assert_eq!(next(), [load("one")]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn nobody_hears_of_a_simulated_doubt_but_the_simulator() {
        let store = store("doubt-sim");
        let [mut real, mut simulated] = [false, true].map(|own| store.doubts(own));
        simulated.keep(&doubt("one", 5)).unwrap();
        assert!(real.read().unwrap().is_empty());
        // Not even if both are called the same.
        real.keep(&doubt("one", 60)).unwrap();
        real.end("one").unwrap();
        assert_eq!(simulated.read().unwrap(), [doubt("one", 5)]);
        fs::remove_dir_all(store.root()).unwrap();
    }

    #[test]
    fn a_broken_file_is_replaced_by_the_next_doubt() {
        let store = store("doubt-broken");
        let mut file = store.doubts(false);
        fs::create_dir_all(store.root()).unwrap();
        for broken in ["{ half", "", r#"{ "trainers": [{ "id": 3 }] }"#] {
            fs::write(store.doubt_path(), broken).unwrap();
            assert!(file.read().is_err(), "{broken:?}");
            file.keep(&doubt("one", 5)).unwrap();
            assert_eq!(file.read().unwrap(), [doubt("one", 5)]);
        }
        // It does not come back with the end of another doubt either.
        fs::write(store.doubt_path(), "{ half").unwrap();
        file.end("one").unwrap();
        assert!(!store.doubt_path().exists());
        fs::remove_dir_all(store.root()).unwrap();
    }

    /// The trainer, the time, and nothing else.
    #[test]
    fn the_file_says_no_more_than_it_has_to() {
        let store = store("doubt-words");
        store.doubts(false).keep(&doubt("one", 5)).unwrap();
        let text = fs::read_to_string(store.doubt_path()).unwrap();
        let own: serde_json::Value = serde_json::from_str(&text).unwrap();
        let expected = serde_json::json!({ "trainers": [{
            "id": "one",
            "since": "2026-12-23T04:26:35Z",
            "ridden": "2026-12-23T04:26:40Z",
        }] });
        assert_eq!(own, expected);
        fs::remove_dir_all(store.root()).unwrap();
    }
}
