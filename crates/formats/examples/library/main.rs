//! Generates the open library of Take a Pull: the `.zwo` files of
//! `workouts/library`, from the family tables of each zone's module.
//!
//! ```text
//! cargo run -p takeapull-formats --example library            # list them
//! cargo run -p takeapull-formats --example library -- --write # write them
//! ```
//!
//! The output depends on the tables only, so the same tables always give
//! the same files; `crates/formats/tests/library_workouts.rs` checks that
//! the files in the repository are what the tables give. `--write`
//! replaces the folder's `.zwo` files, removing those no table makes.

mod an;
mod en;
mod families;
mod parts;
mod rc;
mod sp;
mod sw;
mod th;
mod tp;
mod vo;
mod zwo;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use takeapull_core::workout::{LEVEL_VERSION, Scaling};
use takeapull_formats::{WorkoutFormat, parse_workout};

fn main() -> ExitCode {
    let write = std::env::args().skip(1).any(|a| a == "--write");
    let specs = families::library();
    let mut keys = BTreeSet::new();
    println!(
        "{:<24}  {:>5}  {:>4}  {:>9}  {:<22}  structure ({LEVEL_VERSION})",
        "key", "level", "load", "intensity", "title"
    );
    let mut generated = Vec::new();
    for spec in &specs {
        let file = spec.generate();
        assert_eq!(spec.seconds() % 60, 0, "{}: not whole minutes", file.key);
        assert!(keys.insert(file.key.clone()), "{}: key twice", file.key);
        let workout = parse_workout(&file.text, WorkoutFormat::Zwo)
            .unwrap_or_else(|e| panic!("{}: {e}", file.key));
        // Recovery has no level on purpose.
        let level = workout
            .level(None)
            .map_or_else(String::new, |l| format!("{:.1}", l.value));
        let planned = workout.planned(Scaling::new(100));
        let mark = if spec.bench { "  benchmark" } else { "" };
        println!(
            "{:<24}  {:>5}  {:>4.0}  {:>9.2}  {:<22}  {}{mark}",
            file.key,
            if level.is_empty() { "-" } else { &level },
            planned.load.unwrap_or(0.0),
            planned.intensity.unwrap_or(0.0),
            [spec.zone.code().unwrap_or("-"), &level, spec.shape.label()]
                .iter()
                .filter(|w| !w.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join(" "),
            spec.structure,
        );
        generated.push(file);
    }
    if write {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../workouts/library");
        if let Err(e) = write_all(&dir, &generated) {
            eprintln!("cannot write {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
        println!("wrote {} files to {}", generated.len(), dir.display());
    }
    ExitCode::SUCCESS
}

fn write_all(dir: &std::path::Path, generated: &[zwo::Generated]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let keep: BTreeSet<String> = generated.iter().map(|g| format!("{}.zwo", g.key)).collect();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        if path.extension().is_some_and(|e| e == "zwo") && !name.is_some_and(|n| keep.contains(&n))
        {
            fs::remove_file(&path)?;
        }
    }
    for file in generated {
        fs::write(dir.join(format!("{}.zwo", file.key)), &file.text)?;
    }
    Ok(())
}
