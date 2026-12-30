//! The two graphs on the screen, and what is said over them.
use super::{
    Progress, ProgressPlaces, Told, WEEKS, best,
    steady::{Change, DAYS, Steady},
    times,
};
use crate::{
    diary::Diary,
    ink,
    path::{self, Path},
    places::{Box, Fit, Places},
    steps::{self, Level, Pen},
    ui,
    words::{NOTHING, number, time_of},
};
use chrono::{Datelike, Days, NaiveDate};
use glam::{Vec2, vec2};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

/// Steps lower than this are not drawn.
const LOW: f32 = 1.5;
/// So long is a stroke that is only a dot.
const POINT: f32 = 0.02;
/// The minutes that have a name on the ruler.
const NAMED: [u32; 4] = [1, 5, 20, 60];

impl Progress {
    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit, diary: &mut Diary, ftp: u32) {
        if self.shown == Some(fit) {
            return;
        }
        self.shown = Some(fit);
        let told = self.told.get_or_insert_with(|| Told::read(diary, ftp));
        let progress = ui.global::<ui::Progress>();
        self.places.show_best(&progress, p, fit, told, self.at);
        self.places.show_heart(&progress, p, fit, told);
    }
}

impl ProgressPlaces {
    /// Where the lines begin and end: their ink fills the graph.
    fn ends(&self, own: Box) -> [f32; 2] {
        let half = self.line.x / 2.;
        [own.x + half, own.x + own.width - half]
    }

    /// The X of a time. Twice as long is always as far.
    fn x_of(&self, seconds: f32) -> f32 {
        let [a, b] = self.ends(self.best);
        a + (b - a) * (seconds / 60.).ln() / 60_f32.ln()
    }

    /// The time whose level is at this place, from the left end of the ruler.
    pub(super) fn time_at(&self, x: f32) -> u32 {
        let levels = self.levels().into_iter();
        let mut before = levels.take_while(|own| own.1[0] <= self.best.x + x);
        let first = before.next();
        before.last().or(first).map_or(60, |own| own.0)
    }

    /// Every time, and from where to where its level goes: half of the way to its neighbours.
    fn levels(&self) -> Vec<(u32, [f32; 2])> {
        let times: Vec<_> = times().collect();
        let between = times.windows(2);
        let between = between.map(|own| self.x_of((own[0] as f32 * own[1] as f32).sqrt()));
        let [a, b] = self.ends(self.best);
        let borders: Vec<_> = [a].into_iter().chain(between).chain([b]).collect();
        let levels = times.iter().zip(borders.windows(2));
        levels
            .map(|(time, own)| (*time, [own[0], own[1]]))
            .collect()
    }

