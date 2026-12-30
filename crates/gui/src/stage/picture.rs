//! Pictures for tests, and rides of the script to take them of. The processor draws them, so they need no graphics card.
use super::{Stage, World};
use crate::{
    diary::Diary,
    feed::{
        Command, Feed,
        devices::{Devices, scripted::Scripted},
        live::beside::Beside,
        script::{self, Script},
    },
    headless::Paper,
    own::Own,
    ui,
};
use slint::ComponentHandle;
use takeapull_core::device::AdapterState;

/// The ride of the script with some events, and what is done at its second 1500, up to this second.
pub fn ride(ui: &ui::App, events: &[&str], does: &[Command], until: f64) -> Stage {
    let events = events.iter().map(|own| own.parse().unwrap()).collect();
    let mut own = Script::new(
        script::workout("th-delta-60-3x9").unwrap(),
        Vec::new(),
        None,
        events,
    );
    for command in does {
        own.command(*command, 1500.);
    }
    let world = World {
        feed: Feed::Script(Box::new(own)),
        devices: Devices::Script(Box::new(Scripted::new(AdapterState::On, &[]))),
        own: Own::on_paper(),
        diary: Diary::new(None, None),
        asked: true,
        last_on: None,
        beside: Beside::default(),
    };
    let mut stage = Stage::new(ui.clone_strong(), world, Some(until));
    stage.ride_to(until);
    stage
}

/// The window as it is, and where in the design a pixel of it is.
pub struct Picture {
    pixels: Vec<[u8; 3]>,
    row: usize,
    /// Pixels for one of the design, and where that begins.
    fine: f32,
    left: f32,
    top: f32,
}

impl Picture {
    pub fn of(paper: &Paper, stage: &mut Stage, size: [u32; 2], scale: f32) -> Self {
        stage.go_on(0.05);
        paper.draw().unwrap();
        let [width, height] = size.map(|own| own as f32 * scale);
        let fine = (width / 1600.).min(height / 1000.);
        Self {
            pixels: paper.pixels(),
            row: width.round() as usize,
            fine,
            left: (width - 1600. * fine) / 2.,
            top: (height - 1000. * fine) / 2.,
        }
    }

    /// The box around all pixels for which this is true: left, top, right and bottom, in the design.
    pub fn around(&self, is: impl Fn(usize) -> bool) -> Option<[f32; 4]> {
        let mut own: Option<[usize; 4]> = None;
        for at in (0..self.pixels.len()).filter(|at| is(*at)) {
            let (x, y) = (at % self.row, at / self.row);
            let [left, top, right, bottom] = own.unwrap_or([x, y, x, y]);
            own = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
        }
        let own = own.map(|own| own.map(|side| side as f32));
        own.map(|[left, top, right, bottom]| {
            let x = |own: f32| (own - self.left) / self.fine;
            let y = |own: f32| (own - self.top) / self.fine;
            [x(left), y(top), x(right + 1.), y(bottom + 1.)]
        })
    }

    /// What is drawn in this box of the design: left, top, right and bottom.
    pub fn within(&self, [left, top, right, bottom]: [f32; 4]) -> Option<[f32; 4]> {
        let ground = self.pixels[0];
        self.around(|at| {
            let x = ((at % self.row) as f32 - self.left) / self.fine;
            let y = ((at / self.row) as f32 - self.top) / self.fine;
            (left..right).contains(&x) && (top..bottom).contains(&y) && self.pixels[at] != ground
        })
    }

    /// What is drawn in the row of the effort, to the right of this.
    pub fn beside(&self, from: f32) -> Option<[f32; 4]> {
        self.within([from, 725., f32::INFINITY, 790.])
    }

    pub fn changed(&self, before: &Self) -> Option<[f32; 4]> {
        self.around(|at| self.pixels[at] != before.pixels[at])
    }
}
