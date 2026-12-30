//! Sweet spot: PULL, DELTA, STEP, LAUNCH, KICK and MIX, from 45 to 90
//! minutes.
//!
//! A DELTA here swings between the top of tempo and the bottom of threshold.
//! A share of the workouts end with a stronger last effort.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, r, ramp, spins, steps};

/// Sweet spot PULL: square efforts with rests between them.
#[rustfmt::skip]
const PULL: Family = Family { zone: Category::SweetSpot, shape: Shape::Pull, rows: &[
    r(45, "3 × 6", ramp(10, 50, 75), 60,
      &[Pulls(3, 6 * M, 88, 4 * M, 50)],
      "Three 6-minute efforts at the bottom of sweet spot with 4-minute rests, a first sweet-spot \
       workout for a rider new to the zone."),
    r(45, "2 × 12", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Pulls(2, 12 * M, 93, 4 * M, 50)],
      "Two 12-minute efforts at the top of sweet spot, a short session that still asks for real \
       concentration."),
    r(60, "2 × 18", ramp(10, 50, 75), 60,
      &[Pulls(2, 18 * M, 90, 5 * M, 50)],
      "Two 18-minute efforts at 90 % of FTP, a plain sweet-spot benchmark to repeat at the same \
       power and compare heart rate and feel.").bench(),
    r(75, "4 × 10", ramp(10, 50, 75), 60,
      &[Pulls(4, 10 * M, 88, 5 * M, 50)],
      "Four 10-minute efforts at the bottom of sweet spot with 5-minute rests, a volume session \
       that stays comfortably controlled."),
    r(75, "2 × 25", spins(10, 50, 70, 2), 60,
      &[Pulls(2, 25 * M, 92, 5 * M, 50)],
      "Two 25-minute efforts high in sweet spot, long enough that pacing the first half calmly \
       decides the second."),
    r(90, "5 × 10", spins(12, 50, 70, 2), 60,
      &[Reps(4, 10 * M, 88, 4 * M, 50), Hold(10 * M, 91)],
      "Five 10-minute sweet-spot efforts with short rests, the last a little stronger, a long but \
       forgiving session."),
    r(90, "3 × 20", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Reps(2, 20 * M, 88, 7 * M, 50), Hold(20 * M, 90)],
      "Three 20-minute efforts with long rests, the last one two points stronger, the classic \
       long sweet-spot session with a firm finish."),
]};

/// Sweet spot DELTA: under and over the zone in turn.
#[rustfmt::skip]
const DELTA: Family = Family { zone: Category::SweetSpot, shape: Shape::Delta, rows: &[
    r(45, "2 × 10", spins(10, 50, 70, 2), 60,
      &[Sets(2, &[Times(4, &[Hold(90, 85), Hold(60, 94)])], 4 * M, 50)],
      "Two 10-minute blocks that rock between 85 and 94 % of FTP every minute or so, an easy \
       introduction to changing pace inside an effort."),
    r(45, "2 × 12", ramp(10, 50, 75), 60,
      &[Sets(2, &[Times(4, &[Hold(2 * M, 91), Hold(60, 101)])], 4 * M, 50)],
      "Two 12-minute over-unders of 2 minutes at 91 % and 1 minute at 101 % of FTP, a compact \
       session that brushes threshold."),
    r(60, "3 × 9", spins(12, 50, 70, 2), 60,
      &[Sets(3, &[Times(3, &[Hold(2 * M, 86), Hold(60, 95)])], 5 * M, 50)],
      "Three 9-minute blocks alternating 2 minutes just below and 1 minute just above sweet spot, \
       for rhythm changes at a moderate cost."),
    r(60, "2 × 16", ramp(12, 50, 75), 60,
      &[Sets(2, &[Times(4, &[Hold(3 * M, 92), Hold(60, 101)])], 5 * M, 50)],
      "Two 16-minute blocks of 3 minutes at 92 % and 1 minute at 101 % of FTP, so each surge has \
       to be absorbed without a rest."),
    r(75, "3 × 15", ramp(10, 50, 75), 60,
      &[Sets(3, &[Times(3, &[Hold(4 * M, 87), Hold(60, 96)])], 5 * M, 50)],
      "Three 15-minute blocks of 4 minutes under and 1 minute over sweet spot, long efforts with \
       a lift to stay alert."),
    r(90, "3 × 20", spins(10, 50, 70, 2), 60,
      &[
          Times(4, &[Hold(4 * M, 87), Hold(60, 96)]),
          Rest(5 * M, 50),
          Times(4, &[Hold(4 * M, 87), Hold(60, 96)]),
          Rest(5 * M, 50),
          Times(4, &[Hold(3 * M, 88), Hold(2 * M, 97)]),
      ],
      "Three 20-minute over-unders whose overs grow from 1 to 2 minutes in the last block, so the \
       session ends with its hardest riding."),
]};

