//! The bones of the rig, the two sides of a rider and the moves of all bones.

use glam::{DAffine3, DVec3};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::fmt;
use std::ops::{Index, IndexMut};
use std::str::FromStr;

/// A side of the rider, as the rider has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The right side; its pedal is ahead where the angle of the crank is 0.
    Right,
    /// The left side, half a turn of the crank away.
    Left,
}

impl Side {
    /// Right, then left.
    pub const BOTH: [Self; 2] = [Self::Right, Self::Left];

    /// Sign of Y on this side: Y points to the rider's left.
    pub const fn sign(self) -> f64 {
        match self {
            Self::Right => -1.0,
            Self::Left => 1.0,
        }
    }

    /// A direction told as ahead, outwards and up, in the axes of the ride.
    pub fn outwards(self, v: DVec3) -> DVec3 {
        DVec3::new(v.x, self.sign() * v.y, v.z)
    }

    /// Angle of this side's own crank, radians, where the right one is at `crank`.
    pub fn own_crank(self, crank: f64) -> f64 {
        match self {
            Self::Right => crank,
            Self::Left => crank + PI,
        }
    }

    const fn letter(self) -> char {
        match self {
            Self::Right => 'R',
            Self::Left => 'L',
        }
    }
}

/// One of a thing for each side; `{"R": ..., "L": ...}` in the data files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Sides<T> {
    /// That of the right side.
    #[serde(rename = "R")]
    pub right: T,
    /// That of the left side.
    #[serde(rename = "L")]
    pub left: T,
}

impl<T> Sides<T> {
    /// Makes the thing of each side, the right one first.
    pub fn from_fn(mut make: impl FnMut(Side) -> T) -> Self {
        Self {
            right: make(Side::Right),
            left: make(Side::Left),
        }
    }
}

impl<T> Index<Side> for Sides<T> {
    type Output = T;

    fn index(&self, side: Side) -> &T {
        match side {
            Side::Right => &self.right,
            Side::Left => &self.left,
        }
    }
}

impl<T> IndexMut<Side> for Sides<T> {
    fn index_mut(&mut self, side: Side) -> &mut T {
        match side {
            Side::Right => &mut self.right,
            Side::Left => &mut self.left,
        }
    }
}

/// An enum of bones whose names are those of the data files and of the rig.
macro_rules! bones {
    ($(#[$doc:meta])* $group:ident { $($bone:ident),* $(,)? }) => {
        $(#[$doc])*
        #[allow(missing_docs)] // the names say it
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $group { $($bone),* }

        impl $group {
            /// How many there are.
            pub const COUNT: usize = Self::ALL.len();

            /// All of them, in the order in which the solver makes them.
            pub const ALL: &[Self] = &[$(Self::$bone),*];

            /// The name in the data files and in the rig.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$bone => stringify!($bone)),*
                }
            }
        }
    };
}

bones! {
    /// The bones that a pose turns one by one, from the saddle up. Each carries the ones after it.
    Trunk { Pelvis, Spine1, Spine2, Chest, Neck, Head, Hair1, Hair2, Hair3, Hair4 }
}

bones! {
    /// The bones that each side has: leg, arm, and the helper bones that follow from them.
    ///
    /// The numbers of the helpers of the shoulder are percent of the new swing of the arm, see
    /// [`solver`](crate::solver).
    Limb {
        Thigh, Shin, Foot, Toe, Pedal,
        KneeTop, KneeCap, KneeSide, KneeBack, Hip, Groin,
        Hand, Clavicle, UpperArm, Forearm,
        Thumb1, Thumb2, Thumb3, Index1, Index2, Index3, Middle1, Middle2, Middle3,
        Ring1, Ring2, Ring3, Pinky1, Pinky2, Pinky3,
        Arm0, BladeLow0, Arm25, Blade25, ArmLow25, BladeLow25, Arm50, Blade50, ArmLow50, BladeLow50,
        Arm75, Blade75, ArmLow75, BladeLow75, Swell, Arm100, Blade100, ArmLow100,
        Roll1, Roll2,
        Tip, Tendon, Crook1, Crook2, Stay,
    }
}

impl Limb {
    /// The bone of that side.
    pub const fn on(self, side: Side) -> Bone {
        Bone::Limb(self, side)
    }
}

