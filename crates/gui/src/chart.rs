//! The graph of a workout with its ruler, in a place on a screen.
use crate::{
    feed::Plan,
    graph::{self, Axis, Blocks, Look, Planned},
    ink,
    path::{self, Path},
    places::{Box, Fit, Places},
    ui,
};
use glam::vec2;
use slint::{ModelRc, VecModel};

pub struct Chart {
    pub axis: Axis,
    pub planned: Planned,
    pub duration_s: u32,
}

/// The same as a row of blocks, as the ride has it.
pub struct Road {
    pub axis: Axis,
    pub blocks: Blocks,
    pub marks: Marks,
}

/// The line and its ruler, in pixels of the window.
pub struct Strokes {
    pub line: ui::Stroke,
    pub weight: f32,
    pub ruler: ui::Minutes,
}

/// How the ruler of a workout is written, in pixels of the design.
#[derive(Clone, Copy, Debug)]
pub struct Ruler {
    /// How far a tick is under the ground of the workout, its length with its round ends, its weight, and the least distance
    /// between two of them.
    pub gap: f32,
    pub tick: f32,
    pub weight: f32,
    pub least: f32,
    /// The size of the numbers.
    pub size: f32,
    /// How far their baseline is under the ground.
    pub base: f32,
    /// The least distance between two of them, and from the middle of one to the ink of the last.
    pub apart: f32,
    pub room: f32,
}

/// What stands under a workout.
#[derive(Clone, Debug)]
pub struct Marks {
    /// The X of every tick.
    pub ticks: Vec<f32>,
    pub numbers: Vec<Name>,
    /// At the end: how long the workout is.
    pub length: Name,
}

/// A number, and where its ink begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub text: String,
    pub edge: f32,
}

/// A number for every so many minutes.
const STEPS: [u32; 5] = [5, 10, 15, 30, 60];

impl Chart {
    /// `percent`: pixels for one per cent of the threshold power, if the workout has room for so many.
    pub fn new(plan: &Plan, area: Box, percent: f32, p: &Places) -> Self {
        Self::with(plan, area, percent, p.look)
    }

    pub fn with(plan: &Plan, area: Box, percent: f32, look: Look) -> Self {
        let axis = Axis::new(area, percent, plan, look);
        Self {
            planned: graph::planned(plan, &axis),
            axis,
            duration_s: plan.duration_s(),
        }
    }

    /// `ruler`: the ground of the ruler, which need not be that of the line.
    pub fn strokes(&self, p: &Places, fit: Fit, ruler: f32) -> Strokes {
        let weight = self.axis.pen.weight;
        Strokes {
            line: fit.stroke(&self.planned.line(&self.axis), weight),
            weight: weight * fit.px,
            ruler: self.marks(&p.ruler).written(&p.ruler, ruler, fit),
        }
    }

    pub fn marks(&self, own: &Ruler) -> Marks {
        Marks::new(&self.axis, self.duration_s, own)
    }
}

impl Road {
    pub fn new(plan: &Plan, area: Box, percent: f32, look: Look, p: &Places) -> Self {
        let axis = Axis::new(area, percent, plan, look);
        Self {
            blocks: Blocks::new(plan, &axis, p.blocks),
            marks: Marks::new(&axis, plan.duration_s(), &p.ruler),
            axis,
        }
    }

    /// The same with this share of every height, as where keys stand on the ground of the workout.
    pub fn lowered(self, share: f32) -> Self {
        let axis = self.axis.lowered(share);
        Self {
            blocks: self.blocks.lowered(axis.ground, share),
            axis,
            ..self
        }
    }
}

impl Ruler {
    /// No tick is beyond an end of the workout.
    pub fn held(&self, axis: &Axis, x: f32) -> f32 {
        let [begins, ends] = axis.ends();
        let half = (self.weight / 2. - axis.free).max(0.);
        x.clamp(begins + half, (ends - half).max(begins + half))
    }

    /// Ticks at these places under a ground.
    pub fn ticks(&self, ground: f32, at: impl Iterator<Item = f32>) -> Path {
        // the round ends are part of the length
        let top = ground + self.gap + self.weight / 2.;
        path::strokes(at.map(|x| (vec2(x, top), self.tick - self.weight)))
    }
}

impl Marks {
    /// The ruler as it is written under a ground, in pixels of the window.
    pub fn written(&self, own: &Ruler, ground: f32, fit: Fit) -> ui::Minutes {
        let name = |own: &Name| ui::RulerName {
            text: own.text.as_str().into(),
            edge: own.edge * fit.px,
        };
        let numbers = self.numbers.iter().map(name);
        let ticks = own.ticks(ground, self.ticks.iter().copied());
        ui::Minutes {
            ticks: fit.stroke(&ticks, own.weight),
            base: (ground + own.base) * fit.px,
            numbers: ModelRc::new(VecModel::from_iter(numbers)),
            last: name(&self.length),
        }
    }