    fn show_best(&self, progress: &ui::Progress<'_>, p: &Places, fit: Fit, told: &Told, at: u32) {
        let ground = self.best.y + self.best.height;
        let curves = [&told.before, &told.now];
        let most = curves.iter().filter_map(|own| own.first());
        let most = most.map(|own| own.1).fold(0., f64::max) as f32;
        let watt = self.watt.min(self.best.height / most.max(1.));
        let y = |watts: f64| ground - watts as f32 * watt;
        let pen = Pen {
            weight: self.line.x,
            corner: self.line.y,
        };
        let line = |curve: &best::Curve| {
            let levels = curve.iter().zip(self.levels());
            let levels: Vec<_> = levels
                .map(|(own, (_, [from, to]))| Level::flat(from, to, y(own.1)))
                .collect();
            // it comes down where an hour was ridden, and ends where nobody knows how it goes on
            let ends = curve.last().is_some_and(|own| own.0 == *best::TIMES.end());
            let grounds = [Some(ground), ends.then_some(ground)];
            steps::line(&steps::join(&levels, LOW), pen, grounds)
        };
        let shown = told
            .at(at)
            .zip(told.at(at).and_then(|at| best::watts(&told.now, at)));
        // without a ride of these weeks there is nothing to compare
        let before = match shown {
            Some(_) => line(&told.before),
            None => Path::default(),
        };
        let now = line(&told.now);
        progress.set_before(fit.stroke(&before, pen.weight));
        progress.set_now(fit.stroke(&now, pen.weight + 2. * p.moat));
        if let Some((at, watts)) = shown {
            let place = vec2(self.x_of(at as f32), y(watts));
            let ends = [place, vec2(place.x, ground)];
            let upright = Path::round(&ends, 0.).dashed(p.dash[0], p.dash[1]);
            progress.set_upright(fit.stroke(&upright, p.thin.weight));
            progress.set_at(fit.place(place));
        }
        let name = |m: &u32| {
            let text = if *m == 1 {
                "1 min".into()
            } else {
                m.to_string()
            };
            let width = ink::width(&text, false) * self.small;
            let share = match m {
                1 => 0.,
                60 => 1.,
                _ => 0.5,
            };
            let x = match m {
                1 => self.best.x,
                60 => self.best.x + self.best.width,
                _ => self.x_of(60. * *m as f32),
            };
            (text, x - share * width)
        };
        let ticks = (1..=60).filter_map(|m: u32| {
            let x = self.x_of(60. * m as f32);
            let near = m > 1 && x - self.x_of(60. * (m - 1) as f32) < p.ruler.least;
            let kind = match m {
                // the long ones are those with a number
                _ if NAMED.contains(&m) => 2,
                _ if m.is_multiple_of(5) => 1,
                _ if near => return None,
                _ => 0,
            };
            Some((x, kind))
        });
        let time = told.at(at).unwrap_or(at);
        let (strong, rest) = said_of_best(told, shown);
        progress.set_best(ui::Measured {
            label: slint::format!("Best {}", minutes(time)),
            known: shown.is_some(),
            figure: shown.map_or(NOTHING.into(), |own| number(own.1)),
            strong: strong.into(),
            rest: rest.into(),
            note: "The most you have shown, not the most you can".into(),
            wire: self.dead_wire(self.best, p, fit),
            ..ruler(ticks, ground, NAMED.iter().map(name), p, fit)
        });
    }

