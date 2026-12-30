//! Endurance: HOLD, WAVE, RISE and KICK, from 45 minutes to 3 hours.
//!
//! Apart from HOLD, something changes every 5 to 10 minutes: a wave, a
//! cadence block or a short seated acceleration. Rides of 90 minutes and more
//! have an arc, the second half unlike the first; the plain HOLD rides are
//! kept for riders who want to watch a film.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, r, ramp, spins, steps};

/// Endurance HOLD: one steady block, nothing else.
#[rustfmt::skip]
const HOLD: Family = Family { zone: Category::Endurance, shape: Shape::Hold, rows: &[
    r(60, "45", steps(&[(4, 50), (3, 58), (3, 63)]), 62,
      &[Hold(45 * M, 65)],
      "Forty-five minutes at one steady endurance power after a stepped warm-up, for aerobic \
       volume without interruptions."),
    r(60, "50", ramp(5, 45, 70), 65,
      &[Hold(50 * M, 74)],
      "Fifty minutes of steady riding at the top of the endurance zone, to extend the time spent \
       at a firm aerobic effort.").bench(),
    r(45, "35", ramp(5, 45, 62), 60,
      &[Hold(35 * M, 64)],
      "Thirty-five minutes at an easy, even endurance power, a short aerobic ride for a busy day \
       or a first week back."),
    r(75, "60", steps(&[(4, 50), (3, 58), (3, 64)]), 64,
      &[Hold(60 * M, 69)],
      "An hour at a mid-endurance power after a stepped warm-up, the plain base ride of a \
       training week."),
    r(90, "75", ramp(8, 45, 63), 62,
      &[Hold(75 * M, 66)],
      "Seventy-five minutes at one moderate power with nothing to watch for, a ride to spend with \
       a film."),
    r(120, "105", steps(&[(5, 50), (5, 58)]), 62,
      &[Hold(105 * M, 65)],
      "Close to two hours at one moderate endurance power, steady volume with nothing to count."),
    r(150, "135", ramp(8, 45, 62), 62,
      &[Hold(135 * M, 64)],
      "Two and a quarter hours at one easy endurance power, a long ride indoors that asks only \
       for patience."),
    r(180, "165", steps(&[(5, 50), (5, 58)]), 60,
      &[Hold(165 * M, 63)],
      "Close to three hours at an easy, even power, the long base ride of a winter week done \
       indoors."),
]};

