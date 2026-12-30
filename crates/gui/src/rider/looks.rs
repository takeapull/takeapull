//! How a rider looks beyond where the bones are: the skin of the hands, the normals at the elbows and the contact shade.
//!
//! All three differ from pose to pose. The ride of a rider has a table with each of them for every pose, and for a hand
//! in the air; `assets/scene/README.md` describes it. [`Shares`] says how much of each look a moment has: the trunk by
//! how far it is on its way, and each hand by where it is itself. The vertex shader mixes the table by them, so a frame
//! needs nothing but its shares, and in a pose it has exactly the look of that pose.
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use gltf::mesh::Reader;
use takeapull_figure::{
    Bone, FINGERS, Limb, Side,
    change::{Position, State},
    hands::{Hands, Place, Skins},
};

/// How many looks there are: one for each [`Position`], in that order, and [`OPEN`].
const LOOKS: usize = Position::COUNT + 1;
/// The look of a hand in the air, and of a bar that nobody holds.
const OPEN: usize = Position::COUNT;

/// Morph targets with places and normals: which look each of them is. The hoods are the mesh itself, and a rider who
/// stands holds them with the same skin.
const TARGETS: [usize; 5] = [
    Position::Drops as usize,
    Position::Aero as usize,
    Position::Climb as usize,
    Position::Recovery as usize,
    OPEN,
];

/// Metres to each side of the middle of the bar over which its shade goes from the one hand to the other.
const MIDDLE: f32 = 0.03;

/// Shares of the looks, which add up to 1: of the trunk and all that goes with it, and of the two hands, each with its
/// half of the bar. Four numbers a row, as the shader has them.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Shares([[f32; 8]; 3]);

impl Default for Shares {
    /// The first look alone. A ride without a table has no other.
    fn default() -> Self {
        let mut first = [0.; 8];
        first[0] = 1.;
        Self([first; 3])
    }
}

impl Shares {
    /// What a moment of a change has.
    pub fn new(state: &State, hands: &Hands<'_>) -> Self {
        let trunk = std::array::from_fn(|i| state.trunk.get(i).map_or(0., |&share| share as f32));
        let up = state.trunk[Position::Standing as usize] + state.trunk[Position::Climb as usize];
        let hand = |side| match hands {
            Hands::Each(hands) => hand(&hands[side].skins, up),
            Hands::Alike(_) => trunk,
        };
        Self([trunk, hand(Side::Right), hand(Side::Left)])
    }

    /// The sum of the shares, for the worst of trunk and hands.
    #[cfg(test)]
    pub fn whole(&self) -> f32 {
        let sums = self.0.map(|shares| shares.iter().sum::<f32>());
        sums.into_iter().fold(1., |a, b| {
            if (a - 1_f32).abs() > (b - 1.).abs() {
                a
            } else {
                b
            }
        })
    }

    /// The largest difference of a share.
    #[cfg(test)]
    pub fn farthest(&self, other: &Self) -> f32 {
        let both = self.0.as_flattened().iter().zip(other.0.as_flattened());
        both.map(|(a, b)| (a - b).abs()).fold(0., f32::max)
    }
}

/// The looks of a hand by the shapes of its skin. `up`: how far the rider is out of the saddle, from 0 to 1.
fn hand(skins: &Skins, up: f64) -> [f32; 8] {
    let mut looks = [0.; 8];
    for (place, share) in Place::ALL.into_iter().zip(skins.laid) {
        let look = match place {
            // one skin, but another shade when the arm comes down on it from above
            Place::Hoods => {
                looks[Position::Standing as usize] = (share * up) as f32;
                looks[Position::Hoods as usize] = (share * (1. - up)) as f32;
                continue;
            }
            Place::Drops => Position::Drops,
            Place::Hooks => Position::Climb,
            Place::Aero => Position::Aero,
            Place::Tops => Position::Recovery,
        };
        looks[look as usize] = share as f32;
    }
    looks[OPEN] = skins.open as f32;
    looks
}

/// What a vertex takes from the looks.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Look {
    /// The shade of each look; the last byte is not used.
    shade: [u8; 8],
    /// With what the shade goes, trunk, right hand and left hand, 255 in all.
    with: [u8; 4],
    /// The row of the table that has its place and its normal, or 0 where the bones alone are right, and with which of
    /// the three that goes.
    row: [u16; 2],
}

/// Place and normal for each look.
type Row = [[[f32; 4]; 2]; LOOKS];

/// The places and normals of all vertices that differ from look to look.
pub struct Table {
    rows: Vec<Row>,
}

impl Table {
    /// Rows beside each other in the texture. A device with the limits of WebGL 2 has textures of 2048 at most.
    const BESIDE: usize = 2048 / (2 * LOOKS);

    pub fn new() -> Self {
        // the row that stands for none
        Self {
            rows: vec![[[[0.; 4]; 2]; LOOKS]],
        }
    }

