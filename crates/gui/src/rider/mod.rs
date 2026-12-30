//! The rider layer: one of the two riders on bike and trainer, drawn into a texture with a transparent background.
//!
//! [`Loaded`] is a rider who has been read, which takes a moment and can be done on another thread. It also says where
//! the wires begin. [`Layer`] draws the rider at a place of the screen. Everything here counts in pixels of the screen;
//! what the layout wants is the business of the caller.
mod chain;
mod gpu;
mod load;
mod looks;
mod model;
mod ride;
mod scene;
mod style;
mod view;

pub use ride::{Cyclist, Pose, Ride, Who};
pub use view::View;

use anyhow::Result;
use glam::{Vec2, Vec3};
use scene::{Picture, Scene};

/// Where the band of a heart rate sensor sits on the right upper arm, as a share of the way from shoulder to elbow.
const BAND: f32 = 0.62;

/// The scene of a rider, `assets/scene`.
fn file(who: Who) -> &'static [u8] {
    match who {
        Who::Her => include_bytes!("../../../../assets/scene/female.glb"),
        Who::Him => include_bytes!("../../../../assets/scene/male.glb"),
    }
}

/// A rider who has been read, with everything that the graphics card needs already there.
pub struct Loaded {
    pub cyclist: Cyclist,
    rig: model::Rig,
    scene: Scene,
    /// The slot of the right upper arm, and where the band is while the model is at rest.
    band: (usize, Vec3),
}

impl Loaded {
    pub fn read(who: Who, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Self> {
        let cyclist = Cyclist::load(who)?;
        let (rig, mesh) = load::scene(file(who))?;
        let arm = rig.slot("UpperArm.R")?;
        let [shoulder, elbow] = [arm, rig.slot("Forearm.R")?].map(|slot| rig.at_rest(slot));
        Ok(Self {
            scene: Scene::new(device, queue, &mesh),
            cyclist,
            rig,
            band: (arm, shoulder.lerp(elbow, BAND)),
        })
    }

    /// Puts the rider where he is at a moment, for all pictures until the next call.
    pub fn place(&mut self, pose: &Pose) {
        self.rig.place(pose.turns, &pose.moves, pose.looks);
    }

    /// Where the band on the upper arm is on the screen.
    pub fn band(&self, view: View) -> Vec2 {
        let (arm, band) = self.band;
        view.on_screen(self.rig.palette()[arm].transform_point3(band))
    }
}

/// The picture of the rider on the screen.
#[derive(Default)]
pub struct Layer {
    picture: Option<([u32; 2], Picture)>,
}

impl Layer {
    /// Draws the rider where [`Loaded::place`] put him. The picture covers [`View::frame`]. Gives the texture, if it is
    /// another one than the last time. A layer is for one rider.
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rider: &Loaded,
        view: View,
    ) -> Option<wgpu::Texture> {
        let size = view.frame().size;
        let stale = self.picture.as_ref().is_none_or(|(own, _)| *own != size);
        if stale {
            self.picture = Some((size, rider.scene.picture(device, queue, view)));
        }
        let (_, picture) = self.picture.as_mut()?;
        rider.scene.draw(device, queue, &rider.rig, view, picture);
        stale.then(|| picture.color.clone())
    }

    /// What it has drawn last.
    pub fn texture(&self) -> Option<&wgpu::Texture> {
        self.picture.as_ref().map(|(_, picture)| &picture.color)
    }
}
