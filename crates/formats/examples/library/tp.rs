//! Tempo: PULL, WAVE, RISE and KICK, from 30 minutes to 2 hours.
//!
//! Tempo levels sit close together at long durations, so the long cells hold
//! fewer workouts than the short ones. A share of the workouts end with a
//! stronger last effort.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, r, ramp, spins, steps};

/// Tempo PULL: square efforts with rests between them.
#[rustfmt::skip]
const PULL: Family = Family { zone: Category::Tempo, shape: Shape::Pull, rows: &[
    r(30, "3 × 4", ramp(8, 45, 65), 55,
      &[Pulls(3, 4 * M, 80, 3 * M, 55)],
      "Three 4-minute tempo efforts with easy riding between them in half an hour, a first ride on \
       a trainer that shows what holding a target feels like."),
    r(45, "2 × 10", ramp(10, 50, 72), 60,
      &[Pulls(2, 10 * M, 79, 5 * M, 50)],
      "Two 10-minute efforts at the bottom of the tempo zone with a full rest between, a first \
       tempo workout for a rider new to it."),
    r(60, "3 × 10", spins(10, 50, 70, 2), 62,
      &[Pulls(3, 10 * M, 79, 5 * M, 55)],
      "Three 10-minute tempo efforts with easy spinning between them, to get used to riding \
       firmly for longer than a few minutes."),
    r(60, "2 × 20", ramp(10, 50, 75), 62,
      &[Pulls(2, 20 * M, 85, 5 * M, 50)],
      "Two 20-minute efforts at 85 % of FTP, a plain tempo benchmark to repeat every few weeks at \
       the same power and compare heart rate and feel.").bench(),
    r(75, "3 × 15", steps(&[(4, 50), (4, 60), (4, 68)]), 62,
      &[Pulls(3, 15 * M, 79, 5 * M, 50)],
      "Three 15-minute efforts at a moderate tempo power after a stepped warm-up, steady aerobic \
       work for a rider building the zone."),
    r(75, "2 × 25", ramp(10, 50, 75), 62,
      &[Reps(1, 25 * M, 83, 5 * M, 50), Hold(25 * M, 86)],
      "Two 25-minute tempo efforts, the second three points stronger than the first, to practise \
       holding a firm pace when already tired."),
    r(90, "3 × 12", steps(&[(5, 50), (5, 60), (10, 66)]), 62,
      &[Reps(2, 12 * M, 79, 10 * M, 64), Hold(12 * M, 82)],
      "Three 12-minute tempo efforts set in endurance riding, the last a little firmer, for a \
       long ride that touches the tempo zone without staying in it."),
    r(90, "3 × 20", ramp(10, 50, 72), 62,
      &[Reps(2, 20 * M, 76, 6 * M, 60), Hold(20 * M, 80)],
      "Three 20-minute efforts in the lower tempo zone with easy riding between, the last one \
       stronger, for long steady work below sweet spot."),
    r(120, "3 × 30", ramp(10, 50, 72), 62,
      &[Reps(2, 30 * M, 79, 6 * M, 55), Hold(30 * M, 82)],
      "Three half-hour tempo efforts in two hours, the last the firmest, the backbone of a long- \
       event build."),
]};

