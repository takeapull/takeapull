//! Threshold: PULL, DELTA, STEP, RISE, LAUNCH, KICK and MIX, from 45 to 90
//! minutes.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, r, ramp, spins, steps};

/// Threshold PULL: square efforts with rests between them.
#[rustfmt::skip]
const PULL: Family = Family { zone: Category::Threshold, shape: Shape::Pull, rows: &[
    r(60, "3 × 10", steps(&[(4, 50), (4, 60), (4, 70)]), 60,
      &[Reps(2, 10 * M, 95, 5 * M, 45), Hold(9 * M, 95), Hold(60, 100)],
      "Three 10-minute efforts at 95 % of FTP with full rests, the last one closing with a minute \
       at FTP."),
    r(60, "5 × 7", ramp(11, 50, 75), 60,
      &[Pulls(5, 7 * M, 100, 2 * M, 60)],
      "Five 7-minute efforts at FTP with short, active rests, so fatigue builds from one effort \
       to the next."),
    r(45, "4 × 5", ramp(10, 50, 75), 60,
      &[Pulls(4, 5 * M, 93, 3 * M, 50)],
      "Four 5-minute efforts just under threshold with short rests, a first threshold workout \
       that teaches the feel of the zone."),
    r(45, "2 × 12", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Pulls(2, 12 * M, 97, 4 * M, 50)],
      "Two 12-minute efforts close to FTP, the compact threshold session for a day with less than \
       an hour."),
    r(45, "3 × 8", spins(10, 50, 70, 2), 60,
      &[Pulls(3, 8 * M, 103, 3 * M, 50)],
      "Three 8-minute efforts just above FTP with short rests, a hard and short session that \
       leans into the reserve."),
    r(60, "4 × 6", ramp(12, 50, 75), 60,
      &[Pulls(4, 6 * M, 95, 4 * M, 50)],
      "Four 6-minute efforts at 95 % of FTP with generous rests, an hour that introduces \
       threshold without asking much."),
    r(60, "2 × 15", ramp(15, 50, 75), 60,
      &[Pulls(2, 15 * M, 96, 5 * M, 50)],
      "Two 15-minute efforts at 96 % of FTP after a long warm-up, a plain threshold benchmark to \
       repeat at the same power.").bench(),
    r(75, "5 × 8", ramp(12, 50, 75), 60,
      &[Pulls(5, 8 * M, 93, 4 * M, 50)],
      "Five 8-minute efforts just under FTP with 4-minute rests, threshold volume in small, \
       manageable pieces."),
    r(75, "3 × 15", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Pulls(3, 15 * M, 98, 5 * M, 50)],
      "Three 15-minute efforts at 98 % of FTP, a demanding classic for riders who already hold 2 \
       × 20 well."),
    r(90, "5 × 10", ramp(14, 50, 75), 60,
      &[Reps(4, 10 * M, 94, 4 * M, 50), Hold(10 * M, 97)],
      "Five 10-minute efforts with short rests, the last one three points stronger, a long \
       threshold session that stays controlled."),
    r(90, "3 × 18", spins(12, 50, 70, 2), 60,
      &[Reps(2, 18 * M, 98, 6 * M, 50), Hold(18 * M, 100)],
      "Three 18-minute efforts close to FTP, the last one at FTP itself, one of the hardest \
       steady sessions in the library."),
]};

