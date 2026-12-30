//! Folders for tests. They go with the test, also when it fails.
use std::{
    fs,
    ops::Deref,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicUsize, Ordering},
};
use takeapull_store::Store;

/// A folder that nobody else has. What writes into it has to go before it does, or it would be made anew.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("takeapull-gui-{name}-{}-{count}", process::id());
        let dir = std::env::temp_dir().join(name);
        // an older run with this number may have been cut off
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A store in a folder of its own, lent to a test.
pub struct Lent {
    store: Store,
    _folder: Folder,
}

pub fn store(name: &str) -> Lent {
    let folder = Folder::new(name);
    Lent {
        store: Store::open(&*folder).unwrap(),
        _folder: folder,
    }
}

impl Deref for Lent {
    type Target = Store;

    fn deref(&self) -> &Store {
        &self.store
    }
}

#[test]
fn a_folder_goes_with_its_test_also_when_that_fails() {
    let (own, other) = (store("scratch"), store("scratch"));
    assert!(own.root().is_dir() && own.root() != other.root());
    let root = other.root().to_path_buf();
    let fails = std::thread::spawn(move || {
        fs::write(other.root().join("a"), "").unwrap();
        // no message of it among those of the tests
        std::panic::resume_unwind(Box::new(()));
    });
    assert!(fails.join().is_err() && !root.exists());
}
