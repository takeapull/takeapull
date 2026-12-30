//! VO2 max: PULL, SWITCH, FLOAT, LAUNCH, STEP and MIX, from 45 to 75
//! minutes.
//!
//! Some warm-ups end with short openers at a moderate power. Long sets have
//! longer rests between them, and a share of the workouts end with a stronger
//! last effort. SWITCH runs 30/30, 40/20 or 20/40 seconds: the 15 seconds of
//! a 30/15 are too short for a trainer that needs up to 7 seconds to change
//! its target.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, openers, r, ramp};

/// VO2 max PULL: square efforts with rests between them.
#[rustfmt::skip]
const PULL: Family = Family { zone: Category::Vo2max, shape: Shape::Pull, rows: &[
    r(45, "5 × 2", ramp(15, 50, 75), 60,
      &[Pulls(5, 2 * M, 109, 3 * M, 50)],
      "Five 2-minute efforts just into the VO2 max zone with full rests, a first VO2 max workout."),
    r(45, "5 × 3", openers(12, 50, 70, 2, 20, 105), 60,
      &[Pulls(5, 3 * M, 113, 3 * M, 50)],
      "Five 3-minute efforts with 3-minute rests after a warm-up with two short openers, the \
       standard short VO2 max set."),
    r(45, "4 × 4", ramp(12, 50, 75), 60,
      &[Reps(3, 4 * M, 113, 4 * M, 50), Hold(4 * M, 116)],
      "Four 4-minute efforts, the last one a little harder, a compact session for a rider used to \
       the zone."),
    r(60, "6 × 3", openers(15, 50, 70, 3, 20, 105), 60,
      &[Pulls(6, 3 * M, 114, 3 * M, 50)],
      "Six 3-minute efforts at 114 % of FTP with equal rests, a plain VO2 max benchmark to repeat \
       at the same power.").bench(),
    r(60, "6 × 4", ramp(12, 50, 75), 60,
      &[Reps(5, 4 * M, 112, 3 * M, 50), Hold(4 * M, 115)],
      "Six 4-minute efforts with 3-minute rests, the last one three points stronger, a long VO2 \
       max set for a rider at home in the zone."),
    r(60, "4 × 5", openers(13, 50, 70, 2, 30, 105), 60,
      &[Reps(3, 5 * M, 114, 5 * M, 50), Hold(5 * M, 117)],
      "Four 5-minute efforts with full rests, the last a little stronger, long intervals for an \
       experienced rider."),
    r(75, "6 × 4", ramp(15, 50, 75), 60,
      &[Reps(5, 4 * M, 106, 5 * M, 50), Hold(4 * M, 109)],
      "Six 4-minute efforts at the lower end of the zone with full rests, the last a little \
       stronger, a long but controlled VO2 max session."),
    r(75, "6 × 5", openers(13, 50, 70, 3, 30, 105), 60,
      &[Reps(5, 5 * M, 115, 4 * M, 50), Hold(5 * M, 118)],
      "Six 5-minute efforts with 4-minute rests, the last one the strongest, as hard a VO2 max \
       session as the library holds."),
]};