/// Threshold DELTA: over-unders, a few percent either side of FTP.
#[rustfmt::skip]
const DELTA: Family = Family { zone: Category::Threshold, shape: Shape::Delta, rows: &[
    r(60, "3 × 9", spins(16, 50, 70, 3), 60,
      &[Sets(3, &[Times(3, &[Hold(2 * M, 95), Hold(60, 105)])], 4 * M, 50)],
      "Three 9-minute efforts that swing between 2 minutes at 95 % and 1 minute at 105 % of FTP, \
       to practise riding through surges near threshold."),
    r(60, "2 × 16", steps(&[(5, 50), (5, 60), (4, 70)]), 60,
      &[Sets(2, &[Times(4, &[Hold(3 * M, 96), Hold(60, 106)])], 6 * M, 45)],
      "Two 16-minute efforts of 3 minutes at 96 % and 1 minute at 106 % of FTP, so each over must \
       be absorbed while still under load."),
    r(45, "3 × 6", spins(10, 50, 70, 2), 60,
      &[Sets(3, &[Times(2, &[Hold(2 * M, 93), Hold(60, 102)])], 4 * M, 50)],
      "Three short over-unders of 2 minutes at 93 % and 1 minute at 102 % of FTP, a first taste \
       of riding either side of threshold."),
    r(45, "2 × 12", ramp(10, 50, 75), 60,
      &[Sets(2, &[Times(4, &[Hold(2 * M, 95), Hold(60, 105)])], 4 * M, 50)],
      "Two 12-minute blocks of 2 minutes under and 1 minute over FTP, short but with little room \
       to recover inside each block."),
    r(75, "3 × 15", ramp(12, 50, 75), 60,
      &[Sets(3, &[Times(3, &[Hold(4 * M, 92), Hold(60, 102)])], 4 * M, 50)],
      "Three 15-minute blocks of 4 minutes just under and 1 minute just over FTP, long efforts \
       with a regular lift."),
    r(75, "2 × 24", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Sets(2, &[Times(6, &[Hold(3 * M, 96), Hold(60, 106)])], 6 * M, 50)],
      "Two 24-minute over-unders of 3 minutes at 96 % and 1 minute at 106 % of FTP, among the \
       hardest threshold work here."),
    r(90, "4 × 12", ramp(14, 50, 75), 60,
      &[
          Sets(3, &[Times(4, &[Hold(2 * M, 94), Hold(60, 104)])], 5 * M, 50),
          Rest(5 * M, 50),
          Times(6, &[Hold(60, 95), Hold(60, 105)]),
      ],
      "Four 12-minute over-unders whose last block switches every minute instead of every three, \
       so the session tightens at the end."),
]};

/// Threshold STEP: a ladder in each effort, or unequal efforts.
#[rustfmt::skip]
const STEP: Family = Family { zone: Category::Threshold, shape: Shape::Step, rows: &[
    r(60, "3 × 12", ramp(10, 50, 75), 60,
      &[Sets(3, &[Hold(4 * M, 91), Hold(4 * M, 95), Hold(4 * M, 99)], 4 * M, 50)],
      "Three 12-minute ladders of 4 minutes each at 91, 95 and 99 % of FTP, so every effort ends \
       at its hardest."),
    r(60, "15-10-6", spins(12, 50, 70, 2), 60,
      &[Hold(15 * M, 94), Rest(5 * M, 40), Hold(10 * M, 98), Rest(4 * M, 40), Hold(6 * M, 102)],
      "Efforts of 15, 10 and 6 minutes at 94, 98 and 102 % of FTP: shorter each time while the \
       power rises."),
    r(45, "3 × 6", ramp(10, 50, 75), 60,
      &[Sets(3, &[Hold(2 * M, 88), Hold(2 * M, 92), Hold(2 * M, 96)], 4 * M, 50)],
      "Three 6-minute ladders from the top of sweet spot to just under FTP, the gentlest \
       threshold workout in the library."),
    r(45, "12-9-6", steps(&[(3, 50), (3, 60), (2, 70)]), 60,
      &[Hold(12 * M, 95), Rest(3 * M, 50), Hold(9 * M, 98), Rest(3 * M, 50), Hold(6 * M, 101)],
      "Efforts of 12, 9 and 6 minutes, each shorter and three points harder, a compact descending \
       threshold set."),
    r(60, "20-15", ramp(10, 50, 75), 60,
      &[Hold(20 * M, 98), Rest(5 * M, 50), Hold(15 * M, 102)],
      "Twenty minutes just under FTP, then fifteen just above it, an hour for riders ready to \
       test the top of their threshold."),
    r(75, "3 × 15", spins(12, 50, 70, 2), 60,
      &[Sets(3, &[Hold(5 * M, 89), Hold(5 * M, 92), Hold(5 * M, 95)], 4 * M, 50)],
      "Three 15-minute ladders from 89 to 95 % of FTP, long efforts that only get hard in their \
       last third."),
    r(75, "20-15-10", ramp(10, 50, 75), 60,
      &[Hold(20 * M, 96), Rest(5 * M, 50), Hold(15 * M, 99), Rest(4 * M, 50), Hold(10 * M, 102)],
      "Efforts of 20, 15 and 10 minutes that rise from 96 to 102 % of FTP as they shorten, a long \
       session built to finish above threshold."),
    r(90, "3 × 18", steps(&[(5, 50), (5, 60), (4, 70)]), 60,
      &[
          Sets(2, &[Hold(6 * M, 91), Hold(6 * M, 94), Hold(6 * M, 97)], 5 * M, 50),
          Rest(5 * M, 50),
          Hold(6 * M, 93),
          Hold(6 * M, 96),
          Hold(6 * M, 99),
      ],
      "Three 18-minute ladders of 6-minute steps, the last ladder two points higher and topping \
       out just under FTP."),
    r(90, "25-20-15", ramp(10, 50, 75), 60,
      &[Hold(25 * M, 95), Rest(6 * M, 50), Hold(20 * M, 98), Rest(5 * M, 50), Hold(15 * M, 101)],
      "Efforts of 25, 20 and 15 minutes from 95 to 101 % of FTP, the longest and hardest \
       threshold ladder in the library."),
]};

