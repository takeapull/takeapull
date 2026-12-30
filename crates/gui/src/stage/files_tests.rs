//! Workout files of the rider's own, from the hand to the ride and out of the library again. They are written here.
use super::{
    ride_tests::{stage, store, until},
    *,
};
use crate::{first::Ask, headless::Paper, scratch::Folder};
use slint::{
    Model, SharedString,
    platform::{Key, WindowEvent},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use takeapull_core::session::Choice;
use takeapull_store::{Schedule, Store, read_session};

/// A name that nobody else has, to look for it.
const NAME: &str = "Kjell's Quarry Loop";

/// A workout with that name, and with words to show on the ride.
pub const OWN: &str = r#"<workout_file><name>Kjell's Quarry Loop</name><workout>
<SteadyState Duration="300" Power="0.6" Cadence="90"><textevent timeoffset="5" message="Hold on"/></SteadyState>
<FreeRide Duration="120"/>
<SteadyState Duration="240" Power="0.9"/>
</workout></workout_file>"#;

pub fn plain(name: &str, minutes: u32) -> String {
    let seconds = 60 * minutes;
    format!(
        r#"<workout_file><name>{name}</name><workout><SteadyState Duration="{seconds}" Power="0.71"/></workout></workout_file>"#
    )
}

/// A folder with files that somebody has somewhere.
pub fn files(name: &str, files: &[(&str, &str)]) -> (Folder, Vec<PathBuf>) {
    let dir = Folder::new(name);
    let write = |(file, text): &(&str, &str)| {
        let path = dir.join(file);
        fs::write(&path, text).unwrap();
        path
    };
    let paths = files.iter().map(write).collect();
    (dir, paths)
}

fn kept(store: &Store) -> usize {
    fs::read_dir(store.root().join("workouts")).map_or(0, Iterator::count)
}

/// What the first screen says: why, what then, what of the file, and what the small key does.
fn says(ui: &ui::App) -> [SharedString; 4] {
    let first = ui.global::<ui::First>();
    [
        first.get_reason(),
        first.get_then(),
        first.get_said(),
        first.get_other(),
    ]
}

#[test]
fn one_file_is_in_front_of_today_and_stays_when_the_file_goes() {
    let store = store("own-one");
    let (dir, own) = files("one", &[("loop.zwo", OWN)]);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let today = stage.first.front().workout.id();
    stage.open_files(&own);
    stage.go_on(FRAME);
    assert_eq!(stage.first.front().name.to_string(), NAME);
    assert!(stage.first.front().yours && kept(&store) == 1);
    let [reason, then, said, other] = says(&ui);
    assert_eq!(
        (reason.as_str(), then.as_str(), other.as_str()),
        ("From your file", "", "")
    );
    let left_out =
        "Its text and cadence are not shown. In free parts the trainer gives the least load";
    assert_eq!(said, left_out);
    // it is still there after another screen, and Escape leads to that of today
    stage.grant(Wish::Go(ui::Room::Progress));
    stage.grant(Wish::Go(ui::Room::Calendar));
    stage.open_files(&own);
    stage.go_on(FRAME);
    assert_eq!(stage.shown, Shown::First);
    assert_eq!(says(&ui)[0], "You have this one already");
    assert_eq!(kept(&store), 1);
    // beside it there is only the way back, by any of these
    for ask in [Ask::Home, Ask::Pick(0), Ask::Go(1)] {
        stage.open_files(&own);
        stage.go_on(FRAME);
        let cards = ui.global::<ui::First>().get_cards();
        let reasons = cards.iter().map(|own| own.reason).collect::<Vec<_>>();
        assert_eq!(reasons, ["Today"]);
        stage.grant(Wish::First(ask));
        stage.go_on(FRAME);
        assert_eq!(stage.first.front().workout.id(), today);
        assert_eq!(says(&ui)[2], "");
        assert_eq!(ui.global::<ui::First>().get_cards().row_count(), 3);
    }
    drop((dir, stage));
    let library = store.library().unwrap();
    let names = library.workouts.iter().map(|own| own.workout.name.clone());
    assert!(names.flatten().any(|own| own == NAME));
}

#[test]
fn a_ride_of_a_file_is_no_time_for_another() {
    let store = store("own-ride");
    let (_dir, own) = files("ride", &[("loop.zwo", OWN)]);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.open_files(&own);
    let ridden = stage.first.front().workout.id();
    stage.grant(Wish::Start);
    // a ride is no time for files
    stage.go_on(FRAME);
    stage.hold_over(&own);
    let (_others, other) = files("ride-other", &[("other.zwo", &plain("Other", 20))]);
    stage.open_files(&other);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 70);
    assert!(!ui.global::<ui::Files>().get_over() && kept(&store) == 1);
    stage.close();
    let dirs = store.session_dirs().unwrap();
    let session = read_session(&dirs[0]).unwrap().session;
    assert_eq!(session.background.choice, Some(Choice::File));
    assert_eq!(session.workout_id, Some(ridden));
}

