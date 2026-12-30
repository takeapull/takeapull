//! Reads a rider out of a scene file, `assets/scene/female.glb` or `male.glb`.
use super::{
    chain::Chain,
    looks::{self, Look, Shares, Skeleton, Table},
    model::{MAX_SLOTS, Mesh, Rig, Track, Tree, Vertex},
    style::{self, Part},
};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec2, Vec3};
use gltf::Gltf;

/// The slots of a scene.
struct Slots {
    /// First joint of each skin and how many it has.
    skins: Vec<(usize, usize)>,
    /// The slot that moves the mesh of a node without a skin.
    nodes: Vec<usize>,
}

pub fn scene(bytes: &[u8]) -> Result<(Rig, Mesh)> {
    let scene = Gltf::from_slice(bytes).context("invalid scene GLB")?;
    ensure!(
        scene.skins().len() > 0 && scene.animations().len() == 1,
        "expected a rider and one animation"
    );
    let bin = scene.blob.as_deref().context("missing scene buffer")?;
    let mut joints: Vec<(usize, Mat4)> = Vec::new();
    let mut names = Vec::new();
    let mut slots = Slots {
        skins: Vec::new(),
        nodes: vec![0; scene.nodes().len()],
    };
    for skin in scene.skins() {
        let bind = skin.reader(|_| Some(bin)).read_inverse_bind_matrices();
        let bind = bind.context("missing inverse bind matrices")?;
        ensure!(skin.joints().len() == bind.len(), "invalid palette size");
        slots.skins.push((joints.len(), bind.len()));
        for (joint, m) in skin.joints().zip(bind) {
            joints.push((joint.index(), Mat4::from_cols_array_2d(&m)));
            names.push(joint.name().context("unnamed rig joint")?.to_owned());
        }
    }
    let animation = scene.animations().next().context("no animation")?;
    let tracks = animation.channels().map(|ch| Track::read(ch, bin));
    let tracks = tracks.collect::<Result<Vec<_>>>()?;
    let duration = tracks.iter().map(Track::ends).fold(0., f32::max);
    ensure!(duration > 0., "empty animation");
    let tree = Tree::new(&scene)?;
    let node = |name: &str| {
        let node = scene.nodes().find(|n| n.name() == Some(name));
        let node = node.with_context(|| format!("no node {name}"))?;
        anyhow::Ok(node.index())
    };
    // Wheels, cranks and pedals turn as whole objects. Parents come first.
    let bones = joints.len();
    for &(i, parent) in &tree.order {
        let turned = tracks.iter().any(|t| t.node == i);
        slots.nodes[i] = if turned && joints[..bones].iter().all(|j| j.0 != i) {
            joints.push((i, tree.world[i].inverse()));
            joints.len()
        } else {
            parent.map_or(0, |p| slots.nodes[p])
        };
    }
    ensure!(joints.len() < MAX_SLOTS, "too many moving parts");
    let mut mesh = Mesh {
        vertices: Vec::new(),
        indices: Vec::new(),
        table: Table::new(),
    };
    append(&scene, &tree, &slots, &mut mesh).context("scene geometry")?;

    let mut pins = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if let Some(n) = name.strip_prefix("Link") {
            let origin = joints[i].1.inverse().transform_point3(Vec3::ZERO);
            pins.push((n.parse::<usize>()?, i + 1, origin));
        }
    }
    pins.sort_unstable_by_key(|p| p.0);
    let chain = Chain::new(pins.into_iter().map(|(_, slot, p)| (slot, p)).collect())?;
    let bones = (1..).zip(&names);
    let bones =
        bones.filter_map(|(slot, name)| Some((slot, name.strip_prefix("Man.")?.parse().ok()?)));
    let bones: Vec<_> = bones.collect();
    // The clip moves the chain and the bones of the rider too. These are worked out in another way, so nobody asks where the
    // clip has them.
    let own =
        |slot: usize| chain.slots().any(|own| own == slot) || bones.iter().any(|own| own.0 == slot);
    let clipped: Vec<_> = (0..joints.len()).filter(|i| !own(i + 1)).collect();
    let spindles = [node("Spindle R")?, node("Spindle L")?];
    let asked = clipped.iter().map(|&i| joints[i].0).chain(spindles);
    let (mut tree, mut tracks) = (tree, tracks);
    let needed = tree.above_all(asked);
    tracks.retain(|track| needed[track.node]);
    tree.order.retain(|own| needed[own.0]);
    let rig = Rig {
        chain,
        tracks,
        duration,
        bones,
        clipped,
        spindles: spindles.map(|node| tree.below(node)),
        tree,
        joints,
        names,
        now: Box::new([Mat4::IDENTITY; MAX_SLOTS]),
        looks: Shares::default(),
    };
    Ok((rig, mesh))
}

