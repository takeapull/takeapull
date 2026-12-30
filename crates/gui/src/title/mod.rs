//! The title: a row of four dots that leaves the first screen behind it.
//!
//! The film was drawn and accepted as pictures; its speeds and moments are taken over as they were. Here it rides today's
//! workout, whatever that is, and ends as the first screen that is there afterwards.
mod full;
mod motion;
mod road;
mod short;

use crate::{
    chart::{Chart, Ruler},
    path::{Path, Piece},
    places::{Fit, Places},
    ui,
};
use glam::{DVec2, dvec2};
use motion::{Row, smooth};
use road::{Ground, Lap, Road};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, clap::ValueEnum)]
pub enum Kind {
    /// All of it, for the first time.
    Full,
    Short,
}

/// Where a rider is to be seen: at one place, or at two while he crosses the edge of the window.
type Ways = [Option<DVec2>; 2];
/// All of them, the leader last.
type Riders = [Ways; 4];

/// What the layout says of all that the film goes over.
struct Stand {
    /// The left and the right edge of the window, which may be wider than the design.
    edges: [f64; 2],
    /// The size of a dot, how far apart two of them are, and how far the leader is before the others.
    dot: f64,
    close: f64,
    lead: f64,
    /// The middle of the crank. The riders on the bare ruler have its height.
    crank: DVec2,
    /// The ruler: its ends, where it hangs, and its ticks as shares of it.
    ruler: [f64; 2],
    ground: f64,
    ticks: Vec<f64>,
    /// Where the dots of the name of the app are.
    marks: [f64; 2],
    header: f64,
    /// The left edges of the two keys.
    keys: [f64; 2],
    /// Between these edges the words of the first screen are.
    words: [f64; 2],
}

/// The dots stand so many of their thirds apart, and the leader so many before the next. Under a rider is one of them.
const CLOSE: f64 = 4.;
const LEAD: f64 = 5.;

impl Stand {
    fn read(ui: &ui::App, chart: &Chart, p: &Places) -> Self {
        let (layout, own) = (ui.global::<ui::Layout>(), ui.global::<ui::FirstLayout>());
        let px = ui.global::<ui::Tokens>().get_px();
        let read = |length: f32| f64::from(length / px);
        let marks: Vec<_> = own.get_marks().iter().map(read).collect();
        let (dot, beside) = (read(own.get_mark()), read(ui.get_left()));
        let (ruler, ground) = (
            chart.axis.ends().map(f64::from),
            f64::from(chart.axis.ground),
        );
        let ticks = chart.marks(&p.ruler).ticks.into_iter();
        let ticks = ticks.map(|x| (f64::from(x) - ruler[0]) / (ruler[1] - ruler[0]));
        let workout = own.get_workout();
        Self {
            edges: [-beside, read(layout.get_width()) + beside],
            dot,
            close: CLOSE * dot / 3.,
            lead: LEAD * dot / 3.,
            crank: dvec2((ruler[0] + ruler[1]) / 2., ground - dot / 2. - dot / 3.),
            ruler,
            ground,
            ticks: ticks.collect(),
            marks: [marks[0], marks[marks.len() - 1]],
            header: read(own.get_top_row()),
            keys: [own.get_others_key(), own.get_start_key()].map(read),
            words: [workout.x, workout.x + workout.width].map(read),
        }
    }

    fn road(&self) -> f64 {
        self.ruler[1] - self.ruler[0]
    }

    /// A place on the ruler while it is bent to a wheel, or to a part of a larger one: `bend` 1 is the wheel. And the way out
    /// from its middle there.
    fn rim(&self, share: f64, bend: f64, bottom: f64) -> (DVec2, DVec2) {
        let (share, middle) = (share - 0.5, dvec2(self.crank.x, bottom));
        if bend < 1e-4 {
            return (middle + dvec2(self.road() * share, 0.), DVec2::Y);
        }
        let radius = self.road() / std::f64::consts::TAU / bend;
        let angle = std::f64::consts::TAU * share * bend;
        let out = dvec2(angle.sin(), angle.cos());
        (middle + radius * (out - DVec2::Y), out)
    }
}

/// The effort for the lap over the workout, from edge to edge of a window that is as wide as the design. It is the same for
/// every workout, so the film is always equally long.
const LAP: f64 = 2794.2;
/// What the leader has done of it at the beginning of the short film.
const BEGUN: f64 = 230.;
/// The keys grow out of a dot while the leader has done so much more.
const GROWS: f64 = 470.;

