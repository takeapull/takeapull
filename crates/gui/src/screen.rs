//! Fills the ride screen: from what the feed says to what `ui/ride.slint` shows.
//!
//! Lines are worked out in pixels of the design with the places of `ui/layout.slint`, and come to Slint in pixels of the
//! window. A line is worked out only when it changes.
mod workout;

use crate::{
    crest::{Crest, Said},
    dots::Dots,
    feed::{Brake, GoesOn, Reading, Step, Tick, event::Sensor, way},
    ink,
    machine::wire,
    path::{Path, Piece},
    places::{Box, Fit, Places},
    rows::update,
    steps::{self, Pen},
    target::{self, Miss},
    trace::{self, Track},
    ui,
    wire::Wire,
    words::{self, NOTHING, number, silent_for},
};
use glam::{Vec2, vec2};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use takeapull_core::zones::Scale;
use workout::Workout;

/// Where the sensors are, in pixels of the design.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sensors {
    pub flywheel: Vec2,
    pub crank: Vec2,
    pub band: Vec2,
}

#[derive(Clone, Copy, PartialEq)]
struct Wired {
    /// The sensors of power and cadence.
    sensors: [Vec2; 2],
    /// How much lower than its line the wire of the power comes in.
    step: Option<f32>,
    cut: [bool; 3],
    /// There is a part of the wire from the arm that does not move with it.
    still: bool,
}

pub struct Screen {
    places: Places,
    fit: Fit,
    dots: [Dots; 3],
    beads: Rc<VecModel<ui::Bead>>,
    miss: Miss,
    /// The last number that was drawn as an outline.
    hollow: Option<(SharedString, ui::Hollow)>,
    workout: Option<Workout>,
    /// Of what the wires were made that stand still.
    wired: Option<Wired>,
    /// The last readings of cadence and heart rate.
    tracks: [Track; 2],
    /// Whether the step under way, the way to the next one and that one itself go up, stay level or go down, once all of it
    /// is drawn.
    ways: Option<[i8; 3]>,
    /// The zones of the power and of the heart rate.
    crests: [Crest; 2],
    /// Beats a minute, if the rider knows them.
    highest_heart: Option<u32>,
    /// Keys stand on the ground of the workout, though nothing is paused.
    keys: bool,
}

impl Screen {
    pub fn new(places: Places) -> Self {
        Self {
            places,
            fit: Fit::default(),
            dots: Default::default(),
            beads: Rc::default(),
            miss: Miss::default(),
            hollow: None,
            workout: None,
            wired: None,
            tracks: Default::default(),
            ways: None,
            crests: [Scale::POWER, Scale::HEART].map(Crest::new),
            highest_heart: None,
            keys: false,
        }
    }

    /// The highest heart rate that the rider has set. Without one the heart rate has no zones.
    pub fn set_highest_heart(&mut self, bpm: Option<u32>) {
        self.highest_heart = bpm;
    }

    /// Before the ride keys stand where the workout does, as on a pause.
    pub fn make_room_for_keys(&mut self, own: bool) {
        self.keys = own;
    }

    /// Whether the workout stood over keys the last time.
    pub fn is_over_keys(&self) -> bool {
        self.workout.as_ref().is_some_and(|own| own.keys)
    }

    pub fn places(&self) -> &Places {
        &self.places
    }

    /// Another ride begins.
    pub fn again(&mut self) {
        (self.dots, self.miss) = Default::default();
        self.crests = [Scale::POWER, Scale::HEART].map(Crest::new);
        self.fit(self.fit);
    }

    /// The window has another size.
    pub fn fit(&mut self, fit: Fit) {
        self.fit = fit;
        (self.workout, self.wired) = (None, None);
        (self.ways, self.hollow) = (None, None);
        self.tracks = Default::default();
    }

