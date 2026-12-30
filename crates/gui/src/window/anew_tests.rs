//! One window in place of another: nobody sees either of them, and the other one is a program that says it is there.
use super::{
    anew::{self, in_place, screen_of},
    tests::pictures,
    *,
};
use crate::{
    anew::{self as other, Way, tests::other},
    behind::{self, Ride},
    diary::Diary,
    feed::{
        devices::{Devices, scripted::Scripted},
        script::{self, Script},
        {Feed, live::Live},
    },
    headless::Paper,
    own::Own,
    scratch::{self, Folder},
};
use clap::Parser;
use std::{ffi::OsString, panic::AssertUnwindSafe};
use takeapull_core::{device::AdapterState, session::Source};
use takeapull_ride::in_memory::InMemory;
use takeapull_store::{Figure, read_session};

fn args(line: Vec<OsString>) -> Args {
    Args::parse_from([OsString::from("gui")].into_iter().chain(line))
}

/// What somebody without a trainer asks for, whose files are in this folder.
fn to_simulator(folder: &std::path::Path) -> Args {
    let way = Way::ToSimulator {
        workout: Some("tp-pull-30-3x4".into()),
        rider: Figure::Him,
        ftp_w: Some(245),
    };
    let begun = ["gui".into(), "--data".into(), folder.as_os_str().to_owned()];
    let begun = other::Begun::new(&Args::parse_from(begun));
    args(other::line(&way, other::Frame::default(), &begun))
}

fn ride(args: &Args) -> Ride {
    Ride {
        workout: script::workout(args.workout.as_deref().unwrap_or("tp-pull-30-3x4")).unwrap(),
        measured: Vec::new(),
        trace: None,
    }
}

#[test]
fn a_window_on_the_simulator_never_comes_near_bluetooth() {
    let folder = Folder::new("near");
    let args = to_simulator(&folder);
    // whoever connects here comes to a line that no test may reach, and that is what is said there
    let connects = |args: &Args| -> Option<&'static str> {
        let mut own = crate::own(args, crate::files(args, false));
        let window = || behind::window(args, &mut own, ride(args), &Open(Arc::default()));
        match std::panic::catch_unwind(AssertUnwindSafe(window)) {
            Ok(own) => {
                assert!(own.unwrap().0.source().simulated);
                None
            }
            Err(said) => said.downcast_ref().copied(),
        }
    };
    assert!(args.simulator);
    assert_eq!(connects(&args), None);
    // and that line is on the way of every other window
    let begun = other::Begun::new(&args);
    let back = other::line(&Way::ToOwnTrainer, other::Frame::default(), &begun);
    let back = self::args(back);
    assert!(!back.simulator);
    let said = connects(&back).unwrap();
    assert!(said.contains("never comes near Bluetooth"), "{said}");
}

/// The first picture of a window. `anew`: it takes the place of another one.
fn first_picture(anew: bool) {
    let folder = Folder::new("whole");
    let mut args = to_simulator(&folder);
    args.anew = anew;
    let mut own = crate::own(&args, crate::files(&args, false));
    let behind = behind::window(&args, &mut own, ride(&args), &Open(Arc::default()));
    let (feed, devices) = behind.unwrap();
    let world = World {
        feed,
        devices,
        own,
        ..super::tests::world()
    };
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let app = App::new(&ui, world, None, None);
    app.know_begun(&args);
    app.stage.borrow_mut().go_to_start();
    app.draw_with(&ui, Inputs::new(&[])).unwrap();
    app.notice(&WindowEvent::Moved((0, 0).into()));
    slint::platform::update_timers_and_animations();
    let steps = || app.anew.steps.borrow().clone();
    let forward = if anew { vec!["forward"] } else { vec![] };
    assert_eq!(steps(), forward);
    paper.draw().unwrap();
    assert!(ui.get_scene() == ui::Scene::Launch);
    let rider = ui.global::<ui::Riding>().get_rider();
    assert_eq!(rider.size().width > 0, anew);
    // and the trainer has said something
    assert!(ui.global::<ui::Launch>().get_awake() || !anew);
    let riding = ui.global::<ui::Riding>();
    for own in [riding.get_power(), riding.get_cadence(), riding.get_heart()] {
        assert_eq!(own.text.parse::<u32>().is_ok(), anew, "{}", own.text);
    }
    // only now does the other window hear of it
    assert_eq!(steps(), forward);
    std::thread::sleep(NEAR);
    slint::platform::update_timers_and_animations();
    let there = if anew {
        vec!["forward", "there"]
    } else {
        vec![]
    };
    assert!(!anew::MAC || steps() == there, "{:?}", steps());
}

#[test]
#[ignore = "needs a graphics card"]
fn the_first_picture_in_place_of_another_window_has_the_rider_in_it() {
    // Slint has one window for a thread
    for anew in [true, false] {
        std::thread::spawn(move || first_picture(anew))
            .join()
            .unwrap();
    }
}

/// Seconds go by in this window.
fn wait(paper: &Paper, app: &Rc<App>, seconds: f64) {
    let begins = Instant::now();
    while begins.elapsed().as_secs_f64() < seconds {
        pictures(paper, 0.05);
    }
    app.frame();
}

