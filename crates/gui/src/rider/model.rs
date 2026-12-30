//! A rider with bike and trainer: the skeleton of the scene, and where each of its parts is at a moment.
//!
//! The mesh is skinned on the graphics card by a palette of matrices, one for each slot. Slot 0 stands still. The bones
//! of the rider come from `takeapull-figure`; wheels, cranks and pulleys follow the only clip of the file, which is one
//! turn of the cranks; the links of the chain go round by themselves.
use super::{
    chain::Chain,
    looks::{Look, Shares, Table},
};
use anyhow::{Context, Result, bail, ensure};
use glam::{DAffine3, DMat3, DMat4, DQuat, DVec3, Mat4, Quat, Vec3};
use gltf::{
    Gltf,
    animation::{Interpolation, util::ReadOutputs},
};
use std::ops::Range;
use takeapull_figure::{Bone, Limb, Moves, Side};

/// As many as fit, with the camera, into the 16 kB of uniforms that a window grants (`scene.rs`).
pub const MAX_SLOTS: usize = 240;

/// The matrices of all slots.
pub type Palette = [Mat4; MAX_SLOTS];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Roughness and metal of the material, then gloss and radius: `Paint` in `style.rs`.
    pub surface: [f32; 4],
    /// Colour and number of the part, from there too.
    pub paint: [u8; 4],
    pub joints: [u16; 4],
    pub weights: [f32; 4],
    pub look: Look,
}

/// What only the graphics card needs.
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// The skin and the shade of the rider in every pose.
    pub table: Table,
}

/// A node with everything that hangs on it: their places in the order of the tree.
pub struct Below {
    pub node: usize,
    pub order: Range<usize>,
}

/// The skeleton and where it is.
pub struct Rig {
    pub(super) chain: Chain,
    pub(super) tree: Tree,
    /// The clip of the bike, one turn of the cranks.
    pub(super) tracks: Vec<Track>,
    pub(super) duration: f32,
    /// The node of every slot, from slot 1 on, and its inverse bind matrix.
    pub(super) joints: Vec<(usize, Mat4)>,
    /// Those of them that are where the clip has them.
    pub(super) clipped: Vec<usize>,
    /// The names of the first of these slots, those of the skins.
    pub(super) names: Vec<String>,
    /// Every slot that is a bone of the rider.
    pub(super) bones: Vec<(usize, Bone)>,
    /// The nodes that turn a pedal with its foot, right and left.
    pub(super) spindles: [Below; 2],
    pub(super) now: Box<Palette>,
    pub(super) looks: Shares,
}

impl Rig {
    /// Puts the rider where the solver has every bone and the cranks at `turns`.
    pub fn place(&mut self, turns: f64, moves: &Moves, looks: Shares) {
        self.looks = looks;
        // whole turns change nothing, and without them the angle is as exact after hours as in the first second
        let turn = turns.rem_euclid(1.) as f32;
        for track in &self.tracks {
            track.apply(turn * self.duration, &mut self.tree.local[track.node]);
        }
        self.tree.update();
        for (side, spindle) in Side::BOTH.into_iter().zip(&self.spindles) {
            let node = spindle.node;
            let pedal = upright(moves[Limb::Pedal.on(side)]).matrix3;
            let above = self.tree.above(node).to_scale_rotation_translation().1;
            self.tree.local[node].rotation =
                above.inverse() * DQuat::from_mat3(&pedal).as_quat().normalize();
            self.tree.update_part(spindle.order.clone());
        }
        for &i in &self.clipped {
            let (node, inverse_bind) = self.joints[i];
            self.now[i + 1] = self.tree.world[node] * inverse_bind;
        }
        self.chain.pose(turn, &mut self.now[..]);
        for &(slot, bone) in &self.bones {
            self.now[slot] = DMat4::from(upright(moves[bone])).as_mat4();
        }
    }

    /// Where all slots are.
    pub fn palette(&self) -> &Palette {
        &self.now
    }

    pub fn looks(&self) -> Shares {
        self.looks
    }

    /// The slot of a joint of the rider, by its name without the `Man.` before it.
    pub fn slot(&self, name: &str) -> Result<usize> {
        let own = |joint: &String| joint.strip_prefix("Man.") == Some(name);
        let joint = self.names.iter().position(own);
        Ok(1 + joint.with_context(|| format!("no joint {name}"))?)
    }

    /// Where a joint of the rider is while the model is at rest.
    pub fn at_rest(&self, slot: usize) -> Vec3 {
        self.joints[slot - 1].1.inverse().w_axis.truncate()
    }
}

/// A move of the solver, with Z up and Y to the rider's left, in the axes of a GLB: Y up and Z to the right.
fn upright(m: DAffine3) -> DAffine3 {
    let up = DMat3::from_cols(DVec3::X, -DVec3::Z, DVec3::Y);
    DAffine3 {
        matrix3: up * m.matrix3 * up.transpose(),
        translation: up * m.translation,
    }
}

