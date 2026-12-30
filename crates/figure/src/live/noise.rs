//! All randomness of the living rider: one function of whole numbers, and a smooth curve through what it gives.
//!
//! There is no white noise in the model and no plain sine, and nothing is kept: the same seed gives the same rider on
//! every machine, and any moment of a ride can be made without the ones before it.

use crate::Side;

/// A rider is a seed: the same number gives the same motion, another number another rider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed(pub u32);

impl Seed {
    /// A number from -1 to 1 for a whole `i`, which may be below 0: a hash in 32 bits.
    pub fn rand(self, channel: u32, i: i64) -> f64 {
        let mut h =
            self.0 ^ channel.wrapping_mul(0x9E37_79B1) ^ (i as u32).wrapping_mul(0x85EB_CA77);
        h ^= h >> 16;
        h = h.wrapping_mul(0x7FEB_352D);
        h ^= h >> 15;
        h = h.wrapping_mul(0x846C_A68B);
        h ^= h >> 16;
        f64::from(h) / 2_147_483_648.0 - 1.0
    }

    /// A smooth random curve over `x` with mean 0 and spread 1, never beyond 2.5: a cubic B-spline through the numbers
    /// of [`rand`](Self::rand) at whole `x`. Its first and second change are continuous.
    pub fn noise(self, channel: u32, x: f64) -> f64 {
        let i = x.floor();
        let u = x - i;
        let weights = [
            (1.0 - u).powi(3),
            3.0 * u.powi(3) - 6.0 * u * u + 4.0,
            -3.0 * u.powi(3) + 3.0 * u * u + 3.0 * u + 1.0,
            u.powi(3),
        ];
        let first = i as i64 - 1;
        let through = (first..)
            .zip(weights)
            .map(|(i, w)| self.rand(channel, i) * w);
        2.5016 * through.sum::<f64>() / 6.0
    }

    /// A number from 0 to 1 for a part of a slot of a channel.
    pub(crate) fn chance(self, channel: Channel, slot: i64, part: u32) -> f64 {
        (self.rand(channel.part(part), slot) + 1.0) / 2.0
    }
}

/// What has randomness of its own. Each has sixteen numbers for its parts, by its place in this list: the order is
/// part of the motion, and a new name goes to the end.
#[allow(dead_code)] // some keep a place for what is to come
#[derive(Clone, Copy, Debug)]
pub(crate) enum Channel {
    PelvisRoll,
    PelvisPitch,
    PelvisYaw,
    PelvisSide,
    ChestRoll,
    ChestYaw,
    Lean,
    HeadPitch,
    HeadYaw,
    HeadSide,
    HeadUp,
    /// The change of size and timing that all signals have in common.
    Shared,
    /// What a rider has for the whole ride: its parts are the channels of what has it.
    Style,
    Breath,
    Look,
    Shoulders,
    Elbow,
    Seat,
    Cadence,
    FootRight,
    FootLeft,
    KneeRight,
    KneeLeft,
    BendRight,
    BendLeft,
    SwivelRight,
    SwivelLeft,
    FingersRight,
    FingersLeft,
    SitUp,
    /// How a rider changes from pose to pose. All that chance gives a change hangs on the number, so it stays when the
    /// list above changes.
    Change = 32,
}

impl Channel {
    pub const fn part(self, part: u32) -> u32 {
        16 * (self as u32 + 1) + part
    }

    pub const fn foot(side: Side) -> Self {
        match side {
            Side::Right => Self::FootRight,
            Side::Left => Self::FootLeft,
        }
    }

    pub const fn knee(side: Side) -> Self {
        match side {
            Side::Right => Self::KneeRight,
            Side::Left => Self::KneeLeft,
        }
    }

    pub const fn bend(side: Side) -> Self {
        match side {
            Side::Right => Self::BendRight,
            Side::Left => Self::BendLeft,
        }
    }

    pub const fn swivel(side: Side) -> Self {
        match side {
            Side::Right => Self::SwivelRight,
            Side::Left => Self::SwivelLeft,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_one_that_the_numbers_were_fitted_with() {
        // fixed: another generator would give every rider another life
        for (seed, channel, i, hash) in [
            (1905, 16, 0, 752_515_891_u32),
            (1877, 519, -3, 3_841_291_205),
            (u32::MAX, 208, 123_456_789_012, 1_418_593_162),
            (0, 0, 0, 0),
        ] {
            let number = f64::from(hash) / 2_147_483_648.0 - 1.0;
            assert_eq!(Seed(seed).rand(channel, i), number);
        }
    }

    #[test]
    fn the_curve_has_no_step_and_no_corner() {
        // through numbers from -1 to 1 a cubic B-spline rises by 4/3 at most and bends by 4 at most for 1 of x
        const EACH: f64 = 0.01;
        let height = |i: i32| Seed(7).noise(3, f64::from(i) * EACH);
        let curve: Vec<f64> = (-4000..4000).map(height).collect();
        assert!(curve.iter().all(|v| v.abs() <= 2.5016));
        let rises: Vec<f64> = curve.windows(2).map(|v| v[1] - v[0]).collect();
        assert!(rises.iter().all(|v| v.abs() <= 2.5016 * EACH * 4.0 / 3.0));
        let bends = rises.windows(2).map(|v| v[1] - v[0]);
        assert!(
            bends
                .into_iter()
                .all(|v| v.abs() <= 2.5016 * EACH * EACH * 4.0 + 1e-12)
        );
    }

    #[test]
    fn channels_are_where_the_reference_has_them() {
        assert_eq!(Channel::PelvisRoll.part(0), 16);
        assert_eq!(Channel::Shared.part(1), 193);
        assert_eq!(Channel::Change.part(0), 528);
    }
}
