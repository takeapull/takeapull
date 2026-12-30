//! The window that fills the screen: the switch and the keys for it, and the key to quit that it has in place of a frame.
use super::{Shown, Stage};
use crate::ui;
use slint::ComponentHandle;
use takeapull_store::WindowFrame;

#[derive(Default)]
pub(super) struct Filling {
    pub on: bool,
    /// What the rider wants, until the window has heard of it.
    wants: Option<bool>,
    quits: bool,
}

impl Stage {
    /// The window fills the screen from now on, or not any more.
    pub fn fill(&mut self, on: bool) {
        self.filling.on = on;
        self.show_filling();
    }

    pub(super) fn want_filling(&mut self, on: bool) {
        self.filling.wants = Some(on);
    }

    pub(super) fn want_to_quit(&mut self) {
        // a ride ends first, and only by its own key, and so does the check of a trainer
        self.filling.quits = self.shown != Shown::Ride && !self.is_checked();
    }

    /// What the rider has asked for. Said once.
    pub fn wants_filling(&mut self) -> Option<bool> {
        self.filling.wants.take()
    }

    pub fn wants_to_quit(&mut self) -> bool {
        std::mem::take(&mut self.filling.quits)
    }

    /// Whether the window is like this because somebody has chosen it, and not because the app begins so.
    pub fn has_chosen_to_fill(&self, on: bool) -> bool {
        self.own.settings().full_screen == Some(on)
    }

    /// For the next time. `fills`: only if the rider has chosen that now.
    pub fn keep_window(&mut self, fills: Option<bool>, window: Option<WindowFrame>) {
        self.own.change(|own| {
            own.full_screen = fills.or(own.full_screen);
            own.window = window.or(own.window);
        });
    }

    pub(super) fn show_filling(&self) {
        let own = self.ui.global::<ui::FullScreen>();
        own.set_on(self.filling.on);
    }
}
