//! Somebody closes the window in the middle of a ride, or of a check of the trainer. The devices are in memory, and closing the
//! link to one of them takes as long as it may, as on Windows.
use super::{tests::pictures, *};
use crate::{
    diary::Diary,
    feed::{
        Feed,
        devices::Devices,
        live::{Live, Simulator},
        script,
    },
    headless::Paper,
    own::Own,
    scratch,
};
use slint::platform;
use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
use takeapull_ride::{check::Habit, in_memory::InMemory};
use takeapull_store::Store;

/// How long the end of a link blocks its thread.
const BLOCKS: Duration = Duration::from_secs(30);
const LOAD_W: u16 = 150;

/// A window with a ride in it, and the trainer holds its target. That stays the same from then on, so no request is under way
/// when the window is closed: what happens to one is the matter of a test in `ride`.
fn ride_on(devices: &InMemory, ui: &ui::App, paper: &Paper, store: &Store) -> Rc<App> {
    let known = |file: &mut takeapull_store::Settings| {
        (file.ftp_w, file.title_seen) = (Some(250), true);
    };
    store.update_settings(known).unwrap();
    let mut workout = Workout::new(Origin::UserCreated);
    workout.push(Step::steady(
        StepRole::Work,
        600,
        TargetKind::Watts,
        f64::from(LOAD_W),
    ));
    let live = Live::real(workout, 250, |_| devices.connections(), None).unwrap();
    devices.wait_for_both();
    let world = World {
        devices: Devices::Live(Box::new(live.sensors(true))),
        feed: Feed::Live(Box::new(live)),
        own: Own::new(Ok(store.clone())),
        diary: Diary::new(Some(store.clone()), None),
        asked: true,
        last_on: None,
        beside: Beside::default(),
    };
    let app = App::new(ui, world, None, None);
    ui.show().unwrap();
    pictures(paper, 0.2);
    ui.global::<ui::First>().invoke_start();
    let begins = Instant::now();
    // a ride begins easier than its target
    while ui.get_scene() != ui::Scene::Ride || devices.load_w() != Some(LOAD_W) {
        assert!(begins.elapsed().as_secs() < 15, "nobody rides");
        pictures(paper, 0.1);
    }
    // the trainer has answered
    pictures(paper, 0.5);
    app
}

/// As Slint does it for the key of the window.
fn click(app: &Rc<App>, ui: &ui::App) {
    let asked = app.notice(&WindowEvent::CloseRequested);
    assert!(matches!(asked, EventResult::Propagate));
    let window = ui.window();
    window.dispatch_event(platform::WindowEvent::CloseRequested);
}

struct Left {
    /// Seconds after the click: the window says what it waits for, it has gone, the first sentence, and the end of the app.
    tells: Option<f64>,
    gone: f64,
    said: Option<f64>,
    over: f64,
    /// Pictures a second until the window had gone.
    pictures: f64,
}

fn leaves(name: &str, paper: &Paper, ui: &ui::App, is_silent: bool, card: Option<&Card>) -> Left {
    let store = scratch::store(name);
    let devices = InMemory::start(BLOCKS);
    let app = ride_on(&devices, ui, paper, &store);
    if let Some(card) = card {
        app.give(card.clone(), Who::Her);
        app.stage.borrow_mut().await_rider().unwrap();
        pictures(paper, 1.);
    }
    if is_silent {
        devices.fall_silent();
    }
    // a slow computer is still at a picture, and that is no part of the wait
    std::thread::sleep(Duration::from_millis(500));
    let begins = Instant::now();
    let since = || begins.elapsed().as_secs_f64();
    click(&app, ui);
    let (mut drawn, mut tells) = (0., None);
    while ui.window().is_visible() {
        assert!(since() < 10., "the window stays for ever");
        // whoever is impatient changes nothing, and neither does a key that is pressed now
        click(&app, ui);
        ui.global::<ui::Pause>().invoke_end();
        drawn += 0.05 * pictures(paper, 0.05);
        assert!(ui.get_scene() == ui::Scene::Ride);
        if ui.global::<ui::Riding>().get_letting_go() {
            tells.get_or_insert_with(since);
        }
    }
    let gone = since();
    let said = RefCell::new(Vec::new());
    let say = |own: &str| said.borrow_mut().push((own.to_owned(), since()));
    let ask = |own: &str| -> Option<alert::Answer> { panic!("{own}") };
    app.leave_and(say, ask);
    let over = since();
    // the system may tell of the end twice
    app.leave_and(say, ask);
    let said = said.into_inner();
    let trainer = is_silent.then_some(alert::HOLDS);
    let all = said.iter().map(|own| own.0.as_str());
    assert!(all.eq(trainer), "{said:?}");
    // a silent one has let go as well, but nobody has heard of it
    assert!(!devices.holds());
    // the app has come to its end: nobody keeps a ride of some seconds
    assert!(store.session_dirs().unwrap().is_empty());
    Left {
        tells,
        gone,
        said: said.first().map(|own| own.1),
        over,
        pictures: drawn / gone,
    }
}

