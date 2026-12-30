//! Whether one gets stronger, and how one knows: what was given at best, and what the same power costs the heart.
//!
//! Both are counted from the rides of twelve weeks, in [`best`] and [`steady`]. What that says of the rider the screen
//! leaves to the rider.
mod best;
mod show;
mod steady;
#[cfg(test)]
mod tests;

use crate::{
    diary::{Diary, monday},
    places::{Box, Fit},
    ui,
};
use best::Curve;
use chrono::{Days, NaiveDate};
use glam::Vec2;
use slint::ComponentHandle;
use steady::Steady;
use takeapull_core::session::CURVE_DURATIONS_S;

/// The weeks that are looked at, from Monday on, with the one that is under way.
const WEEKS: u64 = 12;
/// So many of them are now, and those before them are what now is compared with.
const NOW: u64 = 6;
/// The time that is in hand when the screen opens, in seconds.
const OPENS_AT: u32 = 20 * 60;

/// What can be asked for on this screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// So many times further on the left.
    Go(i32),
    /// The time at this place, in pixels of the window from the left end of the ruler.
    Pick(f32),
}

/// What the rides say.
struct Told {
    today: NaiveDate,
    /// The Monday on which the twelve weeks begin.
    from: NaiveDate,
    now: Curve,
    before: Curve,
    steady: Option<Steady>,
    /// There are rides, however long ago.
    ridden: bool,
}

impl Told {
    fn read(diary: &mut Diary, ftp: u32) -> Self {
        let today = diary.today();
        let from = monday(today) - Days::new(7 * (WEEKS - 1));
        let rides = diary.rides(from..=today, ftp);
        let half = from + Days::new(7 * (WEEKS - NOW));
        let of = |now: bool| {
            let own = rides.iter().filter(move |own| (own.day >= half) == now);
            best::curve(own.map(|own| &own.curve))
        };
        let day = |day: NaiveDate| (day - from).num_days();
        let each: Vec<_> = rides.iter().map(|own| (day(own.day), &*own.past)).collect();
        Self {
            today,
            from,
            now: of(true),
            before: of(false),
            steady: Steady::new(&each),
            ridden: diary.has_rides(),
        }
    }

    /// The time in hand, or the longest that was ridden if that is shorter.
    fn at(&self, wished: u32) -> Option<u32> {
        let mut times = self.now.iter().map(|own| own.0);
        times.rfind(|own| *own <= wished)
    }
}

/// The times that the curves have, in seconds.
fn times() -> impl Iterator<Item = u32> {
    CURVE_DURATIONS_S
        .into_iter()
        .filter(|own| best::TIMES.contains(own))
}

/// What `ui/layout.slint` says of this screen, in pixels of the design.
struct ProgressPlaces {
    /// The graphs, on their rulers.
    best: Box,
    heart: Box,
    /// The middle of what the heart did.
    middle: f32,
    watt: f32,
    beat: f32,
    beats_most: f32,
    small: f32,
    /// The corners of the lines, and what is cleared around a dot.
    line: Vec2,
    dot: Vec2,
    /// From the middle of the ring of now to the end of the ground that is cleared around it.
    ring: f32,
}

impl ProgressPlaces {
    fn read(ui: &ui::App) -> Self {
        let own = ui.global::<ui::ProgressLayout>();
        let tokens = ui.global::<ui::Tokens>();
        let px = tokens.get_px();
        Self {
            best: Box::read(own.get_best(), px),
            heart: Box::read(own.get_heart(), px),
            middle: own.get_middle() / px,
            watt: own.get_watt() / px,
            beat: own.get_beat() / px,
            beats_most: own.get_beats_most() / px,
            small: tokens.get_small() / px,
            line: Vec2::new(tokens.get_line(), tokens.get_corner()) / px,
            dot: Vec2::new(tokens.get_bead(), tokens.get_bead_moat()) / px,
            ring: (tokens.get_now() / 2. + tokens.get_moat()) / px,
        }
    }
}

pub struct Progress {
    places: ProgressPlaces,
    /// The time in hand, in seconds.
    at: u32,
    told: Option<Told>,
    /// How the window was when this was shown the last time. None if something else is to be shown.
    shown: Option<Fit>,
}

impl Progress {
    pub fn new(ui: &ui::App) -> Self {
        Self {
            places: ProgressPlaces::read(ui),
            at: OPENS_AT,
            told: None,
            shown: None,
        }
    }

    /// Opens on the rides that there are now, whoever recorded them.
    pub fn open(&mut self, diary: &mut Diary) {
        diary.refresh();
        self.at = OPENS_AT;
        self.renew();
    }

    /// There may be other rides than before, or another day has begun.
    pub fn renew(&mut self) {
        (self.told, self.shown) = (None, None);
    }

    pub fn ask(&mut self, ask: Ask, fit: Fit) {
        let Some(told) = &self.told else {
            return;
        };
        let Some(at) = told.at(self.at) else {
            return;
        };
        let now = &told.now;
        self.at = match ask {
            Ask::Go(by) => {
                let place = now.iter().position(|own| own.0 == at).unwrap_or(0);
                let place = place.saturating_add_signed(by as isize);
                now.get(place).or(now.last()).map_or(at, |own| own.0)
            }
            Ask::Pick(x) => {
                let at = self.places.time_at(x / fit.px);
                told.at(at).unwrap_or(self.at)
            }
        };
        self.shown = None;
    }
}
