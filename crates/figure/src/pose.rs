//! Riding poses: as loops over a turn of the crank, blended with each other, and as numbers at one moment.

use crate::hands::{Grips, Hands, HandsFile, Hold};
use crate::{Error, Mode, Phase, Sides, Trunk, Wave};
use glam::{DMat3, DVec3};
use serde::Deserialize;
use std::ops::{Index, IndexMut};

/// Turns about the axes of the ride: `roll` + is the right side down, `pitch` + is ahead and down, `yaw` + is the
/// right side ahead. Degrees, or a [`Wave`] of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Angles<T = f64> {
    /// About X, the way ahead.
    pub roll: T,
    /// About Y, to the rider's left.
    pub pitch: T,
    /// About Z, up.
    pub yaw: T,
}

impl Angles {
    /// The turn itself: first roll, then pitch, then yaw.
    pub fn turn(self) -> DMat3 {
        DMat3::from_rotation_z(self.yaw.to_radians())
            * DMat3::from_rotation_y(self.pitch.to_radians())
            * DMat3::from_rotation_x(self.roll.to_radians())
    }
}

impl Angles<Wave> {
    /// The angles at a place of the turn of the crank.
    pub fn at(self, phase: Phase) -> Angles {
        Angles {
            roll: self.roll.at(phase),
            pitch: self.pitch.at(phase),
            yaw: self.yaw.at(phase),
        }
    }
}

/// The numbers of the trunk at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Posture {
    /// Place of the point of the pelvis that rests on the saddle ([`Body::seat`](crate::Body::seat)), mm.
    pub seat: DVec3,
    /// How each bone is turned against the one below, degrees; the pelvis against the ride.
    pub turns: [Angles; Trunk::COUNT],
}

impl Index<Trunk> for Posture {
    type Output = Angles;

    fn index(&self, bone: Trunk) -> &Angles {
        &self.turns[bone as usize]
    }
}

impl IndexMut<Trunk> for Posture {
    fn index_mut(&mut self, bone: Trunk) -> &mut Angles {
        &mut self.turns[bone as usize]
    }
}

/// How far the collar bone is turned: the shoulder goes up and ahead, degrees or a [`Wave`] of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(from = "[T; 2]")]
pub struct Collar<T = f64> {
    /// The shoulder goes up.
    pub up: T,
    /// The shoulder goes ahead.
    pub ahead: T,
}

impl<T> From<[T; 2]> for Collar<T> {
    fn from([up, ahead]: [T; 2]) -> Self {
        Self { up, ahead }
    }
}

/// How far each bone of an arm turns about itself beyond the rule of the solver, degrees or a [`Wave`] of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Twist<T = f64> {
    /// The upper arm.
    #[serde(rename = "UpperArm")]
    pub upper_arm: T,
    /// The forearm.
    #[serde(rename = "Forearm")]
    pub forearm: T,
}

/// A riding pose as a loop: every number is a wave over one turn of the crank, `poses.json`.
///
/// The limbs are not in it as angles. Feet, hands and seat have their places, and the solver finds knees and
/// elbows between them.
#[derive(Clone, Debug)]
pub struct Pose {
    /// Place of the seat ahead, to the left and up, see [`Posture::seat`].
    pub seat: [Wave; 3],
    /// Turns of the trunk, see [`Posture::turns`].
    pub turns: [Angles<Wave>; Trunk::COUNT],
    /// The toe is down by so many degrees. Like all that follows in the phase of its own crank.
    pub foot: Sides<Wave>,
    /// How far the knee points outwards for 1 ahead.
    pub knee: Sides<Wave>,
    /// Direction in which the elbow points: ahead, outwards, up.
    pub elbow: DVec3,
    /// Turn of the collar bones.
    pub collar: Sides<Collar<Wave>>,
    /// The elbow leaves the side that `elbow` names by so many degrees about the line from shoulder to wrist.
    /// None where the pose does not say.
    pub swivel: Option<Sides<Wave>>,
    /// What only an accepted ride has, to come back as it was.
    pub twist: Option<Sides<Twist<Wave>>>,
    /// The bend that an elbow keeps while the trunk moves, degrees. None in an accepted ride.
    pub bend: Option<Sides<Wave>>,
    /// Share of the rule that goes with `bend`. A mix has it, a pose of the data does not, which counts as 1.
    pub give: Option<f64>,
    /// What the hands hold, with shares: one place in a pose of the data, several in a mix.
    pub hands: Vec<(Hold, f64)>,
}