    pub fn show(&mut self, ui: &ui::App, tick: &Tick, sensors: Sensors) {
        let screen = ui.global::<ui::Riding>();
        let readings = [tick.power, tick.cadence, tick.heart];
        let rule = self.places.off_target;
        let off = target::off(tick.power.value, tick, rule);
        let off = self.miss.go_on(off, tick.seconds, rule);
        let room = self.places.silent_most;
        let figure = |i: usize| ui::Figure {
            text: readings[i].value.map_or(NOTHING.into(), number),
            lost: readings[i].lost.is_some(),
            // nobody misses what was never there
            silent: readings[i]
                .lost
                .filter(|seconds| seconds.is_finite())
                .map_or(SharedString::new(), |own| silent_for(own as u32, room)),
            hollow: ui::Hollow::default(),
            brake: ui::Brake::Holds,
        };
        let [mut power, cadence, heart] = [0, 1, 2].map(figure);
        // as long as its wire comes in beside the target, so is its figure hollow
        if off.is_some() {
            power.hollow = self.hollow(&power.text);
        }
        // nobody misses a target where none is asked, and from one that is gone nobody waits for an answer
        if tick.target_w.is_some() && !tick.paused && !power.lost {
            power.brake = match tick.brake {
                Brake::Holds => ui::Brake::Holds,
                Brake::Refuses => ui::Brake::Refuses,
                Brake::Silent => ui::Brake::Silent,
            };
        }
        screen.set_waits(tick.waits);
        screen.set_paused(tick.paused);
        screen.set_power(power);
        screen.set_cadence(cadence);
        screen.set_heart(heart);
        words::say(&screen, tick);
        let left = tick.step.map_or(u32::MAX, |step| step.remaining_s);
        screen.set_changing(!tick.paused && left <= self.places.plate_before);
        screen.set_beginning(tick.ridden.len() < self.places.hint);
        let pause = ui.global::<ui::Pause>();
        pause.set_unsaved(tick.unsaved);
        let stands = tick.paused || tick.waits;
        pause.set_gone(stands && tick.goes_on == GoesOn::WithTrainer);
        pause.set_may_brake(stands && tick.may_brake);
        if tick.paused {
            pause.set_by_pedals(tick.goes_on == GoesOn::ByPedals);
            let name = ink::cut(&tick.name, true, self.places.name_most);
            words::so_far(&pause, tick, name);
        }
        self.show_wires(&screen, tick, off, sensors);
        self.show_next(&screen, tick);
        self.show_zones(&screen, tick);
        self.show_traces(&screen, tick);
        self.show_workout(&screen, tick);
    }

    fn show_wires(
        &mut self,
        screen: &ui::Riding<'_>,
        tick: &Tick,
        off: Option<f32>,
        sensors: Sensors,
    ) {
        let (p, fit) = (&self.places, self.fit);
        let cut = [tick.power, tick.cadence, tick.heart].map(|own: Reading| own.lost.is_some());
        // too little power comes in below the line of the target
        let step = off.map(|off| (-off * p.off_percent).clamp(-p.off_most, p.off_most));
        let power = match step {
            Some(step) => Wire::off_target(sensors.flywheel, &p.ways, step),
            None => Wire::power(sensors.flywheel, &p.ways),
        };
        let cadence = Wire::cadence(sensors.crank, &p.ways);
        let heart = Wire::heart(sensors.band, &p.ways);
        // its dashes move with the arm, so a cut wire is one piece
        let from = (p.heart_still * fit.dots()).round() / fit.dots();
        let still = Wire::still(sensors.band, from, &p.ways).filter(|_| !cut[2]);
        let wired = Wired {
            sensors: [sensors.flywheel, sensors.crank],
            step,
            cut,
            still: still.is_some(),
        };
        if self.wired != Some(wired) {
            self.wired = Some(wired);
            screen.set_power_wire(wire(p, fit, &power, sensors.flywheel, cut[0]));
            screen.set_cadence_wire(wire(p, fit, &cadence, sensors.crank, cut[1]));
            let rest = still.as_ref();
            let rest = rest.map(|still| fit.stroke(still.path(), p.thin.weight));
            screen.set_heart_rest(rest.unwrap_or_default());
            screen.set_target_line(step.map_or_else(ui::Stroke::default, |_| {
                let ends = [
                    vec2(p.ways.left, p.ways.power_level),
                    power.path().end().unwrap_or_default(),
                ];
                fit.stroke(&Path::round(&ends, 0.), p.thin.weight)
            }));
        }
        let moves = still.map(|still| heart.without(&still));
        let moves = moves.as_ref().unwrap_or(&heart);
        screen.set_heart_wire(wire(p, fit, moves, sensors.band, cut[2]));
        self.show_dots(screen, tick, [&power, &cadence, &heart], cut);
    }

