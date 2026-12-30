//! The graph of a workout over its minutes: what is planned, as a line of levels, steps and slopes, or, on the ride, as
//! blocks, and what has been ridden, as a line. What a sensor has said is drawn as that line is.
//!
//! The same rules make every one of them, the large one of the ride and the small ones on cards. They work in seconds and
//! shares of the threshold power, and come to the screen by an [`Axis`].
mod blocks;
mod means;
mod moving;
mod plan;
mod ridden;

pub use blocks::{BlockLook, Blocks};
pub use means::means;
pub use moving::Moving;
pub use plan::{Planned, planned};
pub use ridden::{Ridden, Targets, read, ridden, ridden_line};

use crate::{
    feed::Plan,
    places::Box,
    steps::{Level, Pen},
};

/// A column is thirty seconds of the workout, if it is neither too narrow nor too wide on the screen; then it is the next
/// one of these.
const LADDER: [u32; 7] = [5, 15, COLUMN, 60, 120, 300, 600];
const COLUMN: u32 = 30;
/// The least width of a level in weights of the line, and the greatest of a column.
pub const NARROW: f32 = 1.6;
const WIDE: f32 = 4.8;

/// How a graph is drawn, in pixels of the design.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub pen: Pen,
    /// The least width of a column, in weights.
    pub column: f32,
    /// How far an effort too short for its place stands out from both neighbours to be drawn all the same, in weights.
    pub stand: f32,
    /// How much higher than its box the line may go where more was ridden than ever asked.
    pub over: f32,
    /// How much of the height of its box stays free over all that is asked.
    pub head: f32,
    /// How much stays free at either end: a line that comes down there needs half of its weight.
    pub free: f32,
}

impl Look {
    /// On the way from this one to another, which only has another place in its box.
    pub fn towards(&self, other: &Self, gone: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * gone;
        Self {
            head: mix(self.head, other.head),
            free: mix(self.free, other.free),
            ..*self
        }
    }
}

/// The way from seconds and shares of the threshold power to a place on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    left: f32,
    /// Where the workout ends.
    right: f32,
    /// How far it is from there to the ends of the box.
    pub free: f32,
    /// Pixels for a second.
    second: f32,
    /// Where the line stands, and how high and how low it may go.
    pub ground: f32,
    ceiling: f32,
    floor: f32,
    /// Where the highest target stands that has all the room.
    top: f32,
    /// Pixels for the threshold power, or for one of what a sensor says.
    threshold: f32,
    /// Seconds of a column.
    pub column: u32,
    pub pen: Pen,
    /// No level that is to be seen is narrower than this.
    least: f32,
    stand: f32,
}

impl Axis {
    /// The workout fills the width of the box, and stands on its bottom. `percent`: pixels for one per cent of the threshold
    /// power, fewer if the workout would be higher than there is room.
    pub fn new(area: Box, percent: f32, plan: &Plan, look: Look) -> Self {
        let weight = look.pen.weight;
        let duration = plan.duration_s().max(1) as f32;
        let second = (area.width - 2. * look.free) / duration;
        let ends = plan.steps.iter().flat_map(|step| step.power).flatten();
        let highest = ends.fold(0.01_f32, f32::max);
        let width = |i: usize| second * LADDER[i] as f32;
        let fits = |i: usize| width(i) >= look.column * weight - 1e-4;
        let mut i = LADDER.iter().position(|own| *own == COLUMN).unwrap_or(0);
        while i + 1 < LADDER.len() && !fits(i) {
            i += 1;
        }
        while i > 0 && width(i) > WIDE * weight + 1e-4 && fits(i - 1) {
            i -= 1;
        }
        Self {
            left: area.x + look.free,
            right: area.x + look.free + second * duration,
            free: look.free,
            second,
            ground: area.y + area.height,
            ceiling: area.y - look.over,
            floor: area.y + area.height,
            top: area.y + look.head,
            threshold: (100. * percent).min((area.height - look.head) / highest),
            column: LADDER[i],
            pen: look.pen,
            least: NARROW * weight,
            stand: look.stand * weight,
        }
    }

    /// Only time: from `left` on, `second` pixels for each second, in columns of so many. It has no heights yet.
    pub fn of_time([left, second]: [f32; 2], column: u32) -> Self {
        Self {
            left,
            right: f32::INFINITY,
            free: 0.,
            second,
            ground: 0.,
            ceiling: 0.,
            floor: 0.,
            top: 0.,
            threshold: 0.,
            column,
            pen: Pen::default(),
            least: 0.,
            stand: 0.,
        }
    }

    /// The same with this share of every height. The highest target stays where it is, so the ground comes up.
    pub fn lowered(self, share: f32) -> Self {
        let ground = self.top + (self.ground - self.top) * share;
        Self {
            ground,
            floor: ground,
            threshold: self.threshold * share,
            ..self
        }
    }