/// Endurance WAVE: waves between a trough and a crest, one crest a wave.
#[rustfmt::skip]
const WAVE: Family = Family { zone: Category::Endurance, shape: Shape::Wave, rows: &[
    r(60, "6 × 7", ramp(8, 45, 60), 62,
      &[Times(6, &[Ramp(210, 60, 71), Ramp(210, 71, 60)]), Hold(5 * M, 63)],
      "Six slow swells of power through the endurance zone, so the effort changes all the time \
       while it stays aerobic."),
    r(60, "5 × 8", spins(10, 45, 62, 2), 62,
      &[Times(5, &[Hold(5 * M, 65), Spin(3 * M, 75, 95)]), Hold(5 * M, 65)],
      "Five waves of 3 minutes at upper endurance with a quicker cadence, each after 5 minutes of \
       easier riding, to practise changing pace and pedalling speed."),
    r(60, "3 × 15", steps(&[(4, 50), (3, 58), (3, 64)]), 66,
      &[
          Hold(10 * M, 70),
          Hold(5 * M, 75),
          Hold(10 * M, 70),
          Hold(5 * M, 77),
          Hold(10 * M, 70),
          Hold(5 * M, 79),
      ],
      "Three long waves of 10 minutes at 70 % of FTP and 5 minutes on a crest that rises from 75 \
       to 79 %, so the strongest riding comes last."),
    r(45, "4 × 8", ramp(6, 45, 62), 62,
      &[Times(4, &[Hold(5 * M, 64), Hold(3 * M, 73)]), Hold(2 * M, 64)],
      "Four gentle waves on an easy endurance base, a short ride that keeps the legs turning over \
       without strain."),
    r(75, "6 × 9", spins(10, 45, 60, 2), 62,
      &[Times(6, &[Ramp(5 * M, 61, 71), Ramp(4 * M, 71, 61)]), Hold(5 * M, 64)],
      "Six long swells that rise for 5 minutes and ease for 4, so the power is always moving but \
       never leaves the endurance zone."),
    r(75, "5 × 11", steps(&[(4, 50), (3, 58), (3, 64)]), 64,
      &[Times(5, &[Hold(7 * M, 72), Spin(4 * M, 81, 92)])],
      "Five waves with a 4-minute crest at the edge of tempo and a brisk cadence, for an upper- \
       endurance ride that never settles."),
    r(90, "5 × 6 + 3 × 12", ramp(8, 45, 62), 62,
      &[
          Times(5, &[Ramp(3 * M, 65, 73), Ramp(3 * M, 73, 65)]),
          Hold(5 * M, 67),
          Times(3, &[Hold(7 * M, 69), Spin(5 * M, 78, 95)]),
      ],
      "Short soft swells for the first half hour, then three long waves with 5-minute crests at a \
       quicker cadence, so the ride builds towards its end."),
    r(90, "6 × 8 + 2 × 10", steps(&[(4, 50), (3, 58), (3, 64)]), 66,
      &[
          Times(6, &[Hold(5 * M, 72), Hold(3 * M, 80)]),
          Hold(4 * M, 72),
          Times(2, &[Hold(5 * M, 74), Hold(5 * M, 83)]),
      ],
      "Six crests at upper endurance and then two longer ones at the edge of tempo, a firm \
       aerobic ride with its strongest riding last."),
    r(120, "6 × 8 + 4 × 12", spins(10, 45, 62, 2), 62,
      &[
          Times(6, &[Ramp(4 * M, 63, 71), Ramp(4 * M, 71, 63)]),
          Hold(4 * M, 65),
          Times(4, &[Hold(7 * M, 66), Spin(5 * M, 73, 92)]),
          Hold(4 * M, 66),
      ],
      "Two hours of easy waves, short and soft for the first hour and longer with a quicker \
       cadence in the second, for volume that never turns monotonous."),
    r(120, "5 × 10 + 4 × 12", ramp(10, 45, 64), 64,
      &[
          Times(5, &[Hold(6 * M, 72), Hold(4 * M, 79)]),
          Hold(5 * M, 71),
          Times(4, &[Hold(7 * M, 74), Hold(5 * M, 83)]),
          Hold(2 * M, 69),
      ],
      "A two-hour upper-endurance ride whose waves grow from 4-minute crests at 79 % of FTP to \
       5-minute crests at 83 % in the second hour."),
    r(150, "6 × 10 + 4 × 15", steps(&[(5, 50), (5, 58), (3, 64)]), 64,
      &[
          Times(6, &[Ramp(5 * M, 63, 72), Ramp(5 * M, 72, 63)]),
          Hold(5 * M, 65),
          Times(4, &[Hold(10 * M, 67), Spin(5 * M, 75, 92)]),
          Hold(5 * M, 66),
      ],
      "Two and a half hours that start with soft 10-minute swells and move on to long waves with \
       5-minute crests at a quicker cadence, to keep a long ride engaged."),
    r(150, "5 × 10 + 5 × 15", ramp(10, 45, 66), 66,
      &[
          Times(5, &[Hold(6 * M, 73), Hold(4 * M, 80)]),
          Hold(5 * M, 73),
          Times(5, &[Hold(10 * M, 74), Hold(5 * M, 83)]),
          Hold(5 * M, 71),
      ],
      "A long upper-endurance ride whose crests stretch from 4 to 5 minutes and climb from 80 to \
       83 % of FTP after the first hour, for riders preparing long events."),
    r(180, "8 × 10 + 4 × 15", spins(10, 45, 62, 3), 62,
      &[
          Times(4, &[Ramp(5 * M, 63, 71), Ramp(5 * M, 71, 63)]),
          Hold(5 * M, 65),
          Times(4, &[Hold(6 * M, 66), Spin(4 * M, 73, 95)]),
          Hold(5 * M, 65),
          Times(4, &[Hold(10 * M, 67), Hold(5 * M, 75)]),
          Hold(5 * M, 65),
      ],
      "Three hours in three parts, soft swells, then short cadence crests, then long firm waves, \
       so that the last hour feels different from the first."),
    r(180, "6 × 10 + 6 × 15", steps(&[(5, 50), (5, 58), (5, 64)]), 66,
      &[
          Times(6, &[Hold(6 * M, 72), Hold(4 * M, 79)]),
          Hold(5 * M, 71),
          Times(6, &[Hold(10 * M, 73), Hold(5 * M, 81)]),
          Hold(5 * M, 69),
      ],
      "Three hours of upper-endurance waves whose crests lengthen from 4 to 5 minutes in the \
       second half, a long hard aerobic day in one session."),
]};