/// Sweet spot STEP: a ladder in each effort, or unequal efforts.
#[rustfmt::skip]
const STEP: Family = Family { zone: Category::SweetSpot, shape: Shape::Step, rows: &[
    r(45, "2 × 12", ramp(10, 50, 75), 60,
      &[Sets(2, &[Hold(4 * M, 86), Hold(4 * M, 89), Hold(4 * M, 92)], 4 * M, 50)],
      "Two 12-minute ladders of three 4-minute steps through sweet spot, so each effort starts \
       gently and ends at the top of the zone."),
    r(60, "15-12-9", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Hold(15 * M, 88), Rest(4 * M, 50), Hold(12 * M, 91), Rest(3 * M, 50), Hold(9 * M, 94)],
      "Efforts of 15, 12 and 9 minutes, each shorter and harder than the last, from the bottom to \
       the top of sweet spot."),
    r(75, "3 × 15", spins(12, 50, 70, 2), 60,
      &[Sets(3, &[Hold(5 * M, 87), Hold(5 * M, 90), Hold(5 * M, 93)], 4 * M, 50)],
      "Three 15-minute ladders in 5-minute steps, a long sweet-spot session that never sits at \
       one power for long."),
    r(90, "25-20-15", ramp(10, 50, 75), 60,
      &[Hold(25 * M, 88), Rest(5 * M, 50), Hold(20 * M, 91), Rest(5 * M, 50), Hold(15 * M, 94)],
      "Efforts of 25, 20 and 15 minutes that rise through sweet spot as they shorten, a long \
       session built to finish strong."),
]};

/// Sweet spot LAUNCH: a hard start, then a hold.
#[rustfmt::skip]
const LAUNCH: Family = Family { zone: Category::SweetSpot, shape: Shape::Launch, rows: &[
    r(45, "2 × 9", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Sets(2, &[Hold(30, 110), Hold(510, 88)], 5 * M, 50)],
      "Two 9-minute efforts that open with 30 seconds above FTP and settle at the bottom of sweet \
       spot, to learn not to overcook a start."),
    r(60, "4 × 7", ramp(12, 50, 75), 60,
      &[Sets(4, &[Hold(30, 112), Hold(390, 88)], 3 * M, 50)],
      "Four 7-minute efforts with a 30-second hard start, then sweet spot, for practising a \
       controlled settle after a jump."),
    r(60, "2 × 18", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[Sets(2, &[Hold(40, 121), Hold(1040, 94)], 5 * M, 50)],
      "Two 18-minute efforts launched with 40 seconds at 121 % of FTP, then held at the top of \
       sweet spot, like a hard start into a long climb."),
    r(75, "3 × 15", spins(10, 50, 70, 2), 60,
      &[Sets(3, &[Hold(40, 116), Hold(860, 89)], 5 * M, 50)],
      "Three 15-minute efforts with a 40-second launch, to rehearse finding a steady sweet-spot \
       pace after a surge."),
    r(90, "4 × 15", steps(&[(4, 50), (3, 60), (3, 70)]), 60,
      &[
          Sets(3, &[Hold(30, 117), Hold(870, 90)], 3 * M, 50),
          Rest(3 * M, 50),
          Hold(30, 122),
          Hold(870, 93),
      ],
      "Four 15-minute efforts that each open with a 30-second launch, the last launch and hold \
       the strongest, for a long climbing session."),
]};

