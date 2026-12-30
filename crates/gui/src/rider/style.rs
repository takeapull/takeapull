//! Every number of the look of the riders: a muted person with a light contour, on a bike and a trainer in the materials
//! of the model. These are dimmed and have a fainter contour, because the person comes first.
//!
//! These numbers were accepted together with the riders and are tuned for them alone. The colours, weights and sizes of
//! the screen around them are in `ui/tokens.slint`.
use glam::{Vec2, vec2};

/// The contours. Colours are sRGB. Widths are pixels of a picture with [`Ink::SCALE`] pixels to the metre and grow with
/// it.
pub struct Ink {
    /// Contour of the person, its width and the least step in depth that gets one, metres.
    pub contour: ([u8; 3], f32),
    pub contour_width: f32,
    pub contour_step: f32,
    /// How much of it hair has.
    pub contour_hair: f32,
    /// The same for bike and trainer.
    pub bike: ([u8; 3], f32),
    pub bike_width: f32,
    pub bike_step: f32,
}

impl Ink {
    /// Pixels to the metre for which the widths are given.
    const SCALE: f32 = 271.74;
}

const INK: Ink = Ink {
    contour: ([0xf3, 0xf2, 0xeb], 0.60),
    contour_width: 1.0,
    contour_step: 0.025,
    contour_hair: 0.3,
    bike: ([0xd8, 0xd8, 0xd4], 0.28),
    bike_width: 1.0,
    bike_step: 0.010,
};

/// Bike and trainer: how much they have of the colours of their materials, which are linear, and how much gloss they keep.
const DIMMED: f32 = 0.55;
const MACHINE_GLOSS: f32 = 0.6;
/// The radius of a spoke of the model, metres.
const SPOKE: f32 = 0.001;

/// How a part of the model looks.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    /// Colour in full light, sRGB.
    pub colour: [u8; 3],
    /// How much of its gloss it keeps.
    pub gloss: f32,
    /// By which the contours are found: 1 to 31 are of the person, where only depth makes a contour, from 16 on hair
    /// with a faint one; 32 to 63 are of the person too and get one wherever they end; from 64 on bike and trainer, each
    /// part with a contour, but [`CHAIN`] has none.
    pub part: u8,
    /// The radius of a part that is never drawn thinner than a pixel, metres. 0 for all others.
    pub radius: f32,
}

const SKIN: [u8; 3] = [0xb8, 0x82, 0x66];
const JERSEY: [u8; 3] = [0x70, 0x6e, 0x6c];
const DARK: [u8; 3] = [0x3a, 0x39, 0x3a];

/// The number of the chain: it is a line itself.
pub const CHAIN: u8 = 255;
/// The number of all feet of the trainer: they have one contour together.
pub const FEET: u8 = 254;
/// How the names of their parts begin.
const FOOT_PARTS: [&str; 7] = [
    "Leg arm",
    "Levelling knob",
    "Foot pad",
    "Hinge ear",
    "Hinge knuckle",
    "Hinge pin",
    "Pin circlip",
];

/// The number of the vents in the housing of the trainer: they have a contour around them.
pub const VENTS: u8 = 253;
/// The model has no name for them. They are in this object, between these two places, metres ahead of the crank axle and
/// up from it.
pub const VENTED: &str = "Trainer head drive shell";
pub const VENTS_AT: [Vec2; 2] = [vec2(-0.6597, -0.1257), vec2(-0.5563, -0.0503)];

/// What the look of a part goes by.
pub struct Part<'a> {
    /// The name of its object, and which one of the scene it is.
    pub name: &'a str,
    pub object: usize,
    pub material: &'a str,
    /// The colour of the material, linear.
    pub colour: [f32; 3],
    pub rider: bool,
}

pub fn paint(part: &Part) -> Paint {
    let person = |colour, gloss, part| Paint {
        colour,
        gloss,
        part,
        radius: 0.,
    };
    if part.rider {
        return match part.material {
            "Skin" => person(SKIN, 0.35, 1),
            "Nails" => person([0xc2, 0x8e, 0x72], 0.35, 1),
            "Jersey" => person(JERSEY, 0.4, 1),
            "Shorts" | "Socks" => person(DARK, 0.3, 1),
            "Shoe upper" | "Shoe heel cup" | "Shoe tongue" | "Shoe collar" | "Shoe sole" => {
                person([0x42, 0x41, 0x41], 0.4, 1)
            }
            "Zip" | "Zip puller" => person([0x58, 0x55, 0x52], 0.3, 1),
            "Helmet" => person([0x78, 0x76, 0x73], 0.3, 32),
            "Helmet foam" | "Buckle" | "Straps" | "Hair tie" => person([0x24, 0x24, 0x25], 0.2, 2),
            name if name.starts_with("Hair") => person(muted(part.colour), 0.5, 16),
            name if name.starts_with("Shoe") => person([0x2c, 0x2c, 0x2d], 0.3, 1),
            _ => person(muted(part.colour), 0.5, 1),
        };
    }
    Paint {
        colour: srgb(part.colour.map(|v| v * DIMMED)),
        gloss: MACHINE_GLOSS,
        part: if part.name.starts_with("Chain") {
            CHAIN
        } else if FOOT_PARTS.iter().any(|foot| part.name.starts_with(foot)) {
            FEET
        } else {
            64 + (part.object % 189) as u8
        },
        radius: if part.material == "Spoke steel" {
            SPOKE
        } else {
            0.
        },
    }
}

/// The colours of face and hair with less chroma and turned from orange towards umber.
fn muted(linear: [f32; 3]) -> [u8; 3] {
    let [l, a, b] = oklab(linear);
    let (chroma, hue) = (a.hypot(b) * 0.82, b.atan2(a) + 4_f32.to_radians());
    srgb(linear_of([l, chroma * hue.cos(), chroma * hue.sin()]))
}

fn oklab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
    [
        0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
    ]
}

fn linear_of([l, a, b]: [f32; 3]) -> [f32; 3] {
    let x = (l + 0.39633778 * a + 0.21580376 * b).powi(3);
    let y = (l - 0.105561346 * a - 0.06385417 * b).powi(3);
    let z = (l - 0.08948418 * a - 1.2914855 * b).powi(3);
    [
        4.0767417 * x - 3.3077116 * y + 0.23096994 * z,
        -1.268438 * x + 2.6097574 * y - 0.3413194 * z,
        -0.004196086 * x - 0.7034186 * y + 1.7076147 * z,
    ]
}

fn srgb(linear: [f32; 3]) -> [u8; 3] {
    linear.map(|v| (255. * v.clamp(0., 1.).powf(1. / 2.2)).round() as u8)
}

/// The numbers of the look as the shaders have them, `Look` in `contour.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniform {
    contour: [f32; 4],
    bike: [f32; 4],
    /// Width and step of the contours of the person, then of the bike.
    edges: [f32; 4],
    /// How much of a contour hair has, then the metres of the whole range of depth.
    rest: [f32; 4],
}

impl Uniform {
    /// For a picture with so many pixels to the metre.
    pub fn new(scale: f32, depth: f32) -> Self {
        let scale = scale / Ink::SCALE;
        let colour = |(rgb, share): ([u8; 3], f32)| {
            let [r, g, b] = rgb.map(|c| f32::from(c) / 255.);
            [r, g, b, share]
        };
        Self {
            contour: colour(INK.contour),
            bike: colour(INK.bike),
            edges: [
                INK.contour_width * scale,
                INK.contour_step,
                INK.bike_width * scale,
                INK.bike_step,
            ],
            rest: [INK.contour_hair, depth, 0., 0.],
        }
    }
}
