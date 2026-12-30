//! The line of what a sensor has said, the last of it or a whole ride. It is made, and it moves, as that of the power on the
//! workout does; only its sizes are its own.
use crate::{
    graph::{self, Axis, Moving},
    path::Path,
    places::{Box, Trace},
    steps::{Level, Pen},
};
use glam::{Vec2, vec2};

/// The bounds of a whole ride are multiples of this.
const TENS: f32 = 10.;

/// How the line of the last readings is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub place: Trace,
    pub pen: Pen,
    /// Seconds that a new height takes.
    pub step: f64,
    /// Pixels of the screen for one of the design.
    pub dots: f32,
}

/// The last readings of a sensor, on their way from right to left.
#[derive(Clone, Debug, Default)]
pub struct Track {
    /// What they were made of: the seconds ridden, and the number on the screen.
    made_of: Option<(usize, Option<f32>)>,
    levels: Moving,
    /// How far "now" was when they were drawn, from the first second of the ride.
    now: Option<f32>,
}

impl Track {
    /// The line at a second of the ride, and the place of "now" at its end, if there is a reading now. None when both are as
    /// they were. `values`: one for each second, up to the last one that is over. `shown`: the number on the screen, at which
    /// the line ends. Where a whole column had no reading the line is interrupted.
    pub fn go_on(
        &mut self,
        values: &[Option<f32>],
        second: f64,
        shown: Option<f32>,
        look: Look,
    ) -> Option<(Path, Option<Vec2>)> {
        let (own, area) = (look.place, look.place.area);
        let span = own.columns * own.seconds;
        let pixels = area.width / span as f32;
        let count = second as usize;
        // it moves by whole pixels of the screen, so that it is as sharp as when it stands still
        let now = (second as f32 * pixels * look.dots).ceil() / look.dots;
        let fresh = self.made_of != Some((count, shown));
        if fresh {
            self.made_of = Some((count, shown));
            let first = count.saturating_sub(values.len());
            // a column begins at a whole multiple of its seconds, so it keeps its height while it moves on
            let mut begins = count.saturating_sub(span) / own.seconds * own.seconds;
            if begins < first {
                begins = first.next_multiple_of(own.seconds).min(count);
            }
            let values = &values[begins - first..];
            let time = Axis::of_time([begins as f32 * pixels, pixels], own.seconds as u32);
            let heights = heights(values, shown, own, look.pen);
            let axis = time.with_readings(area, heights, look.pen);
            let levels = graph::read(&axis, values, shown);
            self.levels.set(levels, second);
        }
        let moves = self.levels.go_on(second, look.step);
        let come = self.now.replace(now) != Some(now);
        if !fresh && !moves && !come {
            return None;
        }
        let right = area.x + area.width;
        let place = |x: f32| (x - now + right).max(area.x);
        let levels = self.levels.drawn().iter();
        let levels = levels.filter(|own| own.from <= now && place(own.to) > area.x);
        let mut levels: Vec<_> = levels
            .map(|own| Level::flat(place(own.from), place(own.to), own.at))
            .collect();
        // it goes on up to now
        let ends = levels.last_mut().filter(|_| shown.is_some());
        let at = ends.map(|last| {
            last.to = right;
            vec2(right, last.at)
        });
        let axis = Axis::of_time([0.; 2], 1).with_readings(area, [0.; 2], look.pen);
        Some((graph::ridden_line(&levels, &axis, [false; 2]), at))
    }
}

/// The reading in the middle of the band, and the pixels for one more: the mean of what is seen, and as many as the place has,
/// or fewer if the lowest and the highest column would not be in it.
fn heights(values: &[Option<f32>], shown: Option<f32>, own: Trace, pen: Pen) -> [f32; 2] {
    let columns = || values.chunks(own.seconds).filter_map(mean).chain(shown);
    let low = columns().fold(f32::INFINITY, f32::min);
    let high = columns().fold(f32::NEG_INFINITY, f32::max);
    if low > high {
        return [0., 1.];
    }
    let span = own.span.max(high - low);
    let middle = mean(values).or(shown).unwrap_or(low);
    let middle = middle.min(low + span / 2.).max(high - span / 2.);
    [middle, (own.area.height - pen.weight) / span]
}

