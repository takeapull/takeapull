//! The first screen: the workout in front, others to ride instead, and the move of its line into the ride.
mod places;
pub mod said;
mod search;
mod strip;
mod yours;

use crate::{
    chart::{Chart, Road},
    feed::today::{Offer, Offers, RULES, Why},
    ink,
    places::{Box, Fit, Places},
    ui,
    words::figure,
};
use places::FirstPlaces;
pub use places::Key;
use search::Search;
use slint::ComponentHandle;
use std::{iter, rc::Rc};
use strip::{Cards, Strip};
use takeapull_core::{
    session::{Background, Choice, FrontReason},
    workout::WorkoutId,
};
pub use yours::Told;

/// What can be asked for on the first screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// Look through the library, or stop that.
    Look,
    /// The workout of today again.
    Home,
    /// So many workouts further, or so many rows of cards.
    Go(i32),
    Page(i32),
    /// The first of all, or the last.
    End(bool),
    /// The card at this place in its row.
    Pick(usize),
    /// Only such ones, by the place of the word in its row. Once more, and it no longer counts.
    Choose(usize),
    /// Move the cards to the left by so many pixels of the window.
    Scroll(f32),
}

pub struct First {
    places: FirstPlaces,
    today: Offer,
    why: Why,
    others: Vec<Offer>,
    /// One of these is in front, and not that of today.
    chosen: Option<usize>,
    /// From a file that was just opened. It takes the place of that of today.
    opened: Option<yours::Opened>,
    /// What stood here the last time, and not in the library: that is what the rider was offered.
    seen: Option<Offered>,
    /// What has just come of a file.
    told: Option<yours::Told>,
    /// The trainer may still brake.
    holds: bool,
    /// How many others there are to look through, and the threshold power of the rider.
    count: usize,
    ftp: u32,
    search: Option<Search>,
    /// The day for which a workout is looked for, as the key says it.
    put_on: Option<String>,
    strip: Strip,
    /// How the window was when this was shown the last time, and how much of the move was done. None if something else is
    /// to be shown.
    shown: Option<(Around, f32)>,
}

/// The window, and how much more of it there is on either side of the design.
type Around = (Fit, f32);

/// Why the workout of today is there, and that one with those beside it.
type Offered = (Option<FrontReason>, Vec<WorkoutId>);

impl First {
    pub fn new(ui: &ui::App, offers: Offers) -> Self {
        Self {
            places: FirstPlaces::read(ui),
            today: offers.today,
            why: offers.why,
            others: offers.others,
            chosen: None,
            opened: None,
            seen: None,
            told: None,
            holds: false,
            count: offers.count,
            ftp: offers.ftp,
            search: None,
            put_on: None,
            strip: Strip::new(&ui.global::<ui::First>()),
            shown: None,
        }
    }

    /// The trainer may still brake for nobody, or has let go.
    pub fn set_holds(&mut self, holds: bool) {
        if self.holds != holds {
            (self.holds, self.shown) = (holds, None);
        }
    }

    /// There is something else to ride today. A workout that was just opened stays in front of it.
    pub fn renew(&mut self, offers: Offers) {
        (self.today, self.why) = (offers.today, offers.why);
        (self.others, self.count) = (offers.others, offers.count);
        (self.chosen, self.search, self.shown) = (None, None, None);
        (self.put_on, self.told) = (None, None);
        self.measure_by(offers.ftp);
    }

    /// Looks through the library for a workout to put on a day, beginning with this one or with the first of all.
    pub fn look_for(&mut self, day: &str, front: Option<&Offer>, all: Rc<[Offer]>) {
        let Some(front) = front.or(all.first()).cloned() else {
            return;
        };
        self.search = Some(Search::new(all, &front, self.places.room()));
        self.put_on = Some(format!("Put on {day}"));
        (self.told, self.shown) = (None, None);
    }

    /// Whether a workout is looked for that is to be put on a day.
    pub fn is_for_day(&self) -> bool {
        self.put_on.is_some()
    }

    /// Whether the library is there and not what there is to ride today.
    pub fn is_looking(&self) -> bool {
        self.search.is_some()
    }

