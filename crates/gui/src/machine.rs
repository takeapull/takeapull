//! The machine at rest with its three wires, on the screens that are about it.
use crate::{
    places::{Fit, Places},
    screen::Sensors,
    ui,
    wire::Wire,
};
use glam::{Vec2, vec2};
use slint::ComponentHandle;

/// A wire for the screen. One on which nothing comes is dashed.
pub fn wire(p: &Places, fit: Fit, wire: &Wire, sensor: Vec2, cut: bool) -> ui::Wire {
    let dashed = cut.then(|| wire.path().dashed(p.long_dash, p.dash[1]));
    ui::Wire {
        line: fit.stroke(dashed.as_ref().unwrap_or(wire.path()), p.thin.weight),
        cut,
        sensor: fit.place(sensor),
    }
}

/// Of what the wires were made the last time.
#[derive(Default)]
pub struct Machine(Option<(Fit, Sensors, [bool; 3])>);

impl Machine {
    /// `lower`: how much lower it stands than on the ride. `connected`: trainer, cadence and heart rate.
    pub fn show(
        &mut self,
        ui: &ui::App,
        p: &Places,
        fit: Fit,
        lower: f32,
        sensors: Sensors,
        connected: [bool; 3],
    ) {
        if self.0 == Some((fit, sensors, connected)) {
            return;
        }
        self.0 = Some((fit, sensors, connected));
        let ways = p.ways.lower(lower);
        let down = vec2(0., lower);
        let (flywheel, crank) = (sensors.flywheel + down, sensors.crank + down);
        let [power, cadence, heart] = connected.map(|own| !own);
        let own = ui.global::<ui::Machine>();
        let line = Wire::power(flywheel, &ways);
        own.set_power(wire(p, fit, &line, flywheel, power));
        let line = Wire::cadence(crank, &ways);
        own.set_cadence(wire(p, fit, &line, crank, cadence));
        let line = Wire::heart(sensors.band, &ways);
        own.set_heart(wire(p, fit, &line, sensors.band, heart));
    }
}