#[test]
fn a_window_in_place_of_another_one_comes_forward_first_and_is_there_with_its_picture() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let app = App::new(&ui, super::tests::world(), None, None);
    app.know_begun(&args(vec!["--anew".into()]));
    app.front.wait_for(Arc::default());
    ui.show().unwrap();
    let steps = || app.anew.steps.borrow().clone();
    // somebody has gone to another program meanwhile, and stays there
    app.front.elsewhere.set(true);
    app.notice(&WindowEvent::Moved((0, 0).into()));
    wait(&paper, &app, 0.4);
    assert!(steps().is_empty(), "{:?}", steps());
    // he comes back, and nothing tells this window of that
    app.front.elsewhere.set(false);
    wait(&paper, &app, 0.4);
    assert_eq!(steps(), ["forward"]);
    // the question about Bluetooth waits for the picture too
    app.notice(&WindowEvent::Focused(true));
    wait(&paper, &app, 0.1);
    assert_eq!((steps(), app.front.waits()), (vec!["forward"], anew::MAC));
    app.has_picture();
    assert_eq!((steps(), app.front.waits()), (vec!["forward"], false));
    wait(&paper, &app, 0.1);
    assert_eq!(steps(), ["forward", "there"]);
    // all this once
    app.notice(&WindowEvent::Focused(true));
    app.has_picture();
    wait(&paper, &app, 2.);
    assert_eq!(steps(), ["forward", "there"]);
}

#[test]
fn a_window_that_nobody_can_see_is_there_after_a_while() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let app = App::new(&ui, super::tests::world(), None, None);
    app.know_begun(&args(vec!["--anew".into()]));
    ui.show().unwrap();
    app.front.elsewhere.set(true);
    app.notice(&WindowEvent::Occluded(true));
    wait(&paper, &app, 1.);
    assert!(app.anew.steps.borrow().is_empty());
    wait(&paper, &app, 1.5);
    assert_eq!(*app.anew.steps.borrow(), ["there"]);
}

#[test]
fn a_ride_that_was_tried_is_stored_as_simulated_and_not_among_the_real_ones() {
    let folder = Folder::new("tried");
    let real = takeapull_store::Store::open(&*folder).unwrap();
    let settings = || std::fs::read(real.settings_path()).ok();
    let before = settings();
    let args = to_simulator(&folder);
    let files = crate::files(&args, false).unwrap().unwrap();
    assert!(files.root() != real.root());
    // two windows never have the same folder
    let _claim = crate::claim(&files).unwrap().unwrap();
    assert!(real.claim().unwrap().is_some());
    let own = crate::own(&args, Some(Ok(files.clone())));
    // by a clock that goes as fast as somebody asks for
    let (feed, devices) = behind::simulator(&args, &own, ride(&args), false).unwrap();
    let world = World {
        diary: Diary::new(Some(files.clone()), None),
        asked: true,
        last_on: None,
        feed,
        devices,
        own,
        beside: Beside::default(),
    };
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut stage = Stage::new(ui.clone_strong(), world, None);
    stage.go_to_start();
    stage.listen(|| {});
    let launch = ui.global::<ui::Launch>();
    // no title and no other screen before it, and "Start" is ready
    assert!(ui.get_scene() == ui::Scene::Launch);
    stage.go_on(0.5);
    assert!(launch.get_awake() && launch.get_ftp() == "245" && stage.who() == Who::Him);
    assert_eq!(launch.get_name(), "Tempo 3 × 4 min");
    launch.invoke_begin();
    for _ in 0..320 {
        stage.go_on(0.25);
    }
    // what is set there stays there
    ui.global::<ui::Pause>().invoke_end();
    for _ in 0..40 {
        stage.go_on(0.1);
    }
    assert!(ui.get_scene() == ui::Scene::Summary);
    ui.global::<ui::Summary>().invoke_done();
    stage.go_on(0.1);
    ui.global::<ui::Rooms>().invoke_go(ui::Room::Settings);
    stage.go_on(0.1);
    ui.global::<ui::Settings>().invoke_choose_rider(0);
    stage.go_on(1.);
    stage.close();
    let dirs = files.session_dirs().unwrap();
    assert_eq!(dirs.len(), 1);
    let session = read_session(&dirs[0]).unwrap().session;
    assert_eq!(session.source, Source::Simulator);
    assert!(real.session_dirs().unwrap().is_empty() && settings() == before);
}

fn world(feed: Feed, devices: Devices, store: &takeapull_store::Store) -> World {
    World {
        diary: Diary::new(Some(store.clone()), None),
        own: Own::new(Ok(store.clone())),
        asked: true,
        last_on: None,
        feed,
        devices,
        beside: Beside::default(),
    }
}

