//! Every key that a screen names, on the layouts that people have.
use super::{
    keys::{meant, say, stop_by_key, stops},
    tests::pictures,
    *,
};
use crate::headless::Paper;
use slint::{
    LogicalPosition, SharedString,
    platform::{Key as Named, PointerEventButton, WindowEvent as Own},
    winit_030::winit::{
        event::ElementState,
        keyboard::{Key, KeyCode, KeyCode::*, ModifiersState, NamedKey, NativeKey},
    },
};
// and not the key Fn
use std::{collections::BTreeSet, ops::Fn};

/// The letters that a screen listens to, and where they are on QWERTY.
const LETTERS: [(&str, KeyCode); 8] = [
    ("e", KeyE),
    ("f", KeyF),
    ("o", KeyO),
    ("r", KeyR),
    ("s", KeyS),
    ("t", KeyT),
    ("n", KeyN),
    ("y", KeyY),
];
const UPPER_ROW: [KeyCode; 10] = [
    Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
];

fn key(writes: &str) -> Key {
    Key::Character(writes.into())
}

/// What the system says of a key, and what Slint makes of it if the app leaves it to Slint.
fn tell(ui: &ui::App, writes: &str, place: KeyCode, state: ElementState, repeat: bool) {
    let own = say(ui, &key(writes), place.into(), state, repeat);
    if matches!(own, EventResult::Propagate) {
        let text = SharedString::from(writes);
        ui.window().dispatch_event(match state {
            ElementState::Released => Own::KeyReleased { text },
            ElementState::Pressed if repeat => Own::KeyPressRepeated { text },
            ElementState::Pressed => Own::KeyPressed { text },
        });
    }
}

fn press(ui: &ui::App, writes: &str, place: KeyCode) {
    tell(ui, writes, place, ElementState::Pressed, false);
    tell(ui, writes, place, ElementState::Released, false);
}

/// Something is done while these are down.
fn with(ui: &ui::App, held: &[Named], does: impl FnOnce()) {
    let text = |own: &Named| SharedString::from(*own);
    for own in held {
        let pressed = Own::KeyPressed { text: text(own) };
        ui.window().dispatch_event(pressed);
    }
    does();
    for own in held {
        let released = Own::KeyReleased { text: text(own) };
        ui.window().dispatch_event(released);
    }
}

/// What the screens have asked for since somebody last looked.
#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<String>>>);

