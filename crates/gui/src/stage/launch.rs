//! The way through the screen on which the trainer wakes up: from the title or from a workout, and into the ride or away.
use super::{Shown, Stage};
use crate::{feed::event::Sensor, launch::Launch, settings::Ask, ui};
use takeapull_core::text;

impl Stage {
    /// The trainer is asleep, and the workout of the feed is to begin.
    pub(super) fn wait_for_trainer(&mut self) {
        self.shown = Shown::Launch;
        self.now = 0.;
        self.screen.again();
        self.moved = true;
        self.own.look();
        self.judge();
        let tick = self.feed.at(0.);
        self.launch.iter_mut().for_each(|own| own.say(&tick));
        self.listen_to_trainer(0.);
    }

    /// Listens for the trainer, and pedals once it is there.
    pub(super) fn listen_to_trainer(&mut self, seconds: f64) {
        let Some(launch) = &mut self.launch else {
            return;
        };
        let changed = launch.go_on(seconds, &mut self.devices);
        self.tick = self.devices.tell(self.feed.at(0.));
        if launch.is_awake() {
            self.pedal(seconds);
        } else {
            self.moved |= changed;
            self.rest();
        }
    }

    /// Says on the start screen whether this workout can be ridden with this threshold power.
    fn judge(&mut self) {
        let refusal = self.feed.refusal();
        self.launch
            .iter_mut()
            .for_each(|own| own.judge(refusal.as_ref()));
    }

    /// "Start" on the first screen. It leads to the ride, and to the screen on which the trainer wakes up if there is
    /// anything to say or to ask before it: there is no trainer yet, nobody has said what his threshold power is, no ride
    /// can be saved, or this workout cannot be ridden.
    pub(super) fn start(&mut self) {
        self.feed.take(&self.first.front().workout);
        self.own.look();
        let nothing_to_say = self.own.knows_ftp() && self.own.trouble().is_none();
        let begins = nothing_to_say && self.devices.connected(Sensor::Power) && self.begin();
        if !begins {
            self.launch = Some(Launch::new(false, &self.own));
        }
        self.shown = Shown::Leaving(0.);
    }

    /// The ride begins with the sensors that are there. Not if this workout cannot be ridden: then all stays as it is.
    pub(super) fn begin(&mut self) -> bool {
        self.leave_out_silent();
        if self.feed.refusal().is_none() {
            if self.launch.is_some() {
                self.own.accept_ftp();
            }
            // from here to the end of the ride nothing is
            self.own.write();
        }
        let beside = self.beside();
        if let Err(error) = self.feed.begin(self.own.store().cloned(), beside) {
            text::note(format!("This workout cannot be ridden: {error}"));
            self.judge();
            return false;
        }
        self.launch = None;
        self.now = 0.;
        self.screen.again();
        true
    }

    /// What is not there says nothing on the ride.
    pub(super) fn leave_out_silent(&mut self) {
        for sensor in [Sensor::Cadence, Sensor::Heart] {
            if !self.devices.connected(sensor) {
                self.feed.without(sensor);
            }
        }
    }

    /// The threshold power is another one, and so is what the workout asks.
    pub(super) fn change_ftp(&mut self, ask: Ask) {
        self.panel.ask(ask, &mut self.own, &mut self.devices);
        self.feed.measure_by(self.own.ftp());
        self.judge();
    }

    /// To the list of the trainers. The start screen stays behind it.
    pub(super) fn choose_trainer(&mut self) {
        self.go(ui::Room::Settings);
        let open = Ask::Open(Sensor::Power);
        self.panel.ask(open, &mut self.own, &mut self.devices);
    }

    /// From there back to where the trainer wakes up, with the same workout.
    pub(super) fn back_to_trainer(&mut self) {
        let workout = self.feed.workout().clone();
        self.leave_settings();
        self.feed.take(&workout);
        self.wait_for_trainer();
    }

    /// To the workout of today, with what is known of the sensors so far. Whoever only looks around has said nothing of his
    /// threshold power, so the guess is not taken by that.
    pub(super) fn look_around(&mut self) {
        self.launch = None;
        self.feed.take(&self.first.today().workout);
        self.feed.measure_by(self.own.ftp());
        self.renew_first();
        self.shown = Shown::First;
        self.begin_anew();
    }
}