#[test]
fn this_window_stays_until_the_other_one_is_there_and_the_trainer_has_let_go() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let store = scratch::store("stays");
    // somebody has a trainer after all, and it has woken up in the meantime
    let devices = InMemory::start(Duration::ZERO);
    let workout = script::workout("tp-pull-30-3x4").unwrap();
    let live = Live::real(workout, 200, |_| devices.connections(), None).unwrap();
    devices.wait_for_both();
    let sensors = Devices::Live(Box::new(live.sensors(true)));
    let world = world(Feed::Live(Box::new(live)), sensors, &store);
    let app = App::new(&ui, world, None, None);
    ui.show().unwrap();
    pictures(&paper, 0.2);
    let mut opened = Vec::new();
    app.open_with(&["--anew".into()], |line| {
        opened.extend_from_slice(line);
        Ok(other("hangs"))
    });
    assert_eq!(opened, ["--anew"]);
    pictures(&paper, 0.4);
    assert!(ui.window().is_visible());
    app.give_up_other();
    // another one, which is there at once
    app.open_with(&[], |_| Ok(other("there")));
    while app.anew.there.get().is_none() {
        pictures(&paper, 0.05);
    }
    // a Mac says when the other one lies over it
    if anew::MAC {
        wait(&paper, &app, 1.);
        assert!(ui.window().is_visible());
        app.notice(&WindowEvent::Occluded(true));
    }
    // long before it would go by itself
    let most = if anew::MAC { 0.8 } else { 10. };
    let begins = Instant::now();
    while ui.window().is_visible() {
        assert!(begins.elapsed().as_secs_f64() < most, "the window stays");
        pictures(&paper, 0.05);
    }
    assert_eq!(app.way_out.has_let_go(), Some(true));
    app.leave_and(|own| panic!("{own}"), |own| panic!("{own}"));
    assert_eq!(app.ended.who(), Some(By::OtherWindow));
}

#[test]
fn a_window_that_was_given_up_meanwhile_closes() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let app = App::new(&ui, super::tests::world(), None, None);
    ui.show().unwrap();
    wait(&paper, &app, 0.1);
    app.stays_if(true);
    assert!(ui.window().is_visible() && app.ended.who().is_none());
    app.stays_if(false);
    assert!(!ui.window().is_visible());
    assert_eq!(app.ended.who(), Some(By::Alone));
}

#[test]
fn a_window_without_another_one_stays_and_says_so() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let store = scratch::store("without");
    let script = Script::new(
        script::workout("tp-pull-30-3x4").unwrap(),
        Vec::new(),
        None,
        Vec::new(),
    );
    let asleep = ["trainer:new@900".parse().unwrap()];
    let devices = Devices::Script(Box::new(Scripted::new(AdapterState::On, &asleep)));
    let world = world(Feed::Script(Box::new(script)), devices, &store);
    let app = App::new(&ui, world, None, None);
    ui.show().unwrap();
    pictures(&paper, 0.1);
    let anew = ui.global::<ui::Anew>();
    assert!(anew.get_offers());
    for (what, says) in [
        ("none", "The simulator did not open"),
        ("taken", "The simulator is already open"),
        ("dies", "The simulator did not open"),
    ] {
        app.open_with(&[], |_| match what {
            "none" => Err(std::io::Error::other("there is no such program")),
            what => Ok(other(what)),
        });
        let begins = Instant::now();
        while anew.get_trouble() != says {
            assert!(begins.elapsed().as_secs() < 10, "nobody says anything");
            pictures(&paper, 0.05);
        }
        assert!(ui.window().is_visible() && anew.get_offers());
        app.stage.borrow_mut().go_on(0.1);
        ui.global::<ui::Rooms>().invoke_go(ui::Room::Today);
        // the next word is another one
        anew.set_trouble("".into());
    }
}

#[test]
fn the_other_window_stands_where_this_one_stood() {
    let own = |begins, size, unit| Screen { begins, size, unit };
    let screens = [
        own([0., 0.], [1512., 982.], 1.),
        own([-1920., -200.], [1920., 1080.], 1.),
        // at 150 %, on a system that counts the pixels of the screen
        own([1512., 0.], [1280., 720.], 1.5),
    ];
    let on = |place, size| screen_of(place, size, &screens);
    assert_eq!(on([200, 100], [1200., 750.]), Some(screens[0]));
    // most of it is there, although it begins elsewhere
    assert_eq!(on([-300, 100], [1200., 750.]), Some(screens[0]));
    assert_eq!(on([-1900, -190], [1600., 1000.]), Some(screens[1]));
    assert_eq!(on([1600, 20], [1000., 616.]), Some(screens[2]));
    // that screen has gone
    assert_eq!(on([5000, 100], [1200., 750.]), None);
    // as large as it was, also where a new one would be smaller
    let (opening, at) = in_place([1500., 940.], [6, 38], None, screens[0]);
    assert_eq!((opening.size, at), ([1500., 940.], [6., 38.]));
    assert_eq!(opening.least, [1000., 600.]);
    // one that fills the screen has a size for later, on the same screen
    let (opening, at) = in_place([1280., 720.], [1512, 0], Some(Fills::Desktop), screens[2]);
    assert!(opening.size[0] < 1280. && opening.size[1] < 720.);
    assert!(at[0] > 1512. && at[1] >= 0.);
}