impl Heard {
    fn note(&self, what: &'static str) -> impl Fn() + 'static {
        let own = self.0.clone();
        move || own.borrow_mut().push(what.into())
    }

    fn take(&self) -> Vec<String> {
        self.0.take()
    }

    fn listen(&self, ui: &ui::App) {
        let first = ui.global::<ui::First>();
        first.set_other("mine".into());
        first.on_open(self.note("open"));
        first.on_remove(self.note("remove"));
        let calendar = ui.global::<ui::Calendar>();
        calendar.on_today(self.note("today"));
        calendar.on_remove(self.note("take away"));
        ui.global::<ui::FullScreen>().on_change(self.note("fill"));
        let summary = ui.global::<ui::Summary>();
        summary.on_show_file(self.note("file"));
        let own = self.0.clone();
        summary.on_choose(move |effort| own.borrow_mut().push(effort.to_string()));
        let own = self.0.clone();
        let rooms = ui.global::<ui::Rooms>();
        rooms.on_go(move |room| own.borrow_mut().push(format!("{room:?}")));
        let own = self.0.clone();
        let check = ui.global::<ui::Check>();
        check.on_stop(self.note("stop"));
        check.on_by_key(move |key| own.borrow_mut().push(format!("{key:?}")));
        let own = self.0.clone();
        let pause = ui.global::<ui::Pause>();
        pause.on_make_harder(move |by| own.borrow_mut().push(by.to_string()));
        let own = self.0.clone();
        let numbers = ui.global::<ui::Numbers>();
        numbers.on_set(move |_, to| own.borrow_mut().push(to.to_string()));
    }
}

/// `letters`: what a layout writes with E, F, O, R, S, T, N and Y, in this order.
fn every_letter_works(ui: &ui::App, heard: &Heard, name: &str, letters: [&str; 8]) {
    let [e, f, o, r, s, t, n, y] = letters;
    let go = |scene: ui::Scene| {
        ui.set_scene(scene);
        slint::platform::update_timers_and_animations();
    };
    let pause = ui.global::<ui::Pause>();
    go(ui::Scene::Ride);
    let holds = |writes: &str, place: KeyCode, is_down: &dyn Fn() -> bool| {
        tell(ui, writes, place, ElementState::Pressed, false);
        tell(ui, writes, place, ElementState::Pressed, true);
        assert!(is_down(), "{name}: {writes}");
        tell(ui, writes, place, ElementState::Released, false);
        assert!(!is_down(), "{name}: {writes}");
    };
    holds(e, KeyE, &|| pause.get_end_down());
    holds(s, KeyS, &|| pause.get_skip_down());
    go(ui::Scene::Calendar);
    press(ui, t, KeyT);
    // held down it is still said once
    tell(ui, r, KeyR, ElementState::Pressed, false);
    tell(ui, r, KeyR, ElementState::Pressed, true);
    tell(ui, r, KeyR, ElementState::Released, false);
    go(ui::Scene::Summary);
    press(ui, f, KeyF);
    go(ui::Scene::First);
    press(ui, r, KeyR);
    // Slint calls Cmd so on a Mac
    with(ui, &[Named::Control], || press(ui, o, KeyO));
    if cfg!(target_os = "macos") {
        with(ui, &[Named::Control, Named::Meta], || press(ui, f, KeyF));
        assert_eq!(heard.0.borrow_mut().pop().unwrap(), "fill", "{name}");
    }
    let check = ui.global::<ui::Check>();
    check.set_page(ui::CheckPage::Question);
    go(ui::Scene::Check);
    press(ui, y, KeyY);
    press(ui, n, KeyN);
    check.set_page(ui::CheckPage::Result);
    press(ui, r, KeyR);
    // on the bike they are keys like any other, and the window itself stops the check with them
    check.set_page(ui::CheckPage::Ride);
    press(ui, r, KeyR);
    let all = [
        "today",
        "take away",
        "file",
        "remove",
        "open",
        "Y",
        "N",
        "R",
    ];
    assert_eq!(heard.take(), all, "{name}");
}

#[test]
fn every_letter_of_a_screen_works_on_a_layout_without_latin_ones() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let heard = Heard::default();
    heard.listen(&ui);
    ui.global::<ui::Riding>().set_paused(true);
    ui.show().unwrap();
    pictures(&paper, 0.05);
    for (name, letters) in [
        ("QWERTY", ["e", "f", "o", "r", "s", "t", "n", "y"]),
        ("with Caps Lock", ["E", "F", "O", "R", "S", "T", "N", "Y"]),
        ("Russian", ["у", "а", "щ", "к", "ы", "е", "т", "н"]),
        (
            "Russian with Caps Lock",
            ["У", "А", "Щ", "К", "Ы", "Е", "Т", "Н"],
        ),
        ("Ukrainian", ["у", "а", "щ", "к", "і", "е", "т", "н"]),
        ("Bulgarian", ["е", "о", "д", "и", "я", "ш", "х", "щ"]),
        ("Greek", ["ε", "φ", "ο", "ρ", "σ", "τ", "ν", "υ"]),
        ("Hebrew", ["ק", "כ", "ם", "ר", "ד", "א", "מ", "ט"]),
        ("Arabic", ["ث", "ب", "خ", "ق", "س", "ف", "ى", "غ"]),
        (
            "Hindi",
            [
                "\u{93e}", "ि", "द", "\u{940}", "\u{947}", "\u{942}", "ल", "ब",
            ],
        ),
        (
            "Thai",
            ["\u{e33}", "ด", "น", "พ", "ห", "ะ", "\u{e37}", "\u{e31}"],
        ),
        ("Korean", ["ㄷ", "ㄹ", "ㅐ", "ㄱ", "ㄴ", "ㅅ", "ㅜ", "ㅛ"]),
        ("Japanese", ["い", "は", "ら", "す", "と", "か", "み", "ん"]),
    ] {
        every_letter_works(&ui, &heard, name, letters);
    }
}