/// Endurance RISE: a slow rise, in one block or several.
#[rustfmt::skip]
const RISE: Family = Family { zone: Category::Endurance, shape: Shape::Rise, rows: &[
    r(60, "45", ramp(10, 45, 62), 65,
      &[
          Hold(9 * M, 63),
          Spin(9 * M, 66, 75),
          Hold(9 * M, 69),
          Spin(9 * M, 72, 75),
          Hold(9 * M, 75),
      ],
      "A 45-minute climb through the endurance zone in five 9-minute levels, from 63 to 75 % of \
       FTP, with every second level at a low cadence of 75 rpm."),
    r(60, "3 × 14", ramp(7, 45, 60), 62,
      &[Sets(3, &[Ramp(7 * M, 61, 65), RampSpin(7 * M, 65, 69, 95)], 3 * M, 52)],
      "Three 14-minute rises from 61 to 69 % of FTP, the second half of each at a quicker \
       cadence, with short easy breaks to reset."),
    r(45, "30", steps(&[(4, 50), (4, 58)]), 62,
      &[Ramp(15 * M, 60, 66), RampSpin(15 * M, 66, 72, 95)],
      "A slow 30-minute rise from 60 to 72 % of FTP, the second half at a quicker cadence, an \
       easy ride that ends a little firmer than it starts."),
    r(45, "3 × 10", ramp(6, 45, 62), 64,
      &[Hold(10 * M, 68), Spin(10 * M, 72, 80), Hold(10 * M, 77)],
      "Three 10-minute levels climbing from 68 to 77 % of FTP, the middle one at a low cadence of \
       80 rpm, for a short ride with a firm finish."),
    r(75, "60", spins(10, 45, 62, 2), 64,
      &[
          Hold(12 * M, 65),
          Spin(12 * M, 68, 90),
          Hold(12 * M, 71),
          Spin(12 * M, 74, 90),
          Hold(12 * M, 77),
      ],
      "An hour that climbs through the endurance zone in five 12-minute levels, every second one \
       at 90 rpm, so the ride grows firmer as it goes."),
    r(90, "3 × 22", ramp(10, 45, 62), 62,
      &[
          Ramp(22 * M, 64, 70),
          Rest(3 * M, 52),
          Ramp(22 * M, 67, 74),
          Rest(3 * M, 52),
          RampSpin(22 * M, 70, 78, 92),
      ],
      "Three slow climbs of 22 minutes, each starting and ending higher than the one before, the \
       last at a quicker cadence."),
    r(90, "75", steps(&[(4, 50), (3, 58), (3, 64)]), 66,
      &[
          Hold(15 * M, 70),
          Hold(15 * M, 73),
          Spin(15 * M, 75, 80),
          Hold(15 * M, 77),
          Hold(15 * M, 80),
      ],
      "Seventy-five minutes of steady levels from 70 to 80 % of FTP, one of them at a low \
       cadence, for an upper-endurance ride with its hardest riding last."),
    r(120, "100", ramp(10, 45, 64), 66,
      &[
          Hold(20 * M, 68),
          Spin(20 * M, 70, 90),
          Hold(20 * M, 72),
          Spin(20 * M, 74, 90),
          Hold(20 * M, 77),
      ],
      "A hundred minutes in five 20-minute levels that climb to the top of the endurance zone, \
       alternating free and 90 rpm pedalling."),
    r(150, "3 × 40", steps(&[(5, 50), (5, 58)]), 62,
      &[
          Ramp(20 * M, 58, 64),
          Ramp(20 * M, 64, 68),
          Rest(4 * M, 52),
          Ramp(20 * M, 60, 66),
          Ramp(20 * M, 66, 70),
          Rest(4 * M, 52),
          Ramp(20 * M, 62, 68),
          Ramp(20 * M, 68, 72),
      ],
      "Three 40-minute climbs from easy to mid-endurance power with short spins between them, \
       each starting and ending a little higher than the one before."),
    r(150, "130", ramp(10, 45, 64), 68,
      &[
          Hold(25 * M, 68),
          Spin(25 * M, 71, 90),
          Hold(25 * M, 73),
          Spin(25 * M, 76, 90),
          Hold(30 * M, 79),
      ],
      "Over two hours that climb in long levels from 68 to 79 % of FTP, the last half hour the \
       firmest, to rehearse holding power late in a long ride."),
    r(180, "3 × 50", ramp(10, 45, 62), 64,
      &[
          Ramp(50 * M, 61, 66),
          Rest(5 * M, 52),
          Ramp(50 * M, 63, 69),
          Rest(5 * M, 52),
          RampSpin(25 * M, 66, 70, 92),
          Ramp(25 * M, 70, 73),
      ],
      "Three long climbs through the endurance zone, each a little higher than the last and the \
       final one partly at a quicker cadence, for a full three-hour aerobic day."),
]};

