//! The check as it goes when nothing gets in its way: how long its parts are, and
//! what is on the brake in them. It is made of the times that the check itself
//! runs by.
//!
//! What a rider does moves it: a part ends when the trainer has shown what it is
//! there for, waits as long as it has to, and comes again if it told nothing. So
//! the second of the plan at which a check stands is no clock. [`View::second`]
//! jumps ahead, stands still and goes back with it.
//!
//! [`View::second`]: super::View::second

use std::time::Duration;

use super::{
    CheckPlan, FASTER, FREE, HOLD, HOLD_AGAIN, HOLD_UP, Now, PARTS, RELINK, STAND, STILL_FOR,
    TAKES_UP_WITHIN,
};

/// How long the pedals are to stand still, from the moment that is asked.
const STOP: Duration = STILL_FOR.saturating_add(STAND);
/// How long the parts are.
const LONG: [Duration; PARTS] = [
    FREE,
    HOLD,
    HOLD_UP,
    HOLD_AGAIN.saturating_add(FASTER),
    STOP.saturating_add(TAKES_UP_WITHIN),
    RELINK,
];

/// The seconds at which the parts begin, and at which the last of them ends.
pub const BORDERS: [u32; PARTS + 1] = {
    let mut borders = [0; PARTS + 1];
    let mut part = 0;
    while part < PARTS {
        borders[part + 1] = borders[part] + seconds(LONG[part]);
        part += 1;
    }
    borders
};
/// The end of the plan, in seconds.
pub const LENGTH: u32 = BORDERS[PARTS];
/// How long the trainer has no load after its link was dropped, in seconds. This
/// one is no time of the check: nobody knows how long a trainer takes to come
/// back, and it is the one thing here that is drawn by a guess.
pub const AWAY: u32 = 5;

const fn seconds(own: Duration) -> u32 {
    assert!(own.subsec_nanos() == 0, "whole seconds");
    own.as_secs() as u32
}

/// A piece of the plan with one load.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    /// The second at which it ends, and the next one begins.
    pub ends: u32,
    /// As a share of the highest load of the plan. `None`: nothing is asked of the
    /// trainer.
    pub load: Option<f64>,
}

impl CheckPlan {
    /// What is on the brake from the first second to the last.
    pub fn pieces(self) -> [Piece; 6] {
        let easy = Some(f64::from(self.easy_w()) / f64::from(self.up_w()));
        let [_, free, first, up, _, still, end] = BORDERS;
        let piece = |ends, load| Piece { ends, load };
        [
            piece(free, None),
            piece(first, easy),
            piece(up, Some(1.0)),
            // The load stays while the pedals turn faster, and while they stand.
            piece(still, easy),
            piece(still + AWAY, None),
            piece(end, easy),
        ]
    }
}

/// The second of the plan at which a moment of a check stands. `None`: the plan
/// stands still, wherever it was. `left` is what [`super::View::left`] says: while
/// that counts down, this counts up by the same seconds.
pub(super) fn second(now: Now, part: usize, left: Option<Duration>) -> Option<u32> {
    let begins = BORDERS[part - 1];
    let before = |end: u32| {
        let left = left.map_or(0, |own| own.as_secs_f64().ceil() as u32);
        end.saturating_sub(left)
    };
    let stop = seconds(STOP);
    Some(match now {
        // The part begins with what comes next.
        Now::Linking | Now::StartPedalling | Now::Again(_) => begins,
        Now::PedalEasily => before(BORDERS[1]),
        Now::Hold => match part {
            2 | 3 => before(BORDERS[part]),
            4 => before(begins + seconds(HOLD_AGAIN)),
            // It is loaded again, sooner or later than the plan has it.
            PARTS => before(LENGTH).max(begins + AWAY),
            // The next moment of this part is not shown yet.
            _ => begins,
        },
        Now::Faster { .. } => before(BORDERS[4]),
        Now::StopPedalling => before(BORDERS[4] + stop),
        // Until the pedals turn there is nothing to count.
        Now::GoOn if left.is_none() => BORDERS[4] + stop,
        Now::GoOn => before(BORDERS[5]),
        Now::LinkDropped => BORDERS[5],
        Now::Unloading | Now::LinkLost | Now::LettingGo | Now::LetGoNeedsLink | Now::Over => {
            return None;
        }
    })
}

/// The same for a view, which has to stand somewhere: `stood` is where the one
/// before it did. A part may begin before the plan has come to it, and with a
/// moment at which the plan stands still.
pub(super) fn stands(now: Now, part: usize, left: Option<Duration>, stood: u32) -> u32 {
    second(now, part, left)
        .unwrap_or(stood)
        .max(BORDERS[part - 1])
}

/// The mean power of every second of the plan.
#[derive(Debug, Default)]
pub(super) struct PerSecond(Vec<(f64, u32)>);

impl PerSecond {
    /// What was ridden before from this second on does not count any more: the
    /// part comes again.
    pub fn goes_back_to(&mut self, second: u32) {
        self.0.truncate(second as usize);
    }

    pub fn add(&mut self, second: u32, power_w: i32) {
        let at = second.min(LENGTH - 1) as usize;
        if self.0.len() <= at {
            self.0.resize(at + 1, (0.0, 0));
        }
        let (sum, count) = &mut self.0[at];
        *sum += f64::from(power_w);
        *count += 1;
    }

    pub fn means(&self) -> Vec<Option<f64>> {
        let own = self.0.iter();
        own.map(|&(sum, count)| (count > 0).then(|| sum / f64::from(count)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_that_stands_still_does_so_in_the_part_that_has_begun() {
        // It stood in the fourth part, which has ended early.
        let stands = |part| stands(Now::LinkLost, part, None, 120);
        assert_eq!(stands(4), 120);
        assert_eq!(stands(5), BORDERS[4]);
        assert_eq!(second(Now::LinkLost, 5, None), None);
    }
}
