//! Movements of the trunk that change one thing and leave the rest alone.

use crate::{Error, Posture, Side, Sides, Trunk};
use serde::Deserialize;
use std::collections::BTreeMap;

/// A movement of the trunk: by how much every number of a pose changes for one unit of something, degrees and
/// millimetres.
///
/// The modes of the data were found on the figure itself, as the smallest movement that changes one signal by one and
/// leaves alone what a rider keeps still meanwhile.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(try_from = "BTreeMap<String, BTreeMap<String, f64>>")]
pub struct Mode {
    /// What one unit adds to each number; 0 for what stays as it is.
    trunk: Posture,
    /// Bend of the elbows, where the movement bends them.
    pub bend: Option<Sides<f64>>,
}

/// The number that the data files call by the name of a bone and an axis.
fn number<'a>(posture: &'a mut Posture, bone: &str, axis: &str) -> Option<&'a mut f64> {
    let bone = *Trunk::ALL.iter().find(|known| known.name() == bone)?;
    let turned = &mut posture.turns[bone as usize];
    match axis {
        "roll" => Some(&mut turned.roll),
        "pitch" => Some(&mut turned.pitch),
        "yaw" => Some(&mut turned.yaw),
        "x" if bone == Trunk::Pelvis => Some(&mut posture.seat.x),
        "y" if bone == Trunk::Pelvis => Some(&mut posture.seat.y),
        "z" if bone == Trunk::Pelvis => Some(&mut posture.seat.z),
        _ => None,
    }
}

impl TryFrom<BTreeMap<String, BTreeMap<String, f64>>> for Mode {
    type Error = Error;

    fn try_from(mut bones: BTreeMap<String, BTreeMap<String, f64>>) -> Result<Self, Error> {
        let bend = bones
            .remove("arm")
            .filter(|arm| !arm.is_empty())
            .map(|arm| {
                let of = |name| arm.get(name).copied().unwrap_or(0.0);
                Sides {
                    right: of("bend R"),
                    left: of("bend L"),
                }
            });
        let mut trunk = Posture::default();
        for (bone, axes) in &bones {
            for (axis, &share) in axes {
                let unknown = || Error::new(format!("a mode cannot move {axis:?} of {bone:?}"));
                *number(&mut trunk, bone, axis).ok_or_else(unknown)? = share;
            }
        }
        Ok(Self { trunk, bend })
    }
}

impl Mode {
    /// Moves the trunk by so many units of this movement.
    pub fn tip(&self, posture: &mut Posture, by: f64) {
        posture.seat += self.trunk.seat * by;
        for (turned, share) in posture.turns.iter_mut().zip(&self.trunk.turns) {
            turned.roll += share.roll * by;
            turned.pitch += share.pitch * by;
            turned.yaw += share.yaw * by;
        }
    }

    /// Bends the elbows by what goes with so many units of this movement.
    pub fn bend(&self, elbows: &mut Sides<f64>, by: f64) {
        if let Some(share) = self.bend {
            for side in Side::BOTH {
                elbows[side] += share[side] * by;
            }
        }
    }

    /// How far a unit of this movement brings the hips up, mm.
    pub fn up(&self) -> f64 {
        self.trunk.seat.z
    }

    /// The movement for a mix of poses. It moves whatever one of them moves, and a pose that keeps that still has a
    /// part in it with nothing: so the order of the poses does not matter.
    pub(crate) fn mix<'a>(parts: impl Iterator<Item = (&'a Self, f64)>) -> Self {
        let mut mixed = Self::default();
        for (mode, share) in parts {
            mode.tip(&mut mixed.trunk, share);
            if mode.bend.is_some() {
                mode.bend(mixed.bend.get_or_insert_default(), share);
            }
        }
        mixed
    }
}