/// Sweet spot KICK: short bursts on a sweet-spot base.
#[rustfmt::skip]
const KICK: Family = Family { zone: Category::SweetSpot, shape: Shape::Kick, rows: &[
    r(45, "2 × 10", ramp(10, 50, 75), 60,
      &[Sets(2, &[Times(2, &[Hold(280, 88), Hold(20, 112)])], 4 * M, 50)],
      "Two 10-minute sweet-spot blocks, each broken twice by a 20-second kick above FTP, a short \
       session with some punch."),
    r(60, "3 × 10", spins(12, 50, 70, 2), 60,
      &[Sets(3, &[Times(3, &[Hold(3 * M, 89), Hold(20, 114)])], 4 * M, 50)],
      "Three 10-minute blocks with a 20-second kick every 3 minutes and 20 seconds, to keep the \
       effort lively at sweet spot."),
    r(75, "3 × 15", ramp(10, 50, 75), 60,
      &[Sets(3, &[Times(3, &[Hold(280, 89), Hold(20, 114)])], 5 * M, 50)],
      "Three 15-minute sweet-spot blocks with a 20-second kick every 5 minutes, steady work with \
       regular changes of pace."),
    r(90, "3 × 20", spins(10, 50, 70, 2), 60,
      &[
          Sets(2, &[Times(4, &[Hold(280, 88), Hold(20, 112)])], 5 * M, 50),
          Rest(5 * M, 50),
          Times(4, &[Hold(270, 89), Hold(30, 115)]),
      ],
      "Three 20-minute sweet-spot blocks with a kick every 5 minutes, the kicks in the last block \
       longer and harder."),
]};

/// Sweet spot MIX: two shapes in one workout.
#[rustfmt::skip]
const MIX: Family = Family { zone: Category::SweetSpot, shape: Shape::Mix, rows: &[
    r(45, "10 + 3 × 4", ramp(10, 50, 75), 60,
      &[Hold(10 * M, 90), Rest(3 * M, 50), Sets(3, &[Hold(4 * M, 95)], 2 * M, 50)],
      "Ten minutes of steady sweet spot, then three 4-minute efforts at its top, a short session \
       in two parts."),
    r(60, "15 + 2 × 8", spins(12, 50, 70, 2), 60,
      &[
          Hold(15 * M, 89),
          Rest(4 * M, 50),
          Sets(2, &[Times(4, &[Hold(90, 86), Hold(30, 100)])], 3 * M, 50),
      ],
      "A 15-minute sweet-spot hold followed by two 8-minute blocks of 30-second lifts to FTP, \
       steady first and lively after."),
    r(75, "20 + 4 × 6", ramp(10, 50, 75), 60,
      &[Hold(20 * M, 89), Rest(5 * M, 50), Sets(4, &[Ramp(6 * M, 88, 96)], 3 * M, 50)],
      "Twenty minutes of steady sweet spot, then four 6-minute ramps from 88 to 96 % of FTP, a \
       session that turns from patient to sharp."),
    r(90, "2 × 18 + 20", spins(12, 50, 70, 2), 60,
      &[Sets(2, &[Hold(18 * M, 88)], 5 * M, 50), Rest(5 * M, 50), Ramp(20 * M, 88, 92)],
      "Two 18-minute efforts at the bottom of sweet spot, then a 20-minute ramp from 88 to 92 % \
       of FTP, for a long session with a rising finish."),
]};

pub const FAMILIES: &[Family] = &[PULL, DELTA, STEP, LAUNCH, KICK, MIX];
