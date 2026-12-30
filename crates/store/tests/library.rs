//! The workout library: the open library built in, files imported into
//! the data directory, and finding a workout by name.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use takeapull_core::session::{WorkoutRecord, sets};
use takeapull_core::workout::{Category, Origin, Shape};
use takeapull_store::{
    AddError, LookupError, Shelf, Store, WORKOUTS_DIR, load_workout, open_library_workouts,
    own_workout, parse_key, recognise, structure_slug,
};

fn data_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("library-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn library_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../workouts/library")
}

/// Keys of the `.zwo` files in a folder.
fn keys_in(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "zwo"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect()
}

fn open_library_size() -> usize {
    keys_in(&library_dir()).len()
}

/// A file of the rider's own, outside the data directory.
fn own_file(name: &str, file: &str, text: &str) -> PathBuf {
    let dir = data_dir(&format!("{name}-own"));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    fs::write(&path, text).unwrap();
    path
}

const ERG: &str = "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
                   0 100\n10 100\n10 200\n20 200\n[END COURSE DATA]\n";

#[test]
fn the_open_library_is_built_in_with_shape_and_structure() {
    let open = open_library_workouts();
    let keys: BTreeSet<String> = open.iter().map(|w| w.key.clone()).collect();
    assert_eq!(keys, keys_in(&library_dir()), "every file is built in");
    assert_eq!(open.len(), keys.len());
    for w in &open {
        assert_eq!(w.shelf, Shelf::Generated, "{}", w.key);
        assert_eq!(w.workout.origin, Origin::OpenLibrary, "{}", w.key);
        let (category, shape, minutes, slug) = parse_key(&w.key).unwrap();
        assert_eq!(w.workout.category, Some(category), "{}", w.key);
        assert_eq!(w.shape, Some(shape), "{}", w.key);
        assert_eq!(w.workout.duration_s(), minutes * 60, "{}", w.key);
        let structure = w.structure.as_deref().unwrap();
        assert_eq!(structure_slug(structure), slug, "{}", w.key);
        // Recovery has no level on purpose; every other zone has one.
        let code = category.code().unwrap();
        let title = match w.level(None) {
            Some(level) => format!("{code} {:.1} {}", level.value, shape.label()),
            None => {
                assert_eq!(category, Category::Recovery, "{}", w.key);
                format!("{code} {}", shape.label())
            }
        };
        assert_eq!(w.title(None), title, "{}", w.key);
        // Recognised as itself from a copy of its file.
        let file =
            takeapull_formats::read_workout(&library_dir().join(format!("{}.zwo", w.key))).unwrap();
        assert_eq!(file.origin, Origin::ImportedZwo);
        assert_eq!(recognise(file), w.workout, "{}", w.key);
    }
    let switch = open
        .iter()
        .find(|w| w.key == "vo-switch-60-3x9x40-20")
        .unwrap();
    assert_eq!(switch.shape, Some(Shape::Switch));
    assert_eq!(switch.structure.as_deref(), Some("3 × 9 × 40/20"));
}

#[test]
fn an_empty_store_lists_the_open_library() {
    let store = Store::open(data_dir("empty")).unwrap();
    let library = store.library().unwrap();
    assert_eq!(library.workouts.len(), open_library_size());
    assert!(library.failed.is_empty());
}

