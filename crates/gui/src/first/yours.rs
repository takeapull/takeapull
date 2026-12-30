//! Workouts from the rider's own files on the first screen: one that was just opened, those in the library, and the line at
//! the foot that says what there is to say of them.
use super::{
    First,
    places::FirstPlaces,
    said::{Said, left_out},
    search::{Search, Word},
    strip::Cards,
};
use crate::{
    alert,
    feed::today::Offer,
    ink,
    places::{Fit, Places},
    ui,
};
use std::rc::Rc;
use takeapull_core::workout::{Origin, Scaling, WorkoutId};

/// The workout of a file that was just opened.
pub struct Opened {
    pub offer: Offer,
    /// Why it is in front, and what else there is to say of it.
    pub why: [String; 2],
}

impl Opened {
    /// Both on their line.
    pub fn why(&self, places: &FirstPlaces) -> [String; 2] {
        let [reason, then] = &self.why;
        let taken = ink::width(reason, true) + ink::width("\u{b7}", false);
        let room = (places.reason_most - 2. * places.name_gap) / places.note - taken;
        [reason.clone(), ink::cut(then, false, room)]
    }
}

/// What has just come of a file. It stands at the foot until somebody goes on.
pub enum Told {
    /// All went well, so what there is to say of the workout in front matters more.
    Well(Said),
    Said(Said),
    /// A workout was taken out of the library, and can be put back.
    Removed(Said),
}

/// What the small key beside "Open a file" does.
const REMOVE: &str = "Remove";
const UNDO: &str = "Undo";

impl First {
    /// The threshold power of the rider may be another one.
    pub(super) fn measure_by(&mut self, ftp: u32) {
        self.ftp = ftp;
        if let Some(own) = &mut self.opened {
            let (yours, aside) = (own.offer.yours, own.offer.aside);
            let offer = Offer::new(&own.offer.workout, Scaling::new(ftp), "");
            own.offer = Offer {
                yours,
                aside,
                ..offer
            };
        }
    }

    /// The workout of a file comes to the front of today, and `why`.
    pub fn open(&mut self, offer: Offer, why: [String; 2]) {
        self.opened = Some(Opened { offer, why });
        (self.chosen, self.search, self.shown) = (None, None, None);
        (self.put_on, self.told) = (None, None);
    }

    /// Whether one takes the place of that of today, and is not the same.
    pub(super) fn is_another(&self) -> bool {
        let opened = self.opened.as_ref();
        opened.is_some_and(|own| own.offer.workout != self.today.workout)
    }

    /// Whether this one was opened, and is the rider's own.
    pub fn has_opened(&self, own: WorkoutId) -> bool {
        // a file that holds a workout of the open library is that workout
        let is = |opened: &Offer| {
            opened.workout.origin != Origin::OpenLibrary && opened.workout.id() == own
        };
        self.opened.as_ref().is_some_and(|own| is(&own.offer))
    }

    /// It has been ridden, or is not wanted any more.
    pub fn forget_opened(&mut self) {
        (self.opened, self.shown) = (None, None);
    }

    /// Opens the library, with this one in front: on the rider's own workouts if it is one of them.
    pub fn look_at(&mut self, all: Rc<[Offer]>, front: &Offer) {
        let mut search = Search::new(all, front, self.places.room());
        if front.yours {
            search.choose(Word::Yours);
        }
        self.search = Some(search);
        (self.told, self.shown) = (None, None);
    }

    /// Says something at the foot until somebody goes on.
    pub fn tell(&mut self, told: Told) {
        (self.told, self.shown) = (Some(told), None);
    }

    /// The workout of the rider's own that is in hand in the library.
    pub fn yours(&self) -> Option<&Offer> {
        let search = self.search.as_ref().filter(|_| self.put_on.is_none())?;
        Some(search.own()).filter(|own| own.yours)
    }

    /// One was just taken out of the library.
    pub fn can_undo(&self) -> bool {
        matches!(self.told, Some(Told::Removed(_)))
    }

    /// Takes the search away, for as long as the rest of the screen is renewed.
    pub fn take_search(&mut self) -> Option<Search> {
        self.search.take()
    }

    /// Goes on with it, now that there is something else to look through. If nothing is left of what was asked for,
    /// everything is there again, around the workout of today.
    pub fn go_on_with(&mut self, search: Search, all: Rc<[Offer]>, front: Option<&Offer>) {
        let (room, today) = (self.places.room(), &self.today);
        let found = search.renewed(all.clone(), front);
        self.search = Some(found.unwrap_or_else(|| Search::new(all, today, room)));
        self.shown = None;
    }

    /// Beside a workout that was opened there is one card: that of today. The others are shorter or easier than that, and not
    /// than this one.
    pub(super) fn show_way_back(&self, p: &Places, fit: Fit, beside: f32) {
        let today = Offer {
            reason: "Today",
            ..self.today.clone()
        };
        let cards = Cards {
            get: &|place| (place == 0).then_some(&today),
            count: 1,
            front: None,
            gone: 0.,
            kinds: true,
            library: false,
        };
        self.strip.show(&self.places, p, fit, beside, &cards);
    }

    /// The line at the foot, and the key for a file.
    pub(super) fn show_foot(&self, first: &ui::First<'_>) {
        let places = &self.places;
        let key = match (self.can_undo(), self.yours()) {
            (true, _) => UNDO,
            (false, Some(_)) => REMOVE,
            (false, None) => "",
        };
        let most = places.said_most / places.note;
        let front = self.front();
        let left_out = || match front.yours {
            true => left_out(front, self.ftp, most),
            false => String::new(),
        };
        let said = match &self.told {
            // before anything that is said of a file: somebody may be sitting on it
            _ if self.holds => alert::HOLDS_IN_SHORT.into(),
            Some(Told::Said(own) | Told::Removed(own)) => own.within(most),
            Some(Told::Well(own)) => {
                let left_out = left_out();
                if left_out.is_empty() {
                    own.within(most)
                } else {
                    left_out
                }
            }
            None => left_out(),
        };
        first.set_said(said.into());
        first.set_holds(self.holds);
        first.set_other(key.into());
    }
}
