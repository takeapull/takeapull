//! What the ride screen says while the trainer is gone.
use super::{
    picture::Picture,
    ride_tests::{stage, store, until},
    *,
};
use crate::{alert, feed::Command, headless::Paper};
use slint::platform::{Key, WindowEvent};

/// The plate, and from its sides to the words, in pixels of the design. Over it is the time and under it the heart.
const PLATE: [f32; 4] = [1068., 232., 1556., 410.];
const BESIDE: f32 = 16.;
/// How large the words are on it and in the row of the pause.
const SIZE: f32 = 40.;

/// The trainer goes at 80, and is back at 110. The legs stand still until 130.
const GOES: [&str; 2] = ["power:80-110", "pause:90-130"];

fn ride_up_to(stage: &mut Stage, seconds: usize) {
    stage.grant(Wish::Start);
    until(stage, FRAME, |own| {
        own.shown == Shown::Launch || own.shown == Shown::Ride
    });
    if stage.shown == Shown::Launch {
        until(stage, FRAME, |own| {
            own.launch.as_ref().is_some_and(Launch::is_ready)
        });
        stage.grant(Wish::Begin);
    }
    until(stage, 0.25, |own| own.tick.ridden.len() >= seconds);
}

#[test]
fn the_words_fit_where_they_stand() {
    let room = PLATE[2] - PLATE[0] - 2. * BESIDE;
    for line in DOUBT.lines() {
        let wide = ink::width(line, true) * SIZE;
        assert!(wide <= room, "{line}: {wide} of {room}");
    }
    assert_eq!(DOUBT.lines().count(), 3);
    assert_eq!(DOUBT.replace('\n', " "), alert::HOLDS_IN_SHORT);
}

#[test]
fn a_ride_whose_trainer_goes_says_so_and_goes_on_with_it() {
    let store = store("gone");
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut stage = stage(&ui, &store, &GOES);
    let pause = ui.global::<ui::Pause>();
    let riding = ui.global::<ui::Riding>();
    let says = || (riding.get_paused(), pause.get_gone(), pause.get_may_brake());
    ride_up_to(&mut stage, 78);
    assert_eq!(says(), (false, false, false));
    until(&mut stage, FRAME, |own| own.tick.paused);
    // all of it in the first picture of the pause
    assert_eq!(says(), (true, true, true));
    for _ in 0..200 {
        // the key does nothing, and nothing goes wrong
        stage.grant(Wish::Ride(Command::TogglePause));
        stage.go_on(0.1);
        assert_eq!(says(), (true, true, true), "{}", stage.now);
    }
    until(&mut stage, FRAME, |_| !pause.get_gone());
    assert!(pause.get_by_pedals() && riding.get_paused());
    until(&mut stage, FRAME, |_| !pause.get_may_brake());
    (0..10).for_each(|_| stage.go_on(0.1));
    assert!(!riding.get_power().lost && pause.get_by_pedals() && riding.get_paused());
    until(&mut stage, 0.25, |own| !own.tick.paused);
    assert_eq!(says(), (false, false, false));

    // it can be ended meanwhile, and then the summary says it as ever
    let mut stage = super::ride_tests::stage(&ui, &store, &["power:80-900"]);
    ride_up_to(&mut stage, 78);
    until(&mut stage, 0.25, |own| own.tick.paused);
    assert_eq!(says(), (true, true, true));
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
    stage.go_on(FRAME);
    let summary = ui.global::<ui::Summary>();
    assert_eq!(summary.get_trainer(), alert::HOLDS_IN_SHORT);
}

/// As many a trainer does as soon as the pedals stand still: the last that was heard of them is that they turn.
#[test]
fn a_linked_trainer_that_says_nothing_is_not_looked_for() {
    let size = [1600, 1000];
    let (paper, ui) = Paper::by_processor(size, 1.).unwrap();
    let store = store("mute");
    let mut stage = stage(&ui, &store, &[]);
    let pause = ui.global::<ui::Pause>();
    ride_up_to(&mut stage, 78);
    let Feed::Live(live) = &mut stage.feed else {
        panic!("a script has no trainer")
    };
    live.mute(10.);
    until(&mut stage, FRAME, |own| own.tick.paused);
    for _ in 0..50 {
        stage.go_on(0.1);
        assert!(stage.tick.paused && pause.get_by_pedals());
        assert!(!pause.get_gone() && !pause.get_may_brake());
    }
    let own = Picture::of(&paper, &mut stage, size, 1.);
    // "Go on" stands there, and what comes next is all that the plate would cover
    assert!(own.within([1275., 836., 1540., 916.]).is_some());
    let [left, top, right, foot] = PLATE;
    assert!(own.within([left, top, right, 325.]).is_some());
    assert_eq!(own.within([left, 325., right, foot]), None);
    until(&mut stage, 0.25, |own| !own.tick.paused);
}

/// Its link is there and it confirms nothing any more, so nobody knows whether it has taken the easier target of the pause.
#[test]
fn a_linked_trainer_that_answers_nothing_may_brake() {
    let store = store("deaf");
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut stage = stage(&ui, &store, &["pause:90-130"]);
    let pause = ui.global::<ui::Pause>();
    ride_up_to(&mut stage, 78);
    let Feed::Live(live) = &mut stage.feed else {
        panic!("a script has no trainer")
    };
    live.deafen();
    until(&mut stage, FRAME, |own| own.tick.paused);
    until(&mut stage, FRAME, |_| pause.get_may_brake());
    assert!(stage.tick.paused && pause.get_by_pedals() && !pause.get_gone());
    (0..100).for_each(|_| stage.go_on(0.1));
    assert!(stage.tick.paused && pause.get_may_brake());
}