#[test]
fn every_key_stops_the_check_but_those_that_are_only_held_or_are_for_the_window() {
    const NONE: ModifiersState = ModifiersState::empty();
    let both = ModifiersState::SUPER | ModifiersState::CONTROL;
    let named = |own| stops(&Key::Named(own), KeyA.into(), NONE);
    for own in [
        NamedKey::Escape,
        NamedKey::Space,
        NamedKey::F5,
        NamedKey::AudioVolumeUp,
    ] {
        assert!(named(own), "{own:?}");
    }
    for own in [
        NamedKey::Alt,
        NamedKey::AltGraph,
        NamedKey::CapsLock,
        NamedKey::Control,
        NamedKey::F11,
        NamedKey::Fn,
        NamedKey::NumLock,
        NamedKey::ScrollLock,
        NamedKey::Shift,
        NamedKey::Super,
    ] {
        assert!(!named(own), "{own:?}");
    }
    // one that waits for a letter, and one that nobody knows, never come to Slint
    assert!(stops(&Key::Dead(Some('^')), BracketLeft.into(), NONE));
    let unknown = Key::Unidentified(NativeKey::Unidentified);
    assert!(stops(&unknown, KeyA.into(), NONE));
    // Ctrl, Cmd and F fill the screen, on every layout: this one has its F somewhere else, and at that place another letter
    for (writes, place) in [("f", KeyY), ("F", KeyY), ("\u{6}", KeyY)] {
        assert!(!stops(&key(writes), place.into(), both), "{writes:?}");
        assert!(stops(&key(writes), place.into(), NONE), "{writes:?}");
    }
    assert!(stops(&key("u"), KeyF.into(), both));
    for writes in ["f", "а", "\u{6}"] {
        assert!(!stops(&key(writes), KeyF.into(), both), "{writes:?}");
        assert!(stops(&key(writes), KeyF.into(), NONE), "{writes:?}");
    }
    assert!(stops(&key("п"), KeyG.into(), both));
}

#[test]
fn a_key_stops_the_check_once_and_only_on_the_bike() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let heard = Heard::default();
    heard.listen(&ui);
    ui.show().unwrap();
    // as the window does it, and after that Slint hears of the key
    let strike = || {
        stop_by_key(&ui, &key("x"), KeyX.into(), ModifiersState::empty());
        press(&ui, "x", KeyX);
        heard.take()
    };
    ui.set_scene(ui::Scene::Check);
    let check = ui.global::<ui::Check>();
    check.set_page(ui::CheckPage::Ride);
    pictures(&paper, 0.05);
    assert_eq!(strike(), ["stop"]);
    check.set_page(ui::CheckPage::Question);
    pictures(&paper, 0.05);
    assert!(strike().is_empty());
    check.set_page(ui::CheckPage::Ride);
    ui.set_scene(ui::Scene::First);
    pictures(&paper, 0.05);
    assert!(strike().is_empty());
}

#[test]
fn a_latin_layout_is_believed_wherever_it_has_its_letters() {
    // what stands at the places of E, F, O, R, S, T, N and Y there: none of it is that letter only because of the place
    for (name, letters) in [
        ("AZERTY", ["e", "f", "o", "r", "s", "t", "n", "y"]),
        ("Dvorak", [".", "u", "r", "p", "o", "y", "b", "f"]),
        ("Turkish F", ["ğ", "a", "h", "ı", "i", "o", "z", "d"]),
        ("bépo", ["p", "e", "l", "o", "u", "è", "’", "^"]),
    ] {
        for ((_, place), writes) in LETTERS.iter().zip(letters) {
            let own = meant(&key(writes), (*place).into(), true);
            assert_eq!(own, None, "{name}: {writes}");
        }
    }
    // Z and Y have changed places there, and so have A and Q
    for (writes, place) in [
        ("z", KeyY),
        ("y", KeyZ),
        ("a", KeyQ),
        ("q", KeyA),
        ("é", KeyW),
    ] {
        assert_eq!(meant(&key(writes), place.into(), true), None, "{writes}");
    }
    // a sign is no letter, and neither is a key without one
    for writes in ["€", "®", "/", "'", ";"] {
        assert_eq!(meant(&key(writes), KeyE.into(), true), None, "{writes}");
    }
    let enter = Key::Named(NamedKey::Enter);
    assert_eq!(meant(&enter, KeyE.into(), true), None);
}

