//! Lines made of straight pieces, arcs of circles and, where a line leans, a few curves: all that is drawn on a screen beside
//! figures and words.
//!
//! Pixels of the design, X to the right and Y down. A [`Path`] knows its length, so that something can travel along it
//! or a part of it can be cut out, and writes itself down for Slint.
use glam::{Vec2, vec2};
use std::{
    f32::consts::{FRAC_PI_2, PI, TAU},
    fmt::Write,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Line {
        from: Vec2,
        to: Vec2,
    },
    /// Radians, from X towards Y. `sweep` is below 0 against that.
    Arc {
        centre: Vec2,
        radius: f32,
        start: f32,
        sweep: f32,
    },
    /// A cubic curve: from the first place to the last, with the direction in which the second lies from there, and coming
    /// from that of the third.
    Curve([Vec2; 4]),
}

/// The places in 0 to 1 at which a curve is measured, and what each of them counts (Gauss and Legendre).
const MEASURED: [(f32, f32); 5] = [
    (0.046_910_077, 0.118_463_44),
    (0.230_765_34, 0.239_314_34),
    (0.5, 0.284_444_44),
    (0.769_234_66, 0.239_314_34),
    (0.953_089_9, 0.118_463_44),
];
/// So many places of a curve are looked at for the nearest one, or for the highest.
const LOOKED: u32 = 16;

impl Piece {
    pub fn length(&self) -> f32 {
        match *self {
            Self::Line { from, to } => from.distance(to),
            Self::Arc { radius, sweep, .. } => radius * sweep.abs(),
            Self::Curve([a, b, c, d]) => {
                let speed = |at: f32| {
                    let left = 1. - at;
                    let [p, q, r] = [b - a, c - b, d - c];
                    3. * (left * left * p + 2. * left * at * q + at * at * r).length()
                };
                MEASURED
                    .iter()
                    .map(|(at, counts)| counts * speed(*at))
                    .sum()
            }
        }
    }

    /// The place at a share of the way.
    pub fn at(&self, share: f32) -> Vec2 {
        match *self {
            Self::Line { from, to } => from.lerp(to, share),
            Self::Arc {
                centre,
                radius,
                start,
                sweep,
            } => centre + radius * Vec2::from_angle(start + sweep * share),
            Self::Curve(own) => cut(own, share)[0][3],
        }
    }

    /// The part between two shares of the way.
    fn part(&self, from: f32, to: f32) -> Self {
        match *self {
            Self::Line { .. } => Self::Line {
                from: self.at(from),
                to: self.at(to),
            },
            Self::Arc {
                centre,
                radius,
                start,
                sweep,
            } => Self::Arc {
                centre,
                radius,
                start: start + sweep * from,
                sweep: sweep * (to - from),
            },
            Self::Curve(own) => {
                let before = cut(own, to)[0];
                Self::Curve(cut(before, if to > 0. { from / to } else { 0. })[1])
            }
        }
    }

    /// The share of the way at which it is nearest to a place.
    fn beside(&self, at: Vec2) -> f32 {
        let share = match *self {
            Self::Line { from, to } => (at - from).dot(to - from) / from.distance_squared(to),
            Self::Arc {
                centre,
                start,
                sweep,
                ..
            } => {
                // counted from the middle of the arc, so that no end of it is beyond half a turn
                let turn = (at - centre).to_angle() - start - sweep / 2.;
                0.5 + ((turn + PI).rem_euclid(TAU) - PI) / sweep
            }
            Self::Curve(_) => {
                let far = |share: f32| self.at(share).distance_squared(at);
                let nearest = |from: f32, step: f32| {
                    let places = (0..=LOOKED).map(|i| (from + i as f32 * step).clamp(0., 1.));
                    let nearer = |a: f32, b: f32| if far(b) < far(a) { b } else { a };
                    places.reduce(nearer).unwrap_or_default()
                };
                let step = 1. / LOOKED as f32;
                let about = nearest(0., step);
                nearest(about - step, 2. * step * step)
            }
        };
        share.clamp(0., 1.)
    }

