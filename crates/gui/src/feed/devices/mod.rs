//! The sensors of the rider, and what else answers nearby.
pub mod given;
pub mod scripted;

use super::{Reading, Tick, event::Sensor, live::sensors::Sensors};
use scripted::Scripted;
use takeapull_core::device::AdapterState;
use takeapull_store::KnownDevice;

/// Where the cadence comes from.
pub const FROM_TRAINER: &str = "From the trainer";
/// So many can be chosen from.
const MOST: usize = 3;

/// What somebody sees who looks for a sensor.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// By this it is chosen.
    pub id: String,
    pub name: String,
    /// What it measures now.
    pub value: Option<f64>,
    /// It is the one in use.
    pub own: bool,
}

/// Why nothing comes from a trainer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Away {
    /// It is not on the air. It may sleep, or belong to another app at the moment: nobody can tell.
    Asleep,
    /// It is on the air and does not let itself be connected.
    Held,
    /// None is in use, and none is taken by itself: the rider has to choose.
    Unchosen,
}

pub enum Devices {
    /// Those of the script. None of them is real.
    Script(Box<Scripted>),
    /// Those that are connected as long as the app runs.
    Live(Box<Sensors>),
}

/// The same question to either of them.
macro_rules! either {
    ($own:expr, $devices:ident => $answer:expr) => {
        match $own {
            Devices::Script($devices) => $answer,
            Devices::Live($devices) => $answer,
        }
    };
}

impl Devices {
    /// The time goes on by so many seconds.
    pub fn go_on(&mut self, seconds: f64) {
        either!(self, own => own.go_on(seconds));
    }

    /// How many seconds are over.
    pub fn now(&self) -> f64 {
        either!(self, own => own.now())
    }

    pub fn bluetooth(&self) -> AdapterState {
        either!(self, own => own.bluetooth())
    }

    /// Whether anything can be heard. As long as nobody knows, nothing else is said.
    pub fn hears(&self) -> bool {
        matches!(self.bluetooth(), AdapterState::On | AdapterState::Unknown)
    }

    /// Why nothing comes from a trainer, if nothing does.
    pub fn away(&self) -> Away {
        either!(self, own => own.away())
    }

    /// The name of the one in use.
    pub fn own(&self, sensor: Sensor) -> Option<String> {
        match self {
            Self::Script(own) => own.own(sensor).map(Into::into),
            Self::Live(own) => own.own(sensor),
        }
    }

    /// Whether something comes from the one in use.
    pub fn connected(&self, sensor: Sensor) -> bool {
        either!(self, own => own.connected(sensor))
    }

    /// What comes from the one in use, as on a ride.
    pub fn reading(&self, sensor: Sensor) -> Reading {
        either!(self, own => own.reading(sensor))
    }

    /// Takes what there is no doubt about: the trainer whose pedals turn, and the only strap that answers after a while.
    /// Somebody has listened for so many seconds. The connections do that by themselves.
    pub fn take_known(&mut self, seconds: f64) {
        if let Self::Script(own) = self {
            own.take_known(seconds);
        }
    }

    /// Somebody waits for what is not there, or no longer: as long as that lasts it is looked for without a rest.
    pub fn wait(&mut self, waits: bool) {
        if let Self::Live(own) = self {
            own.wait(waits);
        }
    }

    /// Looks now for what is not there.
    pub fn hurry(&mut self) {
        if let Self::Live(own) = self {
            own.hurry();
        }
    }

    /// Somebody looks for a sensor, or no longer for any.
    pub fn look(&mut self, sensor: Option<Sensor>) {
        if let Self::Live(own) = self {
            own.look(sensor);
        }
    }

    /// What has answered somebody who has looked for so many seconds, and the one in use in any case.
    pub fn found(&self, sensor: Sensor, seconds: f64) -> Vec<Found> {
        either!(self, own => own.found(sensor, seconds))
    }

    /// This one from now on.
    pub fn take(&mut self, sensor: Sensor, own: &Found) {
        match self {
            Self::Script(devices) => devices.take(sensor, &own.name),
            Self::Live(devices) => devices.take(sensor, own),
        }
    }

    /// No longer the one in use. After that none is taken by itself.
    pub fn forget(&mut self, sensor: Sensor) {
        either!(self, own => own.forget(sensor));
    }

    /// The trainer and the strap in use, for the settings. Those of the script have no place there.
    pub fn in_use(&self) -> Option<[Option<KnownDevice>; 2]> {
        match self {
            Self::Script(_) => None,
            Self::Live(own) => own.in_use(),
        }
    }

    /// The ride before its first second, with what the sensors say now.
    pub fn tell(&self, before: Tick) -> Tick {
        Tick {
            seconds: self.now(),
            power: self.reading(Sensor::Power),
            cadence: self.reading(Sensor::Cadence),
            heart: self.reading(Sensor::Heart),
            came: either!(self, own => own.came()),
            cadence_before: Default::default(),
            heart_before: Default::default(),
            ..before
        }
    }
}
