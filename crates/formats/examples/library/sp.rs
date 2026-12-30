//! Sprint: KICK, 45 and 60 minutes.
//!
//! Bursts of 20 or 30 seconds between 150 and 180 % of FTP, set on an
//! endurance base. A trainer in ERG mode needs a few seconds to reach a new
//! target, so no burst is shorter than 20 seconds. The levels of this zone
//! rest on the roughest anchors of all.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, openers, r, ramp};

/// Sprint KICK: short bursts on an endurance base.
#[rustfmt::skip]
const KICK: Family = Family { zone: Category::Sprint, shape: Shape::Kick, rows: &[
    r(45, "4 × 20s", ramp(12, 50, 60), 60,
      &[Hold(4 * M, 55), Times(4, &[Hold(20, 150), Hold(280, 55)])],
      "Four 20-second bursts at 150 % of FTP, each followed by almost five minutes of easy \
       endurance, the gentlest way to start sprint work."),
    r(45, "5 × 20s", ramp(12, 50, 60), 60,
      &[Hold(4 * M, 55), Times(5, &[Hold(20, 155), Hold(220, 55)])],
      "Five 20-second bursts at 155 % of FTP on a light endurance base, with time to recover \
       fully between them."),
    r(45, "6 × 20s", openers(12, 50, 60, 2, 20, 105), 60,
      &[Hold(3 * M, 58), Times(6, &[Hold(20, 160), Hold(190, 58)])],
      "Six 20-second bursts at 160 % of FTP after a warm-up with openers, with a little over \
       three minutes of endurance between them."),
    r(45, "6 × 30s", ramp(12, 50, 60), 60,
      &[Hold(3 * M, 55), Times(6, &[Hold(30, 155), Hold(210, 55)])],
      "Six 30-second bursts at 155 % of FTP, longer bursts that turn a sprint into a short hard \
       effort."),
    r(45, "8 × 20s", openers(12, 50, 60, 2, 30, 110), 60,
      &[Hold(2 * M, 60), Times(8, &[Hold(20, 180), Hold(160, 60)])],
      "Eight 20-second bursts at 180 % of FTP with three minutes between them, the hardest short \
       sprint session here."),
    r(60, "6 × 20s", ramp(15, 50, 60), 60,
      &[Hold(6 * M, 55), Times(6, &[Hold(20, 150), Hold(280, 55)])],
      "Six 20-second bursts at 150 % of FTP spread through an hour of easy endurance, sprint \
       practice at a low cost."),
    r(60, "8 × 20s", ramp(15, 50, 60), 60,
      &[Hold(6 * M, 55), Times(8, &[Hold(20, 160), Hold(220, 55)])],
      "Eight 20-second bursts at 160 % of FTP with four minutes of endurance between them, a \
       regular sprint hour."),
    r(60, "8 × 30s", openers(15, 50, 60, 2, 20, 105), 60,
      &[Hold(5 * M, 55), Times(8, &[Hold(30, 155), Hold(210, 55)])],
      "Eight 30-second bursts at 155 % of FTP, long sprints that also tax anaerobic capacity."),
    r(60, "12 × 20s", openers(15, 50, 60, 2, 30, 110), 60,
      &[Hold(3 * M, 60), Times(12, &[Hold(20, 175), Hold(160, 60)])],
      "Twelve 20-second bursts at 175 % of FTP with three minutes between them, a long and hard \
       sprint session."),
]};

pub const FAMILIES: &[Family] = &[KICK];
