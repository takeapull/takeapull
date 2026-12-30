//! Drive-side chain in glTF coordinates (+X forward, +Y up, +Z outboard).
use anyhow::{Result, ensure};
use glam::{Mat4, Vec3};

const LINKS: usize = 112;
const TEETH: f32 = 54.0;

pub struct Chain {
    links: Vec<Link>,
}

struct Link {
    slot: usize,
    pin: Vec3,
    to_local: Mat4,
}

// Unit X joins the two pin centres. Only this axis scales, to account for the
// slightly shorter chord on the small pulleys. Plate width and depth stay fixed.
fn frame(a: Vec3, b: Vec3) -> Mat4 {
    let edge = b - a;
    let normal = Vec3::Z.cross(edge).normalize();
    Mat4::from_cols(
        edge.extend(0.),
        normal.extend(0.),
        Vec3::Z.extend(0.),
        a.extend(1.),
    )
}

impl Chain {
    /// The slot and the place of every pin, in the order in which the chain runs, from Link000 on.
    pub fn new(pins: Vec<(usize, Vec3)>) -> Result<Self> {
        ensure!(pins.len() == LINKS, "expected {LINKS} chain pins");
        let mut links = Vec::with_capacity(LINKS);
        for (i, &(slot, pin)) in pins.iter().enumerate() {
            let next = pins[(i + 1) % LINKS].1;
            ensure!(
                slot != 0 && !pins[..i].iter().any(|&(s, _)| s == slot),
                "invalid palette slot for link {i}"
            );
            ensure!(
                (0.012..0.013).contains(&pin.distance(next)) && (pin.z - pins[0].1.z).abs() < 1e-5,
                "invalid chain pitch or chainline at link {i}"
            );
            links.push(Link {
                slot,
                pin,
                to_local: frame(pin, next).inverse(),
            });
        }
        Ok(Self { links })
    }

    /// Periodic Catmull-Rom interpolation keeps pin velocity continuous even
    /// on the tight reverse bend around the guide pulley.
    fn sample(&self, i: usize, t: f32) -> Vec3 {
        let p = |j: usize| self.links[j % LINKS].pin;
        let (a, b, c, d) = (p(i + LINKS - 1), p(i), p(i + 1), p(i + 2));
        let m = (c - a) * 0.5;
        let n = (d - b) * 0.5;
        let edge = c - b;
        b + t * (m + t * (3. * edge - 2. * m - n + t * (m + n - 2. * edge)))
    }

    pub fn slots(&self) -> impl Iterator<Item = usize> {
        self.links.iter().map(|link| link.slot)
    }

    pub fn pose(&self, turns: f32, palette: &mut [Mat4]) {
        // The 54-tooth ring advances an even number of alternating plates,
        // so the visible chain repeats after exactly one crank revolution.
        let phase = turns.rem_euclid(1.) * TEETH;
        let offset = phase as usize;
        let t = phase.fract();
        let mut a = self.sample(offset, t);
        for (i, link) in self.links.iter().enumerate() {
            let b = self.sample(offset + i + 1, t);
            palette[link.slot] = frame(a, b) * link.to_local;
            a = b;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring() -> Vec<(usize, Vec3)> {
        let step = std::f32::consts::TAU / LINKS as f32;
        let radius = 0.0127 / (2. * (step * 0.5).sin());
        (0..LINKS)
            .map(|i| {
                let (s, c) = (step * i as f32).sin_cos();
                (i + 1, Vec3::new(s * radius, c * radius, 0.0465))
            })
            .collect()
    }

    #[test]
    fn loop_keeps_plates_connected_and_preserves_parity() {
        let pins = ring();
        let chain = Chain::new(pins.clone()).unwrap();
        let mut palette = [Mat4::ZERO; LINKS + 1];
        for (turns, advance) in [
            (0., Some(0)),
            (0.123, None),
            (0.5, Some(27)),
            (1. - f32::EPSILON, Some(54)),
            (1., Some(0)),
        ] {
            chain.pose(turns, &mut palette);
            assert_eq!(palette[0], Mat4::ZERO);
            for (i, &(slot, a)) in pins.iter().enumerate() {
                let (next, b) = pins[(i + 1) % LINKS];
                let end = palette[slot].transform_point3(b);
                assert!(end.distance(palette[next].transform_point3(b)) < 1e-6);
                if let Some(advance) = advance {
                    let actual = palette[slot].transform_point3(a);
                    assert!(actual.distance(pins[(i + advance) % LINKS].1) < 1e-6);
                }
            }
        }
    }

    #[test]
    fn rejects_a_collapsed_segment() {
        let mut pins = ring();
        pins[0].1 = pins[1].1;
        assert!(Chain::new(pins).is_err());
    }
}
