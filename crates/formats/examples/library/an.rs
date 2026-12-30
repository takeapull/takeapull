//! Anaerobic capacity: PULL, SWITCH and FLOAT, 45 and 60 minutes.
//!
//! Every effort lasts at least 20 seconds and stays at or below 150 % of FTP,
//! so the trainer's ERG control has time to settle on each target. The levels
//! of this zone rest on the roughest anchors of all.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, openers, r, ramp};

/// Anaerobic PULL: short square efforts with full rests.
#[rustfmt::skip]
const PULL: Family = Family { zone: Category::Anaerobic, shape: Shape::Pull, rows: &[
    r(45, "6 × 30s", ramp(15, 50, 75), 60,
      &[Pulls(6, 30, 135, 4 * M, 50)],
      "Six 30-second efforts at 135 % of FTP with four minutes easy after each, the entry point \
       to anaerobic work."),
    r(45, "5 × 45s", openers(15, 50, 70, 2, 20, 105), 60,
      &[Pulls(5, 45, 135, 4 * M, 50)],
      "Five 45-second efforts at 135 % of FTP with full rests, a little longer than the first \
       anaerobic set."),
    r(45, "7 × 1", ramp(12, 50, 75), 60,
      &[Pulls(7, 60, 124, 150, 50)],
      "Seven 1-minute efforts at 124 % of FTP with 2 and a half minutes easy, the bottom of the \
       zone held for longer."),
    r(45, "6 × 1", openers(15, 50, 70, 2, 30, 110), 60,
      &[Pulls(6, 60, 145, 150, 50)],
      "Six 1-minute efforts at 145 % of FTP with short rests, one of the hardest short sessions \
       in the library."),
    r(60, "8 × 30s", ramp(15, 50, 75), 60,
      &[Pulls(8, 30, 140, 4 * M, 50)],
      "Eight 30-second efforts at 140 % of FTP with four minutes easy after each, a gentle \
       anaerobic hour."),
    r(60, "8 × 1", openers(15, 50, 70, 2, 20, 105), 60,
      &[Pulls(8, 60, 130, 210, 50)],
      "Eight 1-minute efforts at 130 % of FTP with 3 and a half minutes easy, a plain anaerobic \
       benchmark to repeat at the same power.").bench(),
    r(60, "6 × 90s", ramp(15, 50, 75), 60,
      &[Pulls(6, 90, 128, 270, 50)],
      "Six 90-second efforts at 128 % of FTP with 4 and a half minutes easy, long anaerobic \
       efforts that empty the reserve each time."),
    r(60, "10 × 1", openers(15, 50, 70, 2, 30, 110), 60,
      &[Pulls(10, 60, 142, 150, 50)],
      "Ten 1-minute efforts at 142 % of FTP with 2 and a half minutes easy, a session for a rider \
       at the top of this zone."),
]};

/// Anaerobic SWITCH: short efforts and recoveries in turn, in sets.
#[rustfmt::skip]
const SWITCH: Family = Family { zone: Category::Anaerobic, shape: Shape::Switch, rows: &[
    r(45, "2 × 5 × 20/40", ramp(15, 50, 75), 60,
      &[Sets(2, &[Reps(5, 20, 126, 40, 50)], 5 * M, 50)],
      "Two sets of five 20-second efforts at 126 % of FTP with 40 seconds easy, a light first \
       contact with short hard efforts."),
    r(45, "3 × 5 × 20/40", ramp(12, 50, 75), 60,
      &[Sets(3, &[Reps(5, 20, 138, 40, 50)], 4 * M, 50)],
      "Three sets of five 20-second efforts at 138 % of FTP, short bursts with just enough time \
       to breathe between them."),
    r(45, "3 × 6 × 20/40", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(3, &[Reps(6, 20, 145, 40, 50)], 4 * M, 50)],
      "Three sets of six 20-second efforts at 145 % of FTP after a warm-up with openers, sharp \
       work for an experienced rider."),
    r(60, "3 × 6 × 20/40", ramp(15, 50, 75), 60,
      &[Sets(3, &[Reps(6, 20, 126, 40, 50)], 6 * M, 50)],
      "Three sets of six 20-second efforts at 126 % of FTP with long rests between sets, a \
       moderate anaerobic hour."),
    r(60, "4 × 6 × 20/40", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(4, &[Reps(6, 20, 132, 40, 50)], 4 * M, 50)],
      "Four sets of six 20-second efforts at 132 % of FTP, more sets at a power that stays \
       repeatable."),
    r(60, "4 × 6 × 30/30", ramp(12, 50, 75), 60,
      &[Sets(4, &[Reps(6, 30, 133, 30, 50)], 5 * M, 50)],
      "Four sets of six 30-second efforts at 133 % of FTP with 30 seconds easy, where the reserve \
       never fills inside a set."),
]};

/// Anaerobic FLOAT: short efforts with floats below FTP between them.
#[rustfmt::skip]
const FLOAT: Family = Family { zone: Category::Anaerobic, shape: Shape::Float, rows: &[
    r(45, "3 × 3 × 30s", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(3, &[Pulls(3, 30, 128, 90, 60)], 5 * M, 50)],
      "Three sets of three 30-second efforts at 128 % of FTP with 90-second floats at 60 %, so \
       the legs keep turning between efforts."),
    r(45, "2 × 4 × 40s", ramp(12, 50, 75), 60,
      &[Sets(2, &[Pulls(4, 40, 132, 80, 65)], 6 * M, 50)],
      "Two sets of four 40-second efforts at 132 % of FTP with floats at 65 %, efforts that start \
       before the last one has cleared."),
    r(45, "3 × 4 × 30s", openers(12, 50, 70, 2, 30, 110), 60,
      &[Sets(3, &[Pulls(4, 30, 145, 60, 65)], 5 * M, 50)],
      "Three sets of four 30-second efforts at 145 % of FTP with 1-minute floats, the hardest \
       floating set here."),
    r(60, "4 × 3 × 30s", ramp(15, 50, 75), 60,
      &[Sets(4, &[Pulls(3, 30, 124, 90, 60)], 5 * M, 50)],
      "Four sets of three 30-second efforts at 124 % of FTP with 90-second floats, a steady way \
       to stack short hard efforts."),
    r(60, "3 × 4 × 40s", ramp(15, 50, 75), 60,
      &[Sets(3, &[Pulls(4, 40, 125, 80, 60)], 6 * M, 50)],
      "Three sets of four 40-second efforts at 125 % of FTP with floats at 60 %, long sets with \
       no full recovery inside them."),
    r(60, "3 × 5 × 30s", openers(15, 50, 70, 2, 20, 105), 60,
      &[Sets(3, &[Pulls(5, 30, 135, 60, 65)], 6 * M, 50)],
      "Three sets of five 30-second efforts at 135 % of FTP with 1-minute floats at 65 %, a long \
       and demanding floating session."),
]};

pub const FAMILIES: &[Family] = &[PULL, SWITCH, FLOAT];
