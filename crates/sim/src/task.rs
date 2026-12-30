//! The model as a tokio task, behind the same channels as a Bluetooth
//! device.

use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use takeapull_core::device::{Absence, AdapterState, Command, DeviceEvent, Heard, Identity};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};

use crate::world::{Fault, Output, SimConfig, SimDevice, World};

/// The channels of one simulated device: the same as a Bluetooth device's.
pub struct SimLink {
    /// Commands to the device. Drop it to shut the device down.
    pub commands: mpsc::UnboundedSender<Command>,
    /// Events from the device. Closed once the device has shut down.
    pub events: mpsc::UnboundedReceiver<DeviceEvent>,
    /// What the device is called now.
    pub found: watch::Receiver<Option<Identity>>,
}

/// A running simulation.
pub struct Sim {
    pub trainer: SimLink,
    /// `None` when [`SimConfig::heart_rate`] is off.
    pub heart_rate: Option<SimLink>,
    /// Ends once every device has shut down.
    pub task: JoinHandle<()>,
}

/// Starts the simulation on tokio's clock, with a link to each device on its
/// way: model time is tokio time since now. To run faster than real time, run
/// it under [`run_scaled`] or a paused tokio clock.
///
/// [`run_scaled`]: crate::run_scaled
pub fn spawn(config: SimConfig) -> Sim {
    let trainer = config.trainer_identity.clone();
    let heart_rate = config
        .heart_rate
        .then(|| config.heart_rate_identity.clone());
    let room = Room::open(vec![config]);
    Sim {
        trainer: room.link(SimDevice::Trainer, trainer, false),
        heart_rate: heart_rate.map(|identity| room.link(SimDevice::HeartRate, identity, false)),
        task: room.task,
    }
}

enum Ask {
    Link(SimDevice, Identity, bool, Far),
    Fault(usize, Fault),
}

/// The device's side of a [`SimLink`].
struct Far {
    commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<DeviceEvent>,
    found: watch::Sender<Option<Identity>>,
}

/// Riders in one room, each with a trainer and maybe a heart-rate sensor,
/// and the computer that hears and links their devices. It runs on tokio's
/// clock, as [`spawn`] does, until it is dropped and every link is shut down.
pub struct Room {
    asks: mpsc::UnboundedSender<Ask>,
    adapter: watch::Receiver<AdapterState>,
    trainers: watch::Receiver<Vec<Heard>>,
    heart_rates: watch::Receiver<Vec<Heard>>,
    task: JoinHandle<()>,
}

/// Lets things happen in a running [`Room`], beside what the riders' scripts
/// have.
#[derive(Clone)]
pub struct Faults(mpsc::WeakUnboundedSender<Ask>);

impl Faults {
    /// `rider` counts from 0, in the order the room was opened with. Nothing
    /// happens when there is no such rider, or no room any more.
    pub fn put(&self, rider: usize, fault: Fault) {
        if let Some(asks) = self.0.upgrade() {
            let _ = asks.send(Ask::Fault(rider, fault));
        }
    }
}

impl Room {
    pub fn open(riders: Vec<SimConfig>) -> Self {
        let (asks, asks_rx) = mpsc::unbounded_channel();
        let (adapter_tx, adapter) = watch::channel(AdapterState::On);
        let (trainers_tx, trainers) = watch::channel(Vec::new());
        let (heart_rates_tx, heart_rates) = watch::channel(Vec::new());
        let running = Running {
            worlds: riders.into_iter().map(World::new).collect(),
            links: Vec::new(),
            adapter: adapter_tx,
            heard: [
                (SimDevice::Trainer, trainers_tx),
                (SimDevice::HeartRate, heart_rates_tx),
            ],
        };
        Self {
            asks,
            adapter,
            trainers,
            heart_rates,
            task: tokio::spawn(running.run(asks_rx)),
        }
    }

    /// The computer's Bluetooth.
    pub fn adapter(&self) -> watch::Receiver<AdapterState> {
        self.adapter.clone()
    }

    /// The devices of one kind that a search hears. One that is linked does
    /// not advertise.
    pub fn heard(&self, device: SimDevice) -> watch::Receiver<Vec<Heard>> {
        match device {
            SimDevice::Trainer => self.trainers.clone(),
            SimDevice::HeartRate => self.heart_rates.clone(),
        }
    }

    pub fn faults(&self) -> Faults {
        Faults(self.asks.downgrade())
    }