/// Adds the meshes of all nodes.
fn append(g: &Gltf, tree: &Tree, slots: &Slots, mesh: &mut Mesh) -> Result<()> {
    let bin = g.blob.as_deref().context("missing GLB buffer")?;
    for &(i, _) in &tree.order {
        let node = g.nodes().nth(i).context("no such node")?;
        let Some(own) = node.mesh() else { continue };
        let skinned = node.skin().is_some();
        let (first, joint_count) = node.skin().map_or((0, 0), |s| slots.skins[s.index()]);
        let slot = u16::try_from(slots.nodes[i])?;
        let world = if skinned {
            Mat4::IDENTITY
        } else {
            tree.world[i]
        };
        let normal = world.inverse().transpose();
        let skeleton = node.skin().map(|skin| {
            let names = skin.joints().map(|joint| joint.name().unwrap_or_default());
            Skeleton::new(names.collect::<Vec<_>>().into_iter())
        });
        let held = node.name().is_some_and(|name| name.starts_with("Cockpit"));
        for prim in own.primitives() {
            ensure!(
                prim.mode() == gltf::mesh::Mode::Triangles,
                "expected triangles"
            );
            let material = prim.material();
            let pbr = material.pbr_metallic_roughness();
            let [red, green, blue, _] = pbr.base_color_factor();
            let part = Part {
                name: node.name().unwrap_or_default(),
                object: i,
                material: material.name().unwrap_or_default(),
                colour: [red, green, blue],
                rider: skeleton.as_ref().is_some_and(Skeleton::is_a_rider),
            };
            let paint = style::paint(&part);
            let [rough, metal] = [pbr.roughness_factor(), pbr.metallic_factor()];
            let surface = [rough, metal, paint.gloss, paint.radius];
            let [red, green, blue] = paint.colour;
            let r = prim.reader(|_| Some(bin));
            let positions = r.read_positions().context("missing POSITION")?;
            let normals = r.read_normals().context("missing NORMAL")?;
            let n = positions.len();
            ensure!(n == normals.len(), "normal count mismatch");
            let start = mesh.vertices.len();
            mesh.vertices
                .extend(positions.zip(normals).map(|(p, n)| Vertex {
                    pos: world.transform_point3(p.into()).to_array(),
                    normal: normal.transform_vector3(n.into()).normalize().to_array(),
                    surface,
                    paint: [red, green, blue, paint.part],
                    joints: [slot, 0, 0, 0],
                    weights: [1., 0., 0., 0.],
                    look: Look::default(),
                }));
            let fresh = &mut mesh.vertices[start..];
            let looks = match &skeleton {
                Some(skeleton) if skeleton.is_a_rider() => {
                    looks::of_a_rider(&r, skeleton, &mut mesh.table)?
                }
                _ => {
                    let places = fresh.iter().map(|v| v.pos.into());
                    let places = held.then(|| places.collect::<Vec<Vec3>>());
                    looks::of_a_thing(&r, n, places.as_deref())?
                }
            };
            for (vertex, look) in fresh.iter_mut().zip(looks) {
                vertex.look = look;
            }
            if skinned {
                let joints = r.read_joints(0).context("missing JOINTS_0")?.into_u16();
                let weights = r.read_weights(0).context("missing WEIGHTS_0")?.into_f32();
                ensure!(
                    n == joints.len() && n == weights.len(),
                    "skin attribute count mismatch"
                );
                for (v, (js, ws)) in fresh.iter_mut().zip(joints.zip(weights)) {
                    let known = js.iter().all(|&j| usize::from(j) < joint_count);
                    ensure!(known, "unknown joint");
                    let sum = ws.iter().sum::<f32>();
                    ensure!(
                        sum > 0. && sum.is_finite() && ws.iter().all(|w| *w >= 0.),
                        "invalid skin weights"
                    );
                    v.joints = js.map(|j| j + 1 + first as u16);
                    v.weights = ws.map(|w| w / sum);
                }
            }
            let base = u32::try_from(start)?;
            let offset = mesh.indices.len();
            for index in r.read_indices().context("missing indices")?.into_u32() {
                ensure!((index as usize) < n, "invalid vertex index");
                mesh.indices.push(base + index);
            }
            let fresh = &mut mesh.indices[offset..];
            ensure!(fresh.len().is_multiple_of(3), "incomplete triangle");
            if world.determinant() < 0. {
                for tri in fresh.as_chunks_mut::<3>().0 {
                    tri.swap(1, 2);
                }
            }
            if part.name == style::VENTED {
                mark_vents(&mut mesh.vertices, fresh.as_chunks().0, paint.part);
            }
        }
    }
    ensure!(!mesh.indices.is_empty(), "empty mesh");
    Ok(())
}

/// Gives the vents of the trainer their number. A corner that the face around them has too keeps that of the housing.
fn mark_vents(vertices: &mut [Vertex], triangles: &[[u32; 3]], housing: u8) {
    let [from, to] = style::VENTS_AT;
    for (inside, number) in [(true, style::VENTS), (false, housing)] {
        for corners in triangles.iter().map(|tri| tri.map(|i| i as usize)) {
            let places = corners.map(|i| Vec3::from(vertices[i].pos).truncate());
            let middle = places.iter().sum::<Vec2>() / 3.;
            if (middle.cmpge(from).all() && middle.cmple(to).all()) == inside {
                for i in corners {
                    vertices[i].paint[3] = number;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rider::{Who, file};

    #[test]
    fn both_scenes_have_the_parts_that_look_different() {
        for who in Who::BOTH {
            let (_, mesh) = scene(file(who)).unwrap();
            for number in [style::CHAIN, style::FEET, style::VENTS] {
                assert!(
                    mesh.vertices.iter().any(|v| v.paint[3] == number),
                    "{number}"
                );
            }
            assert!(mesh.vertices.iter().any(|v| v.surface[3] > 0.), "spokes");
        }
    }
}