/// VO2 max SWITCH: short efforts and recoveries in turn, in sets.
#[rustfmt::skip]
const SWITCH: Family = Family { zone: Category::Vo2max, shape: Shape::Switch, rows: &[
    r(45, "3 × 6 × 30/30", ramp(12, 50, 75), 60,
      &[Sets(3, &[Reps(6, 30, 116, 30, 50)], 4 * M, 50)],
      "Three sets of six 30-second efforts with 30-second rests, a gentle introduction to short \
       VO2 max work."),
    r(45, "2 × 10 × 40/20", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(2, &[Reps(10, 40, 112, 20, 50)], 5 * M, 50)],
      "Two 10-minute sets of 40 seconds on and 20 off, where the short recoveries make the work \
       add up quickly."),
    r(45, "3 × 8 × 30/30", ramp(10, 50, 75), 60,
      &[Sets(3, &[Reps(8, 30, 126, 30, 50)], 3 * M, 50)],
      "Three sets of eight hard 30-second efforts at 126 % of FTP, short and sharp, for a rider \
       who likes 30/30s."),
    r(60, "4 × 6 × 20/40", ramp(15, 50, 75), 60,
      &[Sets(4, &[Reps(6, 20, 130, 40, 50)], 4 * M, 50)],
      "Four sets of six 20-second efforts at 130 % of FTP with 40 seconds easy, short hard \
       efforts with time to recover inside each set."),
    r(60, "3 × 8 × 30/30", openers(15, 50, 70, 2, 20, 105), 60,
      &[Sets(3, &[Reps(8, 30, 118, 30, 50)], 5 * M, 50)],
      "Three sets of eight 30/30s with 5-minute rests between sets, classic short intervals at a \
       moderate VO2 max power."),
    r(60, "3 × 9 × 40/20", ramp(12, 50, 75), 60,
      &[Sets(3, &[Reps(9, 40, 108, 20, 50)], 6 * M, 50)],
      "Three 9-minute sets of 40/20 with 6-minute rests between sets, long sets that build \
       pressure because the rests are short."),
    r(75, "4 × 10 × 30/30", openers(13, 50, 70, 3, 20, 105), 60,
      &[Sets(4, &[Reps(10, 30, 120, 30, 50)], 5 * M, 50)],
      "Four 10-minute sets of 30/30s with 5-minute rests between sets, a long session of short \
       efforts."),
    r(75, "4 × 9 × 40/20", ramp(15, 50, 75), 60,
      &[Sets(4, &[Reps(9, 40, 117, 20, 50)], 5 * M, 50)],
      "Four 9-minute sets of 40/20, a long and demanding session where heart rate stays high \
       through each set."),
]};

/// VO2 max FLOAT: efforts with floats at about 85 % of FTP between them.
#[rustfmt::skip]
const FLOAT: Family = Family { zone: Category::Vo2max, shape: Shape::Float, rows: &[
    r(45, "2 × 4 × 2", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(2, &[Pulls(4, 2 * M, 111, 60, 85)], 5 * M, 50)],
      "Two sets of four 2-minute efforts with 1-minute floats at 85 % of FTP, long sets with no \
       real rest inside them."),
    r(60, "3 × 6 × 1", openers(13, 50, 70, 2, 30, 105), 60,
      &[Sets(3, &[Pulls(6, 60, 117, 60, 88)], 4 * M, 50)],
      "Three sets of six 1-minute efforts at 117 % of FTP with floats just under threshold, a \
       hard session where heart rate never settles."),
    r(45, "3 × 4 × 1", ramp(10, 50, 75), 60,
      &[Sets(3, &[Pulls(4, 60, 110, 60, 80)], 5 * M, 50)],
      "Three sets of four 1-minute efforts with 1-minute floats at 80 % of FTP, so heart rate \
       stays up inside each short set."),
    r(45, "2 × 5 × 1", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(2, &[Pulls(5, 60, 116, 60, 85)], 6 * M, 50)],
      "Two sets of five 1-minute efforts at 116 % of FTP with floats at 85 % between them, hard \
       work with no real recovery inside a set."),
    r(60, "3 × 5 × 1", ramp(15, 50, 75), 60,
      &[Sets(3, &[Pulls(5, 60, 112, 60, 80)], 5 * M, 50)],
      "Three sets of five 1-minute efforts with 1-minute floats, VO2 max work that keeps the \
       pressure on through each set."),
    r(60, "3 × 3 × 2", openers(13, 50, 70, 2, 30, 105), 60,
      &[Sets(3, &[Pulls(3, 2 * M, 112, 60, 82)], 6 * M, 50)],
      "Three sets of three 2-minute efforts with short floats and long rests between sets, hard \
       work in compact sets."),
    r(75, "3 × 4 × 2", ramp(15, 50, 75), 60,
      &[Sets(3, &[Pulls(4, 2 * M, 110, 60, 80)], 6 * M, 50)],
      "Three sets of four 2-minute efforts with floats between them and a long rest between sets, \
       long VO2 max work without full recoveries."),
]};