    /// Links to a device, found by its id, or else by its name. One that is
    /// not in the room is looked for as long as the link is there. A second
    /// link to the same device takes the place of the first. `may_hold`: a
    /// trainer was left with a load by an earlier one.
    pub fn link(&self, device: SimDevice, wanted: Identity, may_hold: bool) -> SimLink {
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let (events_tx, events) = mpsc::unbounded_channel();
        let (found_tx, found) = watch::channel(None);
        let far = Far {
            commands: commands_rx,
            events: events_tx,
            found: found_tx,
        };
        let _ = self.asks.send(Ask::Link(device, wanted, may_hold, far));
        SimLink {
            commands,
            events,
            found,
        }
    }
}

struct Link {
    rider: usize,
    device: SimDevice,
    far: Far,
    /// Nobody asks for anything any more: it is gone once it has let go.
    closing: bool,
}

struct Running {
    worlds: Vec<World>,
    links: Vec<Link>,
    adapter: watch::Sender<AdapterState>,
    heard: [(SimDevice, watch::Sender<Vec<Heard>>); 2],
}

/// The next command of any link, or `None` with the link that was closed.
/// In the order of the links, so that the same inputs at the same times are
/// always taken in the same order.
async fn next_command(links: &mut [Link]) -> (usize, Option<Command>) {
    poll_fn(|cx| {
        let open = links.iter_mut().enumerate().filter(|(_, l)| !l.closing);
        for (i, link) in open {
            if let Poll::Ready(command) = link.far.commands.poll_recv(cx) {
                return Poll::Ready((i, command));
            }
        }
        Poll::Pending
    })
    .await
}

impl Running {
    async fn run(mut self, mut asks: mpsc::UnboundedReceiver<Ask>) {
        let origin = Instant::now();
        let mut open = true;
        self.publish();
        while open || !self.links.is_empty() {
            let wake = self.worlds.iter().map(World::next_wake).min();
            tokio::select! {
                biased;
                (i, command) = next_command(&mut self.links) => {
                    let Link { rider, device, .. } = self.links[i];
                    let now = self.now(origin, rider);
                    match command {
                        Some(command) => {
                            let outputs = self.worlds[rider].command(now, device, command);
                            self.send(rider, outputs);
                        }
                        // As over Bluetooth, it is released first.
                        None => {
                            self.links[i].closing = true;
                            let release = Command::Release;
                            let outputs = self.worlds[rider].command(now, device, release);
                            self.send(rider, outputs);
                        }
                    }
                }
                ask = asks.recv(), if open => match ask {
                    Some(ask) => self.ask(origin, ask),
                    None => open = false,
                },
                _ = sleep_until(origin + wake.unwrap_or_default()), if wake.is_some() => {
                    for rider in 0..self.worlds.len() {
                        let outputs = self.worlds[rider].advance(wake.unwrap_or_default());
                        self.send(rider, outputs);
                    }
                }
            }
            self.publish();
        }
    }

    /// Model time now, for one rider.
    fn now(&self, origin: Instant, rider: usize) -> Duration {
        Instant::now()
            .saturating_duration_since(origin)
            .max(self.worlds[rider].now())
    }

    fn ask(&mut self, origin: Instant, ask: Ask) {
        match ask {
            Ask::Fault(rider, fault) => {
                if rider < self.worlds.len() {
                    let now = self.now(origin, rider);
                    let outputs = self.worlds[rider].put(now, fault);
                    self.send(rider, outputs);
                }
            }
            Ask::Link(device, wanted, may_hold, far) => {
                let rider = self
                    .who(device, |i| i.id == wanted.id)
                    .or_else(|| self.who(device, |i| i.name.is_some() && i.name == wanted.name))
                    .unwrap_or_else(|| self.elsewhere(device, wanted));
                if let Some(i) = self
                    .links
                    .iter()
                    .position(|l| l.rider == rider && l.device == device)
                {
                    self.worlds[rider].close(device);
                    self.links.remove(i);
                }
                if may_hold {
                    self.worlds[rider].left_with_a_load();
                }
                self.links.push(Link {
                    rider,
                    device,
                    far,
                    closing: false,
                });
                let now = self.now(origin, rider);
                let outputs = self.worlds[rider].open(now, device);
                self.send(rider, outputs);
            }
        }
    }

    fn who(&self, device: SimDevice, is: impl Fn(&Identity) -> bool) -> Option<usize> {
        self.worlds
            .iter()
            .position(|w| w.identity(device).is_some_and(&is))
    }

    /// A rider whose devices are nowhere near.
    fn elsewhere(&mut self, device: SimDevice, wanted: Identity) -> usize {
        let away = |device| Fault::Absent {
            device,
            why: Absence::NotSeen,
        };
        let mut config = SimConfig::default()
            .with(Duration::ZERO, away(SimDevice::Trainer))
            .with(Duration::ZERO, away(SimDevice::HeartRate))
            .with(Duration::ZERO, Fault::Adapter(*self.adapter.borrow()));
        match device {
            SimDevice::Trainer => config.trainer_identity = wanted,
            SimDevice::HeartRate => config.heart_rate_identity = wanted,
        }
        self.worlds.push(World::new(config));
        self.worlds.len() - 1
    }