    fn show_heart(&self, progress: &ui::Progress<'_>, p: &Places, fit: Fit, told: &Told) {
        let [a, b] = self.ends(self.heart);
        let x = |days: f32| a + (b - a) * days / (7 * WEEKS) as f32;
        let ground = self.heart.y + self.heart.height;
        // a tick is a Monday, and the first one of a month has its name
        let mondays = (0..=WEEKS).map(|week| {
            let day = told.from + Days::new(7 * week);
            (x((7 * week) as f32), day)
        });
        let first = |own: &(f32, NaiveDate)| own.1.day() <= 7;
        let names = mondays.clone().filter(first).map(|(x, day)| {
            let name = month(day);
            // the last one may have no room to the right of its tick
            let most = self.heart.x + self.heart.width - ink::width(&name, false) * self.small;
            (name, (x - p.tick_weight / 2.).min(most))
        });
        let ticks = mondays
            .clone()
            .map(|own| (own.0, 2 * usize::from(first(&own))));
        let measured = ui::Measured {
            wire: self.dead_wire(self.heart, p, fit),
            ..ruler(ticks, ground, names, p, fit)
        };
        let Some(steady) = &told.steady else {
            for set in [
                ui::Progress::set_heart_line,
                ui::Progress::set_around,
                ui::Progress::set_dots,
            ] {
                set(progress, ui::Stroke::default());
            }
            progress.set_heart(ui::Measured {
                label: "Heart rate at the same power".into(),
                figure: NOTHING.into(),
                rest: "After three steady rides with a heart-rate sensor".into(),
                note: "Each dot will be a ride".into(),
                ..measured
            });
            return;
        };
        let today = (told.today - told.from).num_days() as f32 + 0.5;
        let (lines, middle) = self.means(steady, today, x);
        let y = |beats: f64| self.height(beats, middle);
        let pen = Pen {
            weight: self.line.x,
            corner: self.line.y,
        };
        let line = |own: &Vec<Level>| steps::line(own, pen, [None; 2]).pieces().to_vec();
        let line = Path::new(lines.iter().flat_map(line).collect());
        progress.set_heart_line(fit.stroke(&line, pen.weight));

        let dots = steady.readings.iter();
        let dots = dots.map(|own| vec2(x(own.0 as f32 + 0.5), y(own.1)));
        let [dot, cleared] = [self.dot.x, self.dot.x + 2. * self.dot.y];
        // a line that has ended before is no longer that of now
        progress.set_goes_on(steady.is_of_now());
        let end = lines.last().and_then(|own| own.last());
        let end = end.map(|own| vec2(own.to, own.at));
        let now = end.filter(|_| steady.is_of_now());
        let dots = clear_of(now, self.ring + dot / 2., dots);
        // where the line turns, a hole beside it would look like a part of the turn
        let turns = lines
            .iter()
            .flat_map(|own| own.windows(2))
            .map(|own| own[0].to);
        let turns: Vec<_> = turns.collect();
        let clear = |own: &&Vec2| {
            let near = pen.corner + cleared / 2.;
            turns.iter().all(|turn| (own.x - turn).abs() >= near)
        };
        progress.set_around(fit.stroke(&points(dots.iter().filter(clear)), cleared));
        progress.set_dots(fit.stroke(&points(dots.iter()), dot));
        if let Some(end) = end {
            progress.set_today(fit.place(end));
        }

        let [low, high] = steady.band();
        let (strong, rest) = said_of_heart(told.from, steady);
        progress.set_heart(ui::Measured {
            label: slint::format!("Heart rate at {} W", steady.power_w),
            known: true,
            until: until(told, steady).into(),
            figure: steady.last().map_or(NOTHING.into(), |own| number(own.1)),
            strong: strong.into(),
            rest: rest.into(),
            note: slint::format!(
                "Each dot is a ride: its steady minutes between {low} and {high} W"
            ),
            ..measured
        });
    }

    /// The means that follow each other as levels of one line each, and the heart rate in the middle.
    fn means(&self, steady: &Steady, today: f32, x: impl Fn(f32) -> f32) -> (Vec<Vec<Level>>, f64) {
        let known: Vec<_> = steady.means.iter().flatten().map(|own| own.beats).collect();
        let middle = known.iter().sum::<f64>() / known.len().max(1) as f64;
        let days = |i: usize| (i as i64 * DAYS) as f32;
        let mut lines: Vec<Vec<Level>> = vec![Vec::new()];
        for (i, own) in steady.means.iter().enumerate() {
            match (own, lines.last_mut()) {
                (Some(own), Some(line)) => {
                    let ends = [x(days(i)), x(days(i + 1).min(today))];
                    let at = self.height(own.beats, middle);
                    line.push(Level::flat(ends[0], ends[1], at));
                }
                // three weeks without a mean are a gap
                _ => lines.push(Vec::new()),
            }
        }
        lines.retain(|own| !own.is_empty());
        (lines, middle)
    }

    /// The Y of a heart rate. One that is far from the middle lies on the edge.
    fn height(&self, beats: f64, middle: f64) -> f32 {
        let from = (middle - beats) as f32 * self.beat;
        self.middle + from.clamp(-self.beats_most, self.beats_most)
    }

    /// The wire on which nothing comes.
    fn dead_wire(&self, own: Box, p: &Places, fit: Fit) -> ui::Stroke {
        let ends = [own.x, own.x + own.width].map(|x| vec2(x, self.middle));
        let wire = Path::round(&ends, 0.).dashed(p.long_dash, p.dash[1]);
        fit.stroke(&wire, p.thin.weight)
    }
}

