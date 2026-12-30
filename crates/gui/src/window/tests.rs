//! The window without a window: everything that it does, on paper.
use super::*;
use crate::{
    diary::Diary,
    feed::{
        Feed,
        devices::{Devices, scripted::Scripted},
        script::{self, Script},
    },
    headless::Paper,
    own::Own,
    scratch::Folder,
};
use slint::{
    LogicalPosition, SharedString,
    platform::{self, Key, PointerEventButton, WindowEvent},
};
use takeapull_core::device::AdapterState;

/// Lets the time of the app go by and draws when it wants to be drawn. How often was that in a second? A wish from before
/// counts too: Slint does not say it again until the window is drawn.
pub(super) fn pictures(paper: &Paper, seconds: f64) -> f64 {
    let begins = Instant::now();
    let mut count = 0;
    while begins.elapsed().as_secs_f64() < seconds {
        platform::update_timers_and_animations();
        if paper.wishes() > 0 {
            paper.draw().unwrap();
            paper.finish().unwrap();
            count += 1;
        }
        let next = platform::duration_until_next_timer_update();
        std::thread::sleep(next.unwrap_or_default().min(Duration::from_millis(50)));
    }
    f64::from(count) / seconds
}

pub(super) fn world() -> World {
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

#[test]
#[ignore = "needs a graphics card, and is meant for a release build"]
fn the_title_waits_for_the_window_and_has_sixty_pictures_a_second() {
    let (paper, ui) = Paper::new([1600, 1000], 2.).unwrap();
    let app = App::new(&ui, world(), None, Some(Kind::Full));
    let title = ui.global::<ui::Title>();
    pictures(&paper, 0.5);
    assert!(title.get_runs() && title.get_edge() <= 0.);
    app.give(paper.card().clone(), Who::Her);
    let shown = pictures(&paper, 3.);
    assert!((58. ..61.).contains(&shown), "{shown} pictures a second");
    pictures(&paper, 1.);
    assert!(!title.get_runs() && pictures(&paper, 1.) == 0.);
}

#[test]
#[ignore = "needs a graphics card"]
fn any_key_and_any_click_end_the_title_and_enter_starts() {
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let app = App::new(&ui, world(), None, None);
    app.give(paper.card().clone(), Who::Her);
    let title = ui.global::<ui::Title>();
    let position = LogicalPosition::new(300., 300.);
    let click = |own: WindowEvent| ui.window().dispatch_event(own);
    let key = |text: SharedString| click(WindowEvent::KeyPressed { text });
    let open = |kind: Kind| {
        app.stage.borrow_mut().open(kind);
        pictures(&paper, 0.2);
        assert!(title.get_runs());
    };
    open(Kind::Full);
    key("x".into());
    assert!(!title.get_runs());
    open(Kind::Short);
    click(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    assert!(!title.get_runs());
    // what a key does on the first screen it does here too
    open(Kind::Full);
    key(Key::Return.into());
    assert!(!title.get_runs());
    pictures(&paper, 0.6);
    assert!(ui.get_scene() == ui::Scene::Ride);
}

#[test]
#[ignore = "needs a graphics card, and is meant for a release build"]
fn looking_through_the_library_never_waits() {
    let (paper, ui) = Paper::new([1600, 1000], 2.).unwrap();
    let _app = App::new(&ui, world(), None, None);
    paper.draw().unwrap();
    let first = ui.global::<ui::First>();
    let time = |what: &dyn Fn()| {
        let begins = Instant::now();
        what();
        paper.draw().unwrap();
        paper.finish().unwrap();
        1e3 * begins.elapsed().as_secs_f64()
    };
    let opened = time(&|| first.invoke_look());
    time(&|| first.invoke_go(-1000));
    let count = takeapull_store::open_library_workouts().len();
    let mut each: Vec<_> = (0..count).map(|_| time(&|| first.invoke_go(1))).collect();
    each.sort_by(f64::total_cmp);
    let (middle, most) = (each[count / 2], each[count - 1]);
    println!("opened in {opened:.1} ms, one further in {middle:.1} ms, at most {most:.1}");
    // the time of one picture of a screen that has sixty of them in a second
    assert!(opened < 100. && middle < 16.);
}

#[test]
#[ignore = "needs a graphics card"]
fn it_draws_thirty_pictures_a_second_and_none_when_nothing_moves() {
    let (paper, ui) = Paper::new([1600, 1000], 2.).unwrap();
    let app = App::new(&ui, world(), Some(1943.), None);
    app.give(paper.card().clone(), Who::Her);
    app.stage.borrow_mut().await_rider().unwrap();
    // the first pictures take their time
    pictures(&paper, 1.);
    let moving = pictures(&paper, 3.);
    assert!((29. ..30.7).contains(&moving), "{moving} pictures a second");
    // on a pause the rider stands still, but his readings go on
    let riding = ui.global::<ui::Riding>();
    riding.invoke_pause();
    pictures(&paper, 4.);
    assert!(riding.get_paused() && pictures(&paper, 2.) > 20.);
    riding.invoke_pause();
    assert!(pictures(&paper, 2.) > 25. && !riding.get_paused());
    // nothing moves on the summary, and nothing on the first screen
    ui.global::<ui::Pause>().invoke_end();
    pictures(&paper, 1.);
    assert!(ui.get_scene() == ui::Scene::Summary && pictures(&paper, 2.) == 0.);
    ui.global::<ui::Summary>().invoke_done();
    pictures(&paper, 0.5);
    assert!(ui.get_scene() == ui::Scene::First && pictures(&paper, 2.) == 0.);
    ui.global::<ui::First>().invoke_start();
    // the move into the ride is as smooth as the ride
    assert!(pictures(&paper, 0.25) >= 24. && ui.get_scene() == ui::Scene::First);
    assert!(pictures(&paper, 1.) > 25. && ui.get_scene() == ui::Scene::Ride);
}

#[test]
#[ignore = "needs a graphics card"]
fn a_window_that_nobody_sees_is_not_drawn_and_the_ride_goes_on() {
    use slint::winit_030::winit::event::WindowEvent;
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let app = App::new(&ui, world(), Some(1943.), None);
    app.draw_with(&ui, Inputs::new(&[])).unwrap();
    paper.draw().unwrap();
    app.stage.borrow_mut().await_rider().unwrap();
    assert!(pictures(&paper, 2.) > 20.);
    let left = || ui.global::<ui::Riding>().get_time();
    let before = left();
    app.notice(&WindowEvent::Occluded(true));
    pictures(&paper, 0.2);
    assert!(pictures(&paper, 3.) == 0. && left() == before);
    app.notice(&WindowEvent::Occluded(false));
    paper.draw().unwrap();
    // it shows at once what is true now
    assert!(left() != before && pictures(&paper, 2.) > 20.);
}

#[test]
#[ignore = "needs a graphics card"]
fn the_settings_cost_nothing_and_less_motion_draws_only_what_is_new() {
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let app = App::new(&ui, world(), None, None);
    app.give(paper.card().clone(), Who::Her);
    app.stage.borrow_mut().await_rider().unwrap();
    let (rooms, settings) = (ui.global::<ui::Rooms>(), ui.global::<ui::Settings>());
    rooms.invoke_go(ui::Room::Settings);
    pictures(&paper, 0.5);
    assert!(ui.get_scene() == ui::Scene::Settings && pictures(&paper, 1.) == 0.);
    // the values in a list are live
    settings.invoke_open(ui::Source::Heart);
    let live = pictures(&paper, 3.);
    assert!((0.3..5.).contains(&live), "{live} pictures a second");
    settings.invoke_back();
    assert!(!settings.get_heart().open && ui.get_scene() == ui::Scene::Settings);
    // another rider takes his place without a press more
    settings.invoke_choose_rider(1);
    assert!(pictures(&paper, 3.) > 0.);
    settings.invoke_choose_motion(1);
    settings.invoke_back();
    assert!(ui.get_scene() == ui::Scene::First);
    ui.global::<ui::First>().invoke_start();
    pictures(&paper, 1.);
    let still = pictures(&paper, 3.);
    assert!(ui.get_scene() == ui::Scene::Ride);
    assert!((1. ..8.).contains(&still), "{still} pictures a second");
}

#[test]
#[ignore = "needs a graphics card, and is meant for a release build"]
fn calendar_and_progress_never_wait_and_cost_nothing() {
    let folder = Folder::new("days");
    let store = || takeapull_store::Store::open(&*folder);
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 23);
    crate::season::fill(&store().unwrap(), today.unwrap()).unwrap();
    let (paper, ui) = Paper::new([1600, 1000], 2.).unwrap();
    let world = World {
        own: Own::new(store()),
        diary: Diary::new(store().ok(), today),
        ..world()
    };
    let _app = App::new(&ui, world, None, None);
    paper.draw().unwrap();
    let time = |what: &dyn Fn()| {
        let begins = Instant::now();
        what();
        paper.draw().unwrap();
        paper.finish().unwrap();
        1e3 * begins.elapsed().as_secs_f64()
    };
    let calendar = ui.global::<ui::Calendar>();
    let opened = time(&|| ui.global::<ui::Rooms>().invoke_go(ui::Room::Calendar));
    let further = time(&|| calendar.invoke_go(-1));
    let weeks: Vec<_> = (0..11)
        .map(|_| time(&|| calendar.invoke_page(-1)))
        .collect();
    let most = weeks.into_iter().fold(0., f64::max);
    println!("opened in {opened:.1} ms, a day in {further:.1}, a week in at most {most:.1}");
    assert!(ui.get_scene() == ui::Scene::Calendar && opened < 250. && further < 16.);
    pictures(&paper, 0.3);
    assert!(pictures(&paper, 2.) == 0.);
    let opened = time(&|| ui.global::<ui::Rooms>().invoke_go(ui::Room::Progress));
    let further = time(&|| ui.global::<ui::Progress>().invoke_go(1));
    println!("progress opened in {opened:.1} ms, a time further in {further:.1}");
    assert!(ui.get_scene() == ui::Scene::Progress && opened < 250. && further < 16.);
    pictures(&paper, 0.3);
    assert!(pictures(&paper, 2.) == 0.);
}

#[test]
#[ignore = "needs a graphics card"]
fn a_sleeping_trainer_costs_nothing_and_the_ride_begins_once_it_is_awake() {
    let folder = Folder::new("new");
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let world = World {
        devices: Devices::Script(Box::new(Scripted::new(
            AdapterState::On,
            &["trainer:new@4", "heart:nobody"].map(|own| own.parse().unwrap()),
        ))),
        own: Own::new(takeapull_store::Store::open(&*folder)),
        ..world()
    };
    let app = App::new(&ui, world, None, Some(Kind::Full));
    app.give(paper.card().clone(), Who::Her);
    app.stage.borrow_mut().await_rider().unwrap();
    let key = |text: SharedString| {
        let window = ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text });
    };
    // the key that ends the title begins no ride
    pictures(&paper, 0.2);
    key(Key::Return.into());
    pictures(&paper, 0.5);
    assert!(ui.get_scene() == ui::Scene::Launch && pictures(&paper, 1.5) == 0.);
    key(Key::Return.into());
    pictures(&paper, 2.5);
    let launch = ui.global::<ui::Launch>();
    assert!(launch.get_awake() && ui.get_scene() == ui::Scene::Launch);
    let moving = pictures(&paper, 2.);
    assert!((29. ..31.).contains(&moving), "{moving} pictures a second");
    key(Key::Return.into());
    pictures(&paper, 0.1);
    assert!(ui.get_scene() == ui::Scene::Ride);
    app.stage.borrow_mut().close();
    let own = Own::new(takeapull_store::Store::open(&*folder));
    assert!(!own.is_new() && own.ftp() == 200);
}

