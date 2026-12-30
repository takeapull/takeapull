//! The ways of a hand from place to place on the bar, found for each rider: round tape, hood and
//! lever with the whole skin of the hand.
//!
//! A way says how far the hand is off the straight line between its two grips, so it begins and ends in them whatever
//! they are. It is told for a right hand; the left one has it as in a mirror.

use crate::body::metres;
use crate::geometry::ease;
use crate::hands::Place;
use crate::{Error, Side};
use glam::{DQuat, DVec3};
use serde::Deserialize;
use std::collections::HashMap;

/// Places along a way at which the hand is held off the straight line.
const KNOTS: usize = 7;

/// The ways of one rider, `paths.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "HashMap<String, PathFile>")]
pub struct Paths([[Option<Path>; Place::COUNT]; Place::COUNT]);

impl Paths {
    /// Those of one rider out of the text of `paths.json`, which holds all riders by name.
    ///
    /// # Errors
    ///
    /// If the text is not what the file should be, or the rider is not in it.
    pub fn from_json(who: &str, text: &str) -> Result<Self, Error> {
        let riders: Result<HashMap<String, Self>, _> = serde_json::from_str(text);
        let mut riders = riders.map_err(|e| Error::new(format!("paths.json: {e}")))?;
        let missing = || Error::new(format!("paths.json has no rider {who:?}"));
        riders.remove(who).ok_or_else(missing)
    }

    /// The way between two places.
    pub(super) fn between(&self, from: Place, to: Place) -> Option<&Path> {
        self.0[from as usize][to as usize].as_ref()
    }
}

impl TryFrom<HashMap<String, PathFile>> for Paths {
    type Error = Error;

    fn try_from(file: HashMap<String, PathFile>) -> Result<Self, Error> {
        let mut paths = Self(Default::default());
        for (name, path) in file {
            let wrong = |what: &str| Error::new(format!("way {name:?}: {what}"));
            let place = |name: &str| Place::ALL.into_iter().find(|place| place.name() == name);
            let ends = name.split_once('-');
            let ends = ends.and_then(|(from, to)| Some((place(from)?, place(to)?)));
            let (from, to) = ends.ok_or_else(|| wrong("no two places on the bar"))?;
            paths.0[from as usize][to as usize] = Some(path.path().map_err(wrong)?);
        }
        Ok(paths)
    }
}

/// One way. Times are parts of its time, from 0 to 1.
#[derive(Clone, Debug)]
pub(super) struct Path {
    /// From when to when the wrist travels. The fingers begin before that and end after it.
    pub goes: [f64; 2],
    /// Millimetres from a grip between which the skin laid on the bar gets the shape of the open hand.
    fades: [f64; 2],
    /// How far the wrist is off the straight line, metres, at places evenly spaced along the way.
    wrist: [DVec3; KNOTS],
    /// How far the hand is turned there from the straight turn, axis times radians.
    turn: [DVec3; KNOTS],
    /// How far the middle of the way may be moved, metres, so that no two changes are alike.
    aside: DVec3,
    /// When each finger opens, from the thumb to the little finger.
    lets_go: [Finger; 5],
    /// When it closes.
    takes_hold: [Finger; 5],
}

/// How a finger opens or closes.
#[derive(Clone, Copy, Debug)]
struct Finger {
    /// When the knuckle begins.
    knuckle: f64,
    /// When the two hinges begin.
    hinges: f64,
    /// How long each takes.
    takes: f64,
    /// How far the finger is stretched, from 0, the relaxed hand of the air, to 1, flat.
    flat: f64,
}

impl Finger {
    /// How far each of the three bones is.
    fn done(&self, passed: f64) -> [f64; 3] {
        let done = |start| ease((passed - start) / self.takes);
        let hinges = done(self.hinges);
        [done(self.knuckle), hinges, hinges]
    }
}

/// How much a bone of a finger has of the grip that it leaves, of the one that it comes to, of the relaxed hand and of a
/// flat one. They add up to 1.
pub(super) type Bends = [f64; 4];