/// Tempo WAVE: waves through the tempo zone, one crest a wave.
#[rustfmt::skip]
const WAVE: Family = Family { zone: Category::Tempo, shape: Shape::Wave, rows: &[
    r(45, "4 × 6", ramp(8, 50, 70), 62,
      &[Times(4, &[Ramp(3 * M, 70, 79), Ramp(3 * M, 79, 70)]), Hold(5 * M, 70)],
      "Four soft swells from upper endurance into low tempo, an easy way into the zone with the \
       power always moving."),
    r(45, "3 × 9", spins(10, 50, 70, 2), 62,
      &[Times(3, &[Hold(6 * M, 78), Spin(3 * M, 87, 95)])],
      "Three waves of 6 minutes at low tempo and 3 minutes at the top of the zone at a quicker \
       cadence, a short ride with a lively rhythm."),
    r(60, "5 × 8", ramp(10, 50, 70), 62,
      &[Times(5, &[Ramp(4 * M, 74, 84), Ramp(4 * M, 84, 74)])],
      "Forty minutes of slow ramps up and down through the tempo zone without a rest, so the \
       effort never settles into one pace."),
    r(75, "5 × 10", ramp(10, 50, 72), 62,
      &[Times(5, &[Hold(6 * M, 76), Hold(4 * M, 84)]), Hold(5 * M, 72)],
      "Fifty minutes alternating 6 minutes of low tempo with 4 minutes of firm tempo, to learn \
       changing pace while staying aerobic."),
    r(90, "3 × 10 + 2 × 15", steps(&[(4, 50), (3, 60), (3, 68)]), 62,
      &[
          Times(3, &[Hold(6 * M, 81), Hold(4 * M, 89)]),
          Rest(5 * M, 50),
          Times(2, &[Hold(9 * M, 83), Spin(6 * M, 90, 92)]),
      ],
      "Three waves with 4-minute crests, a short spin, then two longer waves whose 6-minute \
       crests at the top of tempo ask for a quicker cadence."),
    r(120, "6 × 8 + 4 × 12", spins(10, 50, 70, 3), 62,
      &[
          Times(6, &[Ramp(4 * M, 70, 80), Ramp(4 * M, 80, 70)]),
          Rest(5 * M, 50),
          Times(4, &[Hold(8 * M, 72), Hold(4 * M, 82)]),
          Hold(4 * M, 68),
      ],
      "Two hours that swing between endurance and tempo, in soft ramps for the first hour and in \
       square waves for the second, for volume with some bite."),
    r(120, "4 × 12 + 2 × 20", ramp(12, 50, 75), 62,
      &[
          Times(4, &[Hold(8 * M, 79), Hold(4 * M, 87)]),
          Rest(5 * M, 50),
          Times(2, &[Hold(12 * M, 81), Hold(8 * M, 88)]),
      ],
      "A long tempo ride whose waves grow from 4-minute to 8-minute crests after a short break, \
       so the hardest riding comes in the second hour."),
]};

/// Tempo RISE: efforts that climb through the zone.
#[rustfmt::skip]
const RISE: Family = Family { zone: Category::Tempo, shape: Shape::Rise, rows: &[
    r(45, "25", ramp(8, 50, 72), 62,
      &[Hold(5 * M, 76), Hold(5 * M, 78), Hold(5 * M, 80), Spin(5 * M, 82, 95), Hold(5 * M, 84)],
      "Twenty-five minutes climbing through the tempo zone in five small steps, one of them at a \
       quicker cadence, an easy introduction to sustained tempo."),
    r(45, "2 × 13", steps(&[(4, 50), (3, 60), (3, 68)]), 60,
      &[Sets(2, &[Ramp(13 * M, 80, 90)], 3 * M, 50)],
      "Two 13-minute ramps from 80 to 90 % of FTP, each ending at the edge of sweet spot, a short \
       session that finishes firm."),
    r(60, "40", spins(10, 50, 70, 2), 62,
      &[Hold(10 * M, 76), Spin(10 * M, 79, 80), Hold(10 * M, 82), Spin(10 * M, 85, 80)],
      "Forty minutes in four rising tempo levels, every second one at a low cadence of 80 rpm, \
       for strength on a long steady effort."),
    r(60, "2 × 20", ramp(10, 50, 75), 60,
      &[Sets(2, &[Hold(5 * M, 83), Hold(5 * M, 86), Hold(5 * M, 89), Hold(5 * M, 92)], 5 * M, 50)],
      "Two 20-minute staircases from mid-tempo to the bottom of sweet spot, the hardest tempo \
       hour here."),
    r(75, "2 × 25", steps(&[(4, 50), (4, 60), (4, 68)]), 62,
      &[Sets(2, &[Ramp(25 * M, 76, 86)], 5 * M, 50)],
      "Two 25-minute ramps that start at the bottom of tempo and end near its top, so each effort \
       feels easy at first and firm at the end."),
    r(75, "55", ramp(10, 50, 72), 62,
      &[Ramp(30 * M, 76, 83), RampSpin(25 * M, 83, 89, 92)],
      "One 55-minute climb from low to high tempo, the last 25 minutes at a quicker cadence, to \
       rehearse a long effort that builds."),
    r(90, "70", ramp(10, 50, 72), 62,
      &[Hold(20 * M, 76), Spin(20 * M, 78, 80), Hold(15 * M, 81), Spin(15 * M, 84, 95)],
      "Seventy minutes of tempo in four levels, at low cadence in the second and quick cadence in \
       the last, for a long effort that changes as it goes."),
    r(120, "4 × 20", ramp(10, 50, 72), 62,
      &[
          Sets(2, &[Hold(10 * M, 76), Hold(10 * M, 81)], 5 * M, 50),
          Rest(5 * M, 50),
          Sets(2, &[Hold(10 * M, 78), Spin(10 * M, 84, 92)], 5 * M, 50),
      ],
      "Four 20-minute efforts that each step up halfway, the second pair higher and finishing at \
       a quicker cadence, for a structured long tempo day."),
    r(120, "100", steps(&[(5, 50), (5, 60)]), 62,
      &[
          Hold(20 * M, 76),
          Spin(20 * M, 79, 90),
          Hold(20 * M, 82),
          Spin(20 * M, 84, 90),
          Hold(20 * M, 87),
      ],
      "A hundred minutes of unbroken tempo climbing in five levels to the top of the zone, the \
       hardest tempo ride of the library."),
]};