    /// The same time, with what a sensor says as heights: `middle` is in the middle of the band, and one more is `unit` pixels
    /// higher. The line never leaves the band.
    pub fn with_readings(self, band: Box, [middle, unit]: [f32; 2], pen: Pen) -> Self {
        let half = pen.weight / 2.;
        Self {
            ground: band.y + band.height / 2. + middle * unit,
            ceiling: band.y + half,
            floor: band.y + band.height - half,
            threshold: unit,
            pen,
            least: NARROW * pen.weight,
            ..self
        }
    }

    pub fn x(&self, second: f32) -> f32 {
        self.left + self.second * second
    }

    /// A level without a width, which is only a height to which a line goes there.
    fn upright(&self, second: f32, at: f32) -> Level {
        let x = self.x(second);
        Level::flat(x, x, at)
    }

    /// From one share of the threshold power to another.
    fn level(&self, from: f32, to: f32, shares: [f32; 2]) -> Level {
        Level::leaning(from, to, shares.map(|share| self.y(share)))
    }

    /// Where the workout begins and ends.
    pub fn ends(&self) -> [f32; 2] {
        [self.left, self.right]
    }

    /// The share of the threshold power at a height.
    pub fn share(&self, y: f32) -> f32 {
        (self.ground - y) / self.threshold
    }

    /// Nobody leaves the screen, however hard he rides.
    pub fn y(&self, share: f32) -> f32 {
        (self.ground - self.threshold * share).clamp(self.ceiling.min(self.floor), self.floor)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::feed::PlannedStep;

    /// Seconds, and per cent at the beginning and at the end.
    pub fn plan(steps: &[(u32, f32, f32)]) -> Plan {
        let steps = steps.iter().map(|&(duration_s, a, b)| PlannedStep {
            duration_s,
            power: (a > 0.).then_some([a / 100., b / 100.]),
        });
        Plan {
            steps: steps.collect(),
        }
    }

    pub const LOOK: Look = Look {
        pen: Pen {
            weight: 5.,
            corner: 16.,
        },
        column: 2.02,
        stand: 1.,
        over: 30.,
        head: 0.,
        free: 2.5,
    };
    /// That of the ride.
    pub const RIDE: Look = Look {
        over: 4.,
        head: 40.,
        free: 0.,
        ..LOOK
    };
    pub const CARD: Look = Look {
        pen: Pen {
            weight: 3.,
            corner: 8.,
        },
        column: NARROW,
        stand: 1.,
        over: 0.,
        head: 0.,
        free: 1.5,
    };

    const AREA: Box = Box {
        x: 44.,
        y: 608.,
        width: 1512.,
        height: 320.,
    };

    /// A line as large as the graph of the ride.
    pub fn axis(plan: &Plan) -> Axis {
        Axis::new(AREA, 2.8, plan, LOOK)
    }

    /// The graph of the ride.
    pub fn ride(plan: &Plan) -> Axis {
        Axis::new(AREA, 2.8, plan, RIDE)
    }

    #[test]
    fn a_column_takes_the_time_that_can_be_seen() {
        for (minutes, column) in [
            (10, 5),
            (15, 15),
            (20, 15),
            (30, 15),
            (45, 30),
            (60, 30),
            (74, 30),
            (75, 60),
            (90, 60),
            (120, 60),
            (180, 120),
            (240, 120),
        ] {
            let axis = axis(&plan(&[(60 * minutes, 50., 50.)]));
            assert_eq!((axis.column, axis.pen.weight), (column, 5.), "{minutes}");
        }
        let hour = axis(&plan(&[(3600, 50., 50.)]));
        assert_eq!((hour.x(0.), hour.x(3600.)), (46.5, 1553.5));
        assert!((hour.x(30.) - hour.x(0.) - 12.558).abs() < 1e-3);
    }

    #[test]
    fn a_hard_workout_is_as_high_as_there_is_room() {
        let axis = axis(&plan(&[(600, 50., 120.), (600, 60., 60.)]));
        assert!((axis.y(1.2) - 608.).abs() < 1e-3);
        assert!((axis.y(0.) - 928.).abs() < 1e-3);
        assert_eq!(axis.y(3.), 578.);
        let easy = super::tests::axis(&plan(&[(600, 50., 90.)]));
        assert!((easy.y(0.5) - (928. - 140.)).abs() < 1e-3);
    }

    #[test]
    fn on_the_ride_there_is_room_over_the_highest_target() {
        for (highest, y) in [(80., 704.), (100., 648.), (120., 648.), (200., 648.)] {
            let own = ride(&plan(&[(600, 50., 50.), (600, highest, highest)]));
            assert!((own.y(highest / 100.) - y).abs() < 1e-3, "{highest}");
            // and nobody leaves the graph
            assert_eq!(own.y(9.), 604.);
            assert_eq!(own.ends(), [44., 1556.]);
        }
    }
}