    /// The dots of all wires. Nothing runs over the dashes of one that is cut.
    fn show_dots(
        &mut self,
        screen: &ui::Riding<'_>,
        tick: &Tick,
        wires: [&Wire; 3],
        cut: [bool; 3],
    ) {
        const OF: [ui::Quantity; 3] = [
            ui::Quantity::Power,
            ui::Quantity::Cadence,
            ui::Quantity::Heart,
        ];
        let (fit, came, speed) = (self.fit, &tick.came, self.places.dot_speed);
        let mut beads = Vec::new();
        for (i, sensor) in Sensor::ALL.into_iter().enumerate() {
            let sent = came.of(sensor).iter().filter(|_| !cut[i]);
            let sent = sent.map(|at| at + f64::from(i as u32) * self.places.dot_apart);
            let own = self.dots[i].go_on(sent, came.now, speed, wires[i]);
            beads.extend(own.into_iter().map(|at| ui::Bead {
                at: fit.place(at),
                of: OF[i],
            }));
        }
        update(&self.beads, beads);
        screen.set_beads(ModelRc::from(self.beads.clone()));
    }

    /// The figure of the power as an outline. It is worked out when the number is another one.
    fn hollow(&mut self, text: &SharedString) -> ui::Hollow {
        let p = &self.places;
        let known = self.hollow.take().filter(|own| own.0 == *text);
        let make = || self.fit.hollow(text, p.power, p.power_size, p.hollow);
        let own = known.unwrap_or_else(|| (text.clone(), make()));
        self.hollow.insert(own).1.clone()
    }

    /// The form of the next step, a piece of the line of the workout, and the signs of the ramps.
    fn show_next(&mut self, screen: &ui::Riding<'_>, tick: &Tick) {
        // to a step without a target, and to the end, it is level
        let next = tick.next.and_then(|step| step.start_w);
        let now = tick.target_w.or(tick.average_w);
        let own = |step: Option<Step>| step.map_or(0, |own| own.way());
        let ways = [own(tick.step), way(now, next), own(tick.next)];
        if self.ways == Some(ways) {
            return;
        }
        self.ways = Some(ways);
        let (p, fit) = (&self.places, self.fit);
        let pen = p.look.pen;
        let form = next_form(ways[1], p.next_form, pen);
        screen.set_next_form(fit.stroke(&form, pen.weight));
        let lean = |way| fit.stroke(&lean(way, p.lean, p.thin.weight), p.thin.weight);
        screen.set_target_lean(lean(ways[0]));
        screen.set_next_lean(lean(ways[2]));
    }

    fn show_zones(&mut self, screen: &ui::Riding<'_>, tick: &Tick) {
        let wholes = [Some(tick.ftp_w.round() as u32), self.highest_heart];
        let said = |own: Reading, whole: Option<u32>| match (own.lost, own.value.zip(whole)) {
            // nobody misses what was never there, nor zones that nobody knows
            _ if whole.is_none() || own.lost.is_some_and(f64::is_infinite) => Said::Nothing,
            (None, Some((value, whole))) => Said::Of(value, whole),
            _ => Said::Lost,
        };
        let said = [said(tick.power, wholes[0]), said(tick.heart, wholes[1])];
        let (look, fit) = (&self.places.crest, self.fit);
        let [power, heart] = &mut self.crests;
        screen.set_power_crest(power.show(said[0], tick.seconds, look, fit));
        screen.set_heart_crest(heart.show(said[1], tick.seconds, look, fit));
    }