    fn send(&mut self, rider: usize, outputs: Vec<Output>) {
        for output in outputs {
            let (device, event) = match output {
                Output::Trainer(event) => (SimDevice::Trainer, event),
                Output::HeartRate(event) => (SimDevice::HeartRate, event),
            };
            let link = self
                .links
                .iter()
                .position(|l| l.rider == rider && l.device == device);
            if let Some(i) = link {
                let gone = self.links[i].closing && event == DeviceEvent::Released;
                // Nobody listening is not an error.
                let _ = self.links[i].far.events.send(event);
                if gone {
                    self.worlds[rider].close(device);
                    self.links.remove(i);
                }
            }
        }
    }

    /// The computer's Bluetooth is one for all, and what changed is said.
    fn publish(&mut self) {
        let before = *self.adapter.borrow();
        let changed = self
            .worlds
            .iter()
            .map(World::adapter)
            .find(|a| *a != before);
        if let Some(state) = changed {
            self.adapter.send_replace(state);
            for rider in 0..self.worlds.len() {
                if self.worlds[rider].adapter() != state {
                    let now = self.worlds[rider].now();
                    let outputs = self.worlds[rider].put(now, Fault::Adapter(state));
                    self.send(rider, outputs);
                }
            }
        }
        for link in &self.links {
            let identity = self.worlds[link.rider].identity(link.device);
            set(&link.far.found, identity.cloned());
        }
        for (device, heard) in &self.heard {
            let worlds = self.worlds.iter().enumerate();
            let list = worlds.filter(|(_, w)| w.is_heard(*device));
            let list = list.filter_map(|(rider, w)| {
                Some(Heard {
                    device: w.identity(*device)?.clone(),
                    // The first rider is the nearest.
                    rssi: Some(-50 - 10 * i16::try_from(rider).unwrap_or(4).min(4)),
                })
            });
            set(heard, list.collect());
        }
    }
}