/// The files of a ride in which the name of the workout, a word of its text, or its file or folder can be read. The note that says how
/// the rider's own copy is called is left out: it never leaves the computer.
pub fn names_in(dir: &Path) -> Vec<PathBuf> {
    let has = |path: &PathBuf| {
        let text = String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned();
        ["Kjell", "Quarry", "Hold on", "loop", "takeapull-gui-"]
            .iter()
            .any(|own| text.contains(own))
    };
    let files = fs::read_dir(dir).unwrap().map(|own| own.unwrap().path());
    let files = files.filter(|own| own.is_file() && !own.ends_with(takeapull_store::COPY_FILE));
    files.filter(has).collect()
}

#[test]
fn several_open_the_library_and_one_can_go_and_come_back() {
    let store = store("own-many");
    let texts = [("a.zwo", 40), ("b.zwo", 50), ("c.zwo", 60)].map(|(own, m)| (own, plain(own, m)));
    let texts: Vec<_> = texts
        .iter()
        .map(|(own, text)| (*own, text.as_str()))
        .collect();
    let (dir, mut own) = files("many", &texts);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let whole = |ui: &ui::App| ui.global::<ui::First>().get_found();
    stage.open_files(&own);
    stage.go_on(FRAME);
    let first = ui.global::<ui::First>();
    assert!(first.get_looking() && whole(&ui) == "3" && kept(&store) == 3);
    assert_eq!(says(&ui)[2..], ["3 workouts opened", "Remove"]);
    // with one that is planned the calendar loses it too
    let day = stage.diary.today();
    stage.diary.put_offer(day, stage.first.front());
    stage.grant(Wish::Remove);
    stage.go_on(FRAME);
    assert_eq!(whole(&ui), "2");
    let gone = "a.zwo is removed. It is no longer in the calendar either";
    assert_eq!(
        (says(&ui)[2].as_str(), says(&ui)[3].as_str()),
        (gone, "Undo")
    );
    assert!(kept(&store) == 2 && stage.diary.on(day, 270).is_empty());
    stage.grant(Wish::Remove);
    stage.go_on(FRAME);
    assert_eq!(
        (whole(&ui).as_str(), says(&ui)[3].as_str()),
        ("3", "Remove")
    );
    assert_eq!((kept(&store), stage.diary.on(day, 270).len()), (3, 1));
    assert_eq!(stage.first.front().name.to_string(), "a.zwo");
    // whoever goes on has said that it may stay away
    stage.grant(Wish::Remove);
    stage.grant(Wish::First(Ask::Go(1)));
    stage.go_on(FRAME);
    assert_eq!((says(&ui)[3].as_str(), kept(&store)), ("Remove", 2));
    // without any the word is gone, and everything is there again
    stage.grant(Wish::Remove);
    stage.grant(Wish::First(Ask::Go(1)));
    stage.grant(Wish::Remove);
    stage.go_on(FRAME);
    assert_eq!((whole(&ui), kept(&store)), (first.get_whole(), 0));
    assert!(first.get_looking() && !stage.first.front().yours);
    assert_eq!(says(&ui)[3], "Undo");
    // the files themselves are nobody's business
    assert!(own.iter().all(|own| own.exists()));
    own.push(dir.join("not there.erg"));
    own.push(dir.to_path_buf());
    stage.open_files(&own);
    stage.go_on(FRAME);
    assert_eq!(
        says(&ui)[2],
        "3 workouts opened, but 2 other files do not open"
    );
    // of a single one it is said what it is
    stage.open_files(&own[..4]);
    stage.go_on(FRAME);
    let sentence = "You have all 3 of them already, but not there.erg is not there any more";
    assert_eq!(says(&ui)[2], sentence);
}