impl Path {
    /// How far wrist and turn are off the straight way when the wrist has gone so much of it. `aside`: how much of the
    /// room for variety this change takes.
    pub(super) fn off(&self, side: Side, along: f64, aside: f64) -> (DVec3, DQuat) {
        let bump = (4.0 * along * (1.0 - along)).powi(2);
        let wrist = curve(&self.wrist, along) + self.aside * aside * bump;
        let turn = curve(&self.turn, along);
        let (wrist, turn) = match side {
            Side::Right => (wrist, turn),
            Side::Left => (
                DVec3::new(wrist.x, -wrist.y, wrist.z),
                DVec3::new(-turn.x, turn.y, -turn.z),
            ),
        };
        (wrist, DQuat::from_scaled_axis(turn))
    }

    /// How much of the skin laid on each end the hand still has or has already, `far` millimetres from them.
    pub(super) fn laid(&self, along: f64, far: [f64; 2]) -> [f64; 2] {
        let [begins, ends] = self.fades;
        let [from, to] = far.map(|far| 1.0 - ease((far - begins) / (ends - begins)));
        // two places near each other share the skin by how far the hand is
        let (from_, to_) = ((1.0 - along) * from, along * to);
        let share = to_ / (from_ + to_).max(1e-12);
        let laid = from + to - from * to;
        [laid * (1.0 - share), laid * share]
    }

    /// How the bones of each finger are bent when so much of the time has passed.
    pub(super) fn fingers(&self, passed: f64, along: f64) -> [[Bends; 3]; 5] {
        std::array::from_fn(|i| {
            let (go, hold) = (&self.lets_go[i], &self.takes_hold[i]);
            let flat = go.flat + along * (hold.flat - go.flat);
            let (gone, holds) = (go.done(passed), hold.done(passed));
            std::array::from_fn(|bone| {
                let (gone, holds) = (gone[bone], holds[bone]);
                let free = gone * (1.0 - holds);
                [
                    (1.0 - gone) * (1.0 - holds),
                    holds,
                    free * (1.0 - flat),
                    free * flat,
                ]
            })
        })
    }
}

/// A cubic B-spline that is 0 at both ends and has no bend there and no corner anywhere.
fn curve(knots: &[DVec3; KNOTS], along: f64) -> DVec3 {
    let x = along.clamp(0.0, 1.0) * (KNOTS + 1) as f64;
    let before = (x as usize).min(KNOTS);
    let u = x - before as f64;
    let weights = [
        (1.0 - u).powi(3),
        3.0 * u.powi(3) - 6.0 * u * u + 4.0,
        -3.0 * u.powi(3) + 3.0 * u * u + 3.0 * u + 1.0,
        u.powi(3),
    ];
    // the knots are the places 1 to KNOTS; at 0 and KNOTS + 1 the hand has its grip, and beyond them it is as in a mirror
    let place = |i: usize| match i.checked_sub(1) {
        None => -knots[0],
        Some(place) if place == 0 || place == KNOTS + 1 => DVec3::ZERO,
        Some(place) if place == KNOTS + 2 => -knots[KNOTS - 1],
        Some(place) => knots[place - 1],
    };
    let parts = weights.iter().enumerate();
    parts
        .map(|(i, weight)| place(before + i) * *weight)
        .sum::<DVec3>()
        / 6.0
}

