//! How the four dots of the title move: closed functions of the time in seconds, so any moment can be asked for.
use std::ops::Range;

/// The speed changes by so many pixels a second between these two seconds.
pub type Change = (f64, Range<f64>);

/// From 0 to 1 between two seconds. It begins and ends softly.
pub fn smooth(t: f64, span: &Range<f64>) -> f64 {
    let x = share(t, span);
    x * x * (3. - 2. * x)
}

/// The same, still softer.
pub fn smoother(t: f64, span: &Range<f64>) -> f64 {
    let x = share(t, span);
    x * x * x * (x * (6. * x - 15.) + 10.)
}

fn share(t: f64, span: &Range<f64>) -> f64 {
    ((t - span.start) / (span.end - span.start)).clamp(0., 1.)
}

pub fn mix(a: f64, b: f64, share: f64) -> f64 {
    a + (b - a) * share
}

/// How far something has come whose speed has changed like this.
pub fn travel(t: f64, changes: &[Change]) -> f64 {
    let each = changes.iter().map(|(by, span)| {
        let long = span.end - span.start;
        let x = share(t, span);
        by * (long * x * x * x * (1. - x / 2.) + (t - span.end).max(0.))
    });
    each.sum()
}

/// Seconds between a move of one rider and the answer of the next, at a second.
pub type Beat = fn(f64) -> f64;

/// How the row comes to rest.
pub struct Landing {
    /// The speed over the last edge, and in how many seconds before it is reached.
    pub speed: f64,
    pub eases: f64,
    /// How long it takes until nobody pushes any more, and from then on to rest.
    pub short: f64,
    pub rolls: f64,
}

/// Four riders behind each other. The way of the leader is counted in effort: a pixel costs more where the workout is hard.
///
/// `roll` is the speed that they share, `push` what the leader adds. The one behind does the same some time later, and the
/// next one twice as late. The leader never pushes backwards, so nobody comes closer than at rest: the row opens by itself
/// when he is fast, and closes when he is not.
pub struct Row {
    start: f64,
    roll: Vec<Change>,
    push: Vec<Change>,
    beat: Beat,
    /// When everybody is at rest.
    pub end: f64,
}

/// Seconds after which nothing changes any more.
const LATE: f64 = 50.;
/// Seconds before the last edge at which the row has the speed of its landing.
const KEEP: f64 = 0.02;

impl Row {
    /// `lap`: the effort at the end of the workout, where the leader leaves on the right for the last time. `rest`: how far
    /// he goes after that.
    pub fn new(
        start: f64,
        [roll, push]: [&[Change]; 2],
        beat: Beat,
        landing: &Landing,
        lap: f64,
        rest: f64,
    ) -> Self {
        let (mut roll, mut push) = (roll.to_vec(), push.to_vec());
        let speed = |changes: &[Change]| changes.iter().map(|own| own.0).sum::<f64>();
        let shared = speed(&roll);
        let most = shared + speed(&push);
        let &Landing {
            speed: edge,
            eases,
            short,
            rolls,
        } = landing;
        let way = lap - start + (most - edge) * (KEEP + eases / 2.);
        let crosses = LATE - (travel(LATE, &roll) + travel(LATE, &push) - way) / most;
        let keeps = rest - (edge + shared) / 2. * short - shared * rolls / 2.;
        let stops = crosses + (keeps / edge).max(0.);
        push.push((edge - most, crosses - KEEP - eases..crosses - KEEP));
        push.push((shared - edge, stops..stops + short));
        roll.push((-shared, stops + short..stops + short + rolls));
        Self {
            start,
            roll,
            push,
            beat,
            end: stops + short + rolls,
        }
    }

    /// How far a rider would have come if he were the leader. The leader is the first, 0.
    pub fn effort(&self, t: f64, rider: usize) -> f64 {
        let late = rider as f64 * (self.beat)(t);
        self.start + travel(t, &self.roll) + travel(t - late, &self.push)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_the_sum_of_its_speeds() {
        let changes = [(400., 0.1..0.3), (-150., 0.5..0.9)];
        let speed = |t: f64| 400. * smooth(t, &changes[0].1) - 150. * smooth(t, &changes[1].1);
        let (mut way, step) = (0., 1e-4);
        for i in 0..12_000 {
            let t = f64::from(i) * step;
            assert!((travel(t, &changes) - way).abs() < 0.05, "at {t}");
            way += step * speed(t + step / 2.);
        }
    }

    #[test]
    fn the_row_lands_where_it_is_to() {
        let beat = |_| 0.02;
        let landing = Landing {
            speed: 2350.,
            eases: 0.12,
            short: 0.13,
            rolls: 0.38,
        };
        let speeds: [&[Change]; 2] = [&[(540., 0.95..1.28)], &[(2430., 1.7..1.99)]];
        let row = Row::new(-784., speeds, beat, &landing, 2794.2, 389.2);
        for rider in 0..4 {
            assert!((row.effort(row.end + 0.1, rider) - 2794.2 - 389.2).abs() < 0.01);
        }
        // nobody overtakes, and nobody goes back
        for i in 0..360 {
            let t = f64::from(i) / 100.;
            let own = [0, 1, 2, 3].map(|rider| row.effort(t, rider));
            assert!(own.is_sorted_by(|a, b| *a >= *b - 1e-6));
            assert!(row.effort(t + 0.01, 3) >= own[3] - 1e-6);
        }
    }
}