impl Pose {
    /// One pose out of several; the shares add up to 1, and a pose without a share does not count.
    ///
    /// Means are added by their shares and swings as arrows, so that no peak jumps. Hands that hold different
    /// places keep them all, each with its share, and the solver puts the hand between them. As the limbs are
    /// solved after this, every contact stays exact. `bend` is mixed over the poses that have it, and `give`
    /// becomes the sum of their shares. The order of the poses does not matter.
    ///
    /// # Errors
    ///
    /// If no pose has a share.
    pub fn mix(parts: &[(&Self, f64)]) -> Result<Self, Error> {
        let parts = parts.iter().copied().filter(|part| part.1 > 0.0);
        if parts.clone().next().is_none() {
            return Err(Error::new("a mix needs a pose with a share above 0"));
        }
        let mut hands: Vec<(Hold, f64)> = Vec::new();
        for (pose, share) in parts.clone() {
            for (hold, part) in &pose.hands {
                match hands.iter_mut().find(|(known, _)| known == hold) {
                    Some((_, sum)) => *sum += share * part,
                    None => hands.push((hold.clone(), share * part)),
                }
            }
        }
        Ok(Self {
            hands,
            ..Self::without_hands(parts)
        })
    }

    /// The mix without what the hands hold, for hands that are somewhere else. It allocates nothing. Every part has a
    /// share above 0.
    pub(crate) fn without_hands<'a>(parts: impl Iterator<Item = (&'a Self, f64)> + Clone) -> Self {
        let mixed = |wave: &dyn Fn(&Self) -> Wave| -> Wave {
            let parts = parts.clone();
            parts.map(|(pose, share)| wave(pose) * share).sum()
        };
        let none = Sides::default();

        let firm: f64 = parts
            .clone()
            .filter(|(pose, _)| pose.bend.is_some())
            .map(|(pose, share)| share * pose.give.unwrap_or(1.0))
            .sum();
        let bend = |side| {
            let own = |pose: &Self| match pose.bend {
                Some(bend) => bend[side] * (pose.give.unwrap_or(1.0) / firm),
                None => Wave::default(),
            };
            mixed(&own)
        };

        let any = |has: &dyn Fn(&Self) -> bool| parts.clone().any(|(pose, _)| has(pose));
        Self {
            seat: std::array::from_fn(|i| mixed(&|pose| pose.seat[i])),
            turns: std::array::from_fn(|i| Angles {
                roll: mixed(&|pose| pose.turns[i].roll),
                pitch: mixed(&|pose| pose.turns[i].pitch),
                yaw: mixed(&|pose| pose.turns[i].yaw),
            }),
            foot: Sides::from_fn(|side| mixed(&|pose| pose.foot[side])),
            knee: Sides::from_fn(|side| mixed(&|pose| pose.knee[side])),
            elbow: parts
                .clone()
                .map(|(pose, share)| pose.elbow.normalize() * share)
                .sum(),
            collar: Sides::from_fn(|side| Collar {
                up: mixed(&|pose| pose.collar[side].up),
                ahead: mixed(&|pose| pose.collar[side].ahead),
            }),
            swivel: any(&|pose| pose.swivel.is_some())
                .then(|| Sides::from_fn(|side| mixed(&|pose| pose.swivel.unwrap_or(none)[side]))),
            twist: any(&|pose| pose.twist.is_some()).then(|| {
                Sides::from_fn(|side| {
                    let own = |pose: &Self| pose.twist.unwrap_or_default()[side];
                    Twist {
                        upper_arm: mixed(&|pose| own(pose).upper_arm),
                        forearm: mixed(&|pose| own(pose).forearm),
                    }
                })
            }),
            bend: any(&|pose| pose.bend.is_some()).then(|| Sides::from_fn(bend)),
            give: any(&|pose| pose.bend.is_some()).then_some(firm),
            hands: Vec::new(),
        }
    }

    /// The numbers of the trunk at a place of the turn.
    pub fn posture(&self, phase: Phase) -> Posture {
        Posture {
            seat: self.seat.map(|wave| wave.at(phase)).into(),
            turns: self.turns.map(|angles| angles.at(phase)),
        }
    }

    /// The loop at an angle of the crank, radians: 0 is the right pedal ahead, then it goes down.
    pub fn at(&self, crank: f64) -> Moment<'_> {
        let phase = Phase::new(crank);
        let phases = phase.sides();
        Moment {
            crank,
            posture: self.posture(phase),
            foot: Sides::from_fn(|side| self.foot[side].at(phases[side])),
            knee: Sides::from_fn(|side| self.knee[side].at(phases[side])),
            elbow: self.elbow,
            collar: Sides::from_fn(|side| Collar {
                up: self.collar[side].up.at(phases[side]),
                ahead: self.collar[side].ahead.at(phases[side]),
            }),
            swivel: Sides::from_fn(|side| self.swivel.map_or(0.0, |s| s[side].at(phases[side]))),
            twist: self.twist_at(phases),
            firm: self.bend.map(|bend| Firm {
                bend: Sides::from_fn(|side| bend[side].at(phases[side])),
                give: self.give.unwrap_or(1.0),
                holds: Sides::from_fn(|_| 1.0),
                least: None,
            }),
            hands: Hands::Alike(&self.hands),
            stands: None,
            hair: Hair::Turned,
            swell: None,
        }
    }

    pub(crate) fn twist_at(&self, phases: Sides<Phase>) -> Sides<Twist> {
        let twist = self.twist.unwrap_or_default();
        Sides::from_fn(|side| Twist {
            upper_arm: twist[side].upper_arm.at(phases[side]),
            forearm: twist[side].forearm.at(phases[side]),
        })
    }
}