    /// The workout that "Start" begins.
    pub fn front(&self) -> &Offer {
        let chosen = || self.others.get(self.chosen?);
        let opened = || Some(&self.opened.as_ref()?.offer);
        let found = self.search.as_ref().map(Search::own);
        found.or_else(chosen).or_else(opened).unwrap_or(&self.today)
    }

    /// Whether it is there only because nobody has ridden yet, and nobody has chosen it either.
    pub fn is_unasked(&self) -> bool {
        let is_chosen = self.search.is_some() || self.chosen.is_some() || self.opened.is_some();
        self.why.front == Some(FrontReason::FirstRide) && !is_chosen
    }

    /// That of today, whatever is in front.
    pub fn today(&self) -> &Offer {
        &self.today
    }

    /// What stands here now if nobody looks through the library.
    fn offers(&self) -> Offered {
        // beside one that was opened there is that of today only
        let others = match self.is_another() {
            true => &[],
            false => &self.others[..],
        };
        let offers = iter::once(&self.today).chain(others);
        let offers = offers.map(|own| own.workout.id()).collect();
        (self.why.front, offers)
    }

    /// What was offered here, and which of it this workout is.
    pub fn offered(&self, ridden: WorkoutId, own: Background) -> Background {
        let seen = self.seen.clone();
        let (front_reason, offers) = seen.unwrap_or_else(|| self.offers());
        let place = offers.iter().position(|own| *own == ridden);
        let choice = match (place, front_reason) {
            (Some(0), Some(FrontReason::PlannedToday)) => Choice::Planned,
            (Some(0), _) => Choice::Front,
            (Some(_), _) => Choice::Alternative,
            (None, _) if self.has_opened(ridden) => Choice::File,
            (None, _) => Choice::Library,
        };
        Background {
            scheduled: Some(choice == Choice::Planned),
            recommended_by: Some(RULES.into()),
            candidate_workout_ids: Some(offers),
            chosen_rank: place.map(|own| own as u32 + 1),
            choice: Some(choice),
            front_reason,
            ..own
        }
    }

    /// `all`: everything that there is to look through.
    pub fn ask(&mut self, ask: Ask, all: impl FnOnce() -> Rc<[Offer]>, fit: Fit) {
        self.shown = None;
        // whoever only moves the cards has not gone on yet
        if !matches!(ask, Ask::Scroll(_)) {
            self.told = None;
        }
        let (room, is_another) = (self.places.room(), self.is_another());
        match (ask, &mut self.search) {
            (Ask::Look, None) => {
                self.search = Some(Search::new(all(), self.front(), room));
            }
            (Ask::Look | Ask::Home, _) => {
                (self.search, self.chosen, self.put_on) = (None, None, None);
                self.opened = None;
            }
            (Ask::Go(by), Some(search)) => search.go(by),
            (Ask::Page(by), Some(search)) => search.page(by),
            (Ask::End(last), Some(search)) => {
                search.pick(if last { search.count() - 1 } else { 0 });
            }
            (Ask::Pick(place), Some(search)) => search.pick(place),
            (Ask::Choose(i), Some(search)) => {
                let word = search.words().nth(i);
                word.into_iter().for_each(|word| search.choose(word));
            }
            (Ask::Scroll(by), Some(search)) => search.scroll(by / fit.px / self.places.pitch),
            // beside one that was opened there is that of today only
            (Ask::Go(by), None) if is_another => {
                if by > 0 {
                    self.opened = None;
                }
            }
            (Ask::Pick(_), None) if is_another => self.opened = None,
            // that of today comes before the first of the others
            (Ask::Go(by), None) => {
                let place = self.chosen.map_or(0, |own| own as i32 + 1) + by;
                let place = place.clamp(0, self.others.len() as i32);
                self.chosen = (place as usize).checked_sub(1);
            }
            // once more, and it is that of today again
            (Ask::Pick(place), None) => {
                self.chosen = (self.chosen != Some(place)).then_some(place);
            }
            (Ask::Choose(_) | Ask::Scroll(_) | Ask::Page(_) | Ask::End(_), None) => {}
        }
    }

    /// The workout in front with its ruler, as it is before it moves.
    pub fn chart(&self, p: &Places) -> Chart {
        let own = &self.places;
        Chart::new(&self.front().plan, own.workout, own.percent, p)
    }