/// What is narrower than this on the line of the workout may be passed over, from nothing at all to everything: the first
/// of these is taken with which nobody touches another one and nobody has to ride too fast.
const LEAST: [f32; 9] = [0., 28., 36., 48., 64., 96., 160., 320., 3000.];
/// The least distance between the middles of two dots, in their size, and the least price of a pixel.
const APART: f64 = 1.05;
const PRICE: f64 = 0.5;

pub struct Film {
    kind: Kind,
    stand: Stand,
    road: Road,
    row: Row,
    /// The effort at which the first word begins to be uncovered, and the last one ends.
    uncovers: [f64; 2],
}

/// What there is to see at one moment, in pixels of the design.
struct Moment {
    riders: Riders,
    /// The beginning, the way out and the share of the length of every tick that is there.
    ticks: Vec<(DVec2, DVec2, f64)>,
    line: Path,
    /// Everything on the left of this is uncovered, and so much of the name of the app.
    edge: f64,
    name: f64,
    /// How much of the keys is there.
    keys: [f64; 2],
    /// Nothing on the ruler moves any more.
    lies: bool,
}

impl Film {
    fn new(kind: Kind, make: impl Fn() -> Stand, chart: &Chart) -> Self {
        let line = chart.planned.line(&chart.axis);
        let film = |least: f32| {
            let stand = make();
            let ground = Ground {
                axis: &chart.axis,
                parts: &chart.planned.parts,
                line: &line,
                edges: stand.edges.map(|own| own as f32),
                bare: stand.crank.y as f32,
            };
            Self::on(kind, stand, &ground, least)
        };
        let mut films = LEAST.into_iter().map(film);
        let good = |own: &Self| own.road.price >= PRICE && own.closest() >= APART * own.stand.dot;
        let last = film(LEAST[LEAST.len() - 1]);
        films.find(good).unwrap_or(last)
    }

    fn on(kind: Kind, stand: Stand, ground: &Ground<'_>, least: f32) -> Self {
        let beside = -stand.edges[0];
        let rest = stand.marks[1] - stand.edges[0];
        let (from, effort) = match kind {
            Kind::Full => (stand.edges[0] as f32, LAP + 2. * beside),
            Kind::Short => (short::BEGINS, LAP - BEGUN + beside),
        };
        let road = Road::new(ground, least, Lap { from, effort });
        let row = match kind {
            Kind::Full => Row::new(
                full::begins(&stand) - stand.edges[1],
                [&full::ROLL, &full::PUSH],
                full::beat,
                &full::LANDING,
                road.effort,
                rest,
            ),
            Kind::Short => Row::new(
                road.effort_to(from),
                [&short::ROLL, &short::PUSH],
                short::beat,
                &short::LANDING,
                road.effort,
                rest,
            ),
        };
        let last = road.effort - (stand.edges[1] - stand.words[1]);
        let first = match kind {
            Kind::Full => road.effort_to(stand.words[0] as f32),
            // so much of it is there already
            Kind::Short => {
                let begins = road.effort_to(from);
                begins - (last - begins) * short::SHOWN / (1. - short::SHOWN)
            }
        };
        Self {
            kind,
            stand,
            road,
            row,
            uncovers: [first, last],
        }
    }

    /// Seconds until it is the first screen.
    pub fn length(&self) -> f64 {
        self.row.end
    }

    /// How far everybody has come since the left edge of the workout: the leader first.
    fn ways(&self, t: f64) -> [f64; 4] {
        let lead = match self.kind {
            Kind::Full => full::lead(&self.stand, t),
            Kind::Short => self.stand.lead,
        };
        [0, 1, 2, 3].map(|rider| {
            let behind = match rider {
                0 => 0.,
                _ => lead + (rider - 1) as f64 * self.stand.close,
            };
            self.road.ride(self.row.effort(t, rider)) - behind
        })
    }

    /// The places at which somebody is to be seen who has come so far. The right edge and the left one are one line: while he
    /// leaves on the right he comes in on the left.
    fn places(&self, way: f64) -> Ways {
        let ([left, right], half) = (self.stand.edges, self.stand.dot / 2.);
        let length = self.road.length;
        let before = (way <= half).then(|| dvec2(right + way, self.stand.crank.y));
        let on = (-half..=length + half).contains(&way).then(|| {
            let beyond = way - way.clamp(0., length);
            self.road.at(way).as_dvec2() + dvec2(beyond, 0.)
        });
        let after = (way >= length - half).then(|| dvec2(left + way - length, self.stand.header));
        let mut places = [before, on, after].into_iter().flatten();
        [places.next(), places.next()]
    }