    fn show_traces(&mut self, screen: &ui::Riding<'_>, tick: &Tick) {
        let p = &self.places;
        let look = |place| trace::Look {
            place,
            pen: p.thin,
            step: p.step,
            dots: self.fit.dots(),
        };
        let readings = |(path, now): (Path, Option<Vec2>)| ui::Readings {
            line: self.fit.stroke(&path, p.thin.weight),
            now: self.fit.place(now.unwrap_or_default()),
            known: now.is_some(),
        };
        // a pause is part of them
        let [cadence, heart] = &mut self.tracks;
        let shown = |own: Reading| own.value.map(|own| own as f32);
        let line = cadence.go_on(
            &tick.cadence_before,
            tick.seconds,
            shown(tick.cadence),
            look(p.cadence_trace),
        );
        if let Some(line) = line {
            screen.set_cadence_trace(readings(line));
        }
        let line = heart.go_on(
            &tick.heart_before,
            tick.seconds,
            shown(tick.heart),
            look(p.heart_trace),
        );
        if let Some(line) = line {
            screen.set_heart_trace(readings(line));
        }
    }
}

/// A piece of the line of the workout that goes up, stays level or goes down: 1, 0 or -1. It fills the width of its box.
fn next_form(way: i8, own: Box, pen: Pen) -> Path {
    let middle = own.y + own.height / 2.;
    let up = f32::from(way) * (own.height - pen.weight) / 2.;
    let half = (own.width - pen.weight) / 2.;
    let levels = steps::columns(pen.weight / 2., half, &[middle + up, middle - up]);
    steps::line(&levels, pen, [None; 2])
}

/// The sign of a ramp: a straight stroke from corner to corner of its box, up or down. A level step has none.
fn lean(way: i8, own: Box, weight: f32) -> Path {
    if way == 0 {
        return Path::default();
    }
    let middle = vec2(own.x + own.width / 2., own.y + own.height / 2.);
    let half = vec2(own.width - weight, -f32::from(way) * (own.height - weight)) / 2.;
    let [from, to] = [middle - half, middle + half];
    Path::new(vec![Piece::Line { from, to }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_step_has_a_form_wherever_it_leads() {
        let own = Box {
            x: 0.,
            y: 278.1,
            width: 44.,
            height: 41.9,
        };
        let pen = Pen {
            weight: 5.,
            corner: 14.,
        };
        let near = |a: Vec2, b: Vec2| a.distance(b) < 0.1;
        for (way, begins, ends) in [(1, 317.5, 280.6), (0, 299., 299.), (-1, 280.6, 317.5)] {
            let form = next_form(way, own, pen);
            assert!(near(form.at(0.), vec2(2.5, begins)), "{way}");
            assert!(near(form.end().unwrap(), vec2(41.5, ends)), "{way}");
        }
    }

    #[test]
    fn a_ramp_has_a_sign_that_goes_where_it_goes() {
        let own = Box {
            x: 0.,
            y: 240.,
            width: 20.,
            height: 18.,
        };
        let ends = |way| {
            let own = lean(way, own, 3.);
            own.end().map(|end| [own.at(0.), end])
        };
        assert_eq!(ends(1), Some([vec2(1.5, 256.5), vec2(18.5, 241.5)]));
        assert_eq!(ends(-1), Some([vec2(1.5, 241.5), vec2(18.5, 256.5)]));
        assert_eq!(ends(0), None);
    }
}