#[test]
fn import_copies_the_file_and_keeps_its_origin() {
    let store = Store::open(data_dir("import")).unwrap();
    let source = own_file("import", "Ladder.erg", ERG);
    let added = store.import_workout(&source).unwrap();
    assert_eq!(added.key, "Ladder");
    assert_eq!(added.workout.origin, Origin::ImportedErg);
    let copy = store.workouts_dir().join("Ladder.erg");
    assert_eq!(added.shelf, Shelf::Imported(copy.clone()));
    assert_eq!(fs::read_to_string(&copy).unwrap(), ERG);

    let library = store.library().unwrap();
    assert_eq!(library.workouts.len(), open_library_size() + 1);
    let found = library.find("ladder").unwrap();
    assert_eq!(found.workout.origin, Origin::ImportedErg);
    assert_eq!(found.workout.id(), added.workout.id());

    // The same workout again, from any file, is refused.
    let again = own_file("import-again", "other name.erg", ERG);
    match store.import_workout(&again) {
        Err(AddError::Duplicate { key, .. }) => assert_eq!(key, "Ladder"),
        other => panic!("{other:?}"),
    }
    // So is a workout of the open library.
    match store.import_workout(&library_dir().join("tp-pull-60-2x20.zwo")) {
        Err(AddError::Duplicate { key, .. }) => assert_eq!(key, "tp-pull-60-2x20"),
        other => panic!("{other:?}"),
    }
    // A different workout under a name already taken gets its own key.
    let other = own_file("import-other", "Ladder.erg", &ERG.replace("200", "220"));
    assert_eq!(store.import_workout(&other).unwrap().key, "Ladder-2");
    let library_name = own_file(
        "import-library-name",
        "tp-pull-60-2x20.erg",
        &ERG.replace("200", "230"),
    );
    assert_eq!(
        store.import_workout(&library_name).unwrap().key,
        "tp-pull-60-2x20-2"
    );
    assert_eq!(
        store.library().unwrap().workouts.len(),
        open_library_size() + 3
    );
}

#[test]
fn a_library_that_is_read_already_takes_files_in_and_gives_them_away() {
    let store = Store::open(data_dir("into")).unwrap();
    let mut library = store.library().unwrap();
    let source = own_file("into", "Ladder.erg", ERG);
    let own = store.import_into(&mut library, &source).unwrap();
    // It stands in the library as after the next start.
    let read = || store.library().unwrap().workouts;
    assert_eq!(library.workouts, read());
    assert_eq!(library.by_id(&own.workout.id()), Some(&own));
    assert!(matches!(
        store.import_into(&mut library, &source),
        Err(AddError::Duplicate { .. })
    ));
    assert_eq!(library.workouts.len(), open_library_size() + 1);

    // The copy goes, the rider's own file does not, and the copy comes back.
    let bytes = store.remove_workout(&own).unwrap().unwrap();
    assert_eq!(library.remove(&own.key), Some(own.clone()));
    assert_eq!(library.workouts, read());
    assert!(source.is_file());
    assert_eq!(fs::read_dir(store.workouts_dir()).unwrap().count(), 0);
    store.put_back_workout(&own, &bytes).unwrap();
    library.add(own.clone());
    assert_eq!(library.workouts, read());
    assert_eq!(
        fs::read(store.workouts_dir().join("Ladder.erg")).unwrap(),
        bytes
    );
}

#[test]
fn only_files_of_the_library_are_ever_removed() {
    let store = Store::open(data_dir("theirs")).unwrap();
    let source = own_file("theirs", "Ladder.erg", ERG);
    let own = own_workout(&source).unwrap();
    assert_eq!(own.shelf, Shelf::Imported(source.clone()));
    assert_eq!(store.remove_workout(&own).unwrap(), None);
    let built_in = &open_library_workouts()[0];
    assert_eq!(store.remove_workout(built_in).unwrap(), None);
    assert!(store.put_back_workout(built_in, b"").is_err());
    assert!(source.is_file());
}

#[test]
fn a_name_from_a_file_can_be_shown_and_what_the_file_holds_beside_it_is_known() {
    let store = Store::open(data_dir("aside")).unwrap();
    let mut library = store.library().unwrap();
    let text = "<workout_file><name>Tuesday&#10;\u{202e}Hills</name><workout>\
                <SteadyState Duration=\"600\" Power=\"0.7\"/>\
                <textevent timeoffset=\"5\" message=\"Hello\"/></workout></workout_file>";
    let hills = own_file("aside", "hills.zwo", text);
    let own = store.import_into(&mut library, &hills).unwrap();
    assert_eq!(own.workout.name.as_deref(), Some("Tuesday Hills"));
    assert!(own.aside.has_text && own.aside.written_for_w.is_none());
    let erg = ERG.replace("MINUTES WATTS", "FTP = 250\nMINUTES WATTS");
    let ladder = own_file("aside-watts", "Ladder.erg", &erg);
    let own = store.import_into(&mut library, &ladder).unwrap();
    assert_eq!(own.aside.written_for_w, Some(250));
    assert_eq!(library.workouts, store.library().unwrap().workouts);
}

