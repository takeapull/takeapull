//! The pauses of a ride. The pedals stand still for a few seconds before the engine calls that a pause, and the trainer
//! needs a few to be at its target again after it. Neither says anything about how the workout was ridden.
use takeapull_core::session::Sample;

/// Nobody rides with fewer turns of the cranks a minute than this, or with less power than that.
const LEAST_RPM: f64 = 20.;
const LEAST_W: i32 = 10;
/// Unless nobody asked for more than this.
const LOW_TARGET_W: f64 = 20.;
/// Legs that turn do not get slower by more than this from one second to the next.
const SLOWS_RPM: f64 = 10.;
/// So many times in a row the cadence of legs that turn may be the same again.
const KEEPS: usize = 3;

/// By the seconds of the workout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    /// The first one in which nobody pedalled any more. The same as `to` where somebody still did when the pause began.
    pub from: u32,
    /// The one with which the ride went on.
    pub to: u32,
}

/// Nobody pushes the pedals in the second of this row, as far as its power says so.
fn is_without_power(row: &Sample) -> bool {
    let target = row.target_power_w.map(f64::from);
    let is_asked = target.is_none_or(|own| own >= LOW_TARGET_W);
    is_asked && row.power_w.is_some_and(|own| own < LEAST_W)
}

/// Whether the legs have let go in the last of these seconds. Without power they may turn all the same, as long as a heavy
/// wheel runs faster than they do. A cadence that changes tells that they turn, and one that falls away that they have
/// stopped. One that stays the same tells neither, as a trainer may repeat it as long as there is no power. Then they have let
/// go until the power is back: that is right for a stop, and after a sprint the line waits for a few seconds.
pub fn lets_go(rows: &[Sample]) -> bool {
    let Some(row) = rows.last().filter(|own| !own.paused) else {
        return false;
    };
    if row.cadence_rpm.is_some_and(|own| own < LEAST_RPM) {
        return true;
    }
    if !is_without_power(row) {
        return false;
    }
    // one with power and one of a pause say nothing of the legs in this one
    let seconds = rows.iter().rev();
    let seconds = seconds.take_while(|own| !own.paused && is_without_power(own));
    let cadence: Vec<_> = seconds.map_while(|own| own.cadence_rpm).collect();
    let slower = cadence.windows(2).map(|own| own[1] - own[0]);
    let falls = slower.clone().any(|own| own > SLOWS_RPM);
    falls || !slower.take(KEEPS).any(|own| own != 0.)
}

/// The pauses in the rows of a ride, also one that nobody ended. `positions`: the second of the workout at each of them, and
/// that after all of them.
pub fn pauses(rows: &[Sample], positions: &[u32]) -> Vec<Pause> {
    let mut pauses = Vec::new();
    let mut begins = 0;
    for own in rows.chunk_by(|a, b| a.paused == b.paused) {
        let ends = begins + own.len();
        if own[0].paused {
            let still = (1..=begins).rev();
            let still = still.take_while(|&count| lets_go(&rows[..count])).count();
            pauses.push(Pause {
                from: positions[begins - still],
                to: positions[ends],
            });
        }
        begins = ends;
    }
    pauses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legs_that_are_asked_for_next_to_nothing_have_not_let_go() {
        let lets_go = |target_power_w: Option<u16>, power: i32| {
            let row = Sample {
                cadence_rpm: Some(85.),
                power_w: Some(power),
                target_power_w,
                ..Sample::default()
            };
            lets_go(&[row])
        };
        assert!(lets_go(Some(150), 0) && lets_go(Some(20), 9) && lets_go(None, 0));
        assert!(!lets_go(Some(0), 0) && !lets_go(Some(19), 9) && !lets_go(Some(150), 10));
    }

    fn row((cadence, power, paused): (f64, i32, bool)) -> Sample {
        Sample {
            cadence_rpm: Some(cadence),
            power_w: Some(power),
            paused,
            ..Sample::default()
        }
    }

    #[test]
    fn legs_that_turn_a_wheel_that_is_faster_have_not_let_go() {
        // after a second with power, seconds without
        let lets_go = |cadence: &[f64]| {
            let first = std::iter::once((80., 260, false));
            let rows = first.chain(cadence.iter().map(|own| (*own, 0, false)));
            lets_go(&rows.map(row).collect::<Vec<_>>())
        };
        for turns in [
            &[80., 79.][..],
            &[80., 70.],
            &[80., 95.],
            // steady legs say the same now and then
            &[80., 79., 79., 79.],
        ] {
            assert!(!lets_go(turns), "{turns:?}");
        }
        for stand in [
            // nobody knows yet, and then it is the same all the time
            &[79.][..],
            &[80., 80., 80., 80., 80.],
            &[80., 79., 79., 79., 79.],
            // it falls away, in ever smaller steps
            &[80., 69.],
            &[80., 60., 45., 36., 29.],
            &[25., 19.],
        ] {
            assert!(lets_go(stand), "{stand:?}");
        }
        let after_a_pause = [(80., 0, true), (79., 0, false)].map(row);
        assert!(super::lets_go(&after_a_pause));
    }

    /// What was ridden without power is part of the ride, and not of the pause that follows.
    #[test]
    fn a_pause_after_a_heavy_wheel_begins_when_the_legs_let_go() {
        let turns = (0..9).map(|own| (80. - 1.5 * f64::from(own), 0, false));
        let rides = [(80., 260, false); 3].into_iter().chain(turns);
        let stops = [(68., 0, false); 5].into_iter().chain([(0., 0, true); 5]);
        let rows: Vec<_> = rides.chain(stops).map(row).collect();
        let positions: Vec<_> = (0..=17).chain([17; 5]).collect();
        // the last second in which they turn is the twelfth, and two more could say the same by chance
        assert_eq!(pauses(&rows, &positions), [Pause { from: 14, to: 17 }]);
    }

    #[test]
    fn a_pause_begins_when_the_legs_let_go() {
        let rides = [(85., 200, false); 3];
        let stops = [(9., 90, false), (0., 0, false)];
        let stands = [(0., 0, true); 4];
        let presses = [(85., 200, true); 2];
        let parts = [
            &rides[..],
            &stops,
            &stands,
            &rides,
            &presses,
            &rides,
            &stands,
        ];
        let rows: Vec<_> = parts.concat().into_iter().map(row).collect();
        let mut second = 0;
        let mut positions = vec![0];
        for row in &rows {
            second += u32::from(!row.paused);
            positions.push(second);
        }
        let pauses = pauses(&rows, &positions);
        let own: Vec<_> = pauses.iter().map(|own| (own.from, own.to)).collect();
        assert_eq!(own, [(3, 5), (8, 8), (11, 11)]);
    }
}
