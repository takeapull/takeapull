//! The numbers of a rider's body.

use crate::geometry::{matrix, turn_and_place};
use crate::{Error, FINGERS, Limb, Moves, Side, Sides, Trunk};
use glam::{DAffine3, DMat3, DQuat, DVec3};
use serde::Deserialize;
use std::collections::HashMap;

/// A rider: where the joints are at rest, and what the accepted ride says about the body.
///
/// `body.json`, in metres. The accepted ride is the one the rider was modelled in; every rule of the solver is
/// made so that this ride comes back unchanged.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "File")]
pub struct Body {
    /// The joint about which each bone of the trunk turns.
    pub trunk: [DVec3; Trunk::COUNT],
    /// Both legs.
    pub legs: Sides<Leg>,
    /// Both arms.
    pub arms: Sides<Arm>,
    /// The point of the pelvis that a pose puts in its place.
    pub seat: DVec3,
    /// The ankle over the middle of the pedal, in the space of the pedal.
    pub ankle: DVec3,
    /// Least bend that a knee keeps, degrees.
    pub stretch: f64,
    /// The axes of the chest: columns ahead, left and up.
    pub chest: DMat3,
    /// How much of the turn of an arm bone about itself is let pass before the bone follows the plane of the arm,
    /// degrees. 0 folds the elbow about its [`hinge`](Arm::hinge) exactly.
    pub hinge_easy: f64,
    /// Neck against chest in the accepted ride.
    pub neck: DMat3,
    /// The end of the hair on the back, for a rider with long hair.
    pub tail: Option<Tail>,
}

/// A leg at rest.
#[derive(Clone, Debug)]
pub struct Leg {
    /// Joint of the hip.
    pub hip: DVec3,
    /// Joint of the knee.
    pub knee: DVec3,
    /// Joint of the ankle.
    pub ankle: DVec3,
    /// Turn of the foot against the pedal.
    pub sole: DMat3,
}

impl Leg {
    /// Length of the thigh.
    pub fn thigh(&self) -> f64 {
        self.hip.distance(self.knee)
    }

    /// Length of the shin.
    pub fn shin(&self) -> f64 {
        self.knee.distance(self.ankle)
    }
}

/// An arm at rest, and what it does in the accepted ride.
#[derive(Clone, Debug)]
pub struct Arm {
    /// Inner end of the collar bone, about which it turns.
    pub collar: DVec3,
    /// Joint of the shoulder.
    pub shoulder: DVec3,
    /// Joint of the elbow.
    pub elbow: DVec3,
    /// Joint of the wrist.
    pub wrist: DVec3,
    /// The three joints of each finger, as in [`FINGERS`].
    pub fingers: [[DVec3; 3]; 5],
    /// The axis about which the elbow bends, in the upper arm.
    pub hinge: DVec3,
    /// The same axis in the forearm.
    pub hinge_low: DVec3,
    /// Direction of the upper arm in the accepted ride, seen from the chest.
    pub way: DVec3,
    /// Turn of the upper arm in the accepted ride, seen from the chest.
    pub turn: DMat3,
    /// Hand against forearm in the accepted ride.
    pub roll: DMat3,
    /// The skin round the elbow.
    pub bend: Bend,
}

/// Sizes of the skin round an elbow at rest, and how it folds beyond the accepted ride.
#[derive(Clone, Debug)]
pub struct Bend {
    /// Bend of the elbow up to which the skin stays as it is, degrees.
    pub free: f64,
    /// How softly the fold begins beyond that, degrees.
    pub soft: f64,
    /// So much further the skin is two shells, degrees.
    pub full: f64,
    /// How far the point goes up the forearm, for each radian of the fold.
    pub rise: f64,
    /// The hinge of the two shells, under the skin at the point of the elbow.
    pub pivot: DVec3,
    /// From the joint to the crease in front.
    pub crease: DVec3,
    /// How open the crook stays: 1 has the skin slide along the bones, 0 keeps its distance from the joint.
    pub open: f64,
    /// How far the forearm gives way in front, against the upper arm.
    pub far: f64,
    /// Most that the skin in front may slide up the upper arm.
    pub room: f64,
    /// Most that it may slide down the forearm.
    pub reach: f64,
}

/// The end of the hair, which lies on the back in the accepted ride: the parts of the back as the last bone of
/// the hair sees them, and the plane in which it lies.
#[derive(Clone, Debug)]
pub struct Tail {
    /// The chest.
    pub chest: DAffine3,
    /// The spine below it.
    pub spine2: DAffine3,
    /// Normal of the plane at rest, away from the back.
    pub flat: DVec3,
}

/// `body.json` as it is written: millimetres, turns as quaternions w, x, y, z.
#[derive(Deserialize)]
struct File {
    joint: HashMap<String, [f64; 3]>,
    seat: [f64; 3],
    ankle: [f64; 3],
    stretch: f64,
    #[serde(rename = "chest axes")]
    chest_axes: [[f64; 3]; 3],
    sole: Sides<[[f64; 3]; 3]>,
    hinge: Sides<Hinge>,
    #[serde(rename = "hinge easy")]
    hinge_easy: f64,
    #[serde(rename = "neck turn")]
    neck_turn: [f64; 4],
    arm: Sides<[f64; 3]>,
    #[serde(rename = "arm turn")]
    arm_turn: Sides<[f64; 4]>,
    roll: Sides<[f64; 4]>,
    elbow: BendFile,
    tail: Option<TailFile>,
    #[serde(rename = "tail flat")]
    tail_flat: Option<[f64; 3]>,
}

