//! Full screen as the rider has it: how the app begins, who changes that, and the way out.
use super::{
    filling::Says,
    tests::{pictures, world},
    *,
};
use crate::{headless::Paper, own::Own, scratch};
use clap::Parser;
use slint::{
    LogicalPosition, SharedString,
    platform::{self, Key, PointerEventButton},
};
use takeapull_store::Store;

fn begins(line: &str, store: &Store) -> Frame {
    let args = Args::parse_from(format!("gui {line}").split_whitespace());
    let mut own = Own::new(Ok(store.clone()));
    let frame = frame(&args, &mut own);
    own.write();
    frame
}

/// A window whose rider has ridden before and has his files here.
fn window(ui: &ui::App, store: &Store, at: Option<f64>) -> Rc<App> {
    store.update_settings(|own| own.ftp_w = Some(250)).unwrap();
    let world = World {
        own: Own::new(Ok(store.clone())),
        ..world()
    };
    let app = App::new(ui, world, at, None);
    app.filling.says.set(Some(WINDOW));
    app
}

/// What the system may say of a window: that it is one, that it fills the screen as the app does it, and that somebody has
/// pressed the green button of a Mac.
const WINDOW: Says = Says {
    fills: false,
    by_button: false,
};
const OURS: Says = Says {
    fills: true,
    by_button: false,
};
const BY_BUTTON: Says = Says {
    fills: true,
    by_button: true,
};

/// The keys of this system for it.
fn press(ui: &ui::App) {
    let keys: Vec<SharedString> = match cfg!(target_os = "macos") {
        true => vec![Key::Control.into(), Key::Meta.into(), "f".into()],
        false => vec![Key::F11.into()],
    };
    for text in keys.iter().cloned() {
        let pressed = platform::WindowEvent::KeyPressed { text };
        ui.window().dispatch_event(pressed);
    }
    for text in keys.into_iter().rev() {
        let released = platform::WindowEvent::KeyReleased { text };
        ui.window().dispatch_event(released);
    }
}

fn click(ui: &ui::App, x: f32, y: f32) {
    let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
    for event in [
        platform::WindowEvent::PointerMoved { position },
        platform::WindowEvent::PointerPressed { position, button },
        platform::WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
}

#[test]
fn the_first_start_fills_the_screen_and_the_next_one_is_as_it_was_left() {
    let store = scratch::store("begins");
    let screen = Some(Fills::Screen);
    let first = begins("", &store);
    assert_eq!((first.size, first.place), ([1600, 1000], None));
    assert_eq!(first.fills, screen);
    // whoever tries something out is not surprised, and says what he wants to see
    for line in ["--data x", "--window", "--size 1280x800"] {
        assert_eq!(begins(line, &store).fills, None, "{line}");
    }
    assert_eq!(begins("--data x --full-screen", &store).fills, screen);
    assert_eq!(begins("--size 1280x800", &store).size, [1280, 800]);
    // none of that is a choice
    assert_eq!(store.settings().unwrap(), Default::default());

    let window = WindowFrame {
        size: [1200, 750],
        place: Some([-40, 90]),
    };
    let leave = |own: &mut takeapull_store::Settings| {
        (own.full_screen, own.window) = (Some(false), Some(window));
    };
    store.update_settings(leave).unwrap();
    for line in ["", "--data x"] {
        let own = begins(line, &store);
        assert_eq!((own.size, own.place), (window.size, window.place));
        assert_eq!(own.fills, None);
    }
    let own = begins("--full-screen", &store);
    assert_eq!((own.size, own.fills), (window.size, screen));
    let own = begins("--size 1280x800", &store);
    assert_eq!((own.size, own.place), ([1280, 800], None));
}

#[test]
fn what_is_chosen_in_one_window_is_so_in_the_folder_of_the_other() {
    let store = scratch::store("handed");
    let chosen = || store.settings().unwrap().full_screen;
    let own = begins("--anew --size 1512x982 --place 0,0 --fills screen", &store);
    assert_eq!((own.fills, own.place), (Some(Fills::Screen), Some([0, 0])));
    // the other window was a window, or was not, and nobody had chosen that
    assert_eq!(begins("--anew --size 1200x750", &store).fills, None);
    assert_eq!(chosen(), None);
    assert!(begins("--anew --size 1200x750 --chosen", &store).chosen);
    assert_eq!(chosen(), Some(false));
    begins("--anew --fills screen", &store);
    assert_eq!(chosen(), Some(false));
    begins("--anew --fills screen --chosen", &store);
    assert_eq!(chosen(), Some(true));
}

#[test]
fn the_keys_change_it_everywhere_and_escape_never_does() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let store = scratch::store("keys");
    let _app = window(&ui, &store, None);
    ui.show().unwrap();
    pictures(&paper, 0.1);
    let own = ui.global::<ui::FullScreen>();
    assert!(!own.get_on());
    press(&ui);
    pictures(&paper, 0.1);
    assert!(own.get_on() && ui.window().is_fullscreen());
    let escape = || {
        let text = SharedString::from(Key::Escape);
        ui.window()
            .dispatch_event(platform::WindowEvent::KeyPressed { text });
    };
    for room in [ui::Room::Settings, ui::Room::Calendar, ui::Room::Progress] {
        ui.global::<ui::Rooms>().invoke_go(room);
        pictures(&paper, 0.1);
        escape();
        pictures(&paper, 0.1);
        assert!(ui.get_scene() == ui::Scene::First && own.get_on());
    }
    // written like any other choice, with the window that it was before
    pictures(&paper, 0.8);
    let settings = store.settings().unwrap();
    assert_eq!(settings.full_screen, Some(true));
    assert_eq!(settings.window.unwrap().size, [1000, 600]);
    press(&ui);
    pictures(&paper, 0.8);
    assert!(!own.get_on() && !ui.window().is_fullscreen());
    assert_eq!(store.settings().unwrap().full_screen, Some(false));
}