/// The first screen has said so, and "Start" ends no doubt.
#[test]
fn the_next_ride_says_from_its_first_picture_on_what_the_last_one_has_left_on_the_brake() {
    let store = store("left");
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    let pause = ui.global::<ui::Pause>();
    let first = ui.global::<ui::First>();
    let begins = |stage: &mut Stage| {
        stage.grant(Wish::Start);
        let launch = ui.global::<ui::Launch>();
        until(stage, FRAME, |own| {
            // the trainer may still be on its way, and that screen has its own line
            let is_said = launch.get_doubt() == alert::HOLDS_IN_SHORT;
            assert!(own.shown != Shown::Launch || is_said == own.feed.holds());
            own.shown == Shown::Ride || own.launch.as_ref().is_some_and(Launch::is_ready)
        });
        if stage.shown == Shown::Launch {
            stage.grant(Wish::Begin);
        }
        until(stage, FRAME, |own| own.shown == Shown::Ride);
    };
    begins(&mut stage);
    assert!(!pause.get_may_brake());
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 30);
    let Feed::Live(live) = &mut stage.feed else {
        panic!("a script has no trainer")
    };
    live.deafen();
    stage.grant(Wish::End);
    until(&mut stage, 0.25, |own| own.shown == Shown::Summary);
    let summary = ui.global::<ui::Summary>();
    until(&mut stage, 0.25, |_| !summary.get_trainer().is_empty());
    stage.grant(Wish::Done);
    until(&mut stage, 0.25, |own| own.shown == Shown::First);
    stage.go_on(FRAME);
    assert_eq!(first.get_said(), alert::HOLDS_IN_SHORT);

    begins(&mut stage);
    for _ in 0..200 {
        assert!(pause.get_may_brake() || !stage.tick.waits, "{}", stage.now);
        stage.go_on(0.1);
    }
    // the legs go on all the same, and as soon as they stand still it is there again
    assert!(!stage.tick.waits);
    stage.grant(Wish::Ride(Command::TogglePause));
    until(&mut stage, FRAME, |own| own.tick.paused);
    assert!(pause.get_may_brake());
}

/// Tab was on "Go on", and that is gone with the trainer.
#[test]
fn the_keyboard_is_heard_in_a_pause_after_the_trainer_has_gone() {
    let store = store("tab-gone");
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut stage = stage(&ui, &store, &["pause:75-200", "power:90-150"]);
    let pause = ui.global::<ui::Pause>();
    ride_up_to(&mut stage, 70);
    let goes_on = |stage: &mut Stage, seconds: f64| {
        stage.go_on(seconds);
        paper.draw().unwrap();
        slint::platform::update_timers_and_animations();
    };
    let strikes = |key: slint::SharedString| {
        let pressed = WindowEvent::KeyPressed { text: key.clone() };
        ui.window().dispatch_event(pressed);
        let is_down = pause.get_end_down();
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text: key });
        is_down
    };
    until(&mut stage, FRAME, |own| own.tick.paused);
    goes_on(&mut stage, FRAME);
    assert!(!pause.get_gone() && strikes("e".into()));
    strikes(Key::Backtab.into());
    until(&mut stage, FRAME, |_| pause.get_gone());
    goes_on(&mut stage, FRAME);
    goes_on(&mut stage, FRAME);
    assert!(strikes("e".into()));
}

#[test]
fn a_strap_that_goes_says_nothing_of_the_trainer() {
    let store = store("strap");
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut stage = stage(&ui, &store, &["heart:80-110"]);
    let pause = ui.global::<ui::Pause>();
    ride_up_to(&mut stage, 78);
    let mut was_lost = false;
    while stage.tick.ridden.len() < 120 {
        stage.go_on(0.25);
        was_lost |= stage.tick.heart.lost.is_some();
        assert!(!stage.tick.paused && !pause.get_gone() && !pause.get_may_brake());
    }
    assert!(was_lost);
}

#[test]
fn the_plate_covers_nothing_but_what_comes_next() {
    // the usual window, the smallest, that on the smallest screen, and a full screen that is wider and one that is higher
    for (size, scale) in [
        ([1600, 1000], 1.),
        ([1000, 600], 1.),
        ([878, 408], 2.),
        ([1920, 1080], 1.),
        ([1280, 1024], 1.),
    ] {
        // the platform of Slint belongs to a thread
        let look = move || {
            let (paper, ui) = Paper::by_processor(size, scale).unwrap();
            let store = store("plate");
            let mut stage = stage(&ui, &store, &["power:80-900"]);
            ride_up_to(&mut stage, 78);
            until(&mut stage, 0.25, |own| own.tick.paused);
            (0..40).for_each(|_| stage.go_on(0.25));
            let pause = ui.global::<ui::Pause>();
            let with = Picture::of(&paper, &mut stage, size, scale);
            assert!(pause.get_gone() && pause.get_may_brake());
            let near = |own: Option<[f32; 4]>, place: [f32; 4]| {
                let own = own.unwrap();
                let is_near = own.iter().zip(place).all(|(a, b)| (a - b).abs() < 3.);
                assert!(is_near, "{size:?}: {own:?}, {place:?}");
            };
            let [left, top, right, foot] = PLATE;
            // free ground all around it: the wire from the arm at the left, the time over it, the heart under it
            near(
                with.within([left - 12., top - 14., right + 40., foot + 14.]),
                PLATE,
            );
            // the row of the pause ends before the time
            let row = with.within([0., 0., 1130., 80.]).unwrap();
            assert!(row[2] < 940., "{row:?}");
            // where the key was there is none
            assert_eq!(with.within([1275., 836., 1540., 916.]), None);
        };
        std::thread::spawn(look).join().unwrap();
    }
}