    /// The table as a texture of four numbers a point: its width, its height and its points.
    pub fn texture(&self) -> ([u32; 2], Vec<[f32; 4]>) {
        let (width, height) = (
            2 * LOOKS * Self::BESIDE,
            self.rows.len().div_ceil(Self::BESIDE),
        );
        let mut points = self.rows.as_flattened().as_flattened().to_vec();
        points.resize(width * height, [0.; 4]);
        ([width as u32, height as u32], points)
    }
}

/// What the bones of a skin mean to the looks, by the numbers in JOINTS_0.
pub struct Skeleton(Vec<Option<(Side, bool)>>);

impl Skeleton {
    pub fn new<'a>(names: impl Iterator<Item = &'a str>) -> Self {
        let known = |name: &str| match name.strip_prefix("Man.")?.parse() {
            Ok(Bone::Limb(limb, side)) => {
                let hand = limb == Limb::Hand || FINGERS.as_flattened().contains(&limb);
                Some((side, hand))
            }
            _ => None,
        };
        Self(names.map(known).collect())
    }

    /// Whether it is that of a rider and not a chain.
    pub fn is_a_rider(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    /// The share of each hand in a vertex.
    fn hands(&self, joints: [u8; 4], weights: [f32; 4]) -> [f32; 2] {
        let mut hands = [0.; 2];
        for (joint, weight) in joints.into_iter().zip(weights) {
            if let Some((side, true)) = self.0[usize::from(joint)] {
                hands[side as usize] += weight;
            }
        }
        hands
    }

    /// The side of the heaviest bone.
    fn side(&self, joints: [u8; 4], weights: [f32; 4]) -> Option<Side> {
        let most = (0..4).max_by(|&a, &b| weights[a].total_cmp(&weights[b]))?;
        Some(self.0[usize::from(joints[most])]?.0)
    }
}

/// The looks of a primitive without a skin. `places`: of its vertices in the ride, or None where nobody holds it.
pub fn of_a_thing<'a, 's, F>(
    reader: &Reader<'a, 's, F>,
    count: usize,
    places: Option<&[Vec3]>,
) -> Result<Vec<Look>>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    let shades = shades(reader, count)?;
    let looks = shades.into_iter().enumerate().map(|(i, shade)| {
        let with = places.map_or([255, 0, 0], |places| {
            let right = ((places[i].z / MIDDLE).clamp(-1., 1.) + 1.) / 2.;
            let right = byte(right * right * (3. - 2. * right));
            [0, right, 255 - right]
        });
        Look {
            shade,
            with: [with[0], with[1], with[2], 0],
            row: [0; 2],
        }
    });
    Ok(looks.collect())
}

/// The looks of a primitive of the rider; its rows go into the table.
pub fn of_a_rider<'a, 's, F>(
    reader: &Reader<'a, 's, F>,
    skeleton: &Skeleton,
    table: &mut Table,
) -> Result<Vec<Look>>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    let places: Vec<_> = reader
        .read_positions()
        .context("missing POSITION")?
        .collect();
    let normals: Vec<_> = reader.read_normals().context("missing NORMAL")?.collect();
    let joints = match reader.read_joints(0).context("missing JOINTS_0")? {
        gltf::mesh::util::ReadJoints::U8(joints) => joints.collect::<Vec<_>>(),
        gltf::mesh::util::ReadJoints::U16(_) => anyhow::bail!("more than 256 joints in a skin"),
    };
    let weights: Vec<_> = reader
        .read_weights(0)
        .context("missing WEIGHTS_0")?
        .into_f32()
        .collect();
    let count = places.len();
    ensure!(
        normals.len() == count && joints.len() == count && weights.len() == count,
        "vertex attributes of different length"
    );
    let mut looks: Vec<_> = shades(reader, count)?
        .into_iter()
        .zip(joints.iter().zip(&weights))
        .map(|(shade, (&joints, &weights))| {
            let [right, left] = skeleton.hands(joints, weights).map(byte);
            Look {
                shade,
                with: [255 - right - left, right, left, 0],
                row: [0; 2],
            }
        })
        .collect();

    let targets: Vec<_> = reader
        .read_morph_targets()
        .map(|(places, normals, _)| Target {
            places: places.map_or(Vec::new(), Iterator::collect),
            normals: normals.map_or(Vec::new(), Iterator::collect),
        })
        .collect();
    let (elbows, skins) = match &targets[..] {
        [] => return Ok(looks),
        [skins @ .., elbows] if skins.len() == TARGETS.len() => (elbows, skins),
        _ => anyhow::bail!("not the table of poses that assets/scene has"),
    };
    for (i, look) in looks.iter_mut().enumerate() {
        let held = skins.iter().any(|skin| skin.changes(i));
        if !held && !elbows.changes(i) {
            continue;
        }
        ensure!(!held || !elbows.changes(i), "a hand is no elbow");
        let rest = [places[i], normals[i]].map(Vec3::from);
        let mut row = [padded(rest); LOOKS];
        let goes_with = if held {
            for (&look, skin) in TARGETS.iter().zip(skins) {
                row[look] = padded(skin.added(i, rest));
            }
            let side = skeleton.side(joints[i], weights[i]);
            1 + side.context("a hand of no side")? as u16
        } else {
            row[Position::Aero as usize] = padded(elbows.added(i, rest));
            0
        };
        look.row = [u16::try_from(table.rows.len())?, goes_with];
        table.rows.push(row);
    }
    Ok(looks)
}