#[test]
fn the_ride_has_the_keys_and_no_key_to_quit() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let app = window(&ui, &scratch::store("riding"), Some(60.));
    ui.show().unwrap();
    pictures(&paper, 0.1);
    press(&ui);
    pictures(&paper, 0.1);
    assert!(app.fills_screen() && ui.get_scene() == ui::Scene::Ride);
    click(&ui, 980., 20.);
    ui.global::<ui::FullScreen>().invoke_quit();
    pictures(&paper, 0.2);
    assert!(ui.window().is_visible() && ui.get_scene() == ui::Scene::Ride);
}

#[test]
fn the_switch_in_the_settings_says_what_the_window_does() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = scratch::store("switch");
    let app = window(&ui, &store, None);
    ui.show().unwrap();
    ui.global::<ui::Rooms>().invoke_go(ui::Room::Settings);
    pictures(&paper, 0.1);
    let own = ui.global::<ui::FullScreen>();
    let chosen = || {
        use slint::Model;
        let all: Vec<_> = own.get_switches().iter().map(|own| own.chosen).collect();
        all.iter().position(|own| *own).unwrap()
    };
    assert_eq!(chosen(), 1);
    let places = ui.global::<ui::SettingsLayout>();
    let (x, y) = (places.get_full_screen().x, places.get_switches());
    click(&ui, x + 20., y + 20.);
    pictures(&paper, 0.1);
    assert!(chosen() == 0 && app.fills_screen());
    pictures(&paper, 0.9);
    assert_eq!(store.settings().unwrap().full_screen, Some(true));
    // it follows a desktop that has changed the window
    app.filling.says.set(Some(WINDOW));
    pictures(&paper, 0.5);
    assert!(chosen() == 1 && !app.fills_screen());
    click(&ui, x + 80., y + 20.);
    pictures(&paper, 0.9);
    assert!(chosen() == 1 && !app.fills_screen());
    assert_eq!(store.settings().unwrap().full_screen, Some(false));
}

#[test]
fn the_green_button_of_a_mac_is_a_choice_both_ways() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let store = scratch::store("button");
    let app = window(&ui, &store, None);
    ui.show().unwrap();
    pictures(&paper, 0.3);
    for (says, chosen) in [(BY_BUTTON, true), (WINDOW, false)] {
        app.filling.says.set(Some(says));
        pictures(&paper, 0.9);
        assert_eq!(app.fills_screen(), chosen);
        assert_eq!(store.settings().unwrap().full_screen, Some(chosen));
    }
}

/// How the app may end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Cross,
    Key,
    Signal,
    /// By Cmd and Q, or because the rider logs out. The system ends the program right after this.
    Quit,
}

