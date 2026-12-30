//! What somebody means with a key, on whatever layout.
//!
//! Slint hands over what the layout writes: on a Russian one that is у for the key with the E, and on a French one the digits
//! are written with Shift. A Latin letter is believed, so on AZERTY and QWERTZ a key is where its letter is. Any other letter
//! stands for the Latin one at its place, and where the app waits for a digit so does everything in the upper row. All this can
//! be done because the app has no field for a text, only for numbers.
//!
//! Slint knows of a modifier only what its own key says. Software that sends keys on a Mac, such as a keyboard on the screen,
//! may leave that key out, and only say with another one that Cmd is held.
use super::App;
use crate::ui;
use slint::{
    ComponentHandle,
    platform::{Key as Named, WindowEvent},
    winit_030::{
        EventResult,
        winit::{
            event::{ElementState, KeyEvent},
            keyboard::{
                Key,
                KeyCode::{self, *},
                ModifiersState, NamedKey, PhysicalKey,
            },
        },
    },
};
use std::cell::Cell;

const DIGITS: [KeyCode; 10] = [
    Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
];
const LETTERS: [KeyCode; 26] = [
    KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP,
    KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
];

/// What winit and Slint call the modifiers of a Mac.
const MODIFIERS: [(NamedKey, ModifiersState, Named); 4] = [
    (NamedKey::Super, ModifiersState::SUPER, Named::Control),
    (NamedKey::Control, ModifiersState::CONTROL, Named::Meta),
    (NamedKey::Shift, ModifiersState::SHIFT, Named::Shift),
    (NamedKey::Alt, ModifiersState::ALT, Named::Alt),
];

/// The modifiers that are held, and those of them that Slint has heard of.
#[derive(Default)]
pub struct Modifiers {
    held: Cell<ModifiersState>,
    heard: Cell<ModifiersState>,
}

impl Modifiers {
    /// The system says which ones are held now. Slint lets go of all others by itself.
    pub(super) fn hold(&self, held: ModifiersState) {
        self.held.set(held);
        self.heard.set(self.heard.get() & held);
    }

    /// Slint is about to hear that this key is pressed. Before that it hears of every modifier that is held without a key of its
    /// own, and those are returned.
    pub(super) fn complete(&self, ui: &ui::App, pressed: &Key) -> ModifiersState {
        let own = MODIFIERS.iter().find(|own| *pressed == Key::Named(own.0));
        let lacks = match own {
            Some(_) => ModifiersState::empty(),
            None => self.held.get() - self.heard.get(),
        };
        let own = own.map_or(lacks, |own| own.1);
        self.heard.set(self.heard.get() | own);
        for (.., name) in MODIFIERS.iter().filter(|own| lacks.contains(own.1)) {
            let text = (*name).into();
            ui.window().dispatch_event(WindowEvent::KeyPressed { text });
        }
        lacks
    }
}

/// What the key stands for in place of what the layout writes with it. `digits`: the app waits for one.
pub(super) fn meant(writes: &Key, place: PhysicalKey, digits: bool) -> Option<char> {
    let written = match writes {
        Key::Character(own) => own.as_str(),
        // it writes nothing before the next letter
        Key::Dead(_) => "",
        _ => return None,
    };
    let at = |row: &[KeyCode]| {
        (0u8..)
            .zip(row)
            .find(|own| place == *own.1)
            .map(|own| own.0)
    };
    if let Some(digit) = at(&DIGITS) {
        let is_digit = written.starts_with(|own: char| own.is_ascii_digit());
        return (digits && !is_digit).then_some(char::from(b'0' + digit));
    }
    let is_of_other_script = |own: char| own.is_alphabetic() && !is_latin(own);
    let foreign = !written.is_empty() && written.chars().all(is_of_other_script);
    at(&LETTERS)
        .filter(|_| foreign)
        .map(|own| char::from(b'a' + own))
}

/// Of a letter, with all that the languages of Europe have over and under one.
fn is_latin(letter: char) -> bool {
    letter.is_ascii() || matches!(letter, '\u{aa}'..='\u{2ff}' | '\u{1e00}'..='\u{1eff}')
}

/// Whether a key stops the check of the trainer, also one that Slint never hears of: a sign that waits for a letter, or one
/// that writes nothing at all. Not one that is only held with others, and none that is for the window.
pub(super) fn stops(writes: &Key, place: PhysicalKey, held: ModifiersState) -> bool {
    // the letter counts and not its place, as in `meant`. With Ctrl it may be a sign that nobody sees
    let is_f = match writes {
        Key::Character(own) => matches!(own.as_str(), "f" | "F" | "\u{6}"),
        _ => false,
    };
    let is_f = is_f || meant(writes, place, false) == Some('f');
    let fills = is_f && held.contains(ModifiersState::SUPER | ModifiersState::CONTROL);
    let is_held = matches!(
        writes,
        Key::Named(
            NamedKey::Alt
                | NamedKey::AltGraph
                | NamedKey::CapsLock
                | NamedKey::Control
                | NamedKey::Fn
                | NamedKey::FnLock
                | NamedKey::Hyper
                | NamedKey::Meta
                | NamedKey::NumLock
                | NamedKey::ScrollLock
                | NamedKey::Shift
                | NamedKey::Super
                | NamedKey::Symbol
                | NamedKey::SymbolLock
        )
    );
    !fills && !is_held && *writes != Key::Named(NamedKey::F11)
}

/// Lets Slint hear what the key stands for, if that is something else than what it writes.
pub(super) fn say(
    ui: &ui::App,
    writes: &Key,
    place: PhysicalKey,
    state: ElementState,
    repeat: bool,
) -> EventResult {
    // the ride has signs for the scale, and on some layouts they are in the upper row: there a sign is a sign
    let digits = ui.get_scene() != ui::Scene::Ride;
    let Some(own) = meant(writes, place, digits) else {
        return EventResult::Propagate;
    };
    let text = own.into();
    ui.window().dispatch_event(match state {
        ElementState::Released => WindowEvent::KeyReleased { text },
        ElementState::Pressed if repeat => WindowEvent::KeyPressRepeated { text },
        ElementState::Pressed => WindowEvent::KeyPressed { text },
    });
    EventResult::PreventDefault
}

/// The only way in which a key stops the check. `held`: the modifiers.
pub(super) fn stop_by_key(ui: &ui::App, writes: &Key, place: PhysicalKey, held: ModifiersState) {
    let check = ui.global::<ui::Check>();
    let rides = ui.get_scene() == ui::Scene::Check && check.get_page() == ui::CheckPage::Ride;
    if rides && stops(writes, place, held) {
        check.invoke_stop();
    }
}

impl App {
    pub(super) fn notice_key(&self, own: &KeyEvent) -> EventResult {
        let ui = self.ui.upgrade();
        ui.map_or(EventResult::Propagate, |ui| {
            if own.state.is_pressed() {
                self.modifiers.complete(&ui, &own.logical_key);
                if !own.repeat {
                    let held = self.modifiers.held.get();
                    stop_by_key(&ui, &own.logical_key, own.physical_key, held);
                }
            }
            say(
                &ui,
                &own.logical_key,
                own.physical_key,
                own.state,
                own.repeat,
            )
        })
    }
}
