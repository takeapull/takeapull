//! The calendar: five weeks of small lines, and the day in hand.
//!
//! What is chosen and which weeks are there the [`Page`] knows, and what is on a day the [`Diary`].
mod page;
mod show;
#[cfg(test)]
mod tests;

pub use page::{Ask, Door};

use crate::{
    diary::Diary,
    first::Key,
    places::{Box, Fit},
    ui,
};
use page::Page;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;

/// What `ui/layout.slint` says of the calendar, in pixels of the design.
struct CalendarPlaces {
    /// The line of two hours in the first cell, and how far it is to the next cell and to the next week.
    line: Box,
    pitch: f32,
    row: f32,
    percent: f32,
    /// How far an effort stands out from its rest, in weights of the line.
    stand: f32,
    headline_most: f32,
    headline_sizes: [f32; 2],
    /// The size of the row over the name, and how much is free on either side of a point in it.
    note: f32,
    gap: f32,
    key: Key,
}

impl CalendarPlaces {
    fn read(ui: &ui::App) -> Self {
        let own = ui.global::<ui::CalendarLayout>();
        let (first, tokens) = (ui.global::<ui::FirstLayout>(), ui.global::<ui::Tokens>());
        let px = tokens.get_px();
        Self {
            line: Box::read(own.get_line(), px),
            pitch: own.get_cell().width / px,
            row: own.get_row() / px,
            percent: first.get_card_percent() / px,
            stand: own.get_stand(),
            headline_most: first.get_name_most() / px,
            headline_sizes: [tokens.get_large(), tokens.get_mid()].map(|size| size / px),
            note: tokens.get_note() / px,
            gap: ui.global::<ui::Layout>().get_name_gap() / px,
            key: Key::read(ui),
        }
    }
}

pub struct Calendar {
    places: CalendarPlaces,
    cells: Rc<VecModel<ui::CalendarDay>>,
    page: Page,
    /// How the window was when this was shown the last time. None if something else is to be shown.
    shown: Option<Fit>,
}

impl Calendar {
    pub fn new(ui: &ui::App) -> Self {
        let cells: Rc<VecModel<_>> = Rc::default();
        ui.global::<ui::Calendar>()
            .set_days(ModelRc::from(cells.clone()));
        Self {
            places: CalendarPlaces::read(ui),
            cells,
            page: Page::default(),
            shown: None,
        }
    }

    pub fn open(&mut self, diary: &mut Diary, ftp: u32) {
        self.page.open(diary, ftp);
        self.shown = None;
    }

    /// Something else is on the days than before.
    pub fn renew(&mut self) {
        self.page.renew();
        self.shown = None;
    }

    pub fn ask(&mut self, ask: Ask, diary: &mut Diary, ftp: u32, fit: Fit) -> Option<Door> {
        self.shown = None;
        let ask = match ask {
            Ask::Scroll(by) => Ask::Scroll(by / fit.px / self.places.row),
            ask => ask,
        };
        self.page.ask(ask, diary, ftp)
    }
}
