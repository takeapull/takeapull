//! Where the app says that there is a newer version of it, and what somebody can answer to that.
use super::{
    question_tests::{clicks, does, real, walk},
    ride_tests::{asleep, stage, store, until},
    *,
};
use crate::{check, headless::Paper, settings::Ask};
use std::{fs, path::Path};
use takeapull_store::Store;

/// The pill, the words of the panel under it and its answers, and the middle of the workout.
const PILL: &str = "1450,28";
const WORDS: &str = "1300,130";
const READ: &str = "1190,234";
const SKIP: &str = "1420,234";
const BESIDE: &str = "600,300";

/// The rider has said whether the app may look, and a look has found this version.
fn found(store: &Store, version: &str, may_look: Option<bool>) {
    let mut own = store.newer().unwrap();
    own.version = Some(version.into());
    store.save_newer(&own).unwrap();
    let say = |own: &mut takeapull_store::Settings| own.look_for_newer = may_look;
    store.update_settings(say).unwrap();
}

fn answered(store: &Store) -> Option<String> {
    store.newer().unwrap().told
}

/// The answer is on the disk, wherever the thread is that writes it.
fn settle(stage: &mut Stage) {
    for _ in 0..50 {
        stage.go_on(FRAME);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The pixels of what is drawn last, and how many are in a row.
fn pixels(paper: &Paper, file: &Path) -> (Vec<[u8; 3]>, usize) {
    paper.draw().unwrap();
    paper.write(file).unwrap();
    let file = std::io::BufReader::new(fs::File::open(file).unwrap());
    let mut picture = png::Decoder::new(file).read_info().unwrap();
    let mut bytes = vec![0; picture.output_buffer_size().unwrap()];
    let info = picture.next_frame(&mut bytes).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    (bytes.as_chunks().0.to_vec(), info.width as usize)
}

#[test]
fn a_newer_version_is_told_wherever_nobody_rides_until_it_is_answered() {
    let store = store("news");
    found(&store, "9.2.0", Some(true));
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    let says = |own: &Stage, tells: bool| {
        assert_eq!(news.get_telling(), tells, "{:?}", own.shown);
        assert!(!news.get_asking() && news.get_version() == "9.2.0");
    };
    let mut own = real(stage(&ui, &store, &[]));
    assert!(own.shown == Shown::First && news.get_title() == "Version 9.2.0 is out");
    walk(&mut own, |own| {
        let is_quiet = matches!(
            own.shown,
            Shown::First | Shown::Calendar | Shown::Progress | Shown::Settings
        );
        says(own, is_quiet);
    });
    // after the ride it is there again
    assert!(own.shown == Shown::First);
    says(&own, true);
    own.shown = Shown::Title(0.);
    own.show_news();
    says(&own, false);
    own.shown = Shown::Settings;
    own.grant(Wish::Check(check::Ask::Begin));
    own.go_on(FRAME);
    assert!(own.shown == Shown::Check);
    says(&own, false);
    own.close();
    drop(own);
    // nor where a trainer wakes up, or on the settings on the way to the ride
    let mut own = real(asleep(&ui, &store));
    says(&own, true);
    own.grant(Wish::Start);
    until(&mut own, FRAME, |own| own.shown == Shown::Launch);
    says(&own, false);
    own.grant(Wish::ChooseTrainer);
    own.go_on(FRAME);
    assert!(own.shown == Shown::Settings);
    says(&own, false);
    own.close();
    // to be seen is no answer
    assert_eq!(answered(&store), None);
}

#[test]
fn it_is_told_only_after_yes_and_never_with_the_question() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    for may_look in [None, Some(false), Some(true)] {
        let store = store(&format!("news-{may_look:?}"));
        found(&store, "9.2.0", may_look);
        let own = real(stage(&ui, &store, &[]));
        let is = (news.get_asking(), news.get_telling());
        assert_eq!(is, (may_look.is_none(), may_look == Some(true)));
        assert_eq!(news.get_version().is_empty(), may_look != Some(true));
        drop(own);
        // one that is no newer is nothing to tell of
        found(&store, env!("CARGO_PKG_VERSION"), may_look);
        let _own = real(stage(&ui, &store, &[]));
        assert!(!news.get_telling() && news.get_version().is_empty());
    }
    // made up, it is there on the simulator too, and elsewhere after the question
    let store = store("news-made-up");
    for is_real in [false, true] {
        let mut own = stage(&ui, &store, &[]);
        own.own.news.pretend("9.0.0");
        if is_real {
            own = real(own);
        }
        own.go_on(FRAME);
        assert_eq!((news.get_asking(), news.get_telling()), (is_real, !is_real));
        news.set_unfolded(true);
        own.grant(Wish::AnswerNewer(true));
        own.go_on(FRAME);
        // the panel of the one does not become that of the other
        assert!(!news.get_asking() && news.get_telling());
        assert_eq!(news.get_unfolded(), !is_real);
    }
}

/// What somebody has done, whether that opens the page, and whether it is an answer.
#[test]
fn both_keys_and_that_on_the_settings_are_an_answer_and_nothing_else_is() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    for (name, room, opens) in [
        ("read", ui::Room::Today, true),
        ("skip", ui::Room::Today, false),
        ("read-there", ui::Room::Calendar, true),
        ("skip-there", ui::Room::Progress, false),
        ("settings", ui::Room::Settings, true),
    ] {
        let store = store(&format!("news-{name}"));
        found(&store, "9.2.0", Some(true));
        let mut own = real(stage(&ui, &store, &[]));
        own.grant(Wish::Go(room));
        own.go_on(FRAME);
        let shown = own.shown;
        does(&ui, &mut own, "move:500,520");
        if name == "settings" {
            news.invoke_open();
        } else {
            for (at, unfolded) in [(PILL, true), (WORDS, true), (BESIDE, false)] {
                clicks(&paper, &ui, &mut own, at);
                assert_eq!(news.get_unfolded(), unfolded, "{at}");
                assert!(own.shown == shown && news.get_telling(), "{at}");
            }
            clicks(&paper, &ui, &mut own, PILL);
            does(&ui, &mut own, "key:enter");
            assert!(news.get_unfolded() && news.get_telling());
            does(&ui, &mut own, "key:escape");
            assert!(!news.get_unfolded() && news.get_telling());
            assert!(own.outside().is_empty());
            settle(&mut own);
            assert_eq!(answered(&store), None);
            clicks(&paper, &ui, &mut own, PILL);
            clicks(&paper, &ui, &mut own, if opens { READ } else { SKIP });
        }
        own.go_on(FRAME);
        assert_eq!(own.outside(), [Outside::Newer][usize::from(!opens)..]);
        assert!(own.shown == shown && !news.get_telling() && !news.get_unfolded());
        settle(&mut own);
        assert_eq!(answered(&store).as_deref(), Some("9.2.0"), "{name}");
        // the settings still have it, and it is told of nowhere any more
        assert_eq!(news.get_version(), "9.2.0");
        walk(&mut own, |_| assert!(!news.get_telling()));
        own.close();
        drop(own);
        let own = real(stage(&ui, &store, &[]));
        assert!(!news.get_telling() && news.get_version() == "9.2.0");
        drop(own);
        // but the next one is
        found(&store, "9.3.0", Some(true));
        let _own = real(stage(&ui, &store, &[]));
        assert!(news.get_telling());
    }
}