#[test]
fn a_bad_file_in_the_library_does_not_hide_the_others() {
    let store = Store::open(data_dir("bad-file")).unwrap();
    store
        .import_workout(&own_file("bad-file", "good.erg", ERG))
        .unwrap();
    let dir = store.root().join(WORKOUTS_DIR);
    fs::write(dir.join("broken.zwo"), "<workout_file>").unwrap();
    fs::write(dir.join("notes.txt"), "not a workout").unwrap();
    let library = store.library().unwrap();
    assert_eq!(library.workouts.len(), open_library_size() + 1);
    assert_eq!(library.failed.len(), 1);
    assert!(library.failed[0].to_string().contains("broken.zwo"));
    // A file that is not a workout cannot be imported.
    assert!(matches!(
        store.import_workout(&dir.join("notes.txt")),
        Err(AddError::Import(_))
    ));
}

#[test]
fn find_by_key_name_or_part_of_either() {
    let store = Store::open(data_dir("find")).unwrap();
    let library = store.library().unwrap();
    let key = |query: &str| library.find(query).map(|w| w.key.as_str());
    assert_eq!(key("th-delta-60-3x9"), Ok("th-delta-60-3x9"));
    assert_eq!(key("Threshold Delta 3 × 9"), Ok("th-delta-60-3x9"));
    assert_eq!(key("TH delta 60 3x9"), Ok("th-delta-60-3x9"));
    assert_eq!(key("3 × 9 × 40/20"), Ok("vo-switch-60-3x9x40-20"));
    assert_eq!(key("RECOVERY IDLE 20"), Ok("rc-idle-30-20"));
    match library.find("threshold") {
        Err(LookupError::Ambiguous { candidates, .. }) => {
            let threshold: Vec<String> = keys_in(&library_dir())
                .into_iter()
                .filter(|k| k.starts_with("th-"))
                .collect();
            assert_eq!(candidates, threshold);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        library.find("hill climb"),
        Err(LookupError::NotFound(_))
    ));
    assert!(matches!(library.find(" "), Err(LookupError::NotFound(_))));
    let id = library.find("tp-pull-75-3x15").unwrap().workout.id();
    assert_eq!(library.by_id(&id).unwrap().key, "tp-pull-75-3x15");
}

