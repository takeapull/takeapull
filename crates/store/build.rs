//! Builds the open library into the app: every `.zwo` file of
//! `workouts/library`, by key, in order of key.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let dir = manifest.join("../../workouts/library");
    println!("cargo::rerun-if-changed={}", dir.display());

    let mut files: Vec<(String, PathBuf)> = match fs::read_dir(&dir) {
        Ok(entries) => entries
            .map(|e| e.expect("read workouts/library").path())
            .filter(|p| p.extension().is_some_and(|e| e == "zwo"))
            .map(|p| {
                let key = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .expect("library file names are UTF-8")
                    .to_owned();
                let path = p.canonicalize().expect("library file exists");
                (key, path)
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();

    let mut code = format!(
        "/// The open library: key and `.zwo` text, in order of key.\n\
         const LIBRARY: [(&str, &str); {}] = [\n",
        files.len()
    );
    for (key, path) in &files {
        let path = path.to_str().expect("library paths are UTF-8");
        let _ = writeln!(code, "    ({key:?}, include_str!({path:?})),");
    }
    code.push_str("];\n");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo"));
    fs::write(out.join("library_files.rs"), code).expect("write library_files.rs");
}