pub struct Transform {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

/// The nodes of the scene.
pub struct Tree {
    local: Vec<Transform>,
    pub world: Vec<Mat4>,
    /// Nodes with their parents, which come first.
    pub order: Vec<(usize, Option<usize>)>,
}

impl Tree {
    pub fn new(g: &Gltf) -> Result<Self> {
        let local = g.nodes().map(|n| {
            let (t, r, s) = n.transform().decomposed();
            Transform {
                translation: t.into(),
                rotation: Quat::from_array(r).normalize(),
                scale: s.into(),
            }
        });
        let local: Vec<_> = local.collect();
        let mut order = Vec::with_capacity(local.len());
        let mut seen = vec![false; local.len()];
        let scene = g.default_scene().or_else(|| g.scenes().next());
        let scene = scene.context("GLB has no scene")?;
        let mut stack: Vec<_> = scene.nodes().map(|node| (node, None)).collect();
        while let Some((node, parent)) = stack.pop() {
            let i = node.index();
            ensure!(!seen[i], "repeated scene node {i}");
            seen[i] = true;
            order.push((i, parent));
            stack.extend(node.children().map(|child| (child, Some(i))));
        }
        let mut tree = Self {
            world: vec![Mat4::IDENTITY; local.len()],
            local,
            order,
        };
        tree.update();
        Ok(tree)
    }

    fn update(&mut self) {
        self.update_part(0..self.order.len());
    }

    /// Whether a node is one of these, or above one.
    pub(super) fn above_all(&self, nodes: impl Iterator<Item = usize>) -> Vec<bool> {
        let mut own = vec![false; self.local.len()];
        nodes.for_each(|node| own[node] = true);
        // children come after their parents
        for &(node, parent) in self.order.iter().rev() {
            if let Some(parent) = parent {
                own[parent] |= own[node];
            }
        }
        own
    }

    /// Everything that hangs on a node follows it in the order at once.
    pub(super) fn below(&self, node: usize) -> Below {
        let begins = self.order.iter().position(|own| own.0 == node);
        let begins = begins.unwrap_or(self.order.len());
        let mut own = vec![node];
        let rest = self.order.iter().skip(begins + 1);
        let hangs = rest.take_while(|(i, parent)| {
            let hangs = parent.is_some_and(|parent| own.contains(&parent));
            own.push(*i);
            hangs
        });
        let order = begins..(begins + 1 + hangs.count()).min(self.order.len());
        Below { node, order }
    }

    fn update_part(&mut self, part: Range<usize>) {
        for &(i, parent) in &self.order[part] {
            let t = &self.local[i];
            let local = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
            self.world[i] = parent.map_or(local, |p| self.world[p] * local);
        }
    }

    /// Where the parent of a node is.
    fn above(&self, node: usize) -> Mat4 {
        let own = self.order.iter().find(|own| own.0 == node);
        let parent = own.and_then(|own| own.1);
        parent.map_or(Mat4::IDENTITY, |p| self.world[p])
    }
}

enum Keys {
    Translation(Vec<Vec3>),
    Rotation(Vec<Quat>),
    Scale(Vec<Vec3>),
}

pub struct Track {
    pub node: usize,
    step: bool,
    times: Vec<f32>,
    keys: Keys,
}

impl Track {
    pub fn read(ch: gltf::animation::Channel<'_>, bin: &[u8]) -> Result<Self> {
        let mode = ch.sampler().interpolation();
        ensure!(
            mode != Interpolation::CubicSpline,
            "bake cubic animation curves before export"
        );
        let reader = ch.reader(|_| Some(bin));
        let times: Vec<_> = reader.read_inputs().context("missing key times")?.collect();
        ensure!(
            !times.is_empty()
                && times.iter().all(|t| t.is_finite())
                && times.windows(2).all(|p| p[0] < p[1]),
            "invalid key times"
        );
        ensure!(
            ch.sampler().output().count() == times.len(),
            "animation key count mismatch"
        );
        let keys = match reader.read_outputs().context("missing animation keys")? {
            ReadOutputs::Translations(t) => Keys::Translation(t.map(Vec3::from_array).collect()),
            ReadOutputs::Scales(s) => Keys::Scale(s.map(Vec3::from_array).collect()),
            ReadOutputs::Rotations(r) => {
                let turns = r.into_f32().map(|q| Quat::from_array(q).normalize());
                Keys::Rotation(turns.collect())
            }
            ReadOutputs::MorphTargetWeights(_) => bail!("morph targets are unsupported"),
        };
        Ok(Self {
            node: ch.target().node().index(),
            step: mode == Interpolation::Step,
            times,
            keys,
        })
    }

    pub fn ends(&self) -> f32 {
        self.times.last().copied().unwrap_or(0.)
    }

    fn apply(&self, time: f32, node: &mut Transform) {
        let hi = self.times.partition_point(|&key| key <= time);
        let a = hi.saturating_sub(1);
        let b = hi.min(self.times.len() - 1);
        let t = if self.step || a == b {
            0.
        } else {
            (time - self.times[a]) / (self.times[b] - self.times[a])
        };
        match &self.keys {
            Keys::Translation(v) => node.translation = v[a].lerp(v[b], t),
            Keys::Scale(v) => node.scale = v[a].lerp(v[b], t),
            Keys::Rotation(v) => node.rotation = v[a].slerp(v[b], t),
        }
    }
}