/// A pose at one moment: every number stands still and each side has its own. The solver works from this.
///
/// [`Pose::at`] gives the moment of a loop, [`live::frame`](crate::live::frame) that of a living rider, who has the
/// numbers from `stands` on besides.
#[derive(Clone, Debug)]
pub struct Moment<'a> {
    /// Angle of the crank, radians.
    pub crank: f64,
    /// The numbers of the trunk.
    pub posture: Posture,
    /// The toe is down by so many degrees.
    pub foot: Sides<f64>,
    /// How far the knee points outwards for 1 ahead.
    pub knee: Sides<f64>,
    /// Direction in which the elbow points: ahead, outwards, up.
    pub elbow: DVec3,
    /// Turn of the collar bones.
    pub collar: Sides<Collar>,
    /// The elbow turned about the line from shoulder to wrist, degrees.
    pub swivel: Sides<f64>,
    /// The bones of the arm turned about themselves.
    pub twist: Sides<Twist>,
    /// Arms that hold the bar and keep their bend.
    pub firm: Option<Firm>,
    /// Where the hands are.
    pub hands: Hands<'a>,
    /// Out of the saddle: the leg that is down carries the hips.
    pub stands: Option<Stands>,
    /// What the hair does.
    pub hair: Hair,
    /// Breath: how much ribs and belly have grown.
    pub swell: Option<Swell>,
}

impl Moment<'_> {
    /// Moves the trunk by so many units of a movement, and bends the elbows by what goes with it.
    pub(crate) fn tip(&mut self, mode: &Mode, by: f64) {
        mode.tip(&mut self.posture, by);
        if let Some(firm) = &mut self.firm {
            mode.bend(&mut firm.bend, by);
        }
    }
}

/// Arms that hold the bar and keep their bend while the trunk moves: the shoulder slides on the ribs instead.
#[derive(Clone, Copy, Debug)]
pub struct Firm {
    /// Bend of each elbow, degrees.
    pub bend: Sides<f64>,
    /// Share of the rule, from 0 to 1; more while a rider sits up.
    pub give: f64,
    /// How much of it each arm has, from 0 to 1: a hand on its way from one place to another lets the elbow open and
    /// close.
    pub holds: Sides<f64>,
    /// A live arm opens no further than this; the shoulder takes the rest.
    pub least: Option<Sides<Least>>,
}

/// The least bend of an elbow.
#[derive(Clone, Copy, Debug)]
pub struct Least {
    /// The bend, degrees.
    pub at: f64,
    /// Half the width of a soft start, mm of the reach of the arm.
    pub soft: f64,
}