/// Tempo KICK: short bursts on a tempo base.
#[rustfmt::skip]
const KICK: Family = Family { zone: Category::Tempo, shape: Shape::Kick, rows: &[
    r(45, "2 × 12", ramp(8, 50, 72), 60,
      &[Sets(2, &[Times(3, &[Hold(220, 77), Spin(20, 100, 100)])], 4 * M, 50)],
      "Two 12-minute tempo blocks with a 20-second spin-up to FTP every 4 minutes, to keep the \
       legs quick while the power is moderate."),
    r(45, "25", spins(10, 50, 70, 2), 62,
      &[Times(5, &[Hold(270, 79), Hold(30, 104)])],
      "Twenty-five minutes of tempo with a 30-second surge above FTP every 5 minutes, a short \
       session with some race-like changes of pace."),
    r(60, "2 × 15", steps(&[(4, 50), (3, 60), (3, 68)]), 62,
      &[Sets(2, &[Times(3, &[Hold(280, 78), Spin(20, 100, 100)])], 5 * M, 50)],
      "Two 15-minute tempo blocks broken by quick 20-second spin-ups, for low tempo with a little \
       speed in it."),
    r(60, "40", ramp(10, 50, 72), 62,
      &[Times(5, &[Hold(450, 78), Hold(30, 103)])],
      "Forty minutes of steady tempo with a 30-second surge just above FTP every 8 minutes, to \
       practise settling back into pace after an acceleration."),
    r(75, "3 × 15", spins(10, 50, 70, 2), 62,
      &[Sets(3, &[Times(3, &[Hold(270, 76), Hold(30, 100)])], 5 * M, 50)],
      "Three 15-minute blocks at low tempo, each with three 30-second lifts to FTP, a moderate \
       session with regular changes of rhythm."),
    r(90, "3 × 20", ramp(10, 50, 72), 62,
      &[
          Times(3, &[Hold(380, 75), Spin(20, 98, 100)]),
          Rest(5 * M, 50),
          Times(4, &[Hold(280, 76), Hold(20, 100)]),
          Rest(5 * M, 50),
          Times(6, &[Hold(170, 77), Hold(30, 102)]),
      ],
      "Three 20-minute tempo blocks whose surges come more often and last longer from one block \
       to the next, so the session sharpens towards its end."),
    r(90, "2 × 30", steps(&[(4, 50), (3, 60), (3, 68)]), 62,
      &[
          Times(5, &[Hold(340, 79), Hold(20, 104)]),
          Rest(6 * M, 50),
          Times(6, &[Hold(270, 81), Hold(30, 106)]),
      ],
      "Two half-hour tempo blocks with surges above FTP, short in the first and longer and more \
       frequent in the second, to rehearse a hard group ride."),
    r(120, "3 × 30", spins(12, 50, 70, 3), 62,
      &[
          Times(6, &[Hold(280, 75), Spin(20, 98, 100)]),
          Rest(5 * M, 50),
          Times(6, &[Hold(280, 76), Hold(20, 100)]),
          Rest(5 * M, 50),
          Times(6, &[Hold(270, 78), Hold(30, 102)]),
      ],
      "Ninety minutes of tempo in three blocks with a surge every 5 minutes, spin-ups first, then \
       lifts to FTP, then 30-second efforts above it."),
]};

pub const FAMILIES: &[Family] = &[PULL, WAVE, RISE, KICK];