/// A way as the file has it: millimetres, degrees, and for each finger when knuckle and hinges begin, how long they take
/// and how flat it is.
#[derive(Clone, Debug, Deserialize)]
struct PathFile {
    goes: [f64; 2],
    fades: [f64; 2],
    wrist: [[f64; 3]; KNOTS],
    turn: [[f64; 3]; KNOTS],
    aside: [f64; 3],
    #[serde(rename = "lets go")]
    lets_go: DigitsFile,
    #[serde(rename = "takes hold")]
    takes_hold: DigitsFile,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DigitsFile {
    thumb: [f64; 4],
    index: [f64; 4],
    middle: [f64; 4],
    ring: [f64; 4],
    pinky: [f64; 4],
}

impl DigitsFile {
    fn fingers(&self) -> [Finger; 5] {
        let all = [self.thumb, self.index, self.middle, self.ring, self.pinky];
        all.map(|[knuckle, hinges, takes, flat]| Finger {
            knuckle,
            hinges,
            takes,
            flat,
        })
    }
}

impl PathFile {
    fn path(self) -> Result<Path, &'static str> {
        let path = Path {
            goes: self.goes,
            fades: self.fades,
            wrist: self.wrist.map(metres),
            turn: self
                .turn
                .map(|turn| DVec3::from(turn) * 1.0_f64.to_radians()),
            aside: metres(self.aside),
            lets_go: self.lets_go.fingers(),
            takes_hold: self.takes_hold.fingers(),
        };
        let within = |start: f64, end: f64| 0.0 <= start && start < end && end <= 1.0 + 1e-9;
        if !within(path.goes[0], path.goes[1]) || path.fades[0] >= path.fades[1] {
            return Err("a time or a distance ends before it begins");
        }
        let fingers = path.lets_go.iter().chain(&path.takes_hold);
        let mut starts = fingers.flat_map(|f| [(f.knuckle, f.takes), (f.hinges, f.takes)]);
        if !starts.all(|(start, takes)| within(start, start + takes)) {
            return Err("a finger moves while its hand holds the bar");
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_begins_and_ends_in_the_grips_and_has_no_corner() {
        let knots: [DVec3; KNOTS] =
            std::array::from_fn(|i| DVec3::new(i as f64, 3.0 - i as f64, (i * i) as f64));
        assert!(curve(&knots, 0.0).length() < 1e-12);
        assert!(curve(&knots, 1.0).length() < 1e-12);
        let step = 1e-5;
        let slope = |v: f64| (curve(&knots, v + step) - curve(&knots, v - step)) / (2.0 * step);
        for i in 0..=KNOTS {
            let v = (i as f64 / (KNOTS + 1) as f64).max(2.0 * step);
            assert!(slope(v - step).abs_diff_eq(slope(v + step), 0.2), "at {v}");
        }
    }

    #[test]
    fn a_way_has_to_fit_the_hand() {
        let digits = r#"{"Thumb": [0, 0, 0.2, 0], "Index": [0, 0, 0.2, 0], "Middle": [0, 0, 0.2, 0], "Ring": [0, 0, 0.2, 0], "Pinky": [0, 0, 0.2, 0]}"#;
        let zero = "[[0,0,0],[0,0,0],[0,0,0],[0,0,0],[0,0,0],[0,0,0],[0,0,0]]";
        let text = |name: &str, goes: &str, digits: &str| {
            format!(
                r#"{{"her": {{"{name}": {{"goes": {goes}, "fades": [3, 28], "wrist": {zero}, "turn": {zero}, "aside": [0, 0, 0], "lets go": {digits}, "takes hold": {digits}}}}}}}"#
            )
        };
        let good = Paths::from_json("her", &text("hoods-aero", "[0.1, 0.8]", digits)).unwrap();
        assert!(good.between(Place::Hoods, Place::Aero).is_some());
        assert!(good.between(Place::Aero, Place::Hoods).is_none());
        assert!(Paths::from_json("him", &text("hoods-aero", "[0.1, 0.8]", digits)).is_err());
        assert!(Paths::from_json("her", &text("hoods-stem", "[0.1, 0.8]", digits)).is_err());
        assert!(Paths::from_json("her", &text("hoods-aero", "[0.8, 0.1]", digits)).is_err());
        let late = digits.replace("[0, 0, 0.2, 0]}", "[0.9, 0.9, 0.2, 0]}");
        assert!(Paths::from_json("her", &text("hoods-aero", "[0.1, 0.8]", &late)).is_err());
    }
}