/// The line over a whole ride, under the graph of its workout, in a band that holds everything between the lowest and the
/// highest value. `values`: one for each second of the workout; where a whole column has none the line is interrupted.
pub fn whole(values: &[Option<f32>], axis: &Axis, band: Box, pen: Pen) -> Path {
    let known = || values.iter().flatten().copied();
    let low = (known().fold(f32::INFINITY, f32::min) / TENS).floor() * TENS;
    let high = (known().fold(f32::NEG_INFINITY, f32::max) / TENS).ceil() * TENS;
    if low > high {
        return Path::default();
    }
    let span = (high - low).max(TENS);
    let heights = [low + span / 2., (band.height - pen.weight) / span];
    let axis = axis.with_readings(band, heights, pen);
    graph::ridden_line(&graph::read(&axis, values, None), &axis, [false; 2])
}

fn mean(values: &[Option<f32>]) -> Option<f32> {
    let known = || values.iter().flatten();
    let sum: f32 = known().sum();
    (known().count() > 0).then(|| sum / known().count() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        feed::{Plan, PlannedStep},
        graph::{Look as Drawn, NARROW},
        path::{Piece, check},
    };

    /// Two pixels for each second and for each beat, columns of five seconds, and the middle at 41.5.
    const OWN: Trace = Trace {
        area: Box {
            x: 30.,
            y: 0.,
            width: 200.,
            height: 83.,
        },
        columns: 20,
        seconds: 5,
        span: 40.,
    };
    const PEN: Pen = Pen {
        weight: 3.,
        corner: 8.,
    };
    const LOOK: Look = Look {
        place: OWN,
        pen: PEN,
        step: 0.3,
        dots: 2.,
    };

    type Line = (Path, Option<Vec2>);

    /// The line at a second, with the last reading on the screen, after everything has come to its height.
    fn at(values: &[Option<f32>], second: f64) -> Line {
        let count = second as usize;
        let shown = count.checked_sub(1).and_then(|last| values[last]);
        with(values, second, shown)
    }

    fn with(values: &[Option<f32>], second: f64, shown: Option<f32>) -> Line {
        let count = second as usize;
        let from = count.saturating_sub(120);
        let look = Look { step: 0., ..LOOK };
        let line = Track::default().go_on(&values[from..count], second, shown, look);
        line.unwrap()
    }

    /// Where it is level: from, to and height.
    fn levels(path: &Path) -> Vec<[f32; 3]> {
        let pieces = path.pieces().iter();
        let level = pieces.filter_map(|own| match own {
            Piece::Line { from, to } if (from.y - to.y).abs() < 1e-3 => Some([from.x, to.x, to.y]),
            _ => None,
        });
        level.collect()
    }

    #[test]
    fn a_column_is_the_mean_of_its_seconds() {
        // one second in five is ten higher: nobody sees it
        let values: Vec<_> = (0..200)
            .map(|i| Some(if i % 5 == 2 { 90. } else { 80. }))
            .collect();
        let (path, now) = with(&values, 200., Some(82.));
        assert_eq!(path.pieces().len(), 1);
        assert_eq!((path.at(0.), path.end()), (vec2(30., 41.5), now));
        assert_eq!(now, Some(vec2(230., 41.5)));
        // it ends at the number on the screen, on the spot when a column has just been closed
        let (path, now) = with(&values, 200., Some(90.));
        assert_eq!(
            (path.end(), now),
            (Some(vec2(230., 25.5)), Some(vec2(230., 25.5)))
        );
        // twenty seconds of ten more are four columns, two pixels higher for each
        let mut values = vec![Some(80.); 200];
        values[150..170].fill(Some(90.));
        let (path, _) = at(&values, 200.);
        check::is_smooth(&path);
        let own = levels(&path);
        let heights: Vec<_> = own.iter().map(|own| own[2]).collect();
        assert_eq!(heights, [45.5, 25.5, 45.5]);
        let [low, high] = path.bounds();
        assert_eq!((low.x, high.x), (30., 230.));
        // up in the middle of its column's border, down likewise
        assert!((own[0][1] - 130.).abs() <= PEN.corner && (own[1][0] - 130.).abs() <= PEN.corner);
        assert!((own[1][1] - 170.).abs() <= PEN.corner && (own[2][0] - 170.).abs() <= PEN.corner);
    }

    #[test]
    fn it_travels_with_time_by_whole_pixels_of_the_screen() {
        let wave = |i: usize| Some(if i % 20 < 10 { 80. } else { 90. });
        let values: Vec<_> = (0..500).map(wave).collect();
        let corners = |second: f64| -> Vec<Vec2> {
            let (path, now) = with(&values, second, Some(85.));
            assert_eq!(now.unwrap().x, 230.);
            let pieces = path.pieces().iter();
            let arcs = pieces.filter(|own| matches!(own, Piece::Arc { .. }));
            arcs.map(|own| own.at(0.)).collect()
        };
        let before = corners(402.);
        assert!(before.len() > 15);
        for (second, way) in [(402.1, 0.5), (402.25, 0.5), (402.5, 1.), (402.9, 2.)] {
            let after = corners(second);
            for own in after.iter().filter(|own| own.x > 45. && own.x < 215.) {
                let earlier = *own + vec2(way, 0.);
                let is = |own: &Vec2| own.distance(earlier) < 1e-2;
                assert!(before.iter().any(is), "{second}: {own}");
            }
        }
    }

    #[test]
    fn between_two_pixels_nothing_is_drawn() {
        let values = [Some(80.); 100];
        let mut own = Track::default();
        let mut go_on = |second: f64| {
            let count = second as usize;
            own.go_on(&values[..count], second, Some(80.), LOOK)
                .is_some()
        };
        assert!(go_on(50.1));
        // half a pixel of the design is a quarter of a second
        assert!(!go_on(50.11) && !go_on(50.24));
        assert!(go_on(50.26));
        assert!(!go_on(50.27));
    }

    #[test]
    fn a_new_height_comes_within_a_moment() {
        let values = [Some(80.); 100];
        let mut own = Track::default();
        let mut now = |second: f64, shown: f32| {
            let count = second as usize;
            let line = own.go_on(&values[..count], second, Some(shown), LOOK);
            line.map(|own| own.1.unwrap().y)
        };
        assert_eq!(now(52., 80.), Some(41.5));
        now(52.4, 80.);
        assert_eq!(now(52.5, 90.), Some(41.5));
        assert_eq!(now(52.65, 90.), Some(31.5));
        assert_eq!(now(52.8, 90.), Some(21.5));
    }

    #[test]
    fn it_begins_at_the_right_and_stops_with_the_sensor() {
        let values = [Some(90.); 200];
        let (path, now) = at(&values, 8.);
        assert_eq!(path.bounds()[0].x, 230. - 16.);
        assert_eq!(now, Some(vec2(230., 41.5)));
        // the second under way goes with it
        assert_eq!(at(&values, 8.5).0.bounds()[0].x, 230. - 17.);
        // before there was a reading, and before the first second is over
        assert_eq!(at(&[None; 60], 50.), (Path::default(), None));
        let (path, now) = with(&[], 0.5, Some(90.));
        assert_eq!((path.bounds()[0].x, now), (229., Some(vec2(230., 41.5))));
    }

    #[test]
    fn where_a_whole_column_has_nothing_there_is_no_line() {
        let ends = |path: &Path| -> Vec<_> {
            let pieces = path.pieces().iter();
            pieces.map(|own| [own.at(0.).x, own.at(1.).x]).collect()
        };
        let mut values = [Some(120.); 200];
        // three seconds are missing in one column, and two columns in all
        values[121..124].fill(None);
        values[150..160].fill(None);
        let (path, now) = at(&values, 200.);
        assert_eq!(ends(&path), [[30., 130.], [150., 230.]]);
        assert_eq!(now, Some(vec2(230., 41.5)));
        // it is there again: the line begins with that
        let (path, now) = with(&values, 157.5, Some(120.));
        assert_eq!(ends(&path), [[30., 215.], [229., 230.]]);
        assert!(now.is_some());
        // and one that is gone has no "now"
        assert_eq!(with(&values, 157.5, None).1, None);
    }

    #[test]
    fn a_leap_is_in_its_box_as_high_as_it_was() {
        // from 80 to 120 and back, where the box holds 40
        let mut values = vec![Some(80.); 100];
        values[50..60].fill(Some(120.));
        let [low, high] = at(&values, 100.).0.bounds();
        assert!((high.y - low.y - 80.).abs() < 1e-3, "{low} {high}");
        assert_eq!((low.y, high.y), (1.5, 81.5));
        // and one of 80 is there as well, with half as many pixels for a beat
        values[70..80].fill(Some(40.));
        let own = levels(&at(&values, 100.).0);
        let heights: Vec<_> = own.iter().map(|own| own[2]).collect();
        assert_eq!(heights, [41.5, 1.5, 41.5, 81.5, 41.5]);
        // the number on the screen is part of it
        let (path, now) = with(&values, 100., Some(200.));
        assert_eq!((now.unwrap().y, path.bounds()[1].y), (1.5, 81.5));
        // less than the box holds is no reason for another scale
        let steady = |more: f32| {
            let mut values = vec![Some(80.); 100];
            values[50..].fill(Some(80. + more));
            let [low, high] = at(&values, 100.).0.bounds();
            high.y - low.y
        };
        assert!((steady(10.) - 20.).abs() < 1e-3 && (steady(39.) - 78.).abs() < 1e-3);
    }

    #[test]
    fn a_whole_ride_fills_its_band() {
        // a pixel for each second, from 0 to 1200
        let (area, look) = (
            Box {
                x: -1.5,
                width: 1203.,
                ..OWN.area
            },
            Drawn {
                pen: PEN,
                column: NARROW,
                free: 1.5,
                ..Drawn::default()
            },
        );
        let plan = Plan {
            steps: vec![PlannedStep {
                duration_s: 1200,
                power: Some([1.; 2]),
            }],
        };
        let axis = Axis::new(area, 1., &plan, look);
        let own = |values: &[Option<f32>]| whole(values, &axis, OWN.area, PEN);
        assert_eq!(own(&[]), Path::default());
        assert_eq!(own(&[None; 600]), Path::default());
        // from 112 to 168: the band is from 110 to 170
        let mut values = vec![Some(112.); 1200];
        values[600..].fill(Some(168.));
        let [low, high] = own(&values).bounds();
        let beat = (83. - 3.) / 60.;
        let near = |a: Vec2, b: Vec2| a.distance(b) < 0.01;
        assert!(near(low, vec2(0., 1.5 + 2. * beat)), "{low}");
        assert!(near(high, vec2(1200., 81.5 - 2. * beat)), "{high}");
        // no signal, no line
        values[300..900].fill(None);
        assert_eq!(own(&values).pieces().len(), 2);
        // less than a third of the line is no step
        let step = |more: f32| own(&[[Some(120.); 600], [Some(120. + more); 600]].concat());
        assert_eq!(step(0.1).pieces().len(), 1);
        assert_eq!(levels(&step(2.)).len(), 2);
    }
}