/// A ruler: the X of its ticks and their kinds, and the names under it.
fn ruler(
    ticks: impl Iterator<Item = (f32, usize)> + Clone,
    ground: f32,
    names: impl Iterator<Item = (String, f32)>,
    p: &Places,
    fit: Fit,
) -> ui::Measured {
    let [short_ticks, long_ticks] = [false, true].map(|long| {
        let own = ticks.clone().filter(|own| (own.1 > 0) == long);
        // the round ends are part of the length
        let own = own.map(|(x, kind)| {
            let top = vec2(x, ground + p.tick_weight / 2.);
            (top, p.ticks[kind] - p.tick_weight)
        });
        fit.stroke(&path::strokes(own), p.tick_weight)
    });
    let names = names.map(|(text, x)| ui::RulerName {
        text: text.into(),
        edge: x * fit.px,
    });
    ui::Measured {
        short_ticks,
        long_ticks,
        names: ModelRc::new(VecModel::from_iter(names)),
        ..Default::default()
    }
}

/// The dots without those that the ring of now would cover in part: what is left of them would look like crumbs beside it.
pub(super) fn clear_of(
    now: Option<Vec2>,
    reach: f32,
    dots: impl Iterator<Item = Vec2>,
) -> Vec<Vec2> {
    let is_clear = |own: &Vec2| now.is_none_or(|now| own.distance(now) >= reach);
    dots.filter(is_clear).collect()
}

fn points<'a>(places: impl Iterator<Item = &'a Vec2>) -> Path {
    path::strokes(places.map(|own| (*own - vec2(0., POINT / 2.), POINT)))
}

/// `20 min`, `1:30 min`.
fn minutes(seconds: u32) -> SharedString {
    if seconds.is_multiple_of(60) {
        slint::format!("{} min", seconds / 60)
    } else {
        slint::format!("{} min", time_of(seconds, 0))
    }
}

fn month(day: NaiveDate) -> String {
    day.format("%B").to_string()
}

/// What stands under the best power: the number in it, and the rest.
pub(super) fn said_of_best(told: &Told, shown: Option<(u32, f64)>) -> (String, String) {
    let Some((at, watts)) = shown else {
        let rest = if told.ridden {
            "After your next ride"
        } else {
            "After your first ride"
        };
        return (String::new(), rest.into());
    };
    let before = best::watts(&told.before, at).map(|own| watts.round() - own.round());
    match before {
        None => (String::new(), "In the last six weeks".into()),
        Some(0.) => ("The same".into(), "as in the six weeks before".into()),
        Some(by) => (
            format!("{} {}", by.abs(), if by > 0. { "more" } else { "less" }),
            "than in the six weeks before".into(),
        ),
    }
}

/// The last day of an older mean, which must not look like that of today. Nothing for the mean of now.
pub(super) fn until(told: &Told, steady: &Steady) -> String {
    let Some((i, _)) = steady.last().filter(|_| !steady.is_of_now()) else {
        return String::new();
    };
    let day = told.from + Days::new(((i as i64 + 1) * DAYS - 1) as u64);
    let this_year = day.year() == told.today.year();
    let day = day.format(if this_year { "%-d %b" } else { "%-d %b %Y" });
    format!("until {day}")
}

/// What stands under the heart rate. Nobody is told that it is better or worse.
pub(super) fn said_of_heart(from: NaiveDate, steady: &Steady) -> (String, String) {
    // the month in the middle of the three weeks
    let when = |i: usize| month(from + Days::new((i as i64 * DAYS + DAYS / 2) as u64));
    match steady.change() {
        Some(Change::By(by, i)) => {
            let word = if by < 0 { "fewer" } else { "more" };
            (
                format!("{} {word}", by.abs()),
                format!("than in {}", when(i)),
            )
        }
        Some(Change::Unclear(i)) => ("No clear change".into(), format!("since {}", when(i))),
        Some(Change::One(i)) if i + 1 < steady.means.len() => {
            (String::new(), format!("In {}", when(i)))
        }
        _ => (String::new(), "In the last three weeks".into()),
    }
}