    fn riders(&self, t: f64) -> Riders {
        let ways = self.ways(t);
        match self.kind {
            Kind::Full => full::riders(&self.stand, t, ways, |way| self.places(way)),
            Kind::Short => {
                let [leader, second, third, last] = ways;
                [last, third, second, leader].map(|way| self.places(way))
            }
        }
    }

    /// The least distance between the middles of two riders over the whole film.
    fn closest(&self) -> f64 {
        const EVERY: f64 = 1. / 240.;
        let count = (self.length() / EVERY) as u32;
        let nearest = (0..=count).flat_map(|i| {
            let riders = self.riders(f64::from(i) * EVERY);
            [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)].map(|(a, b)| {
                let all = riders[a].iter().flatten();
                let all = all.flat_map(|a| riders[b].iter().flatten().map(|b| a.distance(*b)));
                all.fold(f64::INFINITY, f64::min)
            })
        });
        nearest.fold(f64::INFINITY, f64::min)
    }

    fn at(&self, t: f64) -> Moment {
        let (stand, ways) = (&self.stand, self.ways(t));
        let (leader, last) = (ways[0], ways[3]);
        let effort = self.row.effort(t, 0);
        let away = leader >= self.road.length;
        let x = if away {
            f64::INFINITY
        } else {
            f64::from(self.road.at(leader).x)
        };
        let [first, end] = self.uncovers;
        // over the letters the edge keeps pace with the effort of the leader and not with him: he stands still in X wherever
        // the line goes up
        let share = (effort - first) / (end - first);
        let edge = if away {
            stand.edges[1]
        } else if leader <= 0. {
            stand.edges[0]
        } else {
            stand.words[0] + share * (stand.words[1] - stand.words[0])
        };
        let ticks = stand.ticks.iter().filter_map(|own| match self.kind {
            Kind::Full => full::tick(stand, t, *own),
            Kind::Short => short::tick(stand, x, *own),
        });
        let grown = |key: f64| {
            let from = self.road.effort_to(key as f32);
            smooth(effort, &(from..from + GROWS))
        };
        Moment {
            riders: self.riders(t),
            ticks: ticks.collect(),
            line: self.road.drawn(leader),
            edge,
            // one third of a dot behind the last rider
            name: stand.edges[0] + last - self.road.length - stand.dot / 2. - stand.dot / 3.,
            keys: stand.keys.map(grown),
            lies: match self.kind {
                Kind::Full => t >= full::OPENS.end,
                Kind::Short => away,
            },
        }
    }
}

/// The film on the screen.
pub struct Title {
    kind: Kind,
    film: Film,
    /// How far the window goes beyond the design. Another window has another way.
    beside: f32,
    dots: Rc<VecModel<ui::TitleDot>>,
}

impl Title {
    pub fn new(ui: &ui::App, kind: Kind, chart: &Chart, p: &Places) -> Self {
        let dots: Rc<VecModel<_>> = Rc::new(vec![ui::TitleDot::default(); 8].into());
        ui.global::<ui::Title>()
            .set_dots(ModelRc::from(dots.clone()));
        Self {
            kind,
            film: Film::new(kind, || Stand::read(ui, chart, p), chart),
            beside: ui.get_left(),
            dots,
        }
    }

    /// Seconds until it is the first screen.
    pub fn length(&self) -> f64 {
        self.film.length()
    }