#[test]
fn an_open_library_workout_is_itself_however_it_is_loaded() {
    let known = open_library_workouts()
        .into_iter()
        .find(|w| w.key == "th-pull-60-4x6")
        .unwrap()
        .workout;

    // By the path of its file: read as any .zwo, then recognised.
    let file = library_dir().join("th-pull-60-4x6.zwo");
    let as_read = takeapull_formats::read_workout(&file).unwrap();
    assert_eq!(as_read.origin, Origin::ImportedZwo);
    assert_eq!(recognise(as_read), known);
    assert_eq!(load_workout(&file).unwrap(), known);

    // The same steps in a file of the rider's own, under another name and
    // with other words. What counts is what the trainer is asked to do; the
    // rider's wording is free text and is dropped.
    let text = fs::read_to_string(&file)
        .unwrap()
        .replace("Threshold Pull 4 × 6", "Tuesday with Anna")
        .replace("Four 6-minute efforts", "Coach said: four 6-minute efforts")
        .replace("<category>threshold</category>", "");
    let own = own_file("twin", "tuesday.zwo", &text);
    let as_read = takeapull_formats::read_workout(&own).unwrap();
    assert_eq!(as_read.name.as_deref(), Some("Tuesday with Anna"));
    assert_eq!(
        as_read
            .description
            .as_deref()
            .map(|d| d.starts_with("Coach said")),
        Some(true)
    );
    assert_eq!(as_read.category, None);
    assert_eq!(as_read.id(), known.id());
    let loaded = load_workout(&own).unwrap();
    assert_eq!(loaded, known);
    // So a session records the library's workout, by the library's name.
    let record = WorkoutRecord::new(&loaded, 250);
    assert_eq!(record.origin, Origin::OpenLibrary);
    assert_eq!(record.name.as_deref(), Some("Threshold Pull 4 × 6"));
    assert_eq!(record.workout_id, known.id());

    // Copied into the workouts folder by hand, which `import` refuses: it
    // is listed under its own key, as the open-library workout, and that
    // workout's name still finds one workout.
    let store = Store::open(data_dir("twin")).unwrap();
    assert!(matches!(
        store.import_workout(&own),
        Err(AddError::Duplicate { .. })
    ));
    fs::create_dir_all(store.workouts_dir()).unwrap();
    let copy = store.workouts_dir().join("tuesday.zwo");
    fs::copy(&own, &copy).unwrap();
    let library = store.library().unwrap();
    assert_eq!(library.workouts.len(), open_library_size() + 1);
    let listed = library.workouts.last().unwrap();
    assert_eq!(listed.key, "tuesday");
    assert_eq!(listed.shelf, Shelf::Imported(copy));
    assert_eq!(listed.workout, known);
    assert_eq!(listed.shape, Some(Shape::Pull), "the library's shape");
    assert_eq!(listed.structure.as_deref(), Some("4 × 6"));
    assert_eq!(library.find("tuesday").unwrap().workout, known);
    let by_name = library.find("Threshold Pull 4 × 6").unwrap();
    assert_eq!(by_name.key, "th-pull-60-4x6");
    assert_eq!(by_name.shelf, Shelf::Generated);
    // Two different workouts are still two answers.
    assert!(matches!(
        library.find("threshold"),
        Err(LookupError::Ambiguous { .. })
    ));
}

#[test]
fn any_other_workout_keeps_the_origin_of_its_file() {
    // One watt of difference is another workout: the rider's own.
    let file = library_dir().join("th-pull-60-4x6.zwo");
    let text = fs::read_to_string(&file)
        .unwrap()
        .replace("OnPower=\"0.95\"", "OnPower=\"0.96\"");
    assert_ne!(text, fs::read_to_string(&file).unwrap());
    let own = own_file("not-twin", "harder.zwo", &text);
    let loaded = load_workout(&own).unwrap();
    assert_eq!(loaded.origin, Origin::ImportedZwo);
    assert_eq!(loaded.name.as_deref(), Some("Threshold Pull 4 × 6"));
    // The name is the file's, so a session does not record it.
    assert_eq!(WorkoutRecord::new(&loaded, 250).name, None);
    assert_eq!(
        loaded,
        takeapull_formats::read_workout(&own).unwrap(),
        "unchanged"
    );

    let erg = own_file("not-twin-erg", "ladder.erg", ERG);
    assert_eq!(load_workout(&erg).unwrap().origin, Origin::ImportedErg);
}

/// A set as a ride is judged by is a set as the names count it.
#[test]
fn a_workout_has_as_many_sets_as_its_name_says() {
    let library = open_library_workouts();
    for (key, count) in [
        ("th-delta-60-3x9", 3),
        ("sw-delta-60-2x16", 2),
        ("th-step-60-20-15", 2),
        ("vo-mix-60-4x3-8x30-30", 5),
        ("an-switch-60-4x6x30-30", 4),
        ("tp-rise-45-25", 1),
        ("en-kick-60-6x20s", 0),
        ("rc-idle-30-20", 0),
    ] {
        let own = library.iter().find(|own| own.key == key);
        let own = own.unwrap_or_else(|| panic!("no {key}"));
        assert_eq!(sets(&own.workout, 270).len(), count, "{key}");
    }
}