/// Threshold RISE: efforts that climb through the zone.
#[rustfmt::skip]
const RISE: Family = Family { zone: Category::Threshold, shape: Shape::Rise, rows: &[
    r(60, "2 × 16", ramp(14, 50, 75), 60,
      &[Sets(2, &[Ramp(16 * M, 91, 101)], 6 * M, 50)],
      "Two 16-minute efforts that rise smoothly from 91 to 101 % of FTP, starting below threshold \
       and finishing just above it."),
    r(45, "2 × 10", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Sets(2, &[Ramp(10 * M, 88, 98)], 5 * M, 50)],
      "Two 10-minute ramps from the top of sweet spot to just under FTP, an easy way to meet \
       threshold at the end of each effort."),
    r(45, "2 × 12", ramp(10, 50, 75), 60,
      &[Sets(2, &[Ramp(12 * M, 93, 103)], 4 * M, 50)],
      "Two 12-minute ramps that cross FTP in their second half, so each effort ends a little \
       above threshold."),
    r(75, "3 × 14", ramp(15, 50, 75), 60,
      &[Sets(3, &[Ramp(14 * M, 87, 95)], 4 * M, 50)],
      "Three 14-minute ramps from the top of sweet spot to 95 % of FTP after a long warm-up, \
       steady work that grows firmer within each effort."),
    r(75, "2 × 24", spins(12, 50, 70, 2), 60,
      &[Sets(2, &[Ramp(24 * M, 94, 104)], 6 * M, 50)],
      "Two 24-minute ramps from 94 to 104 % of FTP, long efforts that finish above threshold, for \
       riders preparing a long hard climb."),
    r(90, "4 × 12", ramp(15, 50, 75), 60,
      &[
          Sets(3, &[Ramp(12 * M, 90, 98)], 5 * M, 50),
          Rest(5 * M, 50),
          RampSpin(12 * M, 92, 100, 95),
      ],
      "Four 12-minute ramps through threshold, the last one higher and at a quicker cadence, for \
       a long session that ends fresh in the legs but firm."),
]};

/// Threshold LAUNCH: a hard start, then a hold.
#[rustfmt::skip]
const LAUNCH: Family = Family { zone: Category::Threshold, shape: Shape::Launch, rows: &[
    r(60, "2 × 15", steps(&[(5, 50), (5, 60), (5, 70)]), 60,
      &[Sets(2, &[Hold(40, 115), Hold(860, 93)], 7 * M, 45)],
      "Two 15-minute efforts that open with 40 seconds at 115 % of FTP and settle at 93 %, to \
       learn to hold steady after a fast start."),
    r(60, "4 × 7", ramp(15, 50, 75), 60,
      &[Sets(4, &[Hold(40, 120), Hold(380, 99)], 3 * M, 50)],
      "Four 7-minute efforts at 99 % of FTP, each started with 40 seconds at 120 %, with short \
       rests."),
    r(45, "2 × 9", ramp(10, 50, 75), 60,
      &[Sets(2, &[Hold(30, 113), Hold(510, 92)], 5 * M, 50)],
      "Two 9-minute efforts that open with 30 seconds above FTP and settle just under it, to \
       practise a calm settle after a hard start."),
    r(45, "3 × 8", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Sets(3, &[Hold(40, 119), Hold(440, 97)], 3 * M, 50)],
      "Three 8-minute efforts launched with 40 seconds at 119 % of FTP and held close to \
       threshold, short rests between them."),
    r(75, "4 × 10", spins(12, 50, 70, 2), 60,
      &[Sets(4, &[Hold(30, 116), Hold(570, 94)], 4 * M, 50)],
      "Four 10-minute efforts that each start with a 30-second surge, to rehearse settling into \
       threshold after a jump."),
    r(75, "2 × 22", ramp(15, 50, 75), 60,
      &[Sets(2, &[Hold(40, 122), Hold(1280, 100)], 6 * M, 50)],
      "Two 22-minute efforts at FTP, each launched with 40 seconds at 122 %, like attacking the \
       foot of a long climb and holding on."),
    r(90, "4 × 12", steps(&[(5, 50), (5, 60), (4, 70)]), 60,
      &[
          Sets(3, &[Hold(30, 116), Hold(690, 94)], 5 * M, 50),
          Rest(5 * M, 50),
          Hold(40, 120),
          Hold(680, 97),
      ],
      "Four 12-minute efforts with a hard start, the last launch longer and its hold higher, so \
       the session ends on its hardest effort."),
]};

