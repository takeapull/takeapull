//! The program itself, without a window.
use std::{fs, process::Command};
use takeapull_store::Store;

#[test]
fn a_second_app_with_the_same_folder_says_so_and_ends() {
    let folder = std::env::temp_dir().join(format!("takeapull-gui-second-{}", std::process::id()));
    let store = Store::open(&folder).unwrap();
    let first = store.claim().unwrap();
    assert!(first.is_some());
    let picture = folder.join("picture.png");
    // a picture and not a window: whatever goes wrong here, nothing opens
    let second = Command::new(env!("CARGO_BIN_EXE_takeapull-gui"))
        .args(["--simulator", "--data"])
        .arg(&folder)
        .arg("--shot")
        .arg(&picture)
        .output()
        .unwrap();
    let says = String::from_utf8_lossy(&second.stderr).into_owned();
    let made = picture.exists();
    drop(first);
    fs::remove_dir_all(&folder).unwrap();
    assert!(!second.status.success() && !made);
    assert!(says.contains("Take a Pull is already open."), "{says}");
}
