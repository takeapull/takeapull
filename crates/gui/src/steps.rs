//! The stepped line, the signature of the app: a line of one weight over levels. A ramp is a level that leans.
//!
//! Where it steps from one level to the next it turns twice, on arcs of circles. The radius of an arc is that of the
//! corners of the line, but never more than half the width of its level. So a single column has a round top and a level of
//! two columns is a dome. In a low step the arcs stay as large as [`BEND`] says and turn by less than a quarter instead: a
//! difference of a few pixels is a soft wave and never a kink. Levels of equal height are one straight line.
//!
//! Beside a level that leans the corners are the same ones, leaning with it: they leave it in its direction and come
//! upright into the step. Where it ends at the height of the next one there is no step, but one round bend.
use crate::path::{Path, Piece};
use glam::{Vec2, vec2};
use std::f32::consts::FRAC_PI_2;

/// No arc is tighter than so many weights of the line, unless its level is too narrow.
const BEND: f32 = 1.25;
/// Pixels that nobody sees: levels closer than this are one.
const LEVEL: f32 = 0.05;
/// Leans that differ by less are the same.
const STRAIGHT: f32 = 1e-3;

/// A part of the line at one height. Levels that follow each other share their border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub from: f32,
    pub to: f32,
    /// Its height, and, if it leans, that of its middle.
    pub at: f32,
    /// Pixels that it goes down for each to the right.
    pub lean: f32,
}

impl Level {
    pub fn flat(from: f32, to: f32, at: f32) -> Self {
        Self {
            from,
            to,
            at,
            lean: 0.,
        }
    }

    /// From one height to another.
    pub fn leaning(from: f32, to: f32, [a, b]: [f32; 2]) -> Self {
        Self {
            from,
            to,
            at: (a + b) / 2.,
            lean: if to > from { (b - a) / (to - from) } else { 0. },
        }
    }

    pub fn width(&self) -> f32 {
        self.to - self.from
    }

    /// The heights at its beginning and at its end.
    pub fn ends(&self) -> [f32; 2] {
        let half = self.lean * self.width() / 2.;
        [self.at - half, self.at + half]
    }

    /// Its height at a place, and beside it as if it went on.
    pub fn height(&self, x: f32) -> f32 {
        self.at + self.lean * (x - (self.from + self.to) / 2.)
    }

    /// The part of it between two places.
    pub fn part(&self, from: f32, to: f32) -> Self {
        Self::leaning(from, to, [from, to].map(|x| self.height(x)))
    }

    /// The same on another ground, and so much lower over it.
    pub fn lowered(&self, [from, to]: [f32; 2], share: f32) -> Self {
        Self {
            at: to + (self.at - from) * share,
            lean: self.lean * share,
            ..*self
        }
    }

    /// The same between other borders.
    pub fn between(&self, from: f32, to: f32) -> Self {
        Self::leaning(from, to, self.ends())
    }

    /// Whether the two are parts of levels with one direction.
    fn is_along(&self, other: &Self) -> bool {
        (self.lean - other.lean).abs() < STRAIGHT
    }
}

/// How far it is up or down from a level to the next one.
pub fn rise(a: &Level, b: &Level) -> f32 {
    b.ends()[0] - a.ends()[1]
}

/// How a line is drawn, in pixels of the design.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pen {
    pub weight: f32,
    /// The greatest radius of its corners.
    pub corner: f32,
}

/// Columns of one width as levels, the first from `left` on.
pub fn columns(left: f32, pitch: f32, heights: &[f32]) -> Vec<Level> {
    let border = |i: usize| left + i as f32 * pitch;
    let levels = heights.iter().enumerate();
    let levels = levels.map(|(i, at)| Level::flat(border(i), border(i + 1), *at));
    levels.collect()
}

/// Levels that follow each other in one direction become one at their mean, as long as none is `least` or more away from the
/// mean of those before it.
pub fn join(levels: &[Level], least: f32) -> Vec<Level> {
    let mut joined: Vec<Level> = Vec::new();
    for level in levels.iter().filter(|level| level.width() > 1e-4) {
        match joined.last_mut() {
            Some(own) if own.is_along(level) && rise(own, level).abs() < least => {
                *own = mean(own, level);
            }
            _ => joined.push(*level),
        }
    }
    joined
}