#[derive(Deserialize)]
struct Hinge {
    #[serde(rename = "UpperArm")]
    upper_arm: [f64; 3],
    #[serde(rename = "Forearm")]
    forearm: [f64; 3],
}

#[derive(Deserialize)]
struct BendFile {
    free: f64,
    soft: f64,
    full: f64,
    rise: f64,
    pivot: Sides<[f64; 3]>,
    crease: Sides<[f64; 3]>,
    open: f64,
    far: f64,
    room: Sides<f64>,
    reach: f64,
}

impl BendFile {
    fn on(&self, side: Side) -> Bend {
        Bend {
            free: self.free,
            soft: self.soft,
            full: self.full,
            rise: self.rise / 1000.0,
            pivot: metres(self.pivot[side]),
            crease: metres(self.crease[side]),
            open: self.open,
            far: self.far,
            room: self.room[side] / 1000.0,
            reach: self.reach / 1000.0,
        }
    }
}

#[derive(Deserialize)]
struct TailFile {
    #[serde(rename = "Chest")]
    chest: Place,
    #[serde(rename = "Spine2")]
    spine2: Place,
}

#[derive(Deserialize)]
struct Place {
    turn: [f64; 4],
    at: [f64; 3],
}

impl TryFrom<File> for Body {
    type Error = Error;

    fn try_from(file: File) -> Result<Self, Error> {
        let joint = |name: String| match file.joint.get(&name) {
            Some(&at) => Ok(metres(at)),
            None => Err(Error::new(format!("the body has no joint {name}"))),
        };
        let mut trunk = [DVec3::ZERO; Trunk::COUNT];
        for (at, bone) in trunk.iter_mut().zip(Trunk::ALL) {
            *at = joint(bone.name().to_owned())?;
        }
        let leg = |side: Side| {
            Ok(Leg {
                hip: joint(Limb::Thigh.on(side).to_string())?,
                knee: joint(Limb::Shin.on(side).to_string())?,
                ankle: joint(Limb::Foot.on(side).to_string())?,
                sole: rows(file.sole[side]),
            })
        };
        let arm = |side: Side| {
            let mut fingers = [[DVec3::ZERO; 3]; 5];
            for (at, bone) in fingers
                .as_flattened_mut()
                .iter_mut()
                .zip(FINGERS.as_flattened())
            {
                *at = joint(bone.on(side).to_string())?;
            }
            Ok(Arm {
                collar: joint(Limb::Clavicle.on(side).to_string())?,
                shoulder: joint(Limb::UpperArm.on(side).to_string())?,
                elbow: joint(Limb::Forearm.on(side).to_string())?,
                wrist: joint(Limb::Hand.on(side).to_string())?,
                fingers,
                hinge: file.hinge[side].upper_arm.into(),
                hinge_low: file.hinge[side].forearm.into(),
                way: file.arm[side].into(),
                turn: turned(file.arm_turn[side]),
                roll: turned(file.roll[side]),
                bend: file.elbow.on(side),
            })
        };
        let hair = trunk[Trunk::Hair4 as usize];
        let lies = |place: &Place| turn_and_place(turned(place.turn), hair, metres(place.at));
        let tail = match (&file.tail, file.tail_flat) {
            (Some(tail), Some(flat)) => Some(Tail {
                chest: lies(&tail.chest),
                spine2: lies(&tail.spine2),
                flat: flat.into(),
            }),
            (None, None) => None,
            _ => return Err(Error::new("`tail` and `tail flat` go together")),
        };
        Ok(Self {
            trunk,
            legs: Sides {
                right: leg(Side::Right)?,
                left: leg(Side::Left)?,
            },
            arms: Sides {
                right: arm(Side::Right)?,
                left: arm(Side::Left)?,
            },
            seat: metres(file.seat),
            ankle: metres(file.ankle),
            stretch: file.stretch,
            chest: rows(file.chest_axes).transpose(),
            hinge_easy: file.hinge_easy,
            neck: turned(file.neck_turn),
            tail,
        })
    }
}

impl Body {
    /// How far an elbow is bent when the bones are moved like this, degrees. 0 is a straight arm.
    pub fn elbow_bend(&self, moves: &Moves, side: Side) -> f64 {
        let arm = &self.arms[side];
        let [shoulder, elbow, wrist] = [
            (Limb::UpperArm, arm.shoulder),
            (Limb::Forearm, arm.elbow),
            (Limb::Hand, arm.wrist),
        ]
        .map(|(bone, joint)| moves[bone.on(side)].transform_point3(joint));
        (elbow - shoulder).angle_between(wrist - elbow).to_degrees()
    }
}

/// Millimetres of a data file in metres.
pub(crate) fn metres(mm: [f64; 3]) -> DVec3 {
    DVec3::from(mm) / 1000.0
}

/// A quaternion of a data file, as it is written there.
pub(crate) fn quaternion([w, x, y, z]: [f64; 4]) -> DQuat {
    DQuat::from_xyzw(x, y, z, w)
}

fn turned(wxyz: [f64; 4]) -> DMat3 {
    matrix(quaternion(wxyz))
}

fn rows(rows: [[f64; 3]; 3]) -> DMat3 {
    DMat3::from_cols_array_2d(&rows).transpose()
}
