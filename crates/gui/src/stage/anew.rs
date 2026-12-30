//! The key that lets somebody without a trainer ride on the simulator, and the one that leads back to a trainer.
use super::{Launch, Shown, Stage};
use crate::{
    anew::{Heard, Way},
    feed::devices::Away,
    ui,
    words::NOTHING,
};
use slint::ComponentHandle;
use takeapull_core::{device::AdapterState, workout::Workout};
use takeapull_store::Shelf;

/// How it stands with the other window.
#[derive(Default)]
pub(super) enum Anew {
    #[default]
    Not,
    /// Somebody has asked for it, and the window of this app has not heard of that yet.
    Asked(Way),
    Opens,
    /// It did not come, and it was asked for on this screen.
    Failed(Heard, Shown),
}

impl Stage {
    /// Whether the rider here is made up.
    pub(super) fn is_simulated(&self) -> bool {
        self.feed.source().simulated
    }

    /// This window was opened from another one, for somebody who wants to try a ride: his workout is to begin.
    pub fn go_to_start(&mut self) {
        if self.is_simulated() && self.shown == Shown::First {
            self.launch = Some(Launch::new(false, &self.own));
            self.wait_for_trainer();
            self.show();
        }
    }

    /// The simulated trainer and the strap have no numbers on the screen yet. They come by themselves.
    pub fn waits_for_simulated(&self) -> bool {
        let riding = self.ui.global::<ui::Riding>();
        let numbers = [riding.get_power(), riding.get_cadence(), riding.get_heart()];
        let is_there = self.ui.global::<ui::Launch>().get_awake()
            && numbers.iter().all(|own| own.text != NOTHING);
        self.is_simulated() && self.shown == Shown::Launch && !is_there
    }

    /// Whether whoever waits here may have no trainer. Nobody has ridden here, no trainer is known, and none answers. A
    /// picture without a folder shows what somebody sees who rides.
    fn offers_simulator(&self) -> bool {
        let is_new = self.launch.as_ref().is_some_and(Launch::is_unridden);
        let is_deaf = !matches!(
            self.devices.bluetooth(),
            AdapterState::On | AdapterState::Unknown
        );
        self.shown == Shown::Launch
            && is_new
            && !self.is_simulated()
            && !self.own.is_paper()
            && self.own.known().trainer.is_none()
            && !self.devices.connected(crate::feed::event::Sensor::Power)
            && (is_deaf || self.devices.away() == Away::Asleep)
    }

    /// The key was pressed. Not on the ride, which nobody leaves by a slip.
    pub(super) fn ask_for_other_window(&mut self) {
        if self.waits_for_other_window() {
            return;
        }
        let way = match self.shown {
            _ if self.offers_simulator() => Way::ToSimulator {
                workout: self.chosen().and_then(|own| self.name_of(own)),
                rider: self.own.settings().rider,
                ftp_w: self.own.settings().ftp_w,
            },
            Shown::Title(_) | Shown::Leaving(_) | Shown::Ride | Shown::Rising(_) => return,
            _ if self.is_simulated() => Way::ToOwnTrainer,
            _ => return,
        };
        self.anew = Anew::Asked(way);
    }

    /// The workout in front, if somebody has chosen or planned it. The simulator has a ride of its own for everybody else.
    fn chosen(&self) -> Option<&Workout> {
        let is_chosen = self.asked.is_some() || !self.first.is_unasked();
        is_chosen.then(|| self.feed.workout())
    }

    /// What `--workout` finds it by: its name in the open library, or the path of a file of the rider's own.
    fn name_of(&self, workout: &Workout) -> Option<String> {
        let id = workout.id();
        let mut all = self.diary.library().iter();
        let own = all.find(|own| own.workout.id() == id)?;
        match &own.shelf {
            Shelf::Generated => Some(own.key.clone()),
            Shelf::Imported(file) => {
                let file = std::path::absolute(file).ok()?;
                file.to_str().map(Into::into)
            }
        }
    }

    /// Where another window of the app is to lead. Said once.
    pub fn wants_other_window(&mut self) -> Option<Way> {
        match std::mem::take(&mut self.anew) {
            Anew::Asked(way) => {
                self.anew = Anew::Opens;
                Some(way)
            }
            own => {
                self.anew = own;
                None
            }
        }
    }

    /// It is on its way, and until it is there nothing begins here.
    pub(super) fn waits_for_other_window(&self) -> bool {
        matches!(self.anew, Anew::Asked(_) | Anew::Opens)
    }

    /// It did not come, and this window stays.
    pub fn stay_without_other_window(&mut self, heard: Heard) {
        self.anew = Anew::Failed(heard, self.shown);
    }

    pub(super) fn show_anew(&mut self) {
        // whoever has gone on does not need to know any more
        if matches!(self.anew, Anew::Failed(_, on) if on != self.shown) {
            self.anew = Anew::Not;
        }
        let is_taken = match self.anew {
            Anew::Failed(heard, _) => Some(heard == Heard::Taken),
            _ => None,
        };
        let trouble = match (self.is_simulated(), self.shown, is_taken) {
            (_, _, None) => "",
            (false, _, Some(true)) => "The simulator is already open",
            (false, _, Some(false)) => "The simulator did not open",
            // there it is not beside the key
            (true, Shown::Launch, Some(true)) => "The window for your trainer is already open",
            (true, Shown::Launch, Some(false)) => "The window for your trainer did not open",
            (true, _, Some(true)) => "Already open",
            (true, _, Some(false)) => "Did not open",
        };
        let own = self.ui.global::<ui::Anew>();
        own.set_simulated(self.is_simulated());
        own.set_offers(self.offers_simulator());
        own.set_opens(self.waits_for_other_window());
        own.set_trouble(trouble.into());
    }
}