/// Two levels that follow each other as one, which leans as the wider one does.
pub fn mean(a: &Level, b: &Level) -> Level {
    let area = a.at * a.width() + b.at * b.width();
    Level {
        from: a.from,
        to: b.to,
        at: area / (a.width() + b.width()),
        lean: if b.width() > a.width() {
            b.lean
        } else {
            a.lean
        },
    }
}

/// The line over levels that follow each other. `ground`: the heights from which it comes up at its beginning and to which
/// it goes down at its end, if it does.
pub fn line(levels: &[Level], pen: Pen, ground: [Option<f32>; 2]) -> Path {
    let levels = join(levels, LEVEL);
    let (Some(first), Some(last)) = (levels.first(), levels.last()) else {
        return Path::default();
    };
    let [begins, ends] = [first.ends()[0], last.ends()[1]];
    let mut line = Line {
        pieces: Vec::with_capacity(4 * levels.len() + 4),
        pen: vec2(first.from, ground[0].unwrap_or(begins)),
    };
    // half of the width of a level is for the step at either end of it
    let room = |level: &Level| pen.corner.min(level.width() / 2.);
    if let Some(ground) = ground[0] {
        let rise = begins - ground;
        let radius = room(first).min(rise.abs() / 2.);
        let corner = vec2(first.from, begins);
        line.arrive(corner, first.lean, rise, radius, FRAC_PI_2);
    }
    for pair in levels.windows(2) {
        let [a, b] = [&pair[0], &pair[1]];
        let rise = rise(a, b);
        let [from, to] = [vec2(a.to, a.ends()[1]), vec2(a.to, b.ends()[0])];
        if rise.abs() < LEVEL {
            line.bend(a, b, pen.corner);
            continue;
        }
        let bend = (rise.abs() / 2.).max(BEND * pen.weight);
        let [leaves, arrives] = [a, b].map(|level| room(level).min(bend));
        // two quarters of a circle, or as much of them as the step is high: they meet on the riser
        let share = (rise.abs() / (leaves + arrives)).min(1.);
        let turn = (share * (2. - share)).sqrt().atan2(1. - share);
        if share < 1. && !(a.lean == 0. && b.lean == 0.) {
            line.wave([(from, a.lean, leaves), (to, b.lean, arrives)], turn);
            continue;
        }
        line.leave(from, a.lean, rise, leaves, turn);
        line.arrive(to, b.lean, rise, arrives, turn);
    }
    if let Some(ground) = ground[1] {
        let rise = ground - ends;
        let radius = room(last).min(rise.abs() / 2.);
        line.leave(vec2(last.to, ends), last.lean, rise, radius, FRAC_PI_2);
    }
    line.straight(vec2(last.to, ground[1].unwrap_or(ends)));
    Path::new(line.pieces)
}

/// A line under way.
struct Line {
    pieces: Vec<Piece>,
    pen: Vec2,
}

impl Line {
    /// A straight piece, unless it is so short that it only is what the numbers were rounded by.
    fn straight(&mut self, to: Vec2) {
        if self.pen.distance(to) > 5e-3 {
            self.pieces.push(Piece::Line { from: self.pen, to });
            self.pen = to;
        }
    }

    fn round(&mut self, piece: Piece) {
        self.straight(piece.at(0.));
        self.pen = piece.at(1.);
        self.pieces.push(piece);
    }

    /// From a level that ends at `border` into the step there, down or up as `rise` says.
    fn leave(&mut self, border: Vec2, lean: f32, rise: f32, radius: f32, turn: f32) {
        if radius <= 0. {
            return;
        }
        let down = rise.signum();
        if lean == 0. {
            self.round(Piece::Arc {
                centre: border + vec2(-radius * turn.sin(), down * radius),
                radius,
                start: -down * FRAC_PI_2,
                sweep: down * turn,
            });
        } else {
            self.round(Piece::Curve(corner(border, vec2(-1., -lean), down, radius)));
        }
    }

    /// Out of a step into the level that begins at `border`.
    fn arrive(&mut self, border: Vec2, lean: f32, rise: f32, radius: f32, turn: f32) {
        if radius <= 0. {
            return;
        }
        let down = rise.signum();
        if lean == 0. {
            self.round(Piece::Arc {
                centre: border + vec2(radius * turn.sin(), -down * radius),
                radius,
                start: down * (FRAC_PI_2 + turn),
                sweep: -down * turn,
            });
        } else {
            let [a, b, c, d] = corner(border, vec2(1., lean), -down, radius);
            self.round(Piece::Curve([d, c, b, a]));
        }
    }