    /// The direction at the beginning and at the end.
    #[cfg(test)]
    fn heads(&self) -> [Vec2; 2] {
        match *self {
            Self::Line { from, to } => [(to - from).normalize(); 2],
            Self::Arc { start, sweep, .. } => {
                [start, start + sweep].map(|angle| Vec2::from_angle(angle).perp() * sweep.signum())
            }
            Self::Curve([a, b, c, d]) => [(b - a).normalize(), (d - c).normalize()],
        }
    }
}

/// A curve in two at a share of it.
fn cut([a, b, c, d]: [Vec2; 4], share: f32) -> [[Vec2; 4]; 2] {
    let [ab, bc, cd] = [(a, b), (b, c), (c, d)].map(|(a, b)| a.lerp(b, share));
    let [before, after] = [ab.lerp(bc, share), bc.lerp(cd, share)];
    let at = before.lerp(after, share);
    [[a, ab, before, at], [at, after, cd, d]]
}

/// A corner between two others, rounded by this radius, or by less: it has at most half of the way to either of them. None
/// where it goes straight on.
fn turn([before, corner, after]: [Vec2; 3], radius: f32) -> Option<Piece> {
    let [back, on] = [before, after].map(|own| (own - corner).normalize());
    // half of the angle between the two ways
    let half = back.angle_to(on).abs() / 2.;
    if half > FRAC_PI_2 - 1e-3 {
        return None;
    }
    let reach = (radius / half.tan())
        .min(before.distance(corner) / 2.)
        .min(corner.distance(after) / 2.);
    let radius = reach * half.tan();
    let [begin, end] = [back, on].map(|way| corner + way * reach);
    let centre = corner + (back + on).normalize() * (radius / half.sin());
    let start = (begin - centre).to_angle();
    let sweep = ((end - centre).to_angle() - start + PI).rem_euclid(TAU) - PI;
    Some(Piece::Arc {
        centre,
        radius,
        start,
        sweep,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path(Vec<Piece>);

impl Path {
    pub fn new(pieces: Vec<Piece>) -> Self {
        Self(pieces)
    }

    /// Straight from corner to corner, with every corner rounded by this radius, or by less where two corners are too
    /// close for it.
    pub fn round(corners: &[Vec2], radius: f32) -> Self {
        let mut corners = corners.to_vec();
        corners.dedup_by(|b, a| a.distance(*b) < 1e-3);
        let mut pieces = Vec::new();
        let Some(&first) = corners.first() else {
            return Self::default();
        };
        let mut from = first;
        for around in corners.windows(3) {
            if let Some(turn) = turn([around[0], around[1], around[2]], radius) {
                let to = turn.at(0.);
                pieces.push(Piece::Line { from, to });
                pieces.push(turn);
                from = turn.at(1.);
            }
        }
        pieces.push(Piece::Line {
            from,
            to: corners[corners.len() - 1],
        });
        pieces.retain(|piece| piece.length() > 1e-4);
        Self(pieces)
    }

    /// The same around a shape and back to where it began.
    pub fn closed(corners: &[Vec2], radius: f32) -> Self {
        let count = corners.len();
        let turns = (0..count).filter_map(|i| {
            turn(
                [i + count - 1, i, i + 1].map(|i| corners[i % count]),
                radius,
            )
        });
        let turns: Vec<_> = turns.collect();
        let pieces = turns.iter().zip(turns.iter().cycle().skip(1));
        let pieces = pieces.flat_map(|(own, next)| {
            let (from, to) = (own.at(1.), next.at(0.));
            [*own, Piece::Line { from, to }]
        });
        Self(pieces.filter(|piece| piece.length() > 1e-4).collect())
    }

    pub fn pieces(&self) -> &[Piece] {
        &self.0
    }

    pub fn length(&self) -> f32 {
        self.0.iter().map(Piece::length).sum()
    }

    /// The place after so many pixels of the way.
    pub fn at(&self, way: f32) -> Vec2 {
        let mut left = way.max(0.);
        for piece in &self.0 {
            let length = piece.length();
            if left <= length {
                return piece.at(left / length);
            }
            left -= length;
        }
        self.0.last().map_or(Vec2::ZERO, |piece| piece.at(1.))
    }

    /// The pieces that reach left of `right`, and those that reach right of `left`. The path never goes back.
    pub fn around(&self, left: f32, right: f32) -> [Self; 2] {
        let ends = |piece: &Piece| [piece.at(0.).x, piece.at(1.).x];
        let before = self.0.iter().take_while(|own| ends(own)[0] <= right);
        let after = self.0.iter().skip_while(|own| ends(own)[1] < left);
        [before.copied().collect(), after.copied().collect()].map(Self)
    }

    /// The part between two places on the way.
    pub fn part(&self, from: f32, to: f32) -> Self {
        let mut begins = 0.;
        let mut pieces = Vec::new();
        for piece in &self.0 {
            let length = piece.length();
            let [a, b] = [from, to].map(|way| ((way - begins) / length).clamp(0., 1.));
            if a < b {
                pieces.push(piece.part(a, b));
            }
            begins += length;
        }
        Self(pieces)
    }

    /// How long the way is to the place on it that is nearest to `at` and no more than `near` before or behind it in X. Where
    /// it is interrupted there, as far as it goes. The path never goes back.
    pub fn way_beside(&self, at: Vec2, near: f32) -> f32 {
        let (mut begins, mut gone, mut best) = (0., 0., None);
        for piece in &self.0 {
            let [from, to] = [0., 1.].map(|share| piece.at(share).x);
            if to < at.x - near {
                gone = begins + piece.length();
            } else if from <= at.x + near {
                let share = piece.beside(at);
                let far = piece.at(share).distance(at);
                if best.is_none_or(|(least, _)| far < least) {
                    best = Some((far, begins + share * piece.length()));
                }
            }
            begins += piece.length();
        }
        best.map_or(gone, |(_, way)| way)
    }

    /// The place where it ends.
    pub fn end(&self) -> Option<Vec2> {
        self.0.last().map(|piece| piece.at(1.))
    }

    /// The same way in dashes, with a space after each.
    pub fn dashed(&self, dash: f32, space: f32) -> Self {
        let length = self.length();
        let count = (length / (dash + space)).ceil() as u32;
        let begins = (0..count).map(|i| i as f32 * (dash + space));
        let dashes = begins.map(|at| self.part(at, (at + dash).min(length)));
        Self(dashes.flat_map(|dash| dash.0).collect())
    }

    /// The least and the greatest X and Y. The arcs are taken as parts of a quarter of a circle that begins or ends level
    /// or upright, as all here are.
    pub fn bounds(&self) -> [Vec2; 2] {
        let ends = self.0.iter().flat_map(|piece| {
            let places = match piece {
                Piece::Curve(_) => LOOKED,
                _ => 1,
            };
            (0..=places).map(move |i| piece.at(i as f32 / places as f32))
        });
        let bounds = [Vec2::INFINITY, Vec2::NEG_INFINITY];
        let bounds = ends.fold(bounds, |[a, b], p| [a.min(p), b.max(p)]);
        if self.0.is_empty() {
            [Vec2::ZERO; 2]
        } else {
            bounds
        }
    }

    /// The path in the language of SVG, seen from `origin` and `scale` times as large.
    pub fn commands(&self, origin: Vec2, scale: f32) -> String {
        let mut out = String::new();
        let put = |out: &mut String, letter: char, points: &[Vec2]| {
            out.push(letter);
            for p in points {
                let p = (*p - origin) * scale;
                for value in [p.x, p.y] {
                    out.push(' ');
                    write_thousandths(out, value);
                }
            }
        };
        let mut pen = None;
        for piece in &self.0 {
            let from = piece.at(0.);
            if pen.is_none_or(|pen: Vec2| pen.distance(from) > 1e-2) {
                put(&mut out, 'M', &[from]);
            }
            match *piece {
                Piece::Line { to, .. } => put(&mut out, 'L', &[to]),
                Piece::Arc {
                    centre,
                    radius,
                    start,
                    sweep,
                } => {
                    // a cubic curve follows a quarter of a circle to 0.03 per cent
                    let parts = (sweep.abs() / (FRAC_PI_2 + 1e-3)).ceil().max(1.);
                    let turn = sweep / parts;
                    let arm = radius * 4. / 3. * (turn / 4.).tan();
                    for i in 0..parts as u32 {
                        let a = Vec2::from_angle(start + turn * i as f32);
                        let b = Vec2::from_angle(start + turn * (i + 1) as f32);
                        let [p, q] = [a, b].map(|way| centre + radius * way);
                        put(&mut out, 'C', &[p + a.perp() * arm, q - b.perp() * arm, q]);
                    }
                }
                Piece::Curve([_, a, b, to]) => put(&mut out, 'C', &[a, b, to]),
            }
            pen = Some(piece.at(1.));
        }
        out
    }
}

/// Three digits after the point. Wires are written for every frame, and the way of `format!` to exact digits is long.
fn write_thousandths(out: &mut String, value: f32) {
    let all = (f64::from(value) * 1000.).round() as i64;
    if all < 0 {
        out.push('-');
    }
    let all = all.unsigned_abs();
    let _ = write!(out, "{}.", all / 1000);
    let digit = |place| char::from(b'0' + (all / place % 10) as u8);
    out.extend([digit(100), digit(10), digit(1)]);
}

/// Strokes straight down, each from its top and as long as it says.
pub fn strokes(tops: impl Iterator<Item = (Vec2, f32)>) -> Path {
    Path(
        tops.map(|(top, length)| Piece::Line {
            from: top,
            to: top + vec2(0., length),
        })
        .collect(),
    )
}

#[cfg(test)]
pub mod check {
    use super::*;

    /// No gap and no kink between any two pieces.
    pub fn is_smooth(path: &Path) {
        for pair in path.0.windows(2) {
            let gap = pair[0].at(1.).distance(pair[1].at(0.));
            assert!(gap < 0.01, "a gap of {gap} px between {pair:?}");
            let kink = pair[0].heads()[1].angle_to(pair[1].heads()[0]);
            // the ends of a piece of a hundredth of a pixel are rounded by more than that says of its direction
            let rounded = 3e-4 / pair[0].length().min(pair[1].length());
            assert!(
                kink.abs() < 0.01 + rounded,
                "a kink of {kink} between {pair:?}"
            );
        }
    }

    pub fn radii(path: &Path) -> impl Iterator<Item = f32> {
        path.0.iter().filter_map(|piece| match piece {
            Piece::Arc { radius, .. } => Some(*radius),
            Piece::Line { .. } | Piece::Curve(_) => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner() -> Path {
        Path::round(&[vec2(0., 0.), vec2(100., 0.), vec2(100., 50.)], 10.)
    }

    #[test]
    fn a_corner_is_a_quarter_of_a_circle() {
        let path = corner();
        check::is_smooth(&path);
        assert!((path.length() - (90. + 40. + 5. * PI)).abs() < 1e-3);
        assert!(path.at(0.).distance(vec2(0., 0.)) < 1e-4);
        assert!(path.at(1e6).distance(vec2(100., 50.)) < 1e-3);
        let middle = path.at(90. + 2.5 * PI);
        let far = 10. * (1. - FRAC_PI_2.cos().max(0.5_f32.sqrt()));
        assert!(middle.distance(vec2(100. - far, far)) < 1e-3, "{middle}");
    }

    #[test]
    fn corners_too_close_for_their_radius_share_the_way() {
        let path = Path::round(
            &[vec2(0., 0.), vec2(50., 0.), vec2(50., 12.), vec2(100., 12.)],
            10.,
        );
        check::is_smooth(&path);
        assert!(check::radii(&path).all(|radius| (radius - 6.).abs() < 1e-3));
    }

    #[test]
    fn two_parts_are_the_whole() {
        let path = corner();
        let (a, b) = (path.part(0., 97.), path.part(97., path.length()));
        assert!((a.length() - 97.).abs() < 1e-3);
        assert!((a.length() + b.length() - path.length()).abs() < 1e-3);
        assert!(a.at(1e6).distance(b.at(0.)) < 1e-3);
        assert_eq!(path.part(20., 20.), Path::default());
    }

    #[test]
    fn dashes_go_around_corners() {
        let path = corner();
        let dashed = path.dashed(16., 8.);
        let gaps = dashed
            .0
            .windows(2)
            .map(|own| own[0].at(1.).distance(own[1].at(0.)));
        assert_eq!(gaps.filter(|gap| *gap > 1.).count(), 6);
        assert!(dashed.at(20.).distance(path.at(28.)) < 1e-3);
        assert_eq!(dashed.commands(Vec2::ZERO, 1.).matches('M').count(), 7);
    }

    #[test]
    fn a_curve_is_measured_cut_and_found_like_any_other_piece() {
        // a quarter of a circle, once as such and once as a curve
        let arm = 10. * 4. / 3. * (FRAC_PI_2 / 4.).tan();
        let own = [
            vec2(0., 0.),
            vec2(arm, 0.),
            vec2(10., 10. - arm),
            vec2(10., 10.),
        ];
        let path = Path::new(vec![Piece::Curve(own)]);
        assert!((path.length() - 5. * PI).abs() < 0.01);
        let (a, b) = (path.part(0., 4.), path.part(4., path.length()));
        assert!((a.length() + b.length() - path.length()).abs() < 0.01);
        assert!(a.at(1e6).distance(b.at(0.)) < 1e-3);
        check::is_smooth(&Path::new([a.pieces(), b.pieces()].concat()));
        assert_eq!(path.bounds(), [Vec2::ZERO, vec2(10., 10.)]);
        for way in [0., 3., 8., 15.] {
            let at = path.at(way);
            let beside = at + (at - vec2(0., 10.)).normalize() * 2.;
            assert!((path.way_beside(beside, 5.) - way).abs() < 0.3, "{way}");
        }
        assert!(path.commands(Vec2::ZERO, 1.).ends_with("10.000 10.000"));
        // over the top of a dome, where neither end is the highest place
        let dome = [vec2(0., 5.), vec2(3., 0.), vec2(7., 0.), vec2(10., 5.)];
        let [least, _] = Path::new(vec![Piece::Curve(dome)]).bounds();
        assert!((least.y - 1.25).abs() < 1e-3);
    }

    #[test]
    fn slint_gets_one_stroke() {
        let commands = corner().commands(vec2(-1., -2.), 2.);
        assert!(commands.starts_with("M 2.000 4.000L 182.000 4.000C "));
        assert_eq!(commands.matches('M').count(), 1);
        assert_eq!(Path::default().commands(Vec2::ZERO, 1.), "");
    }

    #[test]
    fn numbers_have_three_digits_after_the_point() {
        for (value, text) in [
            (0., "0.000"),
            (-0.25, "-0.250"),
            (1599.9996, "1600.000"),
            (12.0456, "12.046"),
            (-0.0001, "0.000"),
        ] {
            let mut out = String::new();
            write_thousandths(&mut out, value);
            assert_eq!(out, text);
        }
    }

    #[test]
    fn a_line_cut_at_an_upright_is_whole_on_both_sides_of_it() {
        let corners = [
            vec2(0., 90.),
            vec2(0., 40.),
            vec2(60., 40.),
            vec2(60., 20.),
            vec2(140., 20.),
        ];
        let path = Path::round(&corners, 8.);
        let [before, after] = path.around(95., 105.);
        // the cut is in the last level, so the first part is all of it and the second only that level
        assert_eq!(before, path);
        assert_eq!((after.pieces().len(), after.end()), (1, path.end()));
        let [before, after] = path.around(20., 30.);
        assert_eq!(before.end().map(|end| end.x), Some(52.));
        assert_eq!(after.pieces()[0], *before.pieces().last().unwrap());
        assert_eq!(after.end(), path.end());
    }
}