/// A morph target: how far every place and every normal is from the mesh. That of the elbows has no places.
struct Target {
    places: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

impl Target {
    fn far(&self, vertex: usize) -> [Vec3; 2] {
        let of = |all: &[[f32; 3]]| all.get(vertex).copied().unwrap_or_default().into();
        [of(&self.places), of(&self.normals)]
    }

    fn changes(&self, vertex: usize) -> bool {
        self.far(vertex) != [Vec3::ZERO; 2]
    }

    fn added(&self, vertex: usize, [place, normal]: [Vec3; 2]) -> [Vec3; 2] {
        let far = self.far(vertex);
        [place + far[0], normal + far[1]]
    }
}

fn padded(place_and_normal: [Vec3; 2]) -> [[f32; 4]; 2] {
    place_and_normal.map(|v| v.extend(0.).to_array())
}

/// The shade of every look for each vertex. Where a ride has one only, all are the same.
fn shades<'a, 's, F>(reader: &Reader<'a, 's, F>, count: usize) -> Result<Vec<[u8; 8]>>
where
    F: Clone + Fn(gltf::Buffer<'a>) -> Option<&'s [u8]>,
{
    let read =
        |set| -> Option<Vec<[u8; 4]>> { Some(reader.read_colors(set)?.into_rgba_u8().collect()) };
    let Some(first) = read(0) else {
        return Ok(vec![[255; 8]; count]);
    };
    ensure!(first.len() == count, "color count mismatch");
    let (Some(second), Some(third)) = (read(1), read(2)) else {
        return Ok(first.into_iter().map(|[shade, ..]| [shade; 8]).collect());
    };
    ensure!(
        second.len() == count && third.len() == count,
        "color count mismatch"
    );
    let rows = first.into_iter().zip(second).zip(third);
    Ok(rows
        .map(|(([hoods, ..], [b, c, d, e]), [f, g, ..])| [hoods, b, c, d, e, f, g, 0])
        .collect())
}

fn byte(share: f32) -> u8 {
    (255. * share.clamp(0., 1.)).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skins(place: Place, share: f64) -> Skins {
        let mut skins = Skins::default();
        skins.laid[place as usize] = share;
        skins.open = 1. - share;
        skins
    }

    #[test]
    fn a_hand_that_holds_has_the_look_of_the_pose_alone() {
        for (place, up, look) in [
            (Place::Hoods, 0., Position::Hoods),
            (Place::Hoods, 1., Position::Standing),
            (Place::Drops, 0., Position::Drops),
            (Place::Hooks, 1., Position::Climb),
            (Place::Aero, 0., Position::Aero),
            (Place::Tops, 0., Position::Recovery),
        ] {
            let mut alone = [0.; 8];
            alone[look as usize] = 1.;
            assert_eq!(hand(&skins(place, 1.), up), alone);
        }
    }

    #[test]
    fn a_hand_on_its_way_has_the_look_of_the_open_hand_too() {
        let looks = hand(&skins(Place::Hoods, 0.25), 0.5);
        assert_eq!(looks, [0.125, 0., 0., 0.125, 0., 0., 0.75, 0.]);
    }

    #[test]
    fn the_shade_of_the_wrist_goes_with_hand_and_arm() {
        let names = ["Man.Forearm.L", "Man.Hand.L", "Man.Index2.R", "Man.Chest"];
        let skeleton = Skeleton::new(names.into_iter());
        assert!(skeleton.is_a_rider());
        assert!(!Skeleton::new(["Link0"].into_iter()).is_a_rider());
        assert_eq!(skeleton.hands([0, 1, 3, 3], [0.7, 0.3, 0., 0.]), [0., 0.3]);
        assert_eq!(skeleton.hands([2, 0, 0, 0], [1., 0., 0., 0.]), [1., 0.]);
        assert_eq!(
            skeleton.side([0, 1, 0, 0], [0.4, 0.6, 0., 0.]),
            Some(Side::Left)
        );
        assert_eq!(skeleton.side([3, 0, 0, 0], [1., 0., 0., 0.]), None);
    }

    #[test]
    fn a_table_fits_the_smallest_textures() {
        let mut table = Table::new();
        table.rows.resize(20_000, [[[1.; 4]; 2]; LOOKS]);
        let ([width, height], points) = table.texture();
        assert!(width <= 2048 && height <= 2048);
        assert_eq!(points.len(), (width * height) as usize);
        assert_eq!(
            width as usize / (2 * LOOKS),
            Table::BESIDE,
            "as the shader counts"
        );
    }
}