#[test]
fn a_digit_is_written_or_in_the_upper_row() {
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let heard = Heard::default();
    heard.listen(&ui);
    ui.show().unwrap();
    let layout = ui.global::<ui::SettingsLayout>();
    let number = layout.get_ftp();
    let at = LogicalPosition::new(number.x + 10., number.y - layout.get_number_over() / 2.);
    let efforts = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
    let rooms = ["Today", "Calendar", "Progress", "Settings"];
    let digits = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
    for (name, row) in [
        ("QWERTY", digits),
        (
            "AZERTY on a Mac",
            ["&", "é", "\"", "'", "(", "§", "è", "!", "ç", "à"],
        ),
        (
            "AZERTY",
            ["&", "é", "\"", "'", "(", "-", "è", "_", "ç", "à"],
        ),
        ("Czech", ["+", "ě", "š", "č", "ř", "ž", "ý", "á", "í", "é"]),
        (
            "Persian",
            ["۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹", "۰"],
        ),
    ] {
        let upper = || row.into_iter().zip(UPPER_ROW);
        ui.set_scene(ui::Scene::Summary);
        pictures(&paper, 0.05);
        upper().for_each(|(writes, place)| press(&ui, writes, place));
        assert_eq!(heard.take(), efforts, "{name}");
        ui.set_scene(ui::Scene::Settings);
        pictures(&paper, 0.05);
        with(&ui, &[Named::Control], || {
            upper().take(4).for_each(|own| press(&ui, own.0, own.1));
        });
        assert_eq!(heard.take(), rooms, "{name}");
        // 260, typed in the field
        let button = PointerEventButton::Left;
        for event in [
            Own::PointerMoved { position: at },
            Own::PointerPressed {
                position: at,
                button,
            },
            Own::PointerReleased {
                position: at,
                button,
            },
        ] {
            ui.window().dispatch_event(event);
        }
        for place in [1, 5, 9] {
            press(&ui, row[place], UPPER_ROW[place]);
        }
        let text = SharedString::from(Named::Return);
        ui.window().dispatch_event(Own::KeyPressed { text });
        assert_eq!(heard.take(), ["260"], "{name}");
    }
    // whoever has them with Shift or on the block beside the letters types them as ever
    ui.set_scene(ui::Scene::Summary);
    pictures(&paper, 0.05);
    press(&ui, "7", Digit7);
    press(&ui, "8", Numpad8);
    assert_eq!(heard.take(), ["7", "8"]);
}

#[test]
fn a_sign_of_the_ride_is_a_sign_wherever_a_layout_has_it() {
    let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let heard = Heard::default();
    heard.listen(&ui);
    ui.set_scene(ui::Scene::Ride);
    ui.global::<ui::Riding>().set_paused(true);
    ui.show().unwrap();
    pictures(&paper, 0.05);
    for (writes, place, by) in [
        ("-", Minus, "-1"),
        ("=", Equal, "1"),
        ("+", Equal, "1"),
        // AZERTY, Czech and German
        ("-", Digit6, "-1"),
        ("+", Digit1, "1"),
        ("=", Digit0, "1"),
        ("-", NumpadSubtract, "-1"),
    ] {
        press(&ui, writes, place);
        assert_eq!(heard.take(), [by], "{writes} at {place:?}");
    }
}

/// The keys of a Mac, as winit tells of them.
#[cfg(target_os = "macos")]
mod mac {
    use super::{super::keys::Modifiers, *};

    const NONE: ModifiersState = ModifiersState::empty();
    const COMMAND: ModifiersState = ModifiersState::SUPER;
    const BOTH: ModifiersState = COMMAND.union(ModifiersState::CONTROL);

    struct Mac {
        _paper: Paper,
        ui: ui::App,
        modifiers: Modifiers,
        heard: Heard,
    }

    impl Mac {
        fn new() -> Self {
            let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
            let heard = Heard::default();
            heard.listen(&ui);
            ui.set_scene(ui::Scene::First);
            ui.show().unwrap();
            pictures(&paper, 0.05);
            Self {
                _paper: paper,
                ui,
                modifiers: Modifiers::default(),
                heard,
            }
        }

