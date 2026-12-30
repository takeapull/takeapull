//! A double click on the panel of the question, or of a newer version. The first click puts the panel away, and the second is
//! still meant for it and not for what was under it.
use super::{
    question_tests::{begin, does, real},
    ride_tests::{stage, store, until},
    *,
};
use crate::{headless::Paper, season};

#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    First,
    Calendar,
    Progress,
    Settings,
    Ride,
    Pause,
    Summary,
}

/// The first answer is so far from the left, and the second. They are so far from the top on a screen with the row of places,
/// and sixteen lower on a ride.
const ANSWERS: [f32; 2] = [1191., 1421.];
const ASKS: f32 = 298.;
const TELLS: f32 = 234.;

/// The screen on which that ends.
#[derive(Debug, PartialEq)]
struct Ends {
    shown: Shown,
    paused: bool,
    picture: Option<Vec<u8>>,
}

/// The panel is open on that screen, and somebody clicks at one place, and once more so many seconds after that. `tells` of a
/// newer version, and does not ask.
fn ends(on: On, tells: bool, [x, y]: [f32; 2], then: Option<f64>) -> Ends {
    let store = store(&format!("twice-{on:?}-{tells}-{x}-{y}-{then:?}"));
    if on == On::Calendar {
        season::fill(&store, chrono::Local::now().date_naive()).unwrap();
    }
    if tells {
        let mut own = store.newer().unwrap();
        own.version = Some("9.2.0".into());
        store.save_newer(&own).unwrap();
        let may_look = |own: &mut takeapull_store::Settings| own.look_for_newer = Some(true);
        store.update_settings(may_look).unwrap();
    }
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    paper.set_time(0.);
    let news = ui.global::<ui::News>();
    let mut own = real(stage(&ui, &store, &[]));
    match on {
        On::First => {}
        On::Calendar => own.grant(Wish::Go(ui::Room::Calendar)),
        On::Progress => own.grant(Wish::Go(ui::Room::Progress)),
        On::Settings => own.grant(Wish::Go(ui::Room::Settings)),
        On::Ride => begin(&mut own, 5),
        On::Pause => {
            begin(&mut own, 5);
            own.grant(Wish::Ride(crate::feed::Command::TogglePause));
        }
        On::Summary => {
            begin(&mut own, 5);
            own.grant(Wish::End);
            until(&mut own, FRAME, |own| own.shown == Shown::Summary);
        }
    }
    own.go_on(FRAME);
    assert!(news.get_there() && news.get_telling() == tells);
    news.set_unfolded(true);
    own.go_on(FRAME);
    paper.set_time(0.);
    paper.set_time(1.);
    paper.draw().unwrap();
    let click = format!("click:{x},{y}");
    does(&ui, &mut own, &click);
    assert!(!news.get_unfolded());
    paper.set_time(1.);
    if let Some(then) = then {
        paper.set_time(1. + then);
        paper.draw().unwrap();
        does(&ui, &mut own, &click);
    }
    does(&ui, &mut own, "move:5,995");
    paper.set_time(9.);
    paper.draw().unwrap();
    // a ride is another picture with every second
    let rests = own.shown != Shown::Ride;
    let picture = rests.then(|| {
        let file = store.root().join("picture.png");
        paper.write(&file).unwrap();
        std::fs::read(file).unwrap()
    });
    let ends = Ends {
        shown: own.shown,
        paused: own.tick.paused,
        picture,
    };
    own.close();
    ends
}

/// The second click does nothing while it may belong to a double one, and later it does.
fn the_second_does_nothing(cases: &[(On, bool, [f32; 2])]) {
    for (on, tells, at) in cases.iter().copied() {
        // Slint has one window in a thread
        let [once, twice, late] = [None, Some(0.45), Some(0.55)]
            .map(|then| std::thread::spawn(move || ends(on, tells, at, then)))
            .map(|own| own.join().unwrap());
        assert!(once == twice, "{on:?}, {tells}, {at:?}");
        assert!(once != late, "nothing to click: {on:?}, {tells}, {at:?}");
    }
}

/// The ride and the calendar have something to click under the answers.
#[test]
fn the_second_click_on_an_answer_is_none_on_what_was_under_it() {
    let mut cases = Vec::new();
    for x in ANSWERS {
        cases.push((On::Ride, false, [x, ASKS + 16.]));
        cases.push((On::Calendar, false, [x, ASKS]));
        cases.push((On::Calendar, true, [x, TELLS]));
    }
    the_second_does_nothing(&cases);
}

/// The panel is put away with a click anywhere: on "Start", on a place of the row, on the ride, on "Go on" and on "Done".
#[test]
fn nor_is_the_second_click_beside_the_panel() {
    the_second_does_nothing(&[
        (On::First, false, [1430., 874.]),
        (On::First, true, [1430., 874.]),
        (On::Calendar, false, [952., 70.]),
        (On::Progress, true, [952., 70.]),
        (On::Settings, false, [690., 70.]),
        (On::Ride, false, [500., 500.]),
        (On::Pause, false, [1430., 874.]),
        (On::Summary, false, [1430., 874.]),
    ]);
}

/// Only the mouse waits. The space bar is a pause at once, as on every ride.
#[test]
fn a_key_after_an_answer_does_what_it_always_does() {
    let store = store("twice-key");
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    paper.set_time(0.);
    let news = ui.global::<ui::News>();
    let mut own = real(stage(&ui, &store, &[]));
    begin(&mut own, 5);
    news.set_unfolded(true);
    own.go_on(FRAME);
    paper.draw().unwrap();
    does(
        &ui,
        &mut own,
        &format!("click:{},{}", ANSWERS[0], ASKS + 16.),
    );
    assert!(!news.get_asking() && !own.tick.paused);
    does(&ui, &mut own, "key:space");
    assert!(own.tick.paused);
    own.close();
}
