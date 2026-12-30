//! Where the rider is on the screen. The camera has no perspective and does not move, so the way from a place in metres
//! to one on the screen is a turn, a scale and the place of the crank axle, and nothing else.
use glam::{Mat4, Vec2, Vec3, vec2};

/// What the picture has room for, metres of the picture from the crank axle: both riders in all poses and on the way
/// between them, seen from the side or a little from the front. The cable of the trainer ends on the left.
const LEFT: f32 = 0.775;
const RIGHT: f32 = 1.05;
const TOP: f32 = 1.6;
const BOTTOM: f32 = 0.4;

/// The nearest and the farthest that the camera sees, metres.
const DEPTH: [f32; 2] = [0.3, 8.];
/// The crank axle where the camera sees it, in the middle of the chainrings.
pub const CRANK: Vec3 = Vec3::new(0., 0., 0.0465);
/// The middle of rider and bike, at which the light is aimed.
const MIDDLE: Vec3 = Vec3::new(0.08, 0.565, 0.);

/// The place of the rider on the screen, in pixels of the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// The place of [`CRANK`].
    pub crank: Vec2,
    /// Pixels to the metre.
    pub scale: f32,
    /// How far the camera has gone from the rider's right side to his front, and how far up, in radians.
    pub turn: f32,
    pub rise: f32,
}

/// A rectangle of whole pixels: its corner and its width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub at: Vec2,
    pub size: [u32; 2],
}

impl View {
    /// The pixels that the picture of the rider covers.
    pub fn frame(&self) -> Frame {
        let at = (self.crank - vec2(LEFT, TOP) * self.scale).floor();
        let to = (self.crank + vec2(RIGHT, BOTTOM) * self.scale).ceil();
        let size = (to - at).max(Vec2::ONE).as_uvec2();
        Frame {
            at,
            size: size.to_array(),
        }
    }

    /// Towards the camera.
    pub fn eye(&self) -> Vec3 {
        let (up, level) = self.rise.sin_cos();
        let (front, side) = self.turn.sin_cos();
        Vec3::new(front * level, up, side * level)
    }

    fn axes(&self) -> Mat4 {
        Mat4::look_at_rh(CRANK + self.eye() * 4., CRANK, Vec3::Y)
    }

    /// Where a place of the scene is on the screen.
    pub fn on_screen(&self, place: Vec3) -> Vec2 {
        let seen = self.axes().transform_point3(place);
        self.crank + vec2(seen.x, -seen.y) * self.scale
    }

    pub fn camera(&self) -> Mat4 {
        let Frame { at, size } = self.frame();
        let from = (at - self.crank) / self.scale;
        let size = Vec2::from(size.map(|n| n as f32)) / self.scale;
        Mat4::orthographic_rh(
            from.x,
            from.x + size.x,
            -from.y - size.y,
            -from.y,
            DEPTH[0],
            DEPTH[1],
        ) * self.axes()
    }

    /// Metres of the whole range of depth.
    pub const fn depth() -> f32 {
        DEPTH[1] - DEPTH[0]
    }
}

/// Where the key light comes from.
pub fn light() -> Vec3 {
    Vec3::new(-0.38, 0.87, 0.52).normalize()
}

/// The scene as the key light sees it, for the shadows.
pub fn sun() -> Mat4 {
    let eye = MIDDLE + light() * 4.;
    Mat4::orthographic_rh(-1.36, 1.36, -1.36, 1.36, 0.3, 8.)
        * Mat4::look_at_rh(eye, MIDDLE, Vec3::Y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_and_the_wires_agree_to_a_part_of_a_pixel() {
        let views = [
            (1560.8, 924.8, 552., 0.24, 0.06),
            (301.3, 517.7, 213., 0., 0.),
        ];
        for (x, y, scale, turn, rise) in views {
            let view = View {
                crank: vec2(x, y),
                scale,
                turn,
                rise,
            };
            let Frame { at, size } = view.frame();
            for place in [
                Vec3::ZERO,
                Vec3::new(-0.37, 0.07, 0.1),
                Vec3::new(0.2, 0.9, -0.3),
            ] {
                let clip = view.camera().project_point3(place);
                let share = vec2(clip.x + 1., 1. - clip.y) / 2.;
                let seen = at + share * Vec2::from(size.map(|n| n as f32));
                let said = view.on_screen(place);
                assert!(seen.distance(said) < 0.01, "{seen} and {said}");
                assert!((0. ..=1.).contains(&clip.z));
            }
        }
    }

    #[test]
    fn from_the_side_the_front_wheel_is_on_the_right() {
        let view = View {
            scale: 100.,
            ..View::default()
        };
        let seen = view.on_screen(Vec3::new(1., 2., 3.));
        assert!(seen.distance(vec2(100., -200.)) < 1e-3, "{seen}");
        // from a little to the front what is nearer to the camera is farther left
        let view = View { turn: 0.2, ..view };
        assert!(view.on_screen(Vec3::Z).x < -10.);
        assert!(view.on_screen(CRANK).length() < 1e-3);
    }
}