#[test]
fn the_window_stays_until_the_trainer_has_let_go() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let left = leaves("lets-go", &paper, &ui, false, None);
    assert!(left.gone < 1. && left.said.is_none(), "{}", left.gone);
    assert!(left.tells.is_none());
}

/// It has three seconds for its answer, and its link three more to be closed.
#[test]
fn a_silent_trainer_is_told_of_at_once_and_its_link_is_closed_behind_that() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let left = leaves("silent", &paper, &ui, true, None);
    let said = left.said.unwrap();
    assert!((2.5..4.).contains(&left.gone), "{}", left.gone);
    assert!(
        (0.99..1.6).contains(&left.tells.unwrap()),
        "{:?}",
        left.tells
    );
    assert!(said - left.gone < 0.3 && left.over - said > 2., "{said}");
}

#[test]
#[ignore = "needs a graphics card, and is meant for a release build"]
fn a_window_that_waits_for_the_trainer_goes_on_drawing() {
    let (paper, ui) = Paper::new([1600, 1000], 2.).unwrap();
    for is_silent in [false, true] {
        let left = leaves("draws", &paper, &ui, is_silent, paper.card.as_ref());
        println!(
            "the window went after {:.2} s with {:.0} pictures a second, the first word came after {:.2?} s and the end \
             after {:.2}",
            left.gone, left.pictures, left.said, left.over
        );
        assert!(!is_silent || left.pictures > 25., "{}", left.pictures);
    }
}

/// A window in which a simulated trainer is checked, and it has been asked for a load. Its time goes by with the pictures.
fn check_on(like: Habit, ui: &ui::App, store: &Store) -> Rc<App> {
    let known = |file: &mut takeapull_store::Settings| file.title_seen = true;
    store.update_settings(known).unwrap();
    let simulator = Simulator::new(250, &[]).unwrap();
    let known = simulator.known();
    let workout = script::workout("th-delta-60-3x9").unwrap();
    let mut live = Live::simulated(workout, 250, simulator, known, false, None).unwrap();
    live.like(Some(like));
    let world = World {
        devices: Devices::Live(Box::new(live.sensors(true))),
        feed: Feed::Live(Box::new(live)),
        own: Own::new(Ok(store.clone())),
        diary: Diary::new(Some(store.clone()), None),
        asked: true,
        last_on: None,
        beside: Beside::default(),
    };
    let app = App::new(ui, world, None, None);
    ui.show().unwrap();
    let until = |is: &dyn Fn() -> bool| {
        for _ in 0..2000 {
            if is() {
                return;
            }
            app.stage.borrow_mut().go_on(0.1);
        }
        panic!("it never comes to that");
    };
    until(&|| ui.global::<ui::Launch>().get_checks());
    ui.global::<ui::Launch>().invoke_check();
    app.stage.borrow_mut().go_on(1.);
    let check = ui.global::<ui::Check>();
    check.invoke_press(1);
    until(&|| check.get_part() == "Part 3 of 6");
    until(&|| check.get_under() == "same rhythm");
    app
}

/// The window has gone after so many seconds, and this is what was said then.
fn leaves_check(paper: &Paper, ui: &ui::App, like: Habit, clicks: bool) -> (f64, Vec<String>) {
    let store = scratch::store("check");
    let app = check_on(like, ui, &store);
    let begins = Instant::now();
    if clicks {
        click(&app, ui);
        while ui.window().is_visible() {
            assert!(begins.elapsed().as_secs_f64() < 15., "it stays for ever");
            // nobody can do anything about it any more, and nobody is asked anything
            ui.global::<ui::Check>().invoke_stop();
            pictures(paper, 0.05);
            assert!(ui.get_scene() == ui::Scene::Check);
            assert!(ui.global::<ui::Check>().get_page() == ui::CheckPage::Ride);
        }
    }
    let gone = begins.elapsed().as_secs_f64();
    let said = RefCell::new(Vec::new());
    let ask = |own: &str| -> Option<alert::Answer> { panic!("{own}") };
    app.leave_and(|own| said.borrow_mut().push(own.to_owned()), ask);
    (gone, said.into_inner())
}

#[test]
fn a_check_that_is_closed_waits_until_the_trainer_has_let_go() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let (gone, said) = leaves_check(&paper, &ui, Habit::Good, true);
    assert!(gone < 1.5 && said.is_empty(), "{gone} {said:?}");
}

#[test]
fn a_trainer_that_keeps_the_load_of_a_check_is_told_of_when_the_window_has_gone() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let (gone, said) = leaves_check(&paper, &ui, Habit::KeepsTheLoad, true);
    assert_eq!(said, [alert::HOLDS], "{gone}");
}

/// "Quit", the end of the session and SIGTERM close no window first.
#[test]
fn an_app_that_is_quit_in_a_check_does_the_same() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let (_, said) = leaves_check(&paper, &ui, Habit::Good, false);
    assert!(said.is_empty(), "{said:?}");
    let (_, said) = leaves_check(&paper, &ui, Habit::KeepsTheLoad, false);
    assert_eq!(said, [alert::HOLDS]);
}