/// How a rider out of the saddle stands on the leg that is down.
#[derive(Clone, Copy, Debug)]
pub struct Stands {
    /// Share of the rule, from 0 to 1.
    pub share: f64,
    /// Angle of the leg's own crank where it carries most, degrees.
    pub at: f64,
    /// How narrow that part of the turn is.
    pub power: f64,
    /// Place of the seat in the loop at this moment, mm.
    pub seat: DVec3,
    /// Turn of the pelvis in the loop at this moment.
    pub pelvis: Angles,
    /// The toes in the loop at this moment.
    pub foot: Sides<f64>,
    /// The movement that brings the hips up or down under a chest that keeps its place.
    pub mode: Mode,
}

/// What the hair does at one moment. A rider without long hair has the bones too, but nothing hangs on them.
#[derive(Clone, Copy, Debug)]
pub enum Hair {
    /// Its bones turn by the numbers of the pose, as in a loop.
    Turned,
    /// It lies on the back and stays there while the head moves: neck, head and hair as the loop turns them at
    /// this moment, by which the solver knows where it lies.
    Lies([Angles; 6]),
}

/// How much ribs and belly have grown with the breath, as shares ahead, to the side and up.
#[derive(Clone, Copy, Debug)]
pub struct Swell {
    /// `Chest` and `Spine2`.
    pub ribs: DVec3,
    /// `Spine1`.
    pub belly: DVec3,
}

/// What a pose says once for both sides, or for each.
#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum Said<T> {
    Each(Sides<T>),
    Both(T),
}

impl<T: Copy> Said<T> {
    fn sides(self) -> Sides<T> {
        match self {
            Self::Each(sides) => sides,
            Self::Both(one) => Sides {
                right: one,
                left: one,
            },
        }
    }
}

/// A pose as `poses.json` has it.
#[derive(Deserialize)]
pub(crate) struct PoseFile {
    #[serde(rename = "Pelvis")]
    pelvis: PelvisFile,
    #[serde(rename = "Spine1")]
    spine1: Angles<Wave>,
    #[serde(rename = "Spine2")]
    spine2: Angles<Wave>,
    #[serde(rename = "Chest")]
    chest: Angles<Wave>,
    #[serde(rename = "Neck")]
    neck: Angles<Wave>,
    #[serde(rename = "Head")]
    head: Angles<Wave>,
    #[serde(rename = "Hair1")]
    hair1: Angles<Wave>,
    #[serde(rename = "Hair2")]
    hair2: Angles<Wave>,
    #[serde(rename = "Hair3")]
    hair3: Angles<Wave>,
    #[serde(rename = "Hair4")]
    hair4: Angles<Wave>,
    foot: Said<Wave>,
    knee: Said<Wave>,
    elbow: [f64; 3],
    collar: Option<Said<Collar<Wave>>>,
    swivel: Option<Said<Wave>>,
    twist: Option<Said<Twist<Wave>>>,
    bend: Option<Said<Wave>>,
    give: Option<f64>,
    hands: HandsFile,
}

#[derive(Deserialize)]
struct PelvisFile {
    x: Wave,
    y: Wave,
    z: Wave,
    roll: Wave,
    pitch: Wave,
    yaw: Wave,
}

impl PoseFile {
    /// The pose with the grips of its rider.
    pub(crate) fn pose(self, grips: &Grips) -> Result<Pose, Error> {
        let PelvisFile {
            x,
            y,
            z,
            roll,
            pitch,
            yaw,
        } = self.pelvis;
        let pelvis = Angles { roll, pitch, yaw };
        Ok(Pose {
            seat: [x, y, z],
            turns: [
                pelvis,
                self.spine1,
                self.spine2,
                self.chest,
                self.neck,
                self.head,
                self.hair1,
                self.hair2,
                self.hair3,
                self.hair4,
            ],
            foot: self.foot.sides(),
            knee: self.knee.sides(),
            elbow: self.elbow.into(),
            collar: self.collar.map(Said::sides).unwrap_or_default(),
            swivel: self.swivel.map(Said::sides),
            twist: self.twist.map(Said::sides),
            bend: self.bend.map(Said::sides),
            give: self.give,
            hands: self.hands.holds(grips)?,
        })
    }
}