#[test]
fn what_does_not_open_is_said_where_one_is_or_on_the_first_screen() {
    let store = store("own-wrong");
    let wrong = r#"<workout_file><workout>
<SteadyState Power="0.6"/></workout></workout_file>"#;
    let (dir, own) = files("wrong", &[("notes.txt", "Milk"), ("broken.zwo", wrong)]);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let today = stage.first.front().workout.id();
    stage.grant(Wish::Go(ui::Room::Settings));
    stage.open_files(&own[..1]);
    stage.go_on(FRAME);
    assert_eq!(
        (stage.shown, stage.first.front().workout.id()),
        (Shown::First, today)
    );
    let sentence = "notes.txt is no workout file. Take a Pull opens .zwo, .erg and .mrc";
    assert_eq!(says(&ui)[2], sentence);
    stage.grant(Wish::First(Ask::Look));
    stage.open_files(&own[1..]);
    stage.go_on(FRAME);
    assert!(stage.first.is_looking());
    assert!(
        says(&ui)[2].starts_with("broken.zwo has a mistake in line 2: "),
        "{:?}",
        says(&ui)
    );
    stage.open_files(&own);
    stage.go_on(FRAME);
    assert!(says(&ui)[2].starts_with("None of these 2 files opens"));
    stage.open_files(&[dir.to_path_buf()]);
    stage.go_on(FRAME);
    assert!(says(&ui)[2].contains("is a folder"));
    // a workout like any other, but for the spaces at its end
    let large = dir.join("large.zwo");
    let spaces = " ".repeat(takeapull_formats::LARGEST_FILE as usize);
    fs::write(&large, plain("Large", 30) + &spaces).unwrap();
    stage.open_files(&[large]);
    stage.go_on(FRAME);
    let sentence = "large.zwo is too large for a workout. Files up to 1 MB open";
    assert_eq!(says(&ui)[2], sentence);
    assert_eq!(kept(&store), 0);
    // the word stays as long as nobody goes on
    stage.grant(Wish::First(Ask::Go(1)));
    stage.go_on(FRAME);
    assert_eq!(says(&ui)[2], "");
}

#[test]
fn a_file_for_a_day_is_in_front_there_and_goes_on_it() {
    let store = store("own-day");
    let (_dir, own) = files("day", &[("loop.zwo", OWN)]);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.grant(Wish::Go(ui::Room::Calendar));
    stage.grant(Wish::Calendar(crate::calendar::Ask::Days(2)));
    stage.grant(Wish::Calendar(crate::calendar::Ask::Enter));
    stage.go_on(FRAME);
    assert!(stage.is_for_day());
    stage.open_files(&own);
    stage.go_on(FRAME);
    assert!(stage.is_for_day() && stage.first.front().yours);
    let id = stage.first.front().workout.id();
    stage.grant(Wish::Start);
    stage.go_on(FRAME);
    assert_eq!(stage.shown, Shown::Calendar);
    let planned: Schedule = store.schedule().unwrap();
    let day = stage.diary.today() + chrono::Days::new(2);
    assert_eq!(planned.get(day).unwrap().workout_id, id);
}

#[cfg(unix)]
#[test]
fn a_folder_that_takes_nothing_still_lets_a_file_be_ridden() {
    use std::os::unix::fs::PermissionsExt;
    let store = store("own-locked");
    let (_dir, own) = files("locked", &[("loop.zwo", OWN)]);
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let lock = |mode| {
        for own in [store.root().to_path_buf(), store.root().join("workouts")] {
            if own.exists() {
                fs::set_permissions(own, fs::Permissions::from_mode(mode)).unwrap();
            }
        }
    };
    lock(0o500);
    stage.open_files(&own);
    stage.go_on(FRAME);
    lock(0o700);
    assert_eq!(stage.first.front().name.to_string(), NAME);
    let [reason, then, ..] = says(&ui);
    assert_eq!(reason, "From your file");
    assert!(then.starts_with("only until you close the app"), "{then}");
    assert_eq!(kept(&store), 0);
}

#[test]
fn files_over_the_window_are_said_only_where_they_can_be_dropped() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = store("own-over");
    let mut stage = stage(&ui, &store, &[]);
    let own = |stage: &mut Stage, files: &[&str]| {
        stage.hold_over(&files.iter().map(PathBuf::from).collect::<Vec<_>>());
        stage.go_on(FRAME);
        let own = ui.global::<ui::Files>();
        (own.get_over(), own.get_opens())
    };
    assert_eq!(own(&mut stage, &["a.txt", "b.ERG"]), (true, true));
    assert_eq!(own(&mut stage, &["a.txt"]), (true, false));
    assert_eq!(own(&mut stage, &[]), (false, false));
    // the same key everywhere, but not on a ride
    stage.listen(|| {});
    let key = |stage: &mut Stage| {
        let own = [Key::Control.into(), SharedString::from("o")];
        for text in own.clone() {
            ui.window().dispatch_event(WindowEvent::KeyPressed { text });
        }
        for text in own.into_iter().rev() {
            ui.window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        }
        stage.go_on(FRAME);
        stage.chooses()
    };
    for room in [
        ui::Room::Calendar,
        ui::Room::Progress,
        ui::Room::Settings,
        ui::Room::Today,
    ] {
        stage.grant(Wish::Go(room));
        stage.go_on(FRAME);
        paper.draw().unwrap();
        assert!(key(&mut stage) && !stage.chooses(), "{room:?}");
    }
    stage.cannot_choose();
    stage.go_on(FRAME);
    assert!(says(&ui)[2].contains("zenity or kdialog"));
    stage.grant(Wish::Start);
    assert_eq!(own(&mut stage, &["b.erg"]), (false, false));
    assert!(!key(&mut stage));
}