/// Endurance KICK: short seated accelerations on a steady base.
#[rustfmt::skip]
const KICK: Family = Family { zone: Category::Endurance, shape: Shape::Kick, rows: &[
    r(60, "6 × 20s", steps(&[(4, 50), (3, 58), (3, 64)]), 62,
      &[Times(6, &[Hold(380, 69), Spin(20, 100, 105)]), Hold(5 * M, 66)],
      "Steady endurance riding broken every 6 minutes 40 by a 20-second seated acceleration to \
       FTP at a high cadence."),
    r(60, "8 × 30s", ramp(8, 45, 62), 62,
      &[Times(8, &[Hold(270, 65), Spin(30, 90, 100)]), Hold(7 * M, 65)],
      "Easy endurance riding with a 30-second lift to 90 % of FTP every 5 minutes, to keep the \
       legs awake without adding much fatigue."),
    r(60, "5 × 30s", spins(10, 45, 65, 3), 65,
      &[Times(5, &[Hold(450, 72), Hold(30, 105)]), Hold(5 * M, 72)],
      "Upper endurance riding with a 30-second seated surge just above FTP every 8 minutes, to \
       rehearse a change of pace on a firm base."),
    r(45, "5 × 30s", steps(&[(3, 50), (3, 60)]), 64,
      &[Times(5, &[Hold(330, 70), Hold(30, 98)]), Hold(4 * M, 68)],
      "Firm endurance riding with a seated 30-second surge close to FTP every 6 minutes, for a \
       short ride with some snap."),
    r(75, "6 × 30s", ramp(10, 45, 64), 64,
      &[Times(6, &[Hold(570, 73), Spin(30, 103, 100)])],
      "Upper endurance riding with a 30-second seated acceleration just above FTP at 100 rpm \
       every 10 minutes, to practise a change of pace on a firm base."),
    r(90, "4 × 20s + 4 × 30s", spins(10, 45, 62, 2), 64,
      &[
          Times(4, &[Hold(580, 70), Spin(20, 99, 105)]),
          Times(4, &[Hold(330, 74), Hold(30, 104)]),
          Hold(5 * M, 68),
      ],
      "Ninety minutes that start with an easy base and a short spin-up every 10 minutes and end \
       on a firmer base with a 30-second surge every 6, so the ride sharpens as it goes."),
    r(120, "5 × 20s + 6 × 30s", ramp(10, 45, 64), 64,
      &[
          Times(5, &[Hold(580, 69), Spin(20, 98, 105)]),
          Times(6, &[Hold(450, 73), Spin(30, 103, 100)]),
          Hold(5 * M, 68),
      ],
      "Two hours with a short spin-up every 10 minutes in the first hour and a 30-second surge \
       just above FTP every 8 in the second, for a long ride that keeps the legs quick."),
    r(120, "6 × 30s + 6 × 40s", steps(&[(4, 50), (3, 58), (3, 64)]), 66,
      &[
          Times(6, &[Hold(450, 73), Hold(30, 103)]),
          Hold(4 * M, 73),
          Times(6, &[Hold(440, 75), Hold(40, 108)]),
          Hold(5 * M, 71),
      ],
      "A firm two-hour endurance ride with surges just above FTP that grow from 30 to 40 seconds \
       after the first hour, to rehearse answering changes of pace when tired."),
    r(150, "6 × 20s + 6 × 30s", spins(10, 45, 64, 2), 64,
      &[
          Times(6, &[Hold(580, 67), Spin(20, 96, 105)]),
          Hold(5 * M, 67),
          Times(6, &[Hold(570, 71), Hold(30, 103)]),
          Hold(9 * M, 67),
      ],
      "Two and a half hours of endurance riding with short spin-ups early and 30-second surges \
       just above FTP late, so the long ride ends with the sharper work."),
    r(180, "6 × 20s + 6 × 30s", ramp(10, 45, 64), 64,
      &[
          Times(6, &[Hold(580, 69), Spin(20, 98, 105)]),
          Hold(10 * M, 69),
          Times(6, &[Hold(570, 73), Spin(30, 103, 100)]),
          Spin(20 * M, 69, 92),
          Hold(15 * M, 71),
      ],
      "Three hours with quick spin-ups in the first hour, 30-second surges just above FTP in the \
       second and a long block at 92 rpm in the third, a varied long ride for event preparation."),
]};

pub const FAMILIES: &[Family] = &[HOLD, WAVE, RISE, KICK];