    /// `chart`: the workout on the first screen.
    pub fn show(&mut self, ui: &ui::App, chart: &Chart, p: &Places, fit: Fit, t: f64) {
        if self.beside != ui.get_left() {
            *self = Self::new(ui, self.kind, chart, p);
        }
        let (title, now) = (ui.global::<ui::Title>(), self.film.at(t));
        let length = |own: f64| own as f32 * fit.px;
        for (i, at) in now.riders.iter().flatten().enumerate() {
            let place = at.map_or_else(Default::default, |at| fit.place(at.as_vec2()));
            let dot = ui::TitleDot {
                place,
                known: at.is_some(),
                leads: i >= 6,
            };
            self.dots.set_row_data(i, dot);
        }
        let Ruler {
            gap, tick, weight, ..
        } = p.ruler;
        let ticks = now.ticks.iter().map(|&(at, out, grown)| {
            // the round ends are part of the length
            let half = weight / 2.;
            let ends = [half, (tick * grown as f32 - half).max(half + 0.01)];
            let [from, to] = ends.map(|own| at.as_vec2() + out.as_vec2() * (gap + own));
            Piece::Line { from, to }
        });
        title.set_ticks(fit.stroke(&Path::new(ticks.collect()), weight));
        title.set_lies(now.lies);
        title.set_line(fit.stroke(&now.line, chart.axis.pen.weight));
        title.set_edge(length(now.edge));
        title.set_name_edge(length(now.name));
        title.set_others_grown(now.keys[0] as f32);
        title.set_start_grown(now.keys[1] as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        feed::Plan,
        graph::{self, Axis, tests::LOOK},
        places::Box,
    };
    use takeapull_core::workout::{Scaling, Workout};

    fn stand(axis: &Axis, minutes: u32, beside: f64) -> Stand {
        let [left, right] = axis.ends().map(f64::from);
        let ticks = (0..=minutes).map(|minute| f64::from(minute) / f64::from(minutes));
        Stand {
            edges: [-beside, 1600. + beside],
            dot: 24.,
            close: 32.,
            lead: 40.,
            crank: dvec2((left + right) / 2., 500.),
            ruler: [left, right],
            ground: 520.,
            ticks: ticks.collect(),
            marks: [285.2, 389.2],
            header: 70.,
            keys: [1040., 1306.],
            words: [44., 1556.],
        }
    }

    fn chart(plan: &Plan) -> Chart {
        let area = Box {
            x: 44.,
            y: 120.,
            width: 1512.,
            height: 400.,
        };
        let axis = Axis::new(area, 3.3, plan, LOOK);
        Chart {
            planned: graph::planned(plan, &axis),
            axis,
            duration_s: plan.duration_s(),
        }
    }

    /// Both films over a workout, in a window that goes so far beyond the design on either side.
    fn films(workout: &Workout, beside: f64) -> [Film; 2] {
        let chart = chart(&Plan::new(workout, Scaling::new(270)));
        [Kind::Full, Kind::Short].map(|kind| {
            let film = Film::new(kind, || stand(&chart.axis, 60, beside), &chart);
            let (closest, price) = (film.closest(), film.road.price);
            let what = format!(
                "{}, {kind:?}, {beside} beside",
                workout.name.as_deref().unwrap_or("?")
            );
            assert!(closest >= 25., "{closest} apart: {what}");
            assert!(price >= PRICE, "{price} for a pixel: {what}");
            film
        })
    }

    #[test]
    fn nobody_touches_another_one_on_any_workout_and_every_film_is_equally_long() {
        for own in takeapull_store::open_library_workouts() {
            let [full, short] = films(&own.workout, 0.);
            assert!((full.length() - 3.467).abs() < 2e-3, "{}", full.length());
            assert!((short.length() - 1.167).abs() < 2e-3, "{}", short.length());
        }
    }

    #[test]
    fn nobody_touches_another_one_in_a_wide_window() {
        let library = takeapull_store::open_library_workouts();
        for key in ["th-delta-60-3x9", "an-switch-60-4x6x30-30"] {
            let own = library.iter().find(|own| own.key == key).unwrap();
            for beside in [40., 320., 900.] {
                films(&own.workout, beside);
            }
        }
    }

    #[test]
    fn at_the_end_everything_is_there_and_nobody_is_on_the_line() {
        let library = takeapull_store::open_library_workouts();
        for film in films(&library[0].workout, 0.) {
            let end = film.at(film.length());
            let stand = &film.stand;
            assert!(end.lies && end.edge >= stand.words[1] && end.keys == [1.; 2]);
            assert_eq!(end.ticks.len(), stand.ticks.len());
            assert!(end.ticks.iter().all(|own| own.2 == 1.));
            let mut at: Vec<_> = end.riders.iter().flatten().flatten().collect();
            at.sort_by(|a, b| a.x.total_cmp(&b.x));
            // they are the dots of the name now
            let [first, last] = stand.marks;
            assert!((at[0].x - first).abs() < 0.1 && (at[3].x - last).abs() < 0.1);
            assert!(at.len() == 4 && at.iter().all(|own| own.y == stand.header));
        }
    }
}
