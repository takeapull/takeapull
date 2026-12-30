//! Recovery: IDLE, from 30 minutes to an hour.
//!
//! Recovery rides have no level on purpose: how hard they are is not the
//! point. The structure is the length of the easy part in minutes.

use takeapull_core::workout::{Category, Shape};

use super::parts::Part::*;
use super::parts::{Family, M, r, ramp};

/// Recovery IDLE: easy riding below 55 % of FTP.
#[rustfmt::skip]
const IDLE: Family = Family { zone: Category::Recovery, shape: Shape::Idle, rows: &[
    r(30, "20", ramp(5, 40, 50), 50,
      &[Times(4, &[Hold(3 * M, 50), Spin(2 * M, 50, 100)])],
      "Twenty minutes at half of FTP with two minutes of quicker pedalling every five, to loosen \
       the legs after a hard day."),
    r(45, "35", ramp(5, 40, 48), 48,
      &[Hold(35 * M, 48)],
      "Thirty-five minutes just under half of FTP, a quiet ride for the day after a race or a \
       long session."),
    r(60, "50", ramp(5, 40, 52), 52,
      &[Hold(50 * M, 52)],
      "Fifty minutes of easy riding at the top of the recovery zone, an hour on the bike that \
       still counts as rest."),
    r(60, "48", ramp(6, 40, 50), 50,
      &[Times(6, &[Hold(6 * M, 50), Spin(2 * M, 45, 105)])],
      "Forty-eight easy minutes with two minutes of light, fast spinning every eight, to keep the \
       pedal stroke smooth on a rest day."),
]};

pub const FAMILIES: &[Family] = &[IDLE];