/// The page is open to whoever has skipped it, and the switch on the settings takes all of it away and brings it back.
#[test]
fn the_settings_have_it_as_long_as_somebody_wants_to_hear_of_it() {
    let store = store("news-settings");
    found(&store, "9.2.0", Some(true));
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    let mut own = real(stage(&ui, &store, &[]));
    own.grant(Wish::Go(ui::Room::Settings));
    own.grant(Wish::SkipNewer);
    own.grant(Wish::ShowNewer);
    own.go_on(FRAME);
    assert_eq!(own.outside(), [Outside::Newer]);
    for (place, version) in [(1, ""), (0, "9.2.0")] {
        own.grant(Wish::Settings(Ask::Newer(place)));
        own.go_on(FRAME);
        assert_eq!(news.get_version(), version);
        assert_eq!(own.own.looks_for_newer(), Some(place == 0));
    }
}

/// The first screen with this version and this answer, how many pixels are in a row, and how wide the pill is.
fn look(
    size: [u32; 2],
    fills: bool,
    version: &'static str,
    may_look: Option<bool>,
) -> (Vec<[u8; 3]>, usize, f32) {
    // Slint has one window in a thread, and draws all of a new one
    let draw = move || {
        let name = format!("news-place-{}-{fills}-{version}-{may_look:?}", size[0]);
        let store = store(&name);
        found(&store, version, may_look);
        let (paper, ui) = Paper::by_processor(size, 1.).unwrap();
        ui.global::<ui::FullScreen>().set_on(fills);
        let _own = real(stage(&ui, &store, &[]));
        let (picture, width) = pixels(&paper, &store.root().join("picture.png"));
        (picture, width, ui.global::<ui::News>().get_wide())
    };
    std::thread::spawn(draw).join().unwrap()
}