/// The three bones of each finger, from the hand out: thumb, index, middle, ring and little finger.
pub const FINGERS: [[Limb; 3]; 5] = [
    [Limb::Thumb1, Limb::Thumb2, Limb::Thumb3],
    [Limb::Index1, Limb::Index2, Limb::Index3],
    [Limb::Middle1, Limb::Middle2, Limb::Middle3],
    [Limb::Ring1, Limb::Ring2, Limb::Ring3],
    [Limb::Pinky1, Limb::Pinky2, Limb::Pinky3],
];

/// A bone of the rig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bone {
    /// Pelvis, spine, neck, head or hair.
    Trunk(Trunk),
    /// The cloth below the collar: the chest with a share of what the neck turns.
    Nod,
    /// The part of the end of the hair that lies on the chest. Only a rider with long hair has it.
    Tail1,
    /// The part of the end of the hair that lies on the back below it.
    Tail2,
    /// A bone of one side.
    Limb(Limb, Side),
}

impl From<Trunk> for Bone {
    fn from(bone: Trunk) -> Self {
        Self::Trunk(bone)
    }
}

impl Bone {
    /// How many there are.
    pub const COUNT: usize = Trunk::COUNT + 3 + 2 * Limb::COUNT;

    /// All bones in the order in which the solver makes them: the trunk, then legs, knees, arms and shoulders,
    /// each of both sides, then collar and hair.
    pub fn all() -> impl Iterator<Item = Self> {
        let groups = [0..5, 5..11, 11..30, 30..Limb::COUNT];
        let limbs = groups.into_iter().flat_map(|group| {
            Side::BOTH.into_iter().flat_map(move |side| {
                Limb::ALL[group.clone()]
                    .iter()
                    .map(move |limb| limb.on(side))
            })
        });
        let trunk = Trunk::ALL.iter().map(|&bone| bone.into());
        trunk
            .chain(limbs)
            .chain([Self::Nod, Self::Tail1, Self::Tail2])
    }

    const fn index(self) -> usize {
        match self {
            Self::Trunk(bone) => bone as usize,
            Self::Nod => Trunk::COUNT,
            Self::Tail1 => Trunk::COUNT + 1,
            Self::Tail2 => Trunk::COUNT + 2,
            Self::Limb(limb, Side::Right) => Trunk::COUNT + 3 + limb as usize,
            Self::Limb(limb, Side::Left) => Trunk::COUNT + 3 + Limb::COUNT + limb as usize,
        }
    }
}

impl fmt::Display for Bone {
    /// The name as in the rig, `Chest` or `Thigh.R`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Trunk(bone) => f.write_str(bone.name()),
            Self::Nod => f.write_str("Nod"),
            Self::Tail1 => f.write_str("Tail1"),
            Self::Tail2 => f.write_str("Tail2"),
            Self::Limb(limb, side) => write!(f, "{}.{}", limb.name(), side.letter()),
        }
    }
}

impl FromStr for Bone {
    type Err = crate::Error;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::all()
            .find(|bone| bone.to_string() == name)
            .ok_or_else(|| crate::Error::new(format!("no bone has the name {name:?}")))
    }
}

/// The move of every bone: it takes a point of the rest pose to its place in the ride.
///
/// The skin is the weighted sum of the moves of a few bones, as in glTF. With the breath the moves of ribs and
/// belly hold a stretch, so a move is not always a turn and a place alone.
#[derive(Clone, Debug)]
pub struct Moves([DAffine3; Bone::COUNT]);

impl Moves {
    /// Every bone where it is at rest.
    pub const REST: Self = Self([DAffine3::IDENTITY; Bone::COUNT]);
}

impl<B: Into<Bone>> Index<B> for Moves {
    type Output = DAffine3;

    fn index(&self, bone: B) -> &DAffine3 {
        &self.0[bone.into().index()]
    }
}

impl<B: Into<Bone>> IndexMut<B> for Moves {
    fn index_mut(&mut self, bone: B) -> &mut DAffine3 {
        &mut self.0[bone.into().index()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bone_has_a_place_and_a_name_of_its_own() {
        let mut places: Vec<_> = Bone::all().map(Bone::index).collect();
        assert_eq!(places.len(), Bone::COUNT);
        places.sort_unstable();
        assert!(places.iter().enumerate().all(|(i, &place)| i == place));
        for bone in Bone::all() {
            assert_eq!(bone.to_string().parse::<Bone>().unwrap(), bone);
        }
        assert_eq!(Limb::ArmLow25.on(Side::Left).to_string(), "ArmLow25.L");
        assert!("Tail3".parse::<Bone>().is_err());
    }
}
