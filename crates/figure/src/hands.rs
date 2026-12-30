//! What the hands hold: places on the bar, or nothing while a hand is on its way.

use crate::body::{metres, quaternion};
use crate::{Error, FINGERS, Side, Sides};
use glam::{DQuat, DVec3};
use serde::Deserialize;
use std::collections::HashMap;

/// What both hands hold, and how. The hands stand still in the ride.
#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    /// Name of the grip in `grips.json`.
    pub grip: String,
    /// Wrist and fingers of each hand.
    pub hands: Sides<Grip>,
}

impl Hold {
    /// The place on the bar; None if the grip belongs to none, as that of a hand in the air.
    pub fn place(&self) -> Option<Place> {
        let known = |place: &Place| place.name() == self.grip;
        Place::ALL.into_iter().find(known)
    }
}

/// The grip of one hand, in the space of the ride.
#[derive(Clone, Debug, PartialEq)]
pub struct Grip {
    /// Place of the wrist, metres.
    pub wrist: DVec3,
    /// Turn of the hand.
    pub turn: DQuat,
    /// How the fingers are bent.
    pub fingers: Fingers,
}

/// The turns of the fingers of a hand: each bone against the one before, as in [`FINGERS`].
pub type Fingers = [[DQuat; 3]; 5];

/// A place on the bar that hands hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)] // the names say it
pub enum Place {
    Hoods,
    Drops,
    /// The bend of the drops, further up and ahead than [`Drops`](Self::Drops).
    Hooks,
    Aero,
    Tops,
}

impl Place {
    /// How many there are.
    pub const COUNT: usize = 5;
    /// All of them, in the order of [`Skins::laid`].
    pub const ALL: [Self; Self::COUNT] = [
        Self::Hoods,
        Self::Drops,
        Self::Hooks,
        Self::Aero,
        Self::Tops,
    ];

    /// The name of the grip in `grips.json`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hoods => "hoods",
            Self::Drops => "drops",
            Self::Hooks => "hooks",
            Self::Aero => "aero",
            Self::Tops => "tops",
        }
    }
}

/// The shape of the skin of a hand, as shares that add up to 1. It was laid once on every place of the bar, and it has
/// one shape more, with the hand open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Skins {
    /// The shape laid on each place, in the order of [`Place::ALL`].
    pub laid: [f64; Place::COUNT],
    /// The shape of the open hand.
    pub open: f64,
}

/// One hand at one moment, on the bar or on its way.
#[derive(Clone, Copy, Debug)]
pub struct Hand {
    /// Place of the wrist in the space of the ride, metres.
    pub wrist: DVec3,
    /// Turn of the hand.
    pub turn: DQuat,
    /// How the fingers are bent.
    pub fingers: Fingers,
    /// The shape of its skin.
    pub skins: Skins,
}

/// Where the hands are at one moment.
#[derive(Clone, Copy, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "a box would have to be allocated for every frame"
)]
pub enum Hands<'a> {
    /// At what the pose holds, both alike: one place, or between several by their shares in a mix.
    Alike(&'a [(Hold, f64)]),
    /// Each on its own.
    Each(Sides<Hand>),
}

impl Hands<'_> {
    /// Share of the skin that was laid on the hoods. It has the roll of the hand against the forearm in it already, and
    /// that of every other place has none: the forearm turns under the skin accordingly.
    pub(crate) fn on_hoods(&self, side: Side) -> f64 {
        match self {
            Self::Alike(holds) => holds
                .iter()
                .filter(|(hold, _)| hold.place() == Some(Place::Hoods))
                .map(|(_, share)| share)
                .sum(),
            Self::Each(hands) => hands[side].skins.laid[Place::Hoods as usize],
        }
    }
}

/// The grips of a rider by name, `grips.json`.
pub(crate) type Grips = HashMap<String, Sides<GripFile>>;

/// A hand in the air, which holds nothing, has fingers and no place.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct GripFile {
    wrist: Option<[f64; 3]>,
    turn: Option<[f64; 4]>,
    fingers: HashMap<String, [f64; 4]>,
}

impl GripFile {
    pub(crate) fn fingers(&self) -> Result<Fingers, Error> {
        let mut fingers = [[DQuat::IDENTITY; 3]; 5];
        for (turn, bone) in fingers
            .as_flattened_mut()
            .iter_mut()
            .zip(FINGERS.as_flattened())
        {
            let name = bone.name();
            let wxyz = self.fingers.get(name);
            *turn = quaternion(*wxyz.ok_or_else(|| Error::new(format!("a grip has no {name}")))?);
        }
        Ok(fingers)
    }

    fn grip(&self) -> Result<Grip, Error> {
        let (Some(wrist), Some(turn)) = (self.wrist, self.turn) else {
            let needs = "a grip that a pose holds needs `wrist` and `turn`";
            return Err(Error::new(needs));
        };
        Ok(Grip {
            wrist: metres(wrist),
            turn: quaternion(turn),
            fingers: self.fingers()?,
        })
    }
}

/// The grips of the hands in a pose: one in a pose of the data, several with shares after a mix.
#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum HandsFile {
    One(String),
    Several(Vec<(String, f64)>),
}

impl HandsFile {
    /// The holds with their shares, by the grips of the rider.
    pub(crate) fn holds(self, grips: &Grips) -> Result<Vec<(Hold, f64)>, Error> {
        let holds = match self {
            Self::One(grip) => vec![(grip, 1.0)],
            Self::Several(holds) => holds,
        };
        if holds.is_empty() {
            return Err(Error::new("the hands hold nothing"));
        }
        let holds = holds
            .into_iter()
            .map(|(grip, share)| Ok((hold(grip, grips)?, share)));
        holds.collect()
    }
}

/// The grip of this name, as a rider holds it.
fn hold(grip: String, grips: &Grips) -> Result<Hold, Error> {
    let file = grips.get(&grip);
    let file = file.ok_or_else(|| Error::new(format!("no grip has the name {grip:?}")))?;
    let hands = Sides {
        right: file.right.grip()?,
        left: file.left.grip()?,
    };
    Ok(Hold { grip, hands })
}