/// VO2 max LAUNCH: a hard start, then a hold.
#[rustfmt::skip]
const LAUNCH: Family = Family { zone: Category::Vo2max, shape: Shape::Launch, rows: &[
    r(60, "6 × 2", ramp(15, 50, 75), 60,
      &[Sets(6, &[Hold(20, 118), Hold(100, 107)], 4 * M, 50)],
      "Six 2-minute efforts that open with 20 seconds at 118 % of FTP and settle at the bottom of \
       the zone, an easy way to learn the launch."),
    r(45, "5 × 3", ramp(12, 50, 75), 60,
      &[Sets(5, &[Hold(30, 118), Hold(150, 106)], 3 * M, 50)],
      "Five 3-minute efforts that start with 30 seconds at 118 % of FTP and settle just into the \
       zone, to practise pacing after a fast start."),
    r(45, "4 × 4", openers(12, 50, 70, 2, 20, 105), 60,
      &[Sets(4, &[Hold(30, 125), Hold(210, 115)], 3 * M, 50)],
      "Four 4-minute efforts launched at 125 % of FTP, then held at a firm VO2 max power, a hard \
       compact session."),
    r(60, "5 × 4", ramp(15, 50, 75), 60,
      &[Sets(5, &[Hold(30, 118), Hold(210, 106)], 4 * M, 50)],
      "Five 4-minute efforts that open hard and settle at the lower edge of the zone, for \
       practising the start of a long effort."),
    r(60, "3 × 6", ramp(15, 50, 75), 60,
      &[Sets(3, &[Hold(40, 125), Hold(320, 113)], 7 * M, 50)],
      "Three 6-minute efforts that start with 40 seconds at 125 % of FTP, with long rests because \
       the launches leave little in reserve."),
    r(75, "9 × 3", ramp(15, 50, 75), 60,
      &[Sets(9, &[Hold(30, 125), Hold(150, 115)], 3 * M, 50)],
      "Nine 3-minute efforts with a hard start, a long session of race-like openings."),
    r(75, "6 × 5", openers(13, 50, 70, 2, 30, 105), 60,
      &[Sets(6, &[Hold(40, 124), Hold(260, 113)], 5 * M, 50)],
      "Six 5-minute efforts with a 40-second launch at 124 % of FTP, one of the hardest VO2 max \
       sessions here."),
]};

/// VO2 max STEP: unequal efforts, shorter and harder in turn.
#[rustfmt::skip]
const STEP: Family = Family { zone: Category::Vo2max, shape: Shape::Step, rows: &[
    r(75, "2 × 5-4-3-2", ramp(15, 50, 75), 60,
      &[
          Sets(2, &[Hold(5 * M, 110), Rest(2 * M, 50), Hold(4 * M, 114), Rest(2 * M, 50), Hold(3 * M, 118), Rest(2 * M, 50), Hold(2 * M, 122)], 6 * M, 50),
      ],
      "Two ladders of 5, 4, 3 and 2-minute efforts rising to 122 % of FTP with a long rest \
       between them, the longest VO2 max ladder here."),
    r(45, "2 × 3-2-1", ramp(12, 50, 75), 60,
      &[
          Hold(3 * M, 106),
          Rest(2 * M, 50),
          Hold(2 * M, 111),
          Rest(2 * M, 50),
          Hold(60, 116),
          Rest(4 * M, 50),
          Hold(3 * M, 106),
          Rest(2 * M, 50),
          Hold(2 * M, 111),
          Rest(2 * M, 50),
          Hold(60, 119),
      ],
      "Two sets of efforts of 3, 2 and 1 minute, each shorter and harder and the very last harder \
       still, so the zone is reached gradually."),
    r(45, "5-4-3-2", ramp(15, 50, 75), 60,
      &[
          Hold(5 * M, 108),
          Rest(3 * M, 50),
          Hold(4 * M, 112),
          Rest(3 * M, 50),
          Hold(3 * M, 116),
          Rest(3 * M, 50),
          Hold(2 * M, 120),
      ],
      "Efforts of 5, 4, 3 and 2 minutes that climb from 108 to 120 % of FTP, a descending ladder \
       with a sharp finish."),
    r(60, "3 × 3-2-2", openers(12, 50, 70, 2, 20, 105), 60,
      &[
          Sets(3, &[Hold(3 * M, 108), Rest(2 * M, 50), Hold(2 * M, 112), Rest(2 * M, 50), Hold(2 * M, 116)], 4 * M, 50),
      ],
      "Three sets of 3, 2 and 2-minute efforts rising through the zone, plenty of work at a \
       modest cost."),
    r(60, "6-5-4-3-2", ramp(15, 50, 75), 60,
      &[
          Hold(6 * M, 114),
          Rest(3 * M, 50),
          Hold(5 * M, 117),
          Rest(3 * M, 50),
          Hold(4 * M, 120),
          Rest(3 * M, 50),
          Hold(3 * M, 123),
          Rest(3 * M, 50),
          Hold(2 * M, 126),
      ],
      "A ladder down from 6 minutes to 2, every effort shorter and harder than the last, \
       finishing at 126 % of FTP."),
    r(75, "3 × 4-3-2-1", ramp(12, 50, 75), 60,
      &[
          Sets(2, &[Hold(4 * M, 106), Rest(2 * M, 50), Hold(3 * M, 110), Rest(2 * M, 50), Hold(2 * M, 114), Rest(2 * M, 50), Hold(60, 118)], 5 * M, 50),
          Rest(5 * M, 50),
          Hold(4 * M, 106),
          Rest(2 * M, 50),
          Hold(3 * M, 110),
          Rest(2 * M, 50),
          Hold(2 * M, 114),
          Rest(2 * M, 50),
          Hold(60, 121),
      ],
      "Three descending ladders of 4, 3, 2 and 1 minute with longer rests between them, the last \
       ending three points higher, varied work at a moderate level."),
]};