    /// Over a step too low for two quarters, where a level leans: from the first to the second in one wave, as steep in its
    /// middle as the arcs are that turn so far. Each has the place where its level ends or begins, its lean and the radius.
    fn wave(&mut self, [a, b]: [(Vec2, f32, f32); 2], turn: f32) {
        let [from, to] = [(a, -1.), (b, 1.)].map(|((border, lean, radius), way)| {
            border + vec2(1., lean) * way * radius * turn.sin()
        });
        let arm = (to.x - from.x) / (1. + turn.cos());
        let arms = [from + vec2(1., a.1) * arm, to - vec2(1., b.1) * arm];
        self.round(Piece::Curve([from, arms[0], arms[1], to]));
    }

    /// From a level into the next one that begins where it ends, in another direction.
    fn bend(&mut self, a: &Level, b: &Level, radius: f32) {
        let ends = [vec2(a.from, a.ends()[0]), vec2(a.to, a.ends()[1])];
        let way = Path::round(&[ends[0], ends[1], vec2(b.to, b.ends()[1])], radius);
        let own = way.pieces().iter();
        let arcs = own.filter(|own| matches!(own, Piece::Arc { .. }));
        arcs.for_each(|own| self.round(*own));
    }
}

/// A quarter of a circle beside an upright through `border`, leaning with its level: from the level, which goes away from
/// there in this direction, into the upright, down or up.
fn corner(border: Vec2, away: Vec2, down: f32, radius: f32) -> [Vec2; 4] {
    // the arms of a curve that follows a quarter of a circle
    let arm = 4. / 3. * (FRAC_PI_2 / 4.).tan();
    let upright = vec2(0., down * radius);
    [
        border + away * radius,
        border + away * radius * (1. - arm),
        border + upright * (1. - arm),
        border + upright,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::check;

    const PITCH: f32 = 24.;
    const FREE: [Option<f32>; 2] = [None; 2];

    fn pen(corner: f32) -> Pen {
        Pen { weight: 5., corner }
    }

    /// What every line keeps, whatever its levels are.
    fn check(levels: &[Level], corner: f32, ground: [Option<f32>; 2]) -> Path {
        let line = line(levels, pen(corner), ground);
        check::is_smooth(&line);
        assert!(check::radii(&line).all(|radius| radius <= corner + 1e-3));
        // no overshoot
        let heights = || {
            let own = levels.iter().flat_map(Level::ends);
            own.chain(ground.into_iter().flatten())
        };
        let [least, most] = line.bounds();
        assert!(least.y > heights().fold(f32::INFINITY, f32::min) - 0.06);
        assert!(most.y < heights().fold(f32::NEG_INFINITY, f32::max) + 0.06);
        // from end to end, and only to the right
        let (first, last) = (levels[0], levels[levels.len() - 1]);
        let ends = [
            vec2(first.from, ground[0].unwrap_or(first.ends()[0])),
            vec2(last.to, ground[1].unwrap_or(last.ends()[1])),
        ];
        assert!(line.at(0.).distance(ends[0]) < 0.06);
        assert!(line.at(1e9).distance(ends[1]) < 0.06);
        let ways = (0..=3000).map(|i| line.length() * i as f32 / 3000.);
        let places: Vec<_> = ways.map(|way| line.at(way)).collect();
        assert!(places.windows(2).all(|p| p[1].x >= p[0].x - 1e-2));
        // it comes to every level
        for level in &join(levels, LEVEL) {
            let middle = (level.from + level.to) / 2.;
            let near = |p: &&Vec2| (p.x - middle).abs() < level.width() / 4.;
            let height = |x: f32| level.at + level.lean * (x - middle);
            let off = places.iter().filter(near);
            let off = off.map(|p| (p.y - height(p.x)).abs() / vec2(1., level.lean).length());
            assert!(off.fold(f32::INFINITY, f32::min) < 0.06, "{level:?}");
        }
        line
    }

    /// With small and large corners, with and without a ground. Gives it with corners of a whole column.
    fn line_of(heights: &[f32]) -> Path {
        let levels = columns(10., PITCH, heights);
        for corner in [PITCH / 6., PITCH / 2., 3. * PITCH] {
            check(&levels, corner, FREE);
            check(&levels, corner, [Some(400.); 2]);
        }
        check(&levels, PITCH, FREE)
    }

    #[test]
    fn neighbours_of_equal_height_are_one_straight_line() {
        let line = line_of(&[50.; 5]);
        assert_eq!(line.pieces().len(), 1);
        assert_eq!(line.length(), 5. * PITCH);
    }

    #[test]
    fn a_step_is_two_equal_arcs_and_an_upright_if_there_is_room() {
        for (rise, radius, upright) in [
            // a wave: the arcs are as tight as may be, and turn by less than a quarter
            (0.06, 6.25, false),
            (1., 6.25, false),
            (5., 6.25, false),
            (12.4, 6.25, false),
            // an S of two quarters
            (20., 10., false),
            (47., 23.5, false),
            (60., 24., true),
        ] {
            for down in [-1., 1.] {
                let line = line_of(&[100., 100., 100. + down * rise, 100. + down * rise]);
                let radii: Vec<_> = check::radii(&line).collect();
                assert_eq!(radii.len(), 2);
                assert!(
                    radii.iter().all(|own| (own - radius).abs() < 1e-3),
                    "{radii:?}"
                );
                let own =
                    |piece: &&Piece| matches!(piece, Piece::Line { from, to } if from.x == to.x);
                assert_eq!(
                    line.pieces().iter().any(|piece| own(&piece)),
                    upright,
                    "{rise}"
                );
            }
        }
    }

    #[test]
    fn columns_of_nearly_equal_height_are_soft_waves() {
        let mut last = 0.;
        for rise in [0.06, 1., 2.5, 5., 10.] {
            let line = line_of(&[100., 100. - rise, 100., 100. + rise, 100.]);
            assert!(check::radii(&line).all(|radius| radius >= BEND * 5. - 1e-3));
            // the higher the step, the steeper, and upright only from two whole arcs on
            let steps = (0..400).map(|i| {
                let [a, b] = [i, i + 1].map(|i| line.at(line.length() * i as f32 / 400.));
                (b.y - a.y).abs().atan2(b.x - a.x)
            });
            let steepest = steps.fold(0., f32::max);
            assert!(
                steepest > last && steepest < FRAC_PI_2 - 0.1,
                "{steepest} at {rise}"
            );
            last = steepest;
        }
    }

    #[test]
    fn a_narrow_level_beside_a_wide_one_has_a_tighter_arc() {
        let level = Level::flat;
        let levels = [
            level(0., 60., 100.),
            level(60., 64., 60.),
            level(64., 100., 95.),
        ];
        let line = check(&levels, 16., FREE);
        let radii: Vec<_> = check::radii(&line).collect();
        assert_eq!(radii, [16., 2., 2., 16.]);
        // also when it is as narrow as a column that has just begun
        check(&[levels[0], level(60., 60.4, 97.)], 16., FREE);
    }

    #[test]
    fn a_single_column_has_a_round_top_and_a_single_gap_a_round_bottom() {
        for there in [20., 180.] {
            let line = line_of(&[100., 100., there, 100., 100.]);
            let radii: Vec<_> = check::radii(&line).collect();
            assert_eq!(radii[1..3], [PITCH / 2.; 2]);
            // no level piece on the column
            let level = line.pieces().iter().any(|piece| {
                matches!(piece, Piece::Line { from, to } if from.y == there && to.y == there)
            });
            assert!(!level);
        }
    }

    #[test]
    fn a_level_of_two_columns_is_a_dome_and_a_wider_one_has_a_roof() {
        let dome = line_of(&[100., 100., 20., 20., 100., 100.]);
        assert!(check::radii(&dome).all(|r| (r - PITCH).abs() < 1e-3));
        let wide = line_of(&[100., 100., 20., 20., 20., 100., 100.]);
        assert!(check::radii(&wide).all(|r| (r - PITCH).abs() < 1e-3));
        assert_eq!(wide.pieces().len(), dome.pieces().len() + 1);
    }

    #[test]
    fn lines_of_no_and_of_one_column() {
        assert_eq!(line(&[], pen(9.), FREE), Path::default());
        assert_eq!(line(&[], pen(9.), [Some(9.); 2]).length(), 0.);
        let one = line_of(&[70.]);
        assert_eq!((one.length(), one.pieces().len()), (PITCH, 1));
        // from the ground and back it is an arch
        let arch = check(&columns(0., PITCH, &[70.]), PITCH, [Some(100.); 2]);
        assert_eq!(check::radii(&arch).collect::<Vec<_>>(), [PITCH / 2.; 2]);
        // and one without a width is none
        assert_eq!(
            line(&columns(0., 0., &[70.]), pen(9.), FREE),
            Path::default()
        );
    }

    #[test]
    fn any_ride_is_smooth() {
        // steps from nothing to many columns high, narrow and wide, without a pattern
        let mut n = 7_u32;
        let mut chance = || {
            n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (n >> 16) as f32 % 1000. / 1000.
        };
        for _ in 0..60 {
            let steep = [0.4, 4., 40., 160.][(4. * chance()) as usize];
            let heights: Vec<_> = (0..40).map(|_| 100. + steep * chance()).collect();
            line_of(&heights);
        }
    }

    #[test]
    fn what_only_trembles_is_one_level_and_what_climbs_has_steps() {
        let mut heights = vec![100., 100.8, 99.4, 100.2];
        heights.extend((1..=6).map(|i| 100. - 1.5 * i as f32));
        let levels = join(&columns(0., 1., &heights), 2.);
        assert!((levels[0].to - 5.).abs() < 1e-6, "{levels:?}");
        assert_eq!(levels.len(), 4);
        let area = |levels: &[Level]| levels.iter().map(|own| own.width() * own.at).sum::<f32>();
        assert!((area(&levels) - heights.iter().sum::<f32>()).abs() < 1e-2);
    }

    /// Levels one after the other: how wide each is, and its heights at its beginning and at its end.
    fn leaning(levels: &[(f32, f32, f32)]) -> Vec<Level> {
        let mut from = 10.;
        let levels = levels.iter().map(|&(width, a, b)| {
            let to = from + width;
            Level::leaning(std::mem::replace(&mut from, to), to, [a, b])
        });
        levels.collect()
    }

    #[test]
    fn a_ramp_is_one_slope_with_round_corners() {
        for ground in [FREE, [Some(400.); 2]] {
            for levels in [
                // into a step up and into one down, and from both
                vec![(200., 300., 240.), (100., 100., 100.), (150., 230., 290.)],
                vec![(200., 240., 300.), (100., 360., 360.), (150., 230., 170.)],
                // without a step: a bend
                vec![(200., 300., 240.), (100., 240., 240.), (150., 240., 290.)],
                // low steps, in one direction and in two
                vec![(200., 300., 240.), (100., 236., 206.), (100., 203., 203.)],
                vec![(200., 300., 240.), (100., 246., 246.), (100., 244., 290.)],
                // steep and narrow
                vec![(100., 300., 300.), (20., 300., 120.), (100., 120., 120.)],
                vec![(100., 300., 300.), (20., 260., 120.), (12., 300., 300.)],
            ] {
                check(&leaning(&levels), 16., ground);
            }
        }
        let line = line(
            &leaning(&[(200., 300., 240.), (100., 100., 100.)]),
            pen(16.),
            FREE,
        );
        let [first, .., last] = line.pieces() else {
            panic!()
        };
        assert!(
            matches!(first, Piece::Line { from, to } if to.x == 194. && (from.y, to.y) == (300., 244.8))
        );
        assert!(matches!(last, Piece::Line { from, .. } if from.x == 226.));
    }

    #[test]
    fn parts_of_one_slope_are_one_level() {
        // three parts of one ramp, the second a little over it, and what does not lean
        let parts = leaning(&[
            (50., 300., 280.),
            (50., 279., 259.),
            (50., 260., 240.),
            (50., 240., 240.),
        ]);
        let own = join(&parts, 2.);
        assert_eq!(own.len(), 2);
        assert!((own[0].at - 269.67).abs() < 0.01 && (own[0].lean + 0.4).abs() < 1e-4);
        assert_eq!((own[0].from, own[0].to), (10., 160.));
        assert_eq!(join(&parts, 0.5).len(), 4);
    }
}