    /// `gone`: how much of the move into the ride is done. `keys`: whether it leads to a screen with keys on the ground of the
    /// workout.
    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit, gone: f32, keys: bool) {
        let beside = ui.get_left() / fit.px;
        let around = (fit, beside);
        if self.shown == Some((around, gone)) {
            return;
        }
        let first = ui.global::<ui::First>();
        if self.shown.is_none_or(|own| own.0 != around) {
            self.say(&first, fit);
            self.show_foot(&first);
            self.show_cards(&first, p, fit, beside);
            if self.search.is_none() {
                self.seen = Some(self.offers());
            }
        }
        self.shown = Some((around, gone));
        let own = &self.places;
        let mix = |a: f32, b: f32| a + (b - a) * gone;
        let (from, to) = (own.workout, p.workout);
        let area = Box {
            x: mix(from.x, to.x),
            y: mix(from.y, to.y),
            width: mix(from.width, to.width),
            height: mix(from.height, to.height),
        };
        let percent = mix(own.percent, p.workout_percent);
        let look = p.look.towards(&p.ride, gone);
        let plan = &self.front().plan;
        // where keys stand on the ground of the workout it is lower
        let share = if keys { mix(1., p.over_keys) } else { 1. };
        let road = Road::new(plan, area, percent, look, p);
        let ground = road.axis.ground;
        let road = road.lowered(share);
        let low = Box {
            height: road.axis.ground - area.y,
            ..area
        };
        let strokes = Chart::with(plan, low, percent * share, look).strokes(p, fit, ground);
        first.set_line(strokes.line);
        first.set_weight(strokes.weight);
        first.set_minutes(strokes.ruler);
        // the line becomes the blocks of the ride on that way
        first.set_blocks(if gone > 0. {
            fit.stroke(&road.blocks.others(None), 0.)
        } else {
            ui::Stroke::default()
        });
        first.set_gone(gone);
    }

    /// The name of the workout in front, and what it asks.
    fn say(&self, first: &ui::First<'_>, fit: Fit) {
        let (own, front) = (&self.places, self.front());
        let name = front.name.to_string();
        let put_on = self.put_on.as_deref().unwrap_or_default();
        // a wide key leaves less room for the name
        let most = own.name_most + own.key.width - own.key.width(put_on);
        let (name, size) = ink::fitted(&name, true, most, own.name_sizes);
        first.set_name(name.into());
        first.set_name_size(size * fit.px);
        first.set_put_on(put_on.into());
        // that is said of the workout of today only, or of one that was opened in its place
        let is_first = self.search.is_none() && self.chosen.is_none();
        let [reason, then] = match (is_first, &self.opened) {
            (true, Some(own)) => own.why(&self.places),
            (true, None) => [&self.why.reason, &self.why.then].map(String::clone),
            (false, _) => Default::default(),
        };
        first.set_reason(reason.into());
        first.set_then(then.into());
        first.set_way(front.name.way.unwrap_or_default().into());
        first.set_intensity(figure(front.intensity, 2));
        first.set_load(figure(front.load, 0));
        first.set_others(self.count as i32);
        first.set_away(self.search.is_some() || self.chosen.is_some() || self.opened.is_some());
    }

    fn show_cards(&self, first: &ui::First<'_>, p: &Places, fit: Fit, beside: f32) {
        first.set_looking(self.search.is_some());
        let own = &self.places;
        let Some(search) = &self.search else {
            if self.is_another() {
                return self.show_way_back(p, fit, beside);
            }
            let cards = Cards {
                get: &|place| self.others.get(place),
                count: self.others.len(),
                front: self.chosen,
                gone: 0.,
                kinds: true,
                library: false,
            };
            return self.strip.show(own, p, fit, beside, &cards);
        };
        first.set_found(slint::format!("{}", search.count()));
        first.set_whole(slint::format!("{}", search.whole()));
        let cards = Cards {
            get: &|place| search.get(place),
            count: search.count(),
            front: search.front(),
            gone: search.gone(),
            kinds: !search.one_kind(),
            library: true,
        };
        self.strip.show(own, p, fit, beside, &cards);
        self.strip.show_words(own, fit, search);
    }
}