/// In a window of the smallest size too, and in full screen beside the key to quit.
#[test]
fn nothing_on_the_screen_moves_for_it_and_it_stands_where_the_question_does() {
    for (size, scale, fills) in [
        ([1600, 1000], 1., false),
        ([1000, 600], 0.6, false),
        ([1600, 1000], 1., true),
    ] {
        let (blank, ..) = look(size, fills, env!("CARGO_PKG_VERSION"), Some(true));
        // the left, the right, the top and the bottom of all that differs
        let [own, question] = [Some(true), None].map(|may_look| {
            let (now, width, wide) = look(size, fills, "9.2.0", may_look);
            let differs = now.iter().zip(&blank).enumerate();
            let differs = differs.filter(|(_, (now, blank))| now != blank);
            let (x, y): (Vec<_>, Vec<_>) = differs.map(|(i, _)| (i % width, i / width)).unzip();
            let ends = |own: &[usize]| {
                let (from, to) = (own.iter().min().unwrap(), own.iter().max().unwrap());
                [*from as f32, *to as f32 + 1.]
            };
            let ([left, right], [top, bottom]) = (ends(&x), ends(&y));
            assert!(
                (right - left - wide).abs() < 2.,
                "{left} to {right}, {wide}"
            );
            [right, top, bottom]
        });
        assert_eq!(own, question);
        let [right, top, bottom] = own;
        assert!(top >= 8. * scale - 1. && bottom <= 48. * scale + 1.);
        // the margin of the design, or the key to quit with as much on both sides of it
        let margin = if fills { 12. + 32. + 12. } else { 44. * scale };
        assert!(right <= size[0] as f32 - margin + 1., "{right}");
    }
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn from_start_until_the_summary_is_closed_nobody_is_asked() {
    let store = store("news-ride");
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.go_on(FRAME);
    assert!(stage.is_quiet());
    stage.grant(Wish::Start);
    assert!(!stage.is_quiet());
    until(&mut stage, 0.25, |own| {
        assert!(!own.is_quiet());
        own.tick.ridden.len() > 100
    });
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| {
        assert!(!own.is_quiet());
        own.shown == Shown::Summary
    });
    stage.go_on(600.);
    assert!(!stage.is_quiet());
    stage.grant(Wish::Done);
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::First && stage.is_quiet());
    // the list of the trainers belongs to the way to the ride
    stage.launch = Some(Launch::new(false, &stage.own));
    stage.wait_for_trainer();
    assert!(!stage.is_quiet());
    stage.grant(Wish::ChooseTrainer);
    assert!(stage.shown == Shown::Settings && !stage.is_quiet());
    stage.close();
}