/// `size` and `scale`: that of the window of the design, and of screens that a window may fill.
fn rides_without_a_card(size: [u32; 2], scale: f32) {
    let (paper, ui) = Paper::by_processor(size, scale).unwrap();
    // a step ends in the middle of it
    let app = App::new(&ui, world(), Some(2036.), None);
    app.draw_alone(Inputs::new(&[]));
    pictures(&paper, 1.);
    let riding = ui.global::<ui::Riding>();
    let (time, begins) = (riding.get_time(), Instant::now());
    let rider = riding.get_rider();
    let draw = || {
        let drawn = Instant::now();
        paper.draw().unwrap();
        1e3 * drawn.elapsed().as_secs_f64()
    };
    let (mut costs, mut changes, mut last) = (Vec::new(), 0, time);
    while begins.elapsed().as_secs() < 10 {
        platform::update_timers_and_animations();
        if riding.get_time() != last {
            (last, changes) = (riding.get_time(), changes + 1);
        }
        if paper.wishes() > 0 {
            costs.push(draw());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    costs.sort_by(f64::total_cmp);
    let (count, most) = (costs.len(), costs.last().unwrap());
    paper.draw_all();
    let whole = draw();
    println!(
        "{size:?} at {scale}: {count} pictures in 10 s, half of them in {:.1} ms and all in {most:.1} ms, a whole one in \
         {whole:.0} ms",
        costs[count / 2]
    );
    // the small line of the cadence goes to the left by one pixel after the other
    assert!((9..=11).contains(&changes) && count < 100, "{changes}");
    // there is a rider if there is anything that can draw him, and he never moves
    let has_card = paper.card.is_some();
    assert_eq!(riding.get_rider().size().width > 0, has_card);
    assert!(riding.get_rider() == rider);
}

#[test]
#[ignore = "takes a while, and is meant for a release build"]
fn without_a_graphics_card_the_numbers_are_on_time_and_the_rider_sits_still() {
    for (size, scale) in [
        ([1600, 1000], 2.),
        ([1920, 1080], 1.),
        ([2560, 1440], 1.),
        ([1920, 1080], 2.),
    ] {
        // Slint has one window in a thread
        let rides = move || rides_without_a_card(size, scale);
        std::thread::spawn(rides).join().unwrap();
    }
}

/// The middle of a key in the design, clicked where it is in this window.
fn click(ui: &ui::App, [width, height]: [f32; 2], [x, y]: [f32; 2]) {
    let px = (width / 1600.).min(height / 1000.);
    let position = LogicalPosition::new(
        (width - 1600. * px) / 2. + x * px,
        (height - 1000. * px) / 2. + y * px,
    );
    let button = PointerEventButton::Left;
    for own in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(own);
    }
}

#[test]
fn a_click_hits_what_is_seen_however_small_the_window_is() {
    let hits = |size: [u32; 2]| {
        let (paper, ui) = Paper::by_processor(size, 1.5).unwrap();
        let app = App::new(&ui, world(), None, None);
        let size = size.map(|side| side as f32);
        let mut seen = Vec::new();
        for x in [640., 800., 953., 523.] {
            click(&ui, size, [x, 70.]);
            app.frame();
            paper.draw().unwrap();
            seen.push(ui.get_scene());
        }
        use ui::Scene::*;
        assert!(seen == [Calendar, Progress, Settings, First], "{seen:?}");
        // "Start", at the lower edge
        assert!(!app.stage.borrow().rides());
        click(&ui, size, [1512., 870.]);
        app.frame();
        assert!(app.stage.borrow().rides(), "{size:?}");
    };
    // the platform of Slint belongs to a thread
    std::thread::scope(|scope| {
        let small = [[878, 408], [928, 436], [965, 521]];
        let others = [[1000, 600], [1000, 616], [1280, 680], [1600, 1000]];
        for size in small.into_iter().chain(others) {
            scope.spawn(move || hits(size)).join().unwrap();
        }
    });
}

#[test]
fn a_desktop_of_linux_finds_the_app_and_its_icon() {
    let own = concat!(env!("CARGO_MANIFEST_DIR"), "/linux/");
    let file = std::fs::read_to_string(format!("{own}{NAME}.desktop")).unwrap();
    let says = |key: &str, what: &str| file.lines().any(|line| line == format!("{key}={what}"));
    assert!(says("Icon", NAME) && says("StartupWMClass", NAME));
    assert!(says("Exec", env!("CARGO_BIN_NAME")));
    assert!(std::path::Path::new(&format!("{own}{NAME}.svg")).exists());
}

#[test]
fn a_mac_knows_the_app_by_the_same_name() {
    let own = concat!(env!("CARGO_MANIFEST_DIR"), "/macos/Info.plist");
    let file = std::fs::read_to_string(own).unwrap();
    let (_, after) = file.split_once("<key>CFBundleIdentifier</key>").unwrap();
    let said = after.trim_start().lines().next();
    assert_eq!(said, Some(format!("<string>{NAME}</string>").as_str()));
}

#[test]
fn a_window_has_no_least_size_before_its_screen_is_known() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let least = || [ui.get_least_width(), ui.get_least_height()];
    // Slint makes the window with this one if nothing smaller is said in time
    assert_eq!(least(), [1000., 600.]);
    let asked = [1600., 1000.];
    open_as(&ui, &Opening::before(asked));
    assert_eq!(least(), [1., 1.]);
    open_as(&ui, &Opening::new(asked, [960., 540.]));
    assert_eq!(least(), [928., 436.]);
    open_as(&ui, &Opening::anywhere(asked));
    assert_eq!(least(), [1000., 600.]);
}

#[test]
fn a_window_stays_as_long_as_a_question_stands_over_it() {
    use slint::winit_030::winit::event::WindowEvent;
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let app = App::new(&ui, world(), None, None);
    let closes = || app.notice(&WindowEvent::CloseRequested);
    assert!(matches!(closes(), EventResult::Propagate));
    app.asking.set(true);
    assert!(matches!(closes(), EventResult::PreventDefault));
    // the app ends all the same if somebody asks it to from outside, and the question goes with it
    app.leave();
    assert!(!app.asking.get() && matches!(closes(), EventResult::Propagate));
}
