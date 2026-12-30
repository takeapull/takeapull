//! The mouse pointer. Whoever rides has no hand for it, and after a click on "Start" it would lie on the workout until the end.
//! So it goes when nobody uses the mouse, and is there again with the first move.
//!
//! Slint shows one again only when the mouse has moved to something with another pointer, so nothing here gets in its way.
use super::App;
use slint::{
    ComponentHandle,
    winit_030::{
        WinitWindowAccessor,
        winit::{dpi::PhysicalPosition, event::WindowEvent},
    },
};
use std::{cell::Cell, time::Duration};

/// So long after the mouse was used the pointer is still there.
const STAYS: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Pointer {
    /// Where the system saw it last.
    at: Cell<Option<PhysicalPosition<f64>>>,
    /// When the mouse was used last.
    used: Cell<Duration>,
    is_hidden: Cell<bool>,
}

impl Pointer {
    /// Whether this tells that somebody uses the mouse now. A system may also say where a pointer at rest is, for example
    /// because it has just been hidden.
    fn hears(&self, event: &WindowEvent, now: Duration) -> bool {
        let is_used = match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.at.replace(Some(*position)) != Some(*position)
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => true,
            _ => false,
        };
        if is_used {
            self.used.set(now);
        }
        is_used
    }

    /// Whether it is to be seen. `rides`: nothing on the screen waits for a hand.
    fn shows(&self, rides: bool, now: Duration) -> bool {
        !rides || now < self.used.get() + STAYS
    }
}

impl App {
    pub(super) fn notice_pointer(&self, event: &WindowEvent) {
        if self.pointer.hears(event, self.begins.elapsed()) {
            self.show_pointer(true);
        }
    }

    /// With every picture, because a pause begins without the mouse as well.
    pub(super) fn look_at_pointer(&self, rides: bool, now: Duration) {
        self.show_pointer(self.pointer.shows(rides, now));
    }

    fn show_pointer(&self, shows: bool) {
        if self.pointer.is_hidden.replace(!shows) != shows {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.window()
                .with_winit_window(|own| own.set_cursor_visible(shows));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        headless::Paper,
        ui,
        window::tests::{pictures, world},
    };
    use slint::winit_030::winit::event::{DeviceId, ElementState, MouseButton};

    fn moved(x: f64) -> WindowEvent {
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(x, 500.),
        }
    }

    #[test]
    fn it_goes_when_nobody_uses_the_mouse_and_only_in_a_ride() {
        let own = Pointer::default();
        let at = Duration::from_secs_f64;
        assert!(own.hears(&moved(300.), at(10.)));
        let shows = |rides, second| own.shows(rides, at(second));
        assert_eq!([11.9, 12.].map(|now| shows(true, now)), [true, false]);
        assert!(shows(false, 100.));
        // the system says once more where it is, and that is no move
        assert!(!own.hears(&moved(300.), at(13.)) && !shows(true, 13.));
        assert!(own.hears(&moved(301.), at(14.)) && shows(true, 15.9));
        assert!(!own.hears(&WindowEvent::Focused(true), at(20.)) && !shows(true, 20.));
        // nor is a click one, but somebody has the mouse in hand
        let click = WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        };
        assert!(own.hears(&click, at(30.)) && shows(true, 31.));
    }

    #[test]
    fn it_is_gone_in_the_ride_and_there_on_every_pause() {
        let (paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
        let riding = ui.global::<ui::Riding>();
        let app = App::new(&ui, world(), Some(1943.), None);
        app.stage.borrow_mut().await_rider().unwrap();
        let is_hidden = || app.pointer.is_hidden.get();
        // a slow computer needs its time for a picture
        let comes_to = |hidden: bool, paused: bool| {
            (0..50).any(|_| {
                pictures(&paper, 0.1);
                is_hidden() == hidden && riding.get_paused() == paused
            })
        };
        assert!(comes_to(true, false) && ui.get_scene() == ui::Scene::Ride);
        riding.invoke_pause();
        assert!(comes_to(false, true));
        ui.global::<ui::Pause>().invoke_go_on();
        assert!(comes_to(true, false));
        app.notice_pointer(&moved(300.));
        assert!(!is_hidden());
        pictures(&paper, 0.1);
        assert!(!is_hidden(), "somebody has just moved it");
    }
}
