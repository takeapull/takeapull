//! From how things stand to the screen that shows it.
use super::{Fit, Layer, Shown, Stage, View};
use crate::{
    feed::{Feed, event::Sensor},
    launch::Launch,
    ui,
};
use slint::ComponentHandle;
use takeapull_core::device::AdapterState;

impl Stage {
    /// Fills the screen that is there.
    pub(super) fn show(&mut self) {
        self.show_news();
        self.show_files();
        self.show_anew();
        let p = self.screen.places();
        // a move begins and ends softly
        let share = |gone: f64| {
            if p.leave <= 0. {
                return 1.;
            }
            let gone = (gone / p.leave) as f32;
            gone * gone * (3. - 2. * gone)
        };
        let gone = match self.shown {
            Shown::Title(_) | Shown::First => 0.,
            Shown::Leaving(gone) | Shown::Rising(gone) => share(gone),
            _ => 1.,
        };
        let connected = self.connected();
        let sensors = self.ui.global::<ui::Sensors>();
        sensors.set_trainer(connected[0]);
        sensors.set_cadence(connected[1]);
        sensors.set_heart(connected[2]);
        sensors.set_radio(match self.devices.bluetooth() {
            // as long as nobody knows nothing is said of it
            AdapterState::On | AdapterState::Unknown => ui::Radio::On,
            AdapterState::Off => ui::Radio::Off,
            AdapterState::NotAllowed => ui::Radio::Refused,
            AdapterState::Missing => ui::Radio::Missing,
        });
        match (self.shown, &mut self.summary) {
            (Shown::Ride, _) => {
                let waits = self.stays.is_some_and(|own| own >= p.letting_go_after);
                self.screen.make_room_for_keys(false);
                self.screen.show(&self.ui, &self.tick, self.sensors());
                let screen = self.ui.global::<ui::Riding>();
                screen.set_letting_go(waits);
                // no step comes after this one
                screen.set_changing(screen.get_changing() && !waits);
                self.ui.set_scene(ui::Scene::Ride);
            }
            (Shown::Launch, _) => {
                let checks = self.offers_check();
                self.ui.global::<ui::Launch>().set_checks(checks);
                self.screen.make_room_for_keys(true);
                self.screen.show(&self.ui, &self.tick, self.sensors());
                if let Some(launch) = &mut self.launch {
                    launch.show(&self.ui, self.fit, &self.own, &self.devices);
                }
                self.ui.set_scene(ui::Scene::Launch);
            }
            (Shown::Rising(_) | Shown::Summary, Some(summary)) => {
                let keys = self.screen.is_over_keys();
                summary.set_max_heart(self.own.settings().max_hr_bpm);
                summary.show(&self.ui, p, self.fit, gone, keys);
                self.ui.set_scene(ui::Scene::Summary);
            }
            (Shown::Calendar, _) => self.show_calendar(),
            (Shown::Progress, _) => {
                let ftp = self.own.ftp();
                self.progress
                    .show(&self.ui, p, self.fit, &mut self.diary, ftp);
                self.ui.set_scene(ui::Scene::Progress);
            }
            (Shown::Settings, _) => {
                let (lower, sensors) = (p.lower, self.sensors());
                self.panel.offer_check(self.can_check());
                self.machine
                    .show(&self.ui, p, self.fit, lower, sensors, connected);
                self.panel.show(
                    &self.ui,
                    self.fit,
                    &self.own,
                    &self.devices,
                    self.filling.on,
                );
                self.ui.set_scene(ui::Scene::Settings);
            }
            (Shown::Check, _) => self.show_check(),
            _ => {
                let keys = self.launch.is_some();
                self.first.show(&self.ui, p, self.fit, gone, keys);
                let own = self.ui.global::<ui::First>();
                own.set_bare(self.launch.as_ref().is_some_and(Launch::is_first));
                own.set_named(self.launch.is_some());
                if let (Shown::Title(gone), Some(title)) = (self.shown, &mut self.title) {
                    title.show(&self.ui, &self.first.chart(p), p, self.fit, gone);
                }
                self.ui.set_scene(ui::Scene::First);
            }
        }
        if !matches!(self.shown, Shown::Title(_)) {
            self.title = None;
        }
        let title = self.ui.global::<ui::Title>();
        title.set_runs(self.title.is_some());
    }

    /// Whether nothing moves until somebody asks for something.
    pub fn rests(&self) -> bool {
        let still = match self.shown {
            Shown::First | Shown::Summary | Shown::Calendar | Shown::Progress | Shown::Settings => {
                true
            }
            // every reading that comes runs along its wire
            Shown::Launch => self.connected() == [false; 3],
            Shown::Check => !self.check_has_rider(),
            Shown::Title(_) | Shown::Leaving(_) | Shown::Ride | Shown::Rising(_) => false,
        };
        still && self.coming.is_none() && self.fetch.is_none() && self.wishes.borrow().is_empty()
    }

    /// Fits the design into the window, if the window is another one than the last time.
    pub(super) fn refit(&mut self) {
        let fit = Fit::new(self.ui.window(), self.screen.places().size);
        if fit != self.fit || self.view == View::default() {
            self.fit = fit;
            self.ui.global::<ui::Tokens>().set_px(fit.px);
            self.screen.fit(fit);
            self.view = self.screen.places().rider(fit, 0.);
            self.layer = Layer::default();
            self.moved = true;
            self.refit_rider();
        }
    }

    /// From which of trainer, cadence and heart rate something comes.
    pub(super) fn connected(&self) -> [bool; 3] {
        let tick = &self.tick;
        [
            (Sensor::Power, tick.power),
            (Sensor::Cadence, tick.cadence),
            (Sensor::Heart, tick.heart),
        ]
        .map(|(sensor, reading)| {
            // on a ride that is not real a sensor is lost beside the devices
            let lost = matches!(self.feed, Feed::Script(_)) && reading.lost.is_some();
            self.devices.connected(sensor) && !lost
        })
    }
}