    /// A tick for every minute, in a long workout for every five, and numbers under some of them.
    pub fn new(axis: &Axis, duration_s: u32, own: &Ruler) -> Self {
        let [begins, ends] = axis.ends();
        let minute = axis.x(60.) - axis.x(0.);
        let every = if minute < own.least { 5 } else { 1 };
        let fits = |step: &u32| *step as f32 * minute >= own.apart;
        let step = STEPS.into_iter().find(fits);
        let step = step.unwrap_or(STEPS[STEPS.len() - 1]);
        let of = |step: u32| {
            let minutes = (step..).step_by(step as usize);
            minutes.map(|minute| (minute, axis.x((60 * minute) as f32)))
        };
        // the last minute that is not whole may be very short
        let between = of(every).map(|own| own.1);
        let between = between.take_while(|x| ends - x >= own.least);
        let text = match (duration_s / 60, duration_s % 60) {
            (minutes, 0) => format!("{minutes}"),
            (minutes, rest) => format!("{minutes}:{rest:02}"),
        };
        // it ends where the workout does
        let edge = ends + axis.free - ink::width(&text, true) * own.size;
        let numbers = of(step).take_while(|(_, x)| edge - x >= own.room);
        let numbers = numbers.map(|(minute, x)| {
            let text = format!("{minute}");
            let edge = x - ink::width(&text, false) * own.size / 2.;
            Name { text, edge }
        });
        let ticks = [begins].into_iter().chain(between).chain([ends]);
        Self {
            ticks: ticks.map(|x| own.held(axis, x)).collect(),
            numbers: numbers.collect(),
            length: Name { text, edge },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::tests::{LOOK, plan};

    const RULER: Ruler = Ruler {
        gap: 4.,
        tick: 8.,
        weight: 4.,
        least: 10.,
        size: 28.,
        base: 36.,
        apart: 72.,
        room: 36.,
    };

    /// The ruler of a workout from one margin to the other.
    fn ruler(duration_s: u32) -> Marks {
        let plan = plan(&[(duration_s, 50., 50.)]);
        let area = Box {
            x: 44.,
            y: 608.,
            width: 1512.,
            height: 320.,
        };
        let axis = Axis::new(area, 2.8, &plan, LOOK);
        let chart = Chart {
            planned: graph::planned(&plan, &axis),
            axis,
            duration_s,
        };
        chart.marks(&RULER)
    }

    /// Its numbers in one row.
    fn numbers(duration_s: u32) -> String {
        let own = ruler(duration_s);
        let all = own.numbers.iter().chain([&own.length]);
        let all: Vec<_> = all.map(|own| own.text.as_str()).collect();
        all.join(" ")
    }

    #[test]
    fn a_ruler_counts_the_minutes_up_to_the_length_of_the_workout() {
        let own = ruler(1800);
        assert_eq!(numbers(1800), "5 10 15 20 25 30");
        // a tick for every minute, also where a number is, which stands under it
        assert_eq!(own.ticks.len(), 31);
        assert_eq!([own.ticks[0], own.ticks[30]], [46.5, 1553.5]);
        let middle = own.numbers[1].edge + 14. * ink::width("10", false);
        assert!((middle - own.ticks[10]).abs() < 1e-3);
        // and the last one ends with the line
        let end = own.length.edge + 28. * ink::width("30", true);
        assert!((end - 1556.).abs() < 1e-3);
    }

    #[test]
    fn a_long_ruler_has_fewer_numbers_and_ticks() {
        assert!(numbers(5400).starts_with("5 10 15 ") && numbers(5400).ends_with(" 80 85 90"));
        assert_eq!(numbers(7200), "10 20 30 40 50 60 70 80 90 100 110 120");
        assert_eq!(ruler(7200).ticks.len(), 121);
        // a tick for every five minutes
        assert_eq!(ruler(10800).ticks.len(), 37);
        assert!(numbers(14400).starts_with("15 30 45 "));
        for minutes in 1..=400 {
            let own = ruler(60 * minutes);
            assert_eq!(own.length.text, format!("{minutes}"));
            let apart = own.ticks.windows(2).map(|own| own[1] - own[0]);
            assert!(apart.fold(f32::INFINITY, f32::min) >= 10., "{own:?}");
            let ink = own.numbers.iter();
            let ink = ink.map(|own| (own.edge, own.edge + 28. * ink::width(&own.text, false)));
            let ink: Vec<_> = ink.chain([(own.length.edge, 1556.)]).collect();
            assert!(
                ink.windows(2).all(|own| own[0].1 + 8. < own[1].0),
                "{own:?}"
            );
        }
    }

    #[test]
    fn a_workout_that_ends_between_two_minutes_says_so() {
        assert!(numbers(3750).ends_with(" 50 55 62:30"));
        assert_eq!(ruler(3750).ticks.len(), 64);
        // the tick of a minute that ends with it gives way
        assert_eq!(ruler(3605).ticks.len(), 61);
        assert_eq!(numbers(45), "0:45");
    }
}
