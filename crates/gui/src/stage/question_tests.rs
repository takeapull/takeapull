//! The question whether the app may look for new versions. It is on every screen until it is answered.
use super::{
    ride_tests::{asleep, stage, store, until},
    *,
};
use crate::{check, feed::Feed, headless::Paper, input::Input};
use takeapull_store::Store;

/// The pill on a ride, the words of the panel under it and its answers, and a place where the ride has nothing to press.
const PILL: &str = "1400,44";
const WORDS: &str = "1300,150";
const YES: &str = "1190,314";
const NO: &str = "1420,314";
const BESIDE: &str = "500,500";

/// The rider's own trainer, as far as the app can tell.
pub fn real(mut stage: Stage) -> Stage {
    let Feed::Live(own) = &mut stage.feed else {
        panic!("a script");
    };
    own.pass_for_real();
    stage.listen(|| {});
    stage.go_on(FRAME);
    stage
}

pub fn does(ui: &ui::App, stage: &mut Stage, what: &str) {
    let input: Input = format!("0:{what}").parse().unwrap();
    for event in input.events {
        ui.window().dispatch_event(event);
    }
    for _ in 0..2 {
        stage.go_on(FRAME);
    }
}

pub fn clicks(paper: &Paper, ui: &ui::App, stage: &mut Stage, at: &str) {
    paper.draw().unwrap();
    does(ui, stage, &format!("click:{at}"));
    does(ui, stage, "move:500,520");
}

pub fn begin(stage: &mut Stage, seconds: usize) {
    stage.grant(Wish::Start);
    until(stage, 0.1, |own| own.tick.ridden.len() >= seconds);
}

/// On the screen that is there and on every one that it leads to, up to the end of a ride.
pub fn walk(stage: &mut Stage, mut is_there: impl FnMut(&Stage)) {
    for room in [
        ui::Room::Calendar,
        ui::Room::Progress,
        ui::Room::Settings,
        ui::Room::Today,
    ] {
        stage.grant(Wish::Go(room));
        stage.go_on(FRAME);
        is_there(stage);
    }
    begin(stage, 5);
    assert!(stage.shown == Shown::Ride && !stage.tick.paused);
    is_there(stage);
    stage.grant(Wish::Ride(crate::feed::Command::TogglePause));
    stage.go_on(FRAME);
    assert!(stage.tick.paused);
    is_there(stage);
    stage.grant(Wish::End);
    until(stage, FRAME, |own| own.shown == Shown::Summary);
    is_there(stage);
    stage.grant(Wish::Done);
    stage.go_on(FRAME);
}

fn kept(store: &Store) -> Option<bool> {
    store.settings().unwrap().look_for_newer
}

#[test]
fn it_is_on_every_screen_until_it_is_answered() {
    let store = store("asks-everywhere");
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    let mut own = real(stage(&ui, &store, &[]));
    assert!(news.get_asking() && own.shown == Shown::First);
    walk(&mut own, |own| {
        assert!(news.get_asking(), "{:?}", own.shown);
        assert!(!own.own.news.may_ask() && !news.get_asks() && !news.get_never());
    });
    // the test of a trainer has questions of its own
    own.grant(Wish::Go(ui::Room::Settings));
    own.grant(Wish::Check(check::Ask::Begin));
    own.go_on(FRAME);
    assert!(own.shown == Shown::Check && !news.get_asking());
    own.close();
    drop(own);
    let mut own = real(asleep(&ui, &store));
    own.grant(Wish::Start);
    until(&mut own, FRAME, |own| own.shown == Shown::Launch);
    assert!(news.get_asking());
    own.close();
    assert_eq!(kept(&store), None);
}

#[test]
fn both_answers_are_kept_and_nothing_asks_again() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    for (yes, in_settings) in [(true, false), (false, false), (true, true), (false, true)] {
        let store = store(&format!("answers-{yes}-{in_settings}"));
        let mut own = real(stage(&ui, &store, &[]));
        news.set_unfolded(true);
        if in_settings {
            own.grant(Wish::Go(ui::Room::Settings));
            own.go_on(FRAME);
            news.invoke_choose(i32::from(!yes));
        } else {
            news.invoke_answer(yes);
        }
        own.go_on(FRAME);
        assert!(!news.get_asking() && !news.get_unfolded());
        assert_eq!(own.own.looks_for_newer(), Some(yes));
        own.go_on(1.);
        assert_eq!(kept(&store), Some(yes));
        // the settings say the same, and nobody is asked on any other screen
        own.grant(Wish::Go(ui::Room::Settings));
        own.go_on(FRAME);
        assert_eq!((news.get_asks(), news.get_never()), (yes, !yes));
        walk(&mut own, |own| {
            assert!(!news.get_asking() && own.own.news.may_ask() == yes);
        });
        own.close();
        drop(own);
        // nor after the next start
        let own = real(stage(&ui, &store, &[]));
        assert!(!news.get_asking() && own.own.looks_for_newer() == Some(yes));
    }
}