/// VO2 max MIX: two shapes in one workout.
#[rustfmt::skip]
const MIX: Family = Family { zone: Category::Vo2max, shape: Shape::Mix, rows: &[
    r(45, "3 × 3 + 2 × 6 × 30/30", openers(10, 50, 70, 2, 20, 105), 60,
      &[
          Pulls(3, 3 * M, 117, 2 * M, 50),
          Rest(3 * M, 50),
          Sets(2, &[Reps(6, 30, 126, 30, 50)], 2 * M, 50),
      ],
      "Three 3-minute efforts with short rests, then two sets of hard 30/30s, a dense session for \
       a rider short of time."),
    r(75, "4 × 3 + 2 × 8 × 30/30", ramp(15, 50, 75), 60,
      &[
          Pulls(4, 3 * M, 108, 3 * M, 50),
          Rest(6 * M, 50),
          Sets(2, &[Reps(8, 30, 114, 30, 50)], 5 * M, 50),
      ],
      "Four 3-minute efforts at the bottom of the zone, then two sets of 30/30s, a long but \
       moderate mix."),
    r(45, "3 × 3 + 6 × 30/30", ramp(12, 50, 75), 60,
      &[Pulls(3, 3 * M, 111, 3 * M, 50), Rest(4 * M, 50), Reps(6, 30, 120, 30, 50)],
      "Three 3-minute efforts, then six 30/30s, two kinds of VO2 max work in a short session."),
    r(60, "4 × 3 + 8 × 30/30", openers(13, 50, 70, 2, 20, 105), 60,
      &[Pulls(4, 3 * M, 112, 4 * M, 50), Rest(5 * M, 50), Reps(8, 30, 122, 30, 50)],
      "Four 3-minute efforts, then eight hard 30/30s after a short break, so the session finishes \
       with its sharpest work."),
    r(60, "2 × 4 + 2 × 8 × 40/20", ramp(12, 50, 75), 60,
      &[
          Pulls(2, 4 * M, 115, 4 * M, 50),
          Rest(4 * M, 50),
          Sets(2, &[Reps(8, 40, 116, 20, 50)], 4 * M, 50),
      ],
      "Two 4-minute efforts, then two 8-minute sets of 40/20, a demanding session that changes \
       rhythm halfway."),
    r(75, "5 × 4 + 10 × 30/30", openers(13, 50, 70, 2, 30, 105), 60,
      &[Pulls(5, 4 * M, 112, 4 * M, 50), Rest(6 * M, 50), Reps(10, 30, 120, 30, 50)],
      "Five 4-minute efforts, then ten 30/30s after a long rest, long and short VO2 max work in \
       one session."),
]};

pub const FAMILIES: &[Family] = &[PULL, SWITCH, FLOAT, LAUNCH, STEP, MIX];