/// Threshold KICK: short bursts on a threshold base.
#[rustfmt::skip]
const KICK: Family = Family { zone: Category::Threshold, shape: Shape::Kick, rows: &[
    r(60, "3 × 12", ramp(10, 50, 75), 60,
      &[Sets(3, &[Times(3, &[Hold(220, 93), Hold(20, 118)])], 4 * M, 50)],
      "Three 12-minute efforts at 93 % of FTP with a 20-second kick to 118 % every 4 minutes, to \
       recover from surges without leaving threshold."),
    r(45, "2 × 10", ramp(10, 50, 75), 60,
      &[Sets(2, &[Times(2, &[Hold(280, 93), Hold(20, 115)])], 5 * M, 50)],
      "Two 10-minute blocks at 93 % of FTP, each broken twice by a 20-second kick, short \
       threshold work with some snap."),
    r(45, "2 × 12", spins(10, 50, 70, 2), 60,
      &[Sets(2, &[Times(3, &[Hold(210, 96), Hold(30, 119)])], 4 * M, 50)],
      "Two 12-minute threshold blocks with a 30-second kick every 4 minutes, a short hard session \
       close to racing."),
    r(75, "3 × 15", ramp(12, 50, 75), 60,
      &[Sets(3, &[Times(3, &[Hold(280, 94), Hold(20, 116)])], 4 * M, 50)],
      "Three 15-minute blocks just under FTP with a 20-second kick every 5 minutes, steady \
       threshold with regular surges."),
    r(90, "3 × 18", ramp(14, 50, 75), 60,
      &[
          Sets(2, &[Times(4, &[Hold(250, 95), Hold(20, 116)])], 5 * M, 50),
          Rest(5 * M, 50),
          Times(4, &[Hold(4 * M, 96), Hold(30, 120)]),
      ],
      "Three 18-minute threshold blocks with a kick every 4 and a half minutes, the kicks of the \
       last block longer and harder."),
]};

/// Threshold MIX: two shapes in one workout.
#[rustfmt::skip]
const MIX: Family = Family { zone: Category::Threshold, shape: Shape::Mix, rows: &[
    r(60, "20 + 3 × 5", ramp(10, 50, 75), 60,
      &[Hold(20 * M, 97), Rest(5 * M, 50), Sets(3, &[Hold(5 * M, 103)], 2 * M, 50)],
      "Twenty minutes at 97 % of FTP, then three 5-minute efforts at 103 % with short rests: \
       steady work first, then a sharper finish."),
    r(60, "2 × 12 + 6", steps(&[(5, 50), (5, 60), (4, 70)]), 60,
      &[Sets(2, &[Hold(12 * M, 96)], 4 * M, 50), Rest(4 * M, 50), Ramp(6 * M, 93, 103)],
      "Two 12-minute efforts at 96 % of FTP, then a 6-minute rise from 93 to 103 %, so the \
       workout ends on its strongest minutes."),
    r(45, "10 + 3 × 3", ramp(10, 50, 75), 60,
      &[Hold(10 * M, 93), Rest(3 * M, 50), Sets(3, &[Hold(3 * M, 101)], 2 * M, 50)],
      "Ten minutes just under threshold, then three 3-minute efforts just above it, a short \
       session in two parts."),
    r(45, "12 + 4 × 2", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Hold(12 * M, 98), Rest(3 * M, 50), Sets(4, &[Hold(2 * M, 109)], 2 * M, 50)],
      "Twelve minutes close to FTP, then four 2-minute efforts at 109 %, threshold first and a \
       sharper finish after."),
    r(75, "20 + 4 × 5", ramp(10, 50, 75), 60,
      &[Hold(20 * M, 97), Rest(5 * M, 50), Sets(4, &[Hold(5 * M, 103)], 150, 50)],
      "Twenty minutes at 97 % of FTP, then four 5-minute efforts just above threshold with short \
       rests, a long session that turns harder halfway."),
    r(90, "2 × 15 + 4 × 4", spins(12, 50, 70, 2), 60,
      &[
          Sets(2, &[Hold(15 * M, 96)], 5 * M, 50),
          Rest(6 * M, 50),
          Sets(4, &[Times(2, &[Hold(60, 99), Hold(60, 107)])], 2 * M, 50),
      ],
      "Two 15-minute threshold efforts, then four 4-minute blocks that switch between FTP and 107 \
       % every minute, steady first and broken after."),
]};

pub const FAMILIES: &[Family] = &[PULL, DELTA, STEP, RISE, LAUNCH, KICK, MIX];