        /// Slint lets go by itself of what is not held any more.
        fn hold(&self, held: ModifiersState) {
            self.modifiers.hold(held);
            for (own, name) in [(COMMAND, Named::Control), (BOTH - COMMAND, Named::Meta)] {
                if !held.contains(own) {
                    let text = name.into();
                    let released = Own::KeyReleased { text };
                    self.ui.window().dispatch_event(released);
                }
            }
        }

        /// The key of a modifier. What is held then is always said after it.
        fn press_modifier(&self, own: NamedKey, name: Named, held: ModifiersState) {
            let lacks = self.modifiers.complete(&self.ui, &Key::Named(own));
            assert_eq!(lacks, NONE);
            let text = name.into();
            self.ui.window().dispatch_event(Own::KeyPressed { text });
            self.hold(held);
        }

        /// What Slint had not heard of before this key, and what came of it.
        fn press(&self, writes: &str, place: KeyCode) -> (ModifiersState, Vec<String>) {
            let lacks = self.modifiers.complete(&self.ui, &key(writes));
            press(&self.ui, writes, place);
            (lacks, self.heard.take())
        }
    }

    #[test]
    fn a_modifier_that_has_no_key_of_its_own_is_heard_with_the_next_one() {
        let mac = Mac::new();
        mac.hold(BOTH);
        assert_eq!(mac.press("а", KeyF), (BOTH, vec!["fill".into()]));
        assert_eq!(mac.press("f", KeyF), (NONE, vec!["fill".into()]));
        // one of them has gone
        mac.hold(COMMAND);
        assert_eq!(mac.press("f", KeyF), (NONE, vec![]));
        assert_eq!(mac.press("o", KeyO), (NONE, vec!["open".into()]));
        mac.hold(NONE);
        assert_eq!(mac.press("o", KeyO), (NONE, vec![]));
        for (digit, place, room) in [
            ("1", Digit1, "Today"),
            ("2", Digit2, "Calendar"),
            ("3", Digit3, "Progress"),
            ("4", Digit4, "Settings"),
        ] {
            mac.hold(COMMAND);
            assert_eq!(mac.press(digit, place), (COMMAND, vec![room.into()]));
            mac.hold(NONE);
            assert_eq!(mac.press(digit, place), (NONE, vec![]));
        }
    }

    #[test]
    fn a_modifier_of_a_keyboard_is_heard_once_and_never_stays() {
        let mac = Mac::new();
        mac.press_modifier(NamedKey::Super, Named::Control, COMMAND);
        assert_eq!(mac.press("1", Digit1), (NONE, vec!["Today".into()]));
        mac.press_modifier(NamedKey::Control, Named::Meta, BOTH);
        assert_eq!(mac.press("f", KeyF), (NONE, vec!["fill".into()]));
        // away with Cmd and Tab: winit says that nothing is held, and then that the window has not got the keys any more
        mac.hold(NONE);
        let window = mac.ui.window();
        window.dispatch_event(Own::WindowActiveChanged(false));
        window.dispatch_event(Own::WindowActiveChanged(true));
        assert_eq!(mac.press("1", Digit1), (NONE, vec![]));
        // and back with Cmd still down, whose key was pressed elsewhere
        mac.hold(COMMAND);
        assert_eq!(mac.press("2", Digit2), (COMMAND, vec!["Calendar".into()]));
        mac.hold(NONE);
        assert_eq!(mac.press("2", Digit2), (NONE, vec![]));
    }
}

/// Whoever gives a screen a new letter finds it here, and tries it on the other layouts above.
#[test]
fn no_screen_has_another_letter_or_a_field_for_a_text() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/ui");
    let mut letters = BTreeSet::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|own| own != "slint") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        // nobody can type in this one
        let is_clip = path.ends_with("clip.slint");
        for field in ["TextInput", "TextEdit", "LineEdit"] {
            assert!(
                is_clip || !text.contains(field),
                "{} in {}",
                field,
                path.display()
            );
        }
        let after = text.split("text == \"").skip(1);
        let named = after.filter_map(|own| own.split_once('"')).map(|own| own.0);
        let is_letter = |own: &&str| own.len() == 1 && own.as_bytes()[0].is_ascii_alphabetic();
        letters.extend(named.filter(is_letter).map(str::to_lowercase));
    }
    let own = LETTERS.map(|own| own.0.to_owned());
    assert_eq!(letters, BTreeSet::from(own));
}
