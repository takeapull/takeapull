use super::*;
use crate::{
    feed::{
        Command,
        devices::scripted::Scripted,
        script::{self, Script},
    },
    headless::Paper,
    input::Input,
    settings::Ask,
};
use takeapull_core::device::AdapterState;

#[test]
fn a_time_in_frames_is_as_long_and_ends() {
    for seconds in [0., 1e-9, FRAME, 0.5, 8., 8. + 1e-7, 100.] {
        let frames: Vec<_> = frames(seconds).collect();
        assert!((frames.iter().sum::<f64>() - seconds).abs() < 1e-6);
        assert!(frames.iter().all(|own| (0. ..=FRAME + 1e-9).contains(own)));
    }
    assert!([-3., f64::NAN].iter().all(|own| frames(*own).count() == 0));
}

pub fn world() -> World {
    let workout = script::workout("th-delta-60-3x9").unwrap();
    let script = Script::new(workout, Vec::new(), None, Vec::new());
    World {
        feed: Feed::Script(Box::new(script)),
        devices: Devices::Script(Box::new(Scripted::new(AdapterState::On, &[]))),
        own: Own::on_paper(),
        diary: Diary::new(None, None),
        asked: true,
        last_on: None,
        beside: Beside::default(),
    }
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn every_way_over_the_end_leads_to_the_summary() {
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let begin = |at: f64| {
        let mut stage = Stage::new(ui.clone_strong(), world(), Some(at));
        stage.ride_to(at);
        stage
    };
    let ends = |stage: &mut Stage| {
        for _ in 0..60 {
            stage.go_on(FRAME);
        }
        stage.shown == Shown::Summary
    };
    // it begins at the end or after it
    assert!(matches!(begin(3600.).shown, Shown::Rising(_)));
    for at in [3600.5, 3603., 3608., 3700., 1e6] {
        assert!(begin(at).shown == Shown::Summary, "{at}");
    }
    // the last step is skipped
    let mut stage = begin(3590.);
    stage.grant(Wish::Ride(Command::SkipStep));
    assert!(ends(&mut stage));
    // a pause in the last second, and on from there
    let mut stage = begin(3599.5);
    stage.grant(Wish::Ride(Command::TogglePause));
    stage.ride_to(3620.);
    assert!(stage.shown == Shown::Ride && stage.tick.paused);
    stage.grant(Wish::Ride(Command::TogglePause));
    assert!(ends(&mut stage));
    // a clock that runs far over the end between two pictures, and one that says nothing of the kind
    let mut stage = begin(3598.);
    stage.go_on(500.);
    assert!(ends(&mut stage));
    // nobody is left on the ride, and what is asked for then is too late
    stage.grant(Wish::Ride(Command::SkipStep));
    stage.grant(Wish::End);
    assert!(ends(&mut stage));
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn the_ring_is_with_the_hand_that_was_used_last() {
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = Stage::new(ui.clone_strong(), world(), None);
    stage.listen(|| {});
    stage.launch = None;
    stage.shown = Shown::First;
    let hand = ui.global::<ui::Hand>();
    let mut go = |text: &str| {
        let input: Input = format!("0:{text}").parse().unwrap();
        for event in input.events {
            ui.window().dispatch_event(event);
        }
        stage.go_on(FRAME);
        paper.draw().unwrap();
        let first = ui.global::<ui::First>();
        (hand.get_keyboard(), first.get_looking(), first.get_away())
    };
    go("move:1165,874");
    assert_eq!(go("move:1166,874"), (false, false, false));
    // Calendar, Progress, Settings, and then the row of cards
    for _ in 0..4 {
        assert_eq!(go("key:tab"), (true, false, false));
    }
    // a key takes the first card, the arrows go on in the row, and the same key gives it back
    assert_eq!(go("key:space"), (true, false, true));
    assert_eq!(go("key:left"), (true, false, false));
    assert_eq!(go("key:right"), (true, false, true));
    assert_eq!(go("key:space"), (true, false, false));
    // the next stop is one key further, and the ring goes away with the pointer but the keyboard stays there
    assert_eq!(go("key:tab"), (true, false, false));
    assert_eq!(go("move:800,300"), (false, false, false));
    assert_eq!(go("key:space"), (true, true, true));
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn the_list_of_the_trainers_leads_back_to_the_ride() {
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let begin = || {
        let given = ["trainer:two"].map(|own| own.parse().unwrap());
        let world = World {
            devices: Devices::Script(Box::new(Scripted::new(AdapterState::On, &given))),
            ..world()
        };
        let mut stage = Stage::new(ui.clone_strong(), world, None);
        stage.launch = Some(Launch::new(true, &stage.own));
        stage.wait_for_trainer();
        // the pedals of both turn, and one of them is to be chosen
        stage.go_on(1.);
        stage.grant(Wish::ChooseTrainer);
        assert!(stage.shown == Shown::Settings && stage.panel.looks_for(Sensor::Power));
        stage.go_on(1.);
        stage
    };
    let awake = |stage: &Stage| stage.launch.as_ref().is_some_and(Launch::is_awake);
    // a press on one of them
    let mut stage = begin();
    stage.grant(Wish::Settings(Ask::Take(1)));
    stage.go_on(1.);
    assert!(stage.shown == Shown::Launch && awake(&stage) && !stage.panel.is_open());
    // "Done" and Escape, without one
    for wish in [Wish::Settings(Ask::Close), Wish::Back] {
        let mut stage = begin();
        stage.grant(wish);
        stage.go_on(1.);
        assert!(stage.shown == Shown::Launch && !awake(&stage));
    }
    // a strap is not what somebody came for, and whoever goes elsewhere is not led back
    let mut stage = begin();
    stage.grant(Wish::Settings(Ask::Open(Sensor::Heart)));
    stage.go_on(1.);
    stage.grant(Wish::Settings(Ask::Take(1)));
    assert!(stage.shown == Shown::Settings && stage.panel.is_open());
    stage.grant(Wish::Go(ui::Room::Today));
    assert!(stage.shown == Shown::First && stage.launch.is_none());
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn another_rider_comes_with_his_ring() {
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = Stage::new(ui.clone_strong(), world(), None);
    stage.shown = Shown::Settings;
    let mut bands = [Who::Her, Who::Him].map(|who| {
        stage.read_rider(who, paper.card().clone());
        stage.await_rider().unwrap();
        // what is drawn next is this rider
        let (own, fit) = (stage.sensors().band, stage.fit);
        let ring = ui.global::<ui::Machine>().get_heart().sensor;
        assert_eq!(ring, fit.place(own));
        own
    });
    bands.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert!(bands[1].x - bands[0].x > 1.);
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn a_pause_right_after_a_pause_leaves_now_where_it_was() {
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = Stage::new(ui.clone_strong(), world(), Some(1300.));
    let mut ride_for = |seconds: f64| {
        for _ in 0..(seconds / FRAME) as u32 {
            stage.go_on(FRAME);
        }
        let now = ui.global::<ui::Riding>().get_now();
        stage.grant(Wish::Ride(Command::TogglePause));
        now
    };
    ride_for(1.);
    // a long pause, a few seconds on the bike, and the next one
    ride_for(20.);
    let riding = ride_for(3.);
    let paused = ride_for(2.);
    // the last height is still on its way when the pause begins
    assert!((riding.y - paused.y).abs() < 2., "{riding:?} {paused:?}");
}
