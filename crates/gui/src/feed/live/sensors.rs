//! The sensors that are connected as long as the app runs.
use super::{
    heard::{Air, value},
    pace::{Clock, Crew},
    task::Order,
};
use crate::feed::{
    Reading,
    came::Came,
    devices::{Away, FROM_TRAINER, Found},
    event::Sensor,
};
use std::{cell::RefCell, rc::Rc};
use takeapull_core::{
    device::{Absence, AdapterState, Identity},
    session,
};
use takeapull_ride::{LinkState, SensorState, State};
use takeapull_store::KnownDevice;
use tokio::sync::{mpsc::WeakUnboundedSender, watch};

pub struct Sensors {
    state: watch::Receiver<State>,
    orders: Option<WeakUnboundedSender<Order>>,
    clock: Clock,
    came: Rc<RefCell<Came>>,
    air: Air,
    /// What somebody looks for, and whether somebody waits for what is not there.
    looks: Option<Sensor>,
    waits: bool,
    /// What is in use belongs into the settings.
    kept: bool,
}

/// The device from which this is measured: the cadence comes from the trainer.
const fn device(sensor: Sensor) -> session::Sensor {
    match sensor {
        Sensor::Power | Sensor::Cadence => session::Sensor::Trainer,
        Sensor::Heart => session::Sensor::HeartRate,
    }
}

impl Sensors {
    pub fn new(crew: &Crew, kept: bool) -> Self {
        Self {
            state: crew.state.clone(),
            orders: crew.orders(),
            clock: crew.clock.clone(),
            came: crew.came.clone(),
            air: Air::default(),
            looks: None,
            waits: false,
            kept,
        }
    }

    fn ask(&self, order: Order) {
        let orders = self.orders.as_ref();
        if let Some(orders) = orders.and_then(WeakUnboundedSender::upgrade) {
            // an app that closes needs nothing more
            let _ = orders.send(order);
        }
    }

    /// Listens to what has come since the last time. The seconds go by on the clock of the connections.
    pub fn go_on(&mut self, _seconds: f64) {
        self.air.listen(&self.clock, &self.state.borrow());
    }

    pub fn now(&self) -> f64 {
        self.clock.now()
    }

    pub fn bluetooth(&self) -> AdapterState {
        self.state.borrow().bluetooth
    }

    /// Why nothing comes from a trainer.
    pub fn away(&self) -> Away {
        let own = &self.state.borrow().trainer;
        match (&own.device, own.absence) {
            // of two with its name nobody can tell which one it is
            (_, Some(Absence::Ambiguous)) => Away::Unchosen,
            (None, _) if own.undecided || own.link == LinkState::None => Away::Unchosen,
            (Some(_), Some(Absence::NoAnswer)) => Away::Held,
            _ => Away::Asleep,
        }
    }

    /// Somebody waits for what is not there, or no longer.
    pub fn wait(&mut self, waits: bool) {
        if self.waits != waits {
            self.waits = waits;
            self.ask(Order::Wait(waits));
        }
    }

    /// Looks now for what is not there.
    pub fn hurry(&self) {
        if !self.waits {
            self.ask(Order::Wait(true));
            self.ask(Order::Wait(false));
        }
    }

    /// The name of the one in use.
    pub fn own(&self, sensor: Sensor) -> Option<String> {
        if sensor == Sensor::Cadence {
            return Some(FROM_TRAINER.into());
        }
        let state = self.state.borrow();
        let own = state.sensor(device(sensor)).device.as_ref()?;
        Some(name(own, sensor))
    }

    /// Whether something comes from the one in use.
    pub fn connected(&self, sensor: Sensor) -> bool {
        let state = self.state.borrow();
        let own = state.sensor(device(sensor));
        let sends = sensor != Sensor::Cadence || own.live.cadence_rpm.is_some();
        own.link == LinkState::Connected && sends
    }

    pub fn reading(&self, sensor: Sensor) -> Reading {
        if self.connected(sensor) {
            self.air.reading(sensor, self.now())
        } else {
            Reading::NEVER
        }
    }

    /// When the last readings came.
    pub fn came(&self) -> Came {
        self.came.borrow().clone()
    }

    pub fn look(&mut self, sensor: Option<Sensor>) {
        if self.looks != sensor {
            self.looks = sensor;
            self.ask(Order::Look(sensor.map(device)));
        }
    }

    /// What is nearby, and the one in use in any case.
    pub fn found(&self, sensor: Sensor, _seconds: f64) -> Vec<Found> {
        let state = self.state.borrow();
        let SensorState {
            device,
            live,
            nearby,
            ..
        } = state.sensor(device(sensor));
        let found = |own: &Identity, live| Found {
            id: own.id.clone(),
            name: name(own, sensor),
            value: value(sensor, live, &self.clock),
            own: device.as_ref().is_some_and(|used| used.id == own.id),
        };
        let silent = device.iter();
        let silent = silent.filter(|own| nearby.iter().all(|near| near.device.id != own.id));
        let silent = silent.map(|own| found(own, live));
        let nearby = nearby.iter().map(|own| found(&own.device, &own.live));
        silent.chain(nearby).collect()
    }

    pub fn take(&mut self, sensor: Sensor, own: &Found) {
        let identity = Identity {
            id: own.id.clone(),
            name: Some(own.name.clone()),
        };
        self.ask(Order::Choose(device(sensor), identity));
    }

    pub fn forget(&mut self, sensor: Sensor) {
        self.ask(Order::Forget(device(sensor)));
    }

    /// What is in use, if that belongs into the settings.
    pub fn in_use(&self) -> Option<[Option<KnownDevice>; 2]> {
        let state = self.state.borrow();
        let own = [&state.trainer, &state.heart_rate].map(|own| {
            let Identity { id, name } = own.device.clone()?;
            Some(KnownDevice::new(id, name))
        });
        self.kept.then_some(own)
    }
}

/// What a device calls itself.
fn name(own: &Identity, sensor: Sensor) -> String {
    let nameless = || match sensor {
        Sensor::Power | Sensor::Cadence => "Trainer".into(),
        Sensor::Heart => "Strap".into(),
    };
    let name = own.name.clone().filter(|own| !own.trim().is_empty());
    name.unwrap_or_else(nameless)
}