/// One start after another in the same folder, in which nobody chooses anything. `says`: how the window is for the system.
fn nobody_chooses(says: Says, end: End) {
    let case = format!("{says:?}, {end:?}");
    let store = scratch::store(&format!("nobody-{}-{}-{end:?}", says.fills, says.by_button));
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let app = window(&ui, &store, None);
    let is_kept = |when: &str| {
        let kept = store.settings().unwrap().full_screen;
        assert_eq!(kept, None, "{case}: {when}");
    };
    // the start: the window is not there yet, then it is, and the app fills the screen with it
    app.filling.says.set(None);
    let frame = WindowFrame {
        size: [1000, 600],
        place: None,
    };
    app.begin_filling(&ui, says.fills.then_some(Fills::Screen), frame);
    ui.show().unwrap();
    pictures(&paper, 0.4);
    app.begun();
    app.filling.says.set(Some(says));
    app.filling.know_button(says.by_button);
    pictures(&paper, 0.4);
    assert_eq!(app.fills_screen(), says.fills, "{case}");
    // the question about Bluetooth, or another program, and back
    for event in [
        WindowEvent::Focused(false),
        WindowEvent::Occluded(true),
        WindowEvent::Occluded(false),
        WindowEvent::Focused(true),
    ] {
        app.notice(&event);
        pictures(&paper, 0.3);
    }
    // a question of the app
    app.step_aside();
    pictures(&paper, 0.3);
    app.step_back();
    pictures(&paper, 0.3);
    app.filling.says.set(Some(says));
    pictures(&paper, 0.8);
    is_kept("in front of the rider");
    match end {
        End::Cross => {
            // the app hears of it first, and then Slint
            app.notice(&WindowEvent::CloseRequested);
            let closes = platform::WindowEvent::CloseRequested;
            ui.window().dispatch_event(closes);
        }
        End::Key => app.quit(),
        End::Signal => {
            app.ended.by(By::Signal);
            crate::leave::close(&ui);
        }
        End::Quit => {}
    }
    // Slint gives the window away, and knows nothing of the full screen that the app has on a Mac. The loop goes round once
    // more all the same.
    if end != End::Quit {
        let begins = Instant::now();
        while ui.window().is_visible() {
            assert!(begins.elapsed().as_secs() < 10, "{case}: it stays for ever");
            pictures(&paper, 0.01);
        }
        app.filling.says.set(None);
        ui.window().set_fullscreen(false);
        pictures(&paper, 0.6);
    }
    app.leave_and(|own| panic!("{own}"), |own| panic!("{own}"));
    let by = match end {
        End::Cross => By::Window,
        End::Key => By::Key,
        End::Signal => By::Signal,
        End::Quit => By::Quit,
    };
    assert_eq!(app.ended.who(), Some(by), "{case}");
    is_kept("at the end");
    // so the next one begins like the first
    assert_eq!(begins("", &store).fills, Some(Fills::Screen), "{case}");
}

#[test]
fn a_desktop_that_changes_the_window_is_followed_and_not_remembered() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let store = scratch::store("desktop");
    let app = window(&ui, &store, None);
    ui.show().unwrap();
    for own in [OURS, WINDOW, OURS] {
        app.filling.says.set(Some(own));
        pictures(&paper, 0.9);
        assert_eq!(app.fills_screen(), own.fills);
        assert_eq!(store.settings().unwrap().full_screen, None);
    }
}

#[test]
fn only_what_somebody_has_chosen_is_remembered() {
    let ends = [End::Cross, End::Key, End::Signal, End::Quit];
    let all = [OURS, BY_BUTTON, WINDOW].map(|says| ends.map(|end| (says, end)));
    // Slint has one window in a thread
    let all = all.concat().into_iter();
    let all: Vec<_> = all
        .map(|(says, end)| std::thread::spawn(move || nobody_chooses(says, end)))
        .collect();
    let failed = all.into_iter().filter_map(|own| own.join().err()).count();
    assert_eq!(failed, 0, "of 12");
}

#[test]
fn the_key_to_quit_closes_the_window_in_the_usual_way() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = scratch::store("quits");
    let app = window(&ui, &store, None);
    ui.show().unwrap();
    pictures(&paper, 0.1);
    // a window with a frame has a cross
    click(&ui, 1590., 6.);
    pictures(&paper, 0.1);
    assert!(ui.window().is_visible());
    app.choose_filling(true);
    pictures(&paper, 0.1);
    // a question comes first
    app.asking.set(true);
    click(&ui, 1572., 28.);
    pictures(&paper, 0.1);
    assert!(ui.window().is_visible());
    assert_eq!(app.ended.who(), None, "it stays");
    app.asking.set(false);
    // up to the corner of the screen
    click(&ui, 1599., 1.);
    let begins = Instant::now();
    while ui.window().is_visible() {
        assert!(begins.elapsed().as_secs() < 10, "the window stays for ever");
        pictures(&paper, 0.05);
    }
    app.leave_and(|own| panic!("{own}"), |own| panic!("{own}"));
    assert_eq!(app.ended.who(), Some(By::Key));
    assert_eq!(store.settings().unwrap().full_screen, Some(true));
}

#[test]
fn it_steps_aside_for_a_question_and_that_is_no_choice() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let store = scratch::store("aside");
    let app = window(&ui, &store, None);
    ui.show().unwrap();
    app.choose_filling(true);
    pictures(&paper, 0.8);
    app.step_aside();
    pictures(&paper, 0.8);
    assert!(!ui.window().is_fullscreen() && !app.fills_screen());
    // the dialog for files is still there
    app.files.choosing.set(true);
    app.step_back();
    assert!(!app.fills_screen());
    app.files.choosing.set(false);
    app.step_back();
    pictures(&paper, 0.3);
    assert!(ui.window().is_fullscreen() && app.fills_screen());
    // whoever changes it meanwhile has chosen, and nothing goes back
    app.step_aside();
    app.choose_filling(false);
    app.step_back();
    pictures(&paper, 0.8);
    assert!(!app.fills_screen());
    assert_eq!(store.settings().unwrap().full_screen, Some(false));
}