/// Publishes a value if it is another one.
fn set<T: PartialEq>(watch: &watch::Sender<T>, value: T) {
    watch.send_if_modified(|old| {
        let changed = *old != value;
        *old = value;
        changed
    });
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::{Hold, Refusal, Request, Status};
    use tokio::time::timeout;

    use super::*;

    async fn next(link: &mut SimLink) -> Option<DeviceEvent> {
        timeout(Duration::from_secs(60), link.events.recv())
            .await
            .expect("an event within 60 s")
    }

    #[tokio::test(start_paused = true)]
    async fn runs_on_tokio_time_and_shuts_down() {
        let mut sim = spawn(SimConfig::default());
        sim.trainer
            .commands
            .send(Command::SetTargetPower { watts: 200 })
            .unwrap();
        let start = Instant::now();
        let mut statuses = Vec::new();
        let mut readings = 0;
        while start.elapsed() < Duration::from_secs(10) {
            match next(&mut sim.trainer).await.unwrap() {
                DeviceEvent::Status(s) => statuses.push(s),
                DeviceEvent::Reading(_) => readings += 1,
                _ => {}
            }
        }
        assert_eq!(
            statuses,
            [Status::Connecting, Status::Connected, Status::InControl]
        );
        // Readings from 1 s to 10 s at 2 Hz.
        assert_eq!(readings, 19);
        let hr = sim.heart_rate.as_mut().unwrap();
        assert_eq!(
            next(hr).await,
            Some(DeviceEvent::Status(Status::Connecting))
        );

        let Sim {
            trainer,
            heart_rate,
            task,
        } = sim;
        drop(trainer.commands);
        drop(heart_rate.map(|h| h.commands));
        timeout(Duration::from_secs(5), task)
            .await
            .expect("ends at once")
            .unwrap();
        let mut events = trainer.events;
        while events.recv().await.is_some() {}
    }

    /// The trainer's events for a model minute at 600 times real time, with
    /// the time each came, while the reader stalls the thread now and then
    /// for `stall`.
    fn a_scaled_minute(stall: Duration) -> Vec<(Duration, DeviceEvent)> {
        crate::run_scaled(600.0, async move {
            let mut sim = spawn(SimConfig {
                heart_rate: false,
                ..SimConfig::default()
            });
            assert!(sim.heart_rate.is_none());
            sim.trainer
                .commands
                .send(Command::SetTargetPower { watts: 180 })
                .unwrap();
            let start = Instant::now();
            let mut events = Vec::new();
            while start.elapsed() < Duration::from_secs(60) {
                let event = next(&mut sim.trainer).await.unwrap();
                if events.len() % 10 == 0 {
                    // Busy: 5 ms of wall time is 3 s of the ride.
                    std::thread::sleep(stall);
                }
                events.push((start.elapsed(), event));
            }
            drop(sim.trainer.commands);
            sim.task.await.unwrap();
            events
        })
        .unwrap()
    }

    #[test]
    fn a_busy_reader_misses_nothing_on_the_scaled_clock() {
        let wall = std::time::Instant::now();
        let calm = a_scaled_minute(Duration::ZERO);
        // A model minute at 600 times is 100 ms at least.
        assert!(wall.elapsed() >= Duration::from_millis(100));
        let readings = calm
            .iter()
            .filter(|(_, e)| matches!(e, DeviceEvent::Reading(_)))
            .count();
        // Readings from 1 s to 60 s at 2 Hz.
        assert_eq!(readings, 119);
        assert_eq!(a_scaled_minute(Duration::from_millis(5)), calm);
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_is_shut_down_lets_go_first_or_says_that_it_did_not() {
        for ignores in [0, 1] {
            let config = SimConfig {
                heart_rate: false,
                ..SimConfig::default()
            };
            let ignore = Fault::IgnoreCommands { count: ignores };
            let Sim { mut trainer, .. } = spawn(config.with(Duration::from_secs(5), ignore));
            let target = Command::SetTargetPower { watts: 200 };
            trainer.commands.send(target).unwrap();
            until(&mut trainer, DeviceEvent::Holding(Hold::Power(200))).await;
            tokio::time::sleep(Duration::from_secs(8)).await;
            drop(trainer.commands);
            let mut last = Vec::new();
            while let Some(event) = trainer.events.recv().await {
                last.push(event);
            }
            assert_eq!(last.last(), Some(&DeviceEvent::Released));
            // One that does not answer never says that it holds nothing.
            let holds_nothing = last.contains(&DeviceEvent::Holding(Hold::Nothing));
            assert_eq!(holds_nothing, ignores == 0, "{last:?}");
            let refused = DeviceEvent::Refused {
                request: Request::Release,
                reason: Refusal::NoResponse,
            };
            assert_eq!(last.contains(&refused), ignores > 0, "{last:?}");
        }
    }

    fn named(id: &str) -> SimConfig {
        let mut config = SimConfig::default();
        config.trainer_identity.id = id.into();
        config
    }

    async fn until(link: &mut SimLink, wanted: DeviceEvent) {
        while next(link).await.expect("still open") != wanted {}
    }

    #[tokio::test(start_paused = true)]
    async fn a_room_links_and_lets_go_again_and_again() {
        let room = Room::open(vec![named("a"), named("b")]);
        let mut heard = room.heard(SimDevice::Trainer);
        let ids =
            |list: &[Heard]| -> Vec<String> { list.iter().map(|h| h.device.id.clone()).collect() };
        heard
            .wait_for(|list| ids(list) == ["a", "b"])
            .await
            .unwrap();
        let identity = |id: &str| named(id).trainer_identity;
        for id in ["a", "b", "a"] {
            let mut link = room.link(SimDevice::Trainer, identity(id), false);
            until(&mut link, DeviceEvent::Status(Status::Connected)).await;
            assert_eq!(*link.found.borrow(), Some(identity(id)));
            // Linked, it does not advertise.
            assert!(!ids(&heard.borrow()).contains(&id.to_string()));
            drop(link.commands);
            while link.events.recv().await.is_some() {}
        }
        // One that is not here, while Bluetooth is off.
        let mut adapter = room.adapter();
        room.faults().put(1, Fault::Adapter(AdapterState::Off));
        adapter.wait_for(|a| *a == AdapterState::Off).await.unwrap();
        assert!(heard.borrow().is_empty());
        let elsewhere = Identity {
            id: "c".into(),
            name: Some("Another".into()),
        };
        let mut link = room.link(SimDevice::Trainer, elsewhere, false);
        until(&mut link, DeviceEvent::Status(Status::Connecting)).await;
        assert_eq!(*adapter.borrow(), AdapterState::Off);
        room.faults().put(0, Fault::Adapter(AdapterState::On));
        until(&mut link, DeviceEvent::Absent(Absence::NotSeen)).await;
        // The room ends once nobody has it and nothing is linked.
        let Room { task, asks, .. } = room;
        drop((asks, link));
        timeout(Duration::from_secs(20), task)
            .await
            .unwrap()
            .unwrap();
    }
}