#[test]
fn on_a_ride_it_is_no_pause() {
    let store = store("asks-riding");
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    paper.set_time(0.);
    let news = ui.global::<ui::News>();
    let mut own = real(stage(&ui, &store, &[]));
    begin(&mut own, 5);
    does(&ui, &mut own, "move:500,520");
    let rides = |own: &Stage| own.shown == Shown::Ride && !own.tick.paused;
    assert!(rides(&own) && own.is_hands_free());
    for (at, unfolded) in [(PILL, true), (WORDS, true), (BESIDE, false)] {
        clicks(&paper, &ui, &mut own, at);
        assert_eq!(news.get_unfolded(), unfolded, "{at}");
        // the pointer stays as long as there is something to press
        assert!(
            rides(&own) && own.is_hands_free() == !unfolded,
            "{at}: {}",
            own.tick.paused
        );
    }
    // Enter answers nothing, and Escape puts it away
    clicks(&paper, &ui, &mut own, PILL);
    does(&ui, &mut own, "key:enter");
    assert!(news.get_unfolded() && news.get_asking() && rides(&own));
    does(&ui, &mut own, "key:escape");
    assert!(!news.get_unfolded() && news.get_asking() && rides(&own));
    // it is as before: a click is a pause. The second of a double one has come by then
    paper.set_time(0.);
    paper.set_time(1.);
    clicks(&paper, &ui, &mut own, BESIDE);
    assert!(own.tick.paused);
    own.grant(Wish::Ride(crate::feed::Command::TogglePause));
    until(&mut own, FRAME, |own| !own.tick.paused);
    clicks(&paper, &ui, &mut own, PILL);
    clicks(&paper, &ui, &mut own, NO);
    assert!(rides(&own) && own.is_hands_free());
    assert!(!news.get_asking() && own.own.looks_for_newer() == Some(false));
    own.grant(Wish::End);
    until(&mut own, FRAME, |own| own.shown == Shown::Summary);
    own.go_on(1.);
    assert_eq!(kept(&store), Some(false));
}

/// Enter is "Start" there, and nobody who reads the panel means that.
#[test]
fn enter_does_nothing_on_the_first_screen_as_long_as_the_panel_is_open() {
    let store = store("asks-enter");
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    let mut own = real(stage(&ui, &store, &[]));
    clicks(&paper, &ui, &mut own, "1400,28");
    does(&ui, &mut own, "key:enter");
    assert!(own.shown == Shown::First && news.get_unfolded() && news.get_asking());
    does(&ui, &mut own, "key:escape");
    does(&ui, &mut own, "key:enter");
    assert!(own.shown != Shown::First && news.get_asking());
}

#[test]
fn a_click_on_yes_is_yes() {
    let store = store("asks-yes");
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut own = real(stage(&ui, &store, &[]));
    begin(&mut own, 5);
    clicks(&paper, &ui, &mut own, PILL);
    clicks(&paper, &ui, &mut own, YES);
    assert!(own.own.looks_for_newer() == Some(true) && !own.tick.paused);
}

#[test]
fn the_simulator_does_not_ask() {
    let store = store("asks-simulator");
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let news = ui.global::<ui::News>();
    let mut own = stage(&ui, &store, &[]);
    own.go_on(FRAME);
    assert!(!news.get_asking());
    walk(&mut own, |_| assert!(!news.get_asking()));
    // nor is an answer from there one
    own.grant(Wish::AnswerNewer(true));
    assert_eq!(own.own.looks_for_newer(), None);
}

/// The row over the clock has the words of a pause at its left end, then the name of the step and then the question.
#[test]
fn the_name_of_every_step_has_room_before_it() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let _stage = stage(&ui, &store("asks-room"), &[]);
    let before = 1556. - ui.global::<ui::News>().get_wide() - 22.;
    // "Paused", and what ends it
    let paused = 44. + 40. * ink::width("Paused", true) + 24.;
    let ends = ["Pedal to go on", "Press Space to go on"]
        .map(|own| paused + 40. * ink::width(own, false))
        .into_iter()
        .fold(0., f32::max);
    let mut names = std::collections::BTreeSet::new();
    for own in takeapull_store::open_library_workouts() {
        let course = crate::feed::course::Course::new(own.workout, 270);
        names.extend((0..course.duration_s()).map(|second| course.label(second)));
    }
    assert!(names.len() > 5);
    for name in names {
        let begins = before - 28. * ink::width(&name, false);
        assert!(
            begins > ends + 40.,
            "{name}: {begins}, and the words end at {ends}"
        );
    }
}
