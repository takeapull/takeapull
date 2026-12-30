//! The trainer and the heart-rate sensor of an app that stays open: linked
//! from its start to its end, and lent to one ride after another.
//!
//! ```text
//! Connections::simulator    cannot reach Bluetooth
//! Connections::bluetooth    an app, with the devices it knows
//! Connections::find         a command, with the devices it was told
//!   state     ──▶  Bluetooth, each sensor, its readings: a watch, no polling
//!   search    ◀──  somebody waits for what is not there
//!   look      ◀──  somebody looks at the list of what is nearby
//!   choose, forget
//!   ride      ◀──  a plan and a recorder; a Ride comes back
//!   check     ◀──  a plan; a Check comes back
//! Connections::close        stops, releases and disconnects
//! ```
//!
//! A known device is looked for as long as the app runs, and linked again
//! whenever it is lost. Outside a ride it is only listened to. A ride asks
//! the trainer for control with its first target. When the ride is over the
//! trainer is stopped and gives control back, and the link stays.
//!
//! A trainer that has not confirmed it may still brake. That doubt is about the
//! trainer and not about its link: it stays when the rider forgets the trainer
//! or takes another one, until that trainer has confirmed. As long as it is
//! linked, the doubt is younger than [`DOUBT_FOR`] and no ride is there to take
//! control, it is asked to stop and to let go, again and again with a pause
//! between, and once more when the app closes. Later than that another app may be
//! using it: then only one that has answered nothing since is asked. One that
//! another app has taken over is left alone until its next link. The doubt itself
//! is told until [`TOLD_FOR`] after the ride.
//!
//! The doubt outlives the app as well, with whoever keeps it: [`Kept`]. The
//! connections that are opened next go on with it as if it had been theirs. They
//! say so from the start, and make no link for some seconds first: the system may
//! still have the one that was closed to make it let go.
//!
//! Then the devices of the ride are asked for their make, each of them once in
//! a run of the app. It is the only moment for that: some never answer and take
//! their link with them. So nobody asks one that has not let go or whose link
//! is gone, and nobody asks when the app closes. Later rides know what was
//! said. A trainer that is the heart-rate sensor as well has one link for both,
//! and nothing gets through to it after a question that it does not answer: as
//! the sensor it is not asked either before the trainer has let go.
//!
//! A check has the trainer for itself: it drops the link and makes new ones, so
//! it cannot be lent one as a ride is. The trainer is let go of, and the check
//! gets it once that link is gone. Until the check has closed its own, nothing
//! here looks for that trainer, links to it or takes another one. Then it is
//! linked again as the same device, whatever has come of the check, and a load
//! that it may still have is a doubt like that of a ride. The heart-rate sensor
//! stays linked and goes on as before: a check does not look at it. If the
//! trainer passes the heart rate on, that link goes with it and comes back with
//! it.
//!
//! Without a known trainer the one whose pedals turn is taken by itself, and
//! without a known heart-rate sensor the only one that answers, though not one
//! that turns up in the middle of a ride. Once the pedals of two trainers have
//! turned at the same time the rider chooses, and of several heart-rate
//! sensors none is taken: one may be somebody else's.
//!
//! The radio rests when nobody waits for a device. [`SEARCH_FOR`] after the
//! last reason to expect one, no first device is searched any more, and a
//! known one is tried at growing intervals. Such a reason is the start of the
//! app, Bluetooth that comes on, the start and the end of a ride, a link that
//! drops and a device that was chosen. There is no rest while a client holds
//! what [`Connections::search`] or [`Connections::look`] gave it.

use std::collections::{HashMap, HashSet};
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use takeapull_ble::device::{self, DeviceKind, Often, Taps, TraceSender};
#[cfg(any(test, feature = "in-memory"))]
use takeapull_ble::memory::Memory;
use takeapull_ble::probe::Bluetooth;
use takeapull_ble::search::Rule;
use takeapull_core::device::{
    Absence, AdapterState, Capabilities, Command, Details, DeviceEvent, Heard, Hold, Identity,
    Notice, Reading, Refusal, Status,
};
use takeapull_core::session::{self, Sensor, SessionSink};
use takeapull_core::workout::WorkoutError;
use takeapull_engine::{DeviceLink, READING_HOLD};
use takeapull_sim::{Faults, Room, SimConfig, SimDevice};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};

use crate::check::{Check, CheckPlan, Emulated, Free, Habit, Linker, Loan, Texts, over_the_air};
use crate::devices::{
    self, AtHand, Closing, DeviceChoice, Last, OpenError, OpenProgress, ShutdownError,
};
use crate::doubt::{Keeper, Kept, Load, Since};
use crate::ride::{Ride, RidePlan};

/// How many devices a list shows.
pub const NEARBY: usize = 3;
/// How long a list waits before it puts the strongest signals first.
pub const LOOK_SETTLE: Duration = Duration::from_secs(2);
/// How long there has to be nothing new nearby before a device is taken by
/// itself.
pub const TAKE_AFTER: Duration = Duration::from_secs(3);
/// How long there is no rest for the radio while a device is not there.
pub const SEARCH_FOR: Duration = Duration::from_secs(120);
/// How long nobody looks at an old doubt while nothing else happens.
const LOOKS_AGAIN: Duration = Duration::from_secs(60);
/// So long a trainer that did not let go is left in peace before it is asked
/// again, at first and at most.
const PEACE: Duration = Duration::from_secs(2);
const MAX_PEACE: Duration = Duration::from_secs(10);
/// The devices the rider has used before, as the settings keep them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    pub trainer: Option<Identity>,
    pub heart_rate: Option<Identity>,
}

/// Everything there is to see. It changes with every reading.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub bluetooth: AdapterState,
    pub trainer: SensorState,
    pub heart_rate: SensorState,
}

impl State {
    pub fn sensor(&self, sensor: Sensor) -> &SensorState {
        match sensor {
            Sensor::Trainer => &self.trainer,
            Sensor::HeartRate => &self.heart_rate,
        }
    }
}

/// Where a sensor stands.
#[derive(Debug, Clone, PartialEq)]
pub struct SensorState {
    /// The device in use. A client keeps it in the settings whenever it
    /// changes: one is taken or forgotten, or comes back under a new id.
    /// Local only. On the simulator it is a simulated one.
    pub device: Option<Identity>,
    pub link: LinkState,
    /// When `link` last changed.
    pub since: Instant,
    /// Why it cannot be linked, while it cannot; known some 10 s after it was
    /// first tried. The search goes on.
    pub absence: Option<Absence>,
    pub live: Live,
    /// What is nearby, while somebody looks ([`Connections::look`]) and while
    /// a first device is searched: the strongest signal first, at most
    /// [`NEARBY`]. A device keeps its place while somebody looks.
    pub nearby: Vec<Nearby>,
    /// The pedals of more than one trainer have turned at the same time, and
    /// none is in use yet. The rider has to choose, also when all but one
    /// stop: whoever steps off to do so must not get the neighbour's.
    pub undecided: bool,
    /// A trainer may still hold a target of ours, the one in use or one before
    /// it: it did not confirm that it let go, or its link went while it held
    /// one. `false` again once it has confirmed it, or a ride has it under
    /// control again, or an hour after the ride. During a ride that
    /// says nothing of its end. `true` from the start if an app before this one
    /// has left a trainer so.
    pub unsure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkState {
    /// There is no device, and none is searched: it was forgotten, or the
    /// radio rests.
    None,
    /// The device has not been linked yet in this run of the app; or there
    /// is none, and a first one is searched.
    Searching,
    Connected,
    /// The link dropped. It is linked again by itself.
    Lost,
    /// A check has the device, or is about to: [`Connections::check`]. It is
    /// linked again by itself once that is over.
    Checked,
}

/// The last reading of each quantity since the link came up, and when it
/// came. A message with the same value again has a new time.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Live {
    pub power_w: Option<(Instant, i32)>,
    pub cadence_rpm: Option<(Instant, f64)>,
    pub heart_rate_bpm: Option<(Instant, u16)>,
}

impl Live {
    fn take(&mut self, now: Instant, reading: &Reading) {
        let at = |own| (now, own);
        self.power_w = reading.power_w.map(at).or(self.power_w);
        let cadence = reading.cadence_rpm.map(|own| (now, own));
        self.cadence_rpm = cadence.or(self.cadence_rpm);
        let bpm = reading.heart_rate.as_ref().map(|own| (now, own.bpm));
        self.heart_rate_bpm = bpm.or(self.heart_rate_bpm);
    }
}

/// A device in the list, with what it measures now.
#[derive(Debug, Clone, PartialEq)]
pub struct Nearby {
    pub device: Identity,
    pub live: Live,
    /// The pedals of this trainer turn.
    pub pedalling: bool,
}

/// Somebody waits for a device or looks at a list. Drop it when that is over.
pub struct Looking {
    /// Of which sensor the list is.
    list: Option<Sensor>,
    asks: mpsc::WeakUnboundedSender<Ask>,
}

impl Drop for Looking {
    fn drop(&mut self) {
        if let Some(asks) = self.asks.upgrade() {
            let _ = asks.send(Ask::LookAway(self.list));
        }
    }
}

enum Ask {
    Look(Option<Sensor>),
    LookAway(Option<Sensor>),
    Choose(Sensor, Identity),
    Forget(Sensor),
    Lend(Sensor, Lent),
    /// `Some`: the way to the trainer that is checked in place of the one in
    /// use.
    Check(Option<Linker>, Lending),
    /// The rider has felt that nothing is on the brake of the trainer that was
    /// checked last.
    Felt,
}

/// The far side of a [`Loan`].
struct Lending {
    free: oneshot::Sender<Free>,
    stays: watch::Sender<()>,
    word: mpsc::UnboundedReceiver<DeviceEvent>,
}

/// The connections of a running app. See the module documentation.
///
/// Dropping it shuts the devices down too, but only [`Connections::close`]
/// waits until the trainer has let go: a process has to live that long.
pub struct Connections {
    asks: mpsc::UnboundedSender<Ask>,
    state: watch::Receiver<State>,
    task: JoinHandle<Closing>,
    source: session::Source,
    /// The devices are those of a [`Room`], which has none to check.
    is_room: bool,
}

impl Connections {
    /// On simulated riders, the nearest first, whose devices are the ones
    /// around. Nothing here touches Bluetooth. Call it inside a tokio
    /// runtime: its clock is that of the simulation, so under a paused one an
    /// hour takes a moment. The handle lets things happen on the way: a
    /// trainer that falls asleep, pedals that stop.
    pub fn simulator(riders: Vec<SimConfig>, known: Known) -> (Self, Faults) {
        Self::simulator_after(riders, known, None)
    }

    /// The same, after somebody who may have left a trainer in doubt. `kept`: as
    /// in [`Connections::bluetooth`], and never those of real trainers.
    pub fn simulator_after(riders: Vec<SimConfig>, known: Known, kept: Kept) -> (Self, Faults) {
        let room = Room::open(riders);
        let faults = room.faults();
        let known = [known.trainer, known.heart_rate].map(|own| own.map(remembered));
        let hub = Hub::new(Source::Simulator(room), known, true, Keeper::open(kept));
        (Self::open(hub, session::Source::Simulator), faults)
    }

    /// On the devices around this computer. Call it inside a tokio runtime. It
    /// returns at once, whether Bluetooth is on, allowed and there or not:
    /// [`State::bluetooth`] says so, and the rest waits for it. On macOS the
    /// first use shows the question of the system: it comes when `ready` is
    /// over, and before that nothing is looked for.
    ///
    /// `kept`: where it is written down which trainer may still brake, by this
    /// app and by whoever had it before. `None`: nobody will know.
    ///
    /// `trace` gets what the links do, for a hardware test. It names the role
    /// of a device, never its name or id: every trainer of a list is the
    /// trainer there. It closes when all of them are gone.
    pub fn bluetooth(
        known: Known,
        kept: Kept,
        trace: Option<TraceSender>,
        ready: impl Future<Output = ()> + Send + 'static,
    ) -> Self {
        let source = Source::Bluetooth(Bluetooth::keep(ready), trace);
        let known = [known.trainer, known.heart_rate].map(|own| own.map(remembered));
        let hub = Hub::new(source, known, true, Keeper::open(kept));
        Self::open(hub, session::Source::Native)
    }

    /// On the devices that the rider named or used before, for a client that
    /// has no use for a ride without them: it waits until Bluetooth is on and
    /// the trainer is found. A heart-rate sensor that is not around yet joins
    /// when it appears; until then [`SensorState::device`] calls it as the
    /// rider did. None is taken by itself.
    ///
    /// The search at launch is the first in `trace`. `kept`: as in
    /// [`Connections::bluetooth`]. Whether a trainer may still brake is known
    /// before that search: [`in_doubt`].
    ///
    /// [`in_doubt`]: crate::in_doubt
    pub async fn find(
        choice: DeviceChoice,
        kept: Kept,
        trace: Option<TraceSender>,
        progress: impl FnMut(OpenProgress),
    ) -> Result<Self, OpenError> {
        let keeper = Keeper::open(kept);
        let left = keeper.all().keys().cloned().collect();
        let AtHand {
            bluetooth,
            trainer,
            heart_rate,
        } = devices::find(choice, left, trace.as_ref(), progress).await?;
        let heart_rate = heart_rate.map(|strap| match strap {
            Ok(device) => remembered(device.identity()),
            Err(wanted) => {
                let rule = wanted.rule();
                let (id, name) = (wanted.query, wanted.name);
                (Identity { id, name }, rule)
            }
        });
        let wanted = [Some(remembered(trainer.identity())), heart_rate];
        let hub = Hub::new(Source::Bluetooth(bluetooth, trace), wanted, false, keeper);
        Ok(Self::open(hub, session::Source::Native))
    }

    /// On a trainer and a heart-rate sensor in memory: see
    /// [`crate::in_memory`].
    #[cfg(any(test, feature = "in-memory"))]
    pub(crate) fn in_memory(devices: [Memory; 2], kept: Kept) -> Self {
        let known = [&devices[0], &devices[1]].map(|own| Some(remembered(own.identity.clone())));
        let source = Source::Memory(Box::new(devices));
        let hub = Hub::new(source, known, false, Keeper::open(kept));
        Self::open(hub, session::Source::Simulator)
    }

    fn open(hub: Hub, source: session::Source) -> Self {
        let (asks, asks_rx) = mpsc::unbounded_channel();
        let (state_tx, state) = watch::channel(hub.view());
        let is_room = matches!(hub.source, Source::Simulator(_));
        Self {
            asks,
            state,
            task: tokio::spawn(hub.run(asks_rx, state_tx)),
            source,
            is_room,
        }
    }

    /// The state now, and a way to wait for its next change. Looking at it
    /// takes no work from the connections.
    pub fn state(&self) -> watch::Receiver<State> {
        self.state.clone()
    }

    /// Looks at once for every device that is not there: the rider is at the
    /// screen that waits for it. The radio does not rest until the guard is
    /// dropped, and in any case not for [`SEARCH_FOR`].
    pub fn search(&self) -> Looking {
        self.look_at(None)
    }

    /// Fills [`SensorState::nearby`] until the guard is dropped. To show what
    /// a device measures it has to be linked: while somebody looks, up to
    /// [`NEARBY`] devices are, and their owners cannot use them.
    pub fn look(&self, sensor: Sensor) -> Looking {
        self.look_at(Some(sensor))
    }

    fn look_at(&self, list: Option<Sensor>) -> Looking {
        let _ = self.asks.send(Ask::Look(list));
        Looking {
            list,
            asks: self.asks.downgrade(),
        }
    }

    /// Uses this device from now on. The one before is stopped, released and
    /// disconnected. A ride under way pauses until the new one is there.
    pub fn choose(&self, sensor: Sensor, device: Identity) {
        let _ = self.asks.send(Ask::Choose(sensor, device));
    }

    /// Uses no device from now on. After this none is taken by itself
    /// either, until the next start of the app without a known one.
    pub fn forget(&self, sensor: Sensor) {
        let _ = self.asks.send(Ask::Forget(sensor));
    }

    /// Starts a ride on the devices, whether they are connected yet or not.
    /// Once it is over, `Ended::devices` waits until the trainer has given
    /// control back; the links stay.
    ///
    /// The next ride can be started at once: it gets the trainer as soon as
    /// the one before has let go of it.
    pub fn ride<S>(&self, plan: RidePlan, sink: S) -> Result<Ride<S>, WorkoutError>
    where
        S: SessionSink + Send + 'static,
    {
        let lend = |sensor| {
            let (commands, commands_rx) = mpsc::unbounded_channel();
            let (events_tx, events) = mpsc::unbounded_channel();
            let lent = Lent::new(commands_rx, events_tx);
            let _ = self.asks.send(Ask::Lend(sensor, lent));
            DeviceLink { commands, events }
        };
        let devices = (lend(Sensor::Trainer), lend(Sensor::HeartRate));
        Ride::new(plan, devices, self.source, sink)
    }

    /// Checks the trainer in use, linked or not. `None` if there is none.
    ///
    /// The check begins at once and shows that it is linking; the trainer is let
    /// go of meanwhile. It gets the trainer once no other link to it is left, and
    /// [`State::trainer`] stands at [`LinkState::Checked`] until its own is gone
    /// as well. Then the trainer is linked again, however the check has ended:
    /// done, stopped, dropped, failed, or without having found it. The device in
    /// use stays the same all the time. Another one that is chosen meanwhile is
    /// linked after the check.
    ///
    /// Not during a ride: the check would wait for its end, though not for long,
    /// and then fail. After one it waits until the trainer has been let go of, and
    /// knows nothing of the load that the ride takes away meanwhile. A ride that
    /// is started during a check gets the trainer after it.
    ///
    /// Closing the connections ends the check and waits until the trainer has
    /// let go, by the same [`Closing`] as after a ride. What the trainer has not
    /// confirmed is told there, in [`SensorState::unsure`] and in what the check
    /// has found.
    ///
    /// On the simulator a trainer that is [`Habit::Good`] is checked in place of
    /// the one in use, with a rider who does what the check says.
    pub fn check(&self, plan: CheckPlan) -> Option<Check> {
        match self.is_room {
            true => self.check_like(plan, Habit::Good),
            false => self.check_by(plan, None),
        }
    }

    /// The same on the simulator, for a trainer with something wrong. `None` on
    /// real devices too.
    pub fn check_like(&self, plan: CheckPlan, like: Habit) -> Option<Check> {
        if !self.is_room {
            return None;
        }
        let trainer = Emulated::start(like, Texts::default(), 1);
        let memory = trainer.memory();
        let check = self.check_by(plan, Some(Box::new(move |taps| memory.trainer(taps))))?;
        check.is_ridden_on(trainer);
        Some(check)
    }

    /// What the rider says after a check whether the pedals turn easily:
    /// [`Findings::turns_easily`]. Yes ends every warning of the trainer that was
    /// checked, in [`SensorState::unsure`], in the record for the next program and
    /// at the end of the app: legs that have tried it count more than a missing
    /// confirmation. The app may still ask the trainer once more to let go, and
    /// nobody hears of that. No, and an answer that is not there, change nothing.
    ///
    /// It holds until a ride or another check asks something of the trainer. What
    /// is not known of another trainer stays as it is.
    ///
    /// [`Findings::turns_easily`]: crate::check::Findings::turns_easily
    pub fn turns_easily(&self, answer: Option<bool>) {
        if answer == Some(true) {
            let _ = self.asks.send(Ask::Felt);
        }
    }

    fn check_by(&self, plan: CheckPlan, link: Option<Linker>) -> Option<Check> {
        let is_unsure = {
            let state = self.state.borrow();
            state.trainer.device.as_ref()?;
            state.trainer.unsure
        };
        let (free_tx, free) = oneshot::channel();
        let (stays_tx, stays) = watch::channel(());
        let (word_tx, word) = mpsc::unbounded_channel();
        let lending = Lending {
            free: free_tx,
            stays: stays_tx,
            word,
        };
        let _ = self.asks.send(Ask::Check(link, lending));
        let loan = Loan {
            is_unsure,
            free,
            stays,
            word: word_tx,
        };
        let simulated = self.source == session::Source::Simulator;
        Some(Check::lent(loan, plan, simulated))
    }

    /// Stops and releases the trainer, disconnects every device and waits
    /// until they are gone, for at most [`SHUTDOWN_WAIT`]. A ride under way
    /// loses its devices: end it first. A check under way ends by itself.
    ///
    /// [`SHUTDOWN_WAIT`]: crate::SHUTDOWN_WAIT
    pub async fn close(self) -> Result<(), ShutdownError> {
        self.closing().await?.wait().await
    }

    /// The same for whoever wants to know before the links are gone whether the
    /// trainer has let go: [`Closing::has_let_go`].
    pub async fn closing(self) -> Result<Closing, ShutdownError> {
        drop(self.asks);
        self.task.await.map_err(|_| ShutdownError::Connections)
    }
}

/// Where the devices come from.
enum Source {
    Simulator(Room),
    Bluetooth(Bluetooth, Option<TraceSender>),
    /// The trainer first.
    #[cfg(any(test, feature = "in-memory"))]
    Memory(Box<[Memory; 2]>),
}

/// A device the rider has: it is also found by its name, under a new id.
fn remembered(device: Identity) -> (Identity, Rule) {
    let rule = Rule::Remembered {
        id: device.id.clone(),
        name: device.name.clone(),
    };
    (device, rule)
}

fn sim_device(sensor: Sensor) -> SimDevice {
    match sensor {
        Sensor::Trainer => SimDevice::Trainer,
        Sensor::HeartRate => SimDevice::HeartRate,
    }
}

fn kind(sensor: Sensor) -> DeviceKind {
    match sensor {
        Sensor::Trainer => DeviceKind::Trainer,
        Sensor::HeartRate => DeviceKind::HeartRate,
    }
}

impl Source {
    fn adapter(&self) -> watch::Receiver<AdapterState> {
        match self {
            Self::Simulator(room) => room.adapter(),
            Self::Bluetooth(bluetooth, _) => bluetooth.power(),
            #[cfg(any(test, feature = "in-memory"))]
            Self::Memory(_) => watch::channel(AdapterState::On).1,
        }
    }

    /// The devices of one kind on the air, for as long as the receiver is
    /// there.
    fn listen(&self, sensor: Sensor) -> watch::Receiver<Vec<Heard>> {
        match self {
            Self::Simulator(room) => room.heard(sim_device(sensor)),
            Self::Bluetooth(bluetooth, _) => bluetooth.heard(kind(sensor)),
            #[cfg(any(test, feature = "in-memory"))]
            Self::Memory(_) => watch::channel(Vec::new()).1,
        }
    }

    /// New links to this trainer for a check. A room has none for that: see
    /// [`Connections::check_like`].
    fn for_a_check(&self, trainer: &Identity) -> Option<Linker> {
        match self {
            Self::Simulator(_) => None,
            Self::Bluetooth(bluetooth, trace) => {
                Some(over_the_air(bluetooth, trainer, trace.clone()))
            }
            #[cfg(any(test, feature = "in-memory"))]
            Self::Memory(devices) => {
                let trainer = devices[0].clone();
                Some(Box::new(move |taps| trainer.trainer(taps)))
            }
        }
    }

    /// An app before this one has left this trainer in doubt: nobody links to it
    /// before the system has given up the link of that one. A simulated trainer
    /// has none.
    fn rest(&self, id: &str) {
        match self {
            Self::Simulator(_) => {}
            Self::Bluetooth(bluetooth, _) => bluetooth.rest(id),
            #[cfg(any(test, feature = "in-memory"))]
            Self::Memory(devices) => {
                let mut own = devices.iter().filter(|own| own.identity.id == id);
                own.by_ref().for_each(Memory::rest);
            }
        }
    }

    /// `doubt`: since when nobody knows whether this trainer has let go.
    fn link(
        &self,
        sensor: Sensor,
        (device, rule): (Identity, Rule),
        often: Often,
        doubt: Option<Since>,
    ) -> Linked {
        let taps = Taps {
            may_hold: doubt.is_some(),
            ..Taps::default()
        };
        let (found, link) = match self {
            Self::Simulator(room) => {
                let link = room.link(sim_device(sensor), device.clone(), doubt.is_some());
                let channels = DeviceLink {
                    commands: link.commands,
                    events: link.events,
                };
                (link.found, channels)
            }
            Self::Bluetooth(bluetooth, trace) => {
                let taps = Taps {
                    trace: trace.clone(),
                    ..taps
                };
                let task = device::spawn_later(bluetooth, kind(sensor), rule, often, taps);
                (task.found.clone(), devices::link(task))
            }
            #[cfg(any(test, feature = "in-memory"))]
            Self::Memory(devices) => {
                let [trainer, heart_rate] = &**devices;
                let task = match sensor {
                    Sensor::Trainer => trainer.trainer(taps),
                    Sensor::HeartRate => heart_rate.heart_rate(taps),
                };
                (task.found.clone(), devices::link(task))
            }
        };
        Linked {
            wanted: device,
            found,
            device: link,
            status: None,
            capabilities: None,
            since: Instant::now(),
            absence: None,
            live: Live::default(),
            pedalling: false,
            load: Load::of(doubt),
            asks: None,
            peace: PEACE,
            is_deaf: false,
            is_taken: false,
            releases: false,
        }
    }
}

/// A device that is linked, or that is being searched.
struct Linked {
    wanted: Identity,
    found: watch::Receiver<Option<Identity>>,
    device: DeviceLink,
    /// What it said last.
    status: Option<Status>,
    capabilities: Option<Capabilities>,
    since: Instant,
    absence: Option<Absence>,
    live: Live,
    pedalling: bool,
    /// What it may still brake for. A doubt goes on until it has let go for good.
    load: Load,
    /// When it is to be asked once more to let go: it is linked again with that
    /// doubt, or did not let go the last time.
    asks: Option<Instant>,
    /// So long it is left in peace if it does not let go the next time.
    peace: Duration,
    /// It leaves without an answer whatever it is asked.
    is_deaf: bool,
    /// Another app has taken control of it.
    is_taken: bool,
    /// It was asked to let go and has not answered. No ride has it until then.
    releases: bool,
}

impl Linked {
    fn identity(&self) -> Identity {
        let Some(found) = self.found.borrow().clone() else {
            return self.wanted.clone();
        };
        Identity {
            name: found.name.or_else(|| self.wanted.name.clone()),
            ..found
        }
    }

    fn is(&self, id: &str) -> bool {
        self.found.borrow().as_ref().unwrap_or(&self.wanted).id == id
    }

    fn state(&self) -> LinkState {
        match self.status {
            None | Some(Status::Connecting) => LinkState::Searching,
            Some(Status::Connected | Status::InControl) => LinkState::Connected,
            Some(Status::Lost | Status::Reconnecting) => LinkState::Lost,
        }
    }

    fn take(&mut self, now: Instant, event: &DeviceEvent) {
        self.load.note(event);
        match event {
            DeviceEvent::Status(status) => {
                let before = self.state();
                self.status = Some(*status);
                if self.state() != before {
                    self.since = now;
                }
                if self.state() == LinkState::Connected {
                    self.absence = None;
                } else {
                    self.live = Live::default();
                    self.pedalling = false;
                    (self.asks, self.peace) = (None, PEACE);
                    (self.is_deaf, self.is_taken) = (false, false);
                }
                if *status == Status::InControl {
                    (self.is_deaf, self.is_taken) = (false, false);
                }
            }
            // That comes with every link, and with an answer that was late.
            DeviceEvent::Capabilities(own) => {
                self.capabilities = Some(*own);
                self.asks = Some(now);
            }
            DeviceEvent::Refused { reason, .. } => self.is_deaf = *reason == Refusal::NoResponse,
            DeviceEvent::Notice(Notice::ControlLost) => self.is_taken = true,
            DeviceEvent::Reading(reading) => {
                self.live.take(now, reading);
                let cadence = self.live.cadence_rpm;
                let cadence = cadence.filter(|(at, _)| now - *at <= READING_HOLD);
                self.pedalling = reading.pedalling(cadence.map(|(_, rpm)| rpm));
            }
            DeviceEvent::Absent(why) => self.absence = Some(*why),
            _ => {}
        }
        self.releases &= *event != DeviceEvent::Released;
        // To have stopped alone is no end of a doubt while it is to let go.
        if !self.releases {
            self.load.settle();
        }
        if *event == DeviceEvent::Released {
            let is_there = self.state() == LinkState::Connected && !self.is_taken;
            self.asks = is_there.then(|| now + self.peace);
            self.peace = (2 * self.peace).min(MAX_PEACE);
        }
        self.asks = self.asks.filter(|_| self.load.doubt().is_some());
    }

    /// When it is to be asked once more to let go. An old doubt is no reason, as
    /// another app may be using it by now, unless it has not said a word since.
    fn is_owed(&self) -> Option<Instant> {
        let counts = |own: Since| own.is_young() || self.is_deaf;
        let is_there =
            self.state() == LinkState::Connected && self.load.doubt().is_some_and(counts);
        self.asks.filter(|_| is_there)
    }

    /// Nobody has to know any more what it was left with.
    fn forget_old(&mut self) {
        if self.load.doubt().is_some_and(Since::is_over) {
            self.forget_doubt();
        }
    }

    fn forget_doubt(&mut self) {
        self.asks = None;
        // Until it says something of that again.
        self.load = Load::default();
    }

    /// Asks it to let go: [`DeviceEvent::Released`] is the answer.
    fn release(&mut self) {
        if std::mem::replace(&mut self.releases, true) {
            return;
        }
        if self.is_owed().is_some() {
            // A trainer that was asked for nothing over this link is left alone
            // otherwise.
            self.send(Command::Stop);
        }
        self.asks = None;
        self.send(Command::Release);
    }

    fn send(&self, command: Command) {
        let _ = self.device.commands.send(command);
    }
}

/// The far side of the link a ride has.
struct Lent {
    commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<DeviceEvent>,
    /// The ride has seen a device connected.
    up: bool,
    /// The ride is over, and its device was asked to let go.
    releasing: bool,
    /// The last that the ride has heard of the load is that nobody knows.
    in_doubt: bool,
}

impl Lent {
    fn new(
        commands: mpsc::UnboundedReceiver<Command>,
        events: mpsc::UnboundedSender<DeviceEvent>,
    ) -> Self {
        Self {
            commands,
            events,
            up: false,
            releasing: false,
            in_doubt: false,
        }
    }

    fn tell(&mut self, event: DeviceEvent) {
        if let DeviceEvent::Holding(hold) = &event {
            self.in_doubt = *hold == Hold::Unsure;
        }
        let event = match event {
            DeviceEvent::Status(Status::Connecting) if self.up => {
                DeviceEvent::Status(Status::Reconnecting)
            }
            event => event,
        };
        self.up |= event == DeviceEvent::Status(Status::Connected);
        let _ = self.events.send(event);
    }

    /// Says where the device stands that the ride has from now on. One that has
    /// said nothing yet will do so itself, and one that still has to let go comes
    /// after that. `make`: what it is known to be.
    fn introduce(&mut self, link: Option<&Linked>, make: Option<Details>) {
        // Before anything else, and also of one that is not linked yet: what is on
        // its brake then is no target of this ride that has yet to be confirmed.
        self.warn(link);
        let link = link.filter(|link| !link.releases);
        let Some((link, mut status)) = link.and_then(|link| Some((link, link.status?))) else {
            return;
        };
        if link.state() == LinkState::Connected {
            status = Status::Connected;
            if let Some(capabilities) = link.capabilities {
                self.tell(DeviceEvent::Capabilities(capabilities));
            }
            if let Some(make) = make {
                self.tell(DeviceEvent::Details(make));
            }
        }
        self.tell(DeviceEvent::Status(status));
    }

    /// Says whether the device may still brake for an earlier ride. A ride that
    /// waits until that one has let go hears of it too: its rider sits there.
    fn warn(&mut self, link: Option<&Linked>) {
        let in_doubt = link.is_some_and(|link| link.load.doubt().is_some());
        if in_doubt != self.in_doubt {
            self.tell(DeviceEvent::Holding(match in_doubt {
                true => Hold::Unsure,
                false => Hold::Nothing,
            }));
        }
    }
}

/// A device in the list.
struct Row {
    device: Identity,
    since: Instant,
}

/// A search under way.
struct Search {
    since: Instant,
    heard: watch::Receiver<Vec<Heard>>,
}

/// What there is of one sensor.
struct Seat {
    sensor: Sensor,
    /// The device in use.
    link: Option<Linked>,
    /// The device in use, while a check has it. There is no link then.
    away: Option<Identity>,
    /// When it became empty.
    since: Instant,
    /// Whether a first device is taken by itself.
    by_itself: bool,
    /// Two trainers could have been the first one: the rider has to say.
    contested: bool,
    /// The ids of what was nearby before the ride under way. A heart-rate
    /// sensor that turns up later may be a visitor's.
    before_ride: Vec<String>,
    /// Until when there is no rest for the radio, whoever waits.
    until: Instant,
    often: watch::Sender<bool>,
    /// Whether a first device is searched.
    searching: bool,
    /// How many wait for a device.
    waiters: usize,
    /// How many look at the list.
    lookers: usize,
    rows: Vec<Row>,
    /// Links to the other devices of the list.
    others: Vec<Linked>,
    lent: Option<Lent>,
    /// The next ride, while the one before lets go.
    waiting: Option<Lent>,
    /// The ride that is over and has everything but the make of its device.
    asking: Option<Lent>,
    /// The device was asked for it: see [`Hub::ask_makes`].
    asked: bool,
    /// What the devices of this run have said of their make, by id. An empty
    /// answer counts too: nobody asks again.
    makes: HashMap<String, Details>,
}

impl Seat {
    /// Whether only what was there before the ride can be a first device now.
    fn is_late(&self) -> bool {
        self.sensor == Sensor::HeartRate && self.lent.is_some()
    }

    fn can_be_first(&self, id: &str) -> bool {
        !self.is_late() || self.before_ride.iter().any(|own| own == id)
    }

    /// Whether there is no rest for the radio now.
    fn is_awaited(&self) -> bool {
        self.waiters + self.lookers > 0 || Instant::now() < self.until
    }

    /// Whether a first device is to be searched now.
    fn searches_first(&self) -> bool {
        let late = self.is_late() && self.before_ride.is_empty();
        self.by_itself && self.link.is_none() && !late && self.is_awaited()
    }

    /// There is a reason to expect the device now.
    fn hurry(&mut self) {
        self.until = Instant::now() + SEARCH_FOR;
        self.often.send_replace(true);
    }

    fn view(&self) -> SensorState {
        let nearby = self.rows.iter().map(|row| {
            let mut links = self.link.iter().chain(&self.others);
            let link = links.find(|l| l.is(&row.device.id));
            Nearby {
                device: row.device.clone(),
                live: link.map(|l| l.live).unwrap_or_default(),
                pedalling: link.is_some_and(|l| l.pedalling),
            }
        });
        let nearby = nearby.collect();
        match &self.link {
            Some(link) => SensorState {
                device: Some(link.identity()),
                link: link.state(),
                since: link.since,
                absence: link.absence,
                live: link.live,
                nearby,
                undecided: false,
                // That is about more than this one: see [`Hub::view`].
                unsure: false,
            },
            None => SensorState {
                device: self.away.clone(),
                link: if self.away.is_some() {
                    LinkState::Checked
                } else if self.searching {
                    LinkState::Searching
                } else {
                    LinkState::None
                },
                since: self.since,
                absence: None,
                live: Live::default(),
                nearby,
                undecided: self.contested && self.searching,
                unsure: false,
            },
        }
    }

    fn lend(&mut self, mut lent: Lent) {
        if self.lent.is_some() {
            self.waiting = Some(lent);
        } else {
            lent.introduce(self.link.as_ref(), self.make());
            self.lent = Some(lent);
        }
    }

    /// The make of the device in use, once it was asked for it.
    fn make(&self) -> Option<Details> {
        let own = self.link.as_ref()?.identity();
        self.makes.get(&own.id).cloned()
    }

    /// A trainer that is still in doubt is asked to let go, again and again: nothing
    /// else takes the load away. The ride that has the one in use takes control of
    /// it anyway. `by`: only whom it is time for then. Without it everyone.
    fn settle(&mut self, by: Option<Instant>) {
        let own = self.link.iter_mut().filter(|_| self.lent.is_none());
        own.chain(&mut self.others)
            .filter(|link| {
                link.is_owed()
                    .is_some_and(|at| by.is_none_or(|by| at <= by))
            })
            .for_each(Linked::release);
    }

    /// When [`Seat::settle`] has something to do next.
    fn next_settle(&self) -> Option<Instant> {
        let own = self.link.iter().filter(|_| self.lent.is_none());
        own.chain(&self.others).filter_map(Linked::is_owed).min()
    }

    /// The ride is over and its device has let go. Nobody needs the link now,
    /// unless the next ride is there already.
    fn want_make(&mut self) {
        let is_up = |l: &Linked| l.state() == LinkState::Connected && !l.load.may_hold();
        if self.link.as_ref().is_some_and(is_up) && self.make().is_none() && self.waiting.is_none()
        {
            self.asking = self.lent.take();
            self.asked = false;
        }
    }

    /// The ride under way has given its device back.
    fn returned(&mut self) {
        self.lent = None;
        self.hurry();
        if let Some(next) = self.waiting.take() {
            self.lend(next);
        }
    }

    /// The device in use is another one now, or there is none: `before` is
    /// what was in use.
    fn swap(&mut self, link: Option<Linked>, leaving: &mut Vec<Leaving>) {
        self.since = Instant::now();
        self.asking = None;
        let before = std::mem::replace(&mut self.link, link);
        let make = self.make();
        if let Some(mut before) = before {
            before.release();
            if self.rows.iter().any(|row| before.is(&row.device.id)) {
                self.others.push(before);
            } else {
                leaving.push(Leaving::new(self.sensor, before));
            }
        }
        match &mut self.lent {
            Some(lent) if lent.releasing => self.returned(),
            Some(lent) => {
                // Lost or never there: either way the engine sends its target
                // again once the new one is up.
                lent.tell(DeviceEvent::Status(if lent.up {
                    Status::Lost
                } else {
                    Status::Reconnecting
                }));
                lent.tell(DeviceEvent::Details(Details::default()));
                lent.introduce(self.link.as_ref(), make);
            }
            None => {}
        }
    }

    /// The first device that can be taken by itself now, among the others.
    fn first(&self, now: Instant) -> Option<usize> {
        let settled = self.rows.iter().all(|row| now >= row.since + TAKE_AFTER);
        if !self.searches_first() || self.contested || !settled {
            return None;
        }
        let rows = self.rows.iter().map(|row| &row.device.id);
        let mut rows = rows.filter(|id| self.can_be_first(id));
        let only = rows.next().filter(|_| rows.next().is_none());
        let others = self.others.iter().enumerate();
        let mut fit = others.filter(|(_, link)| match self.sensor {
            Sensor::Trainer => link.pedalling,
            Sensor::HeartRate => {
                only.is_some_and(|id| link.is(id)) && link.live.heart_rate_bpm.is_some()
            }
        });
        fit.next().filter(|_| fit.next().is_none()).map(|(i, _)| i)
    }

    /// Has no list and no search for one.
    fn rest(&mut self, search: &mut Option<Search>, leaving: &mut Vec<Leaving>) {
        *search = None;
        self.rows.clear();
        let others = self.others.drain(..);
        leaving.extend(others.map(|link| Leaving::new(self.sensor, link)));
    }

    /// Takes a first device when it is time to, and keeps the search, the
    /// list and its links as they are wanted now. `checked`: the trainer that a
    /// check has or is to have, which nobody else may link to.
    fn tidy(
        &mut self,
        source: &Source,
        on: bool,
        checked: Option<&str>,
        search: &mut Option<Search>,
        leaving: &mut Vec<Leaving>,
        doubts: &mut HashMap<String, Since>,
    ) {
        let now = Instant::now();
        if self.away.is_some() || checked.is_some() && self.sensor == Sensor::Trainer {
            self.searching = false;
            return self.rest(search, leaving);
        }
        if !self.is_awaited() {
            self.often.send_if_modified(std::mem::take);
        }
        self.contested |= self.others.iter().filter(|l| l.pedalling).count() > 1;
        if let Some(first) = self.first(now) {
            let link = self.others.remove(first);
            self.swap(Some(link), leaving);
        }
        let searches = self.searches_first();
        if searches != std::mem::replace(&mut self.searching, searches) && self.link.is_none() {
            self.since = now;
        }
        if !on || (self.lookers == 0 && !searches) {
            return self.rest(search, leaving);
        }
        let search = search.get_or_insert_with(|| Search {
            since: now,
            heard: source.listen(self.sensor),
        });
        let mut heard = search.heard.borrow_and_update().clone();
        let is_checked = |id: &str| checked == Some(id);
        heard.retain(|h| !is_checked(&h.device.id));
        self.rows.retain(|row| !is_checked(&row.device.id));
        if self.lent.is_none() {
            let rows = self.rows.iter().map(|row| &row.device.id);
            let ids = rows.chain(heard.iter().map(|h| &h.device.id));
            self.before_ride = ids.cloned().collect();
        }
        if now < search.since + LOOK_SETTLE {
            return;
        }
        heard.sort_by_key(|h| std::cmp::Reverse(h.rssi));
        if self.lookers == 0 {
            heard.retain(|h| self.can_be_first(&h.device.id));
            let mut rows = std::mem::take(&mut self.rows);
            rows.retain(|row| !self.is_gone(row, &heard));
            self.rows = rows;
        }
        // A linked device does not advertise.
        let own = self.link.as_ref();
        let own = own.filter(|l| l.state() == LinkState::Connected);
        let around = own.map(Linked::identity);
        let around = around
            .into_iter()
            .chain(heard.iter().map(|h| h.device.clone()));
        for device in around.collect::<Vec<_>>() {
            if let Some(row) = self.rows.iter_mut().find(|row| row.device.id == device.id) {
                // Its name can come later than itself.
                row.device.name = device.name.or(row.device.name.take());
                continue;
            }
            let row = Row { device, since: now };
            if self.rows.len() < NEARBY {
                self.rows.push(row);
            } else if let Some(gone) = self.rows.iter().position(|row| self.is_gone(row, &heard)) {
                self.rows[gone] = row;
            }
        }
        // Of several heart-rate sensors none is taken, so their owners keep
        // them, unless somebody wants to see what they measure.
        let all = self.lookers > 0 || self.sensor == Sensor::Trainer;
        let rows: &[Row] = match &self.rows[..] {
            rows if all || rows.len() == 1 => rows,
            _ => &[],
        };
        let dropped = self
            .others
            .extract_if(.., |link| !rows.iter().any(|row| link.is(&row.device.id)));
        leaving.extend(dropped.map(|link| Leaving::new(self.sensor, link)));
        for row in rows {
            let id = &row.device.id;
            let has_link = self.link.iter().chain(&self.others).any(|l| l.is(id));
            if !has_link && !leaving.iter().any(|l| l.id == *id) {
                // The one with this id and no other.
                let rule = Rule::Remembered {
                    id: id.clone(),
                    name: None,
                };
                let wanted = (row.device.clone(), rule);
                let doubt = match self.sensor {
                    Sensor::Trainer => doubts.remove(id),
                    Sensor::HeartRate => None,
                };
                let often = self.often.subscribe();
                self.others
                    .push(source.link(self.sensor, wanted, often, doubt));
            }
        }
    }

    /// Whether the device of a row is not heard any more and its link cannot be
    /// had either, so that another one can have its place.
    fn is_gone(&self, row: &Row, heard: &[Heard]) -> bool {
        let id = &row.device.id;
        let heard = heard.iter().any(|h| h.device.id == *id);
        let mut links = self.link.iter().chain(&self.others);
        !heard && !links.any(|l| l.is(id) && l.absence.is_none())
    }

    /// When [`Seat::tidy`] has something to do without any news.
    fn next_wake(&self, search: Option<&Search>) -> Option<Instant> {
        let now = Instant::now();
        let settled = search.map(|search| search.since + LOOK_SETTLE);
        let rows = self.rows.iter().map(|row| row.since + TAKE_AFTER);
        let wakes = settled.into_iter().chain(rows).chain([self.until]);
        let wakes = wakes.filter(|at| *at > now);
        wakes.chain(self.next_settle()).min()
    }
}

/// A device that was put away and shuts down.
struct Leaving {
    id: String,
    last: Last,
}

impl Leaving {
    fn new(sensor: Sensor, link: Linked) -> Self {
        Self {
            id: link.identity().id,
            // Dropping the sender is the shutdown request.
            last: Last::new(sensor, link.device.events, link.load),
        }
    }

    /// Since when it may brake for nobody, if it may.
    fn may_hold(&self) -> Option<Since> {
        let load = self.last.load;
        let may_hold = self.last.sensor == Sensor::Trainer && load.may_hold();
        may_hold.then(|| load.doubt().unwrap_or_else(Since::now))
    }

    /// The last word of a trainer is written down.
    fn told(mut self) -> Last {
        if self.last.sensor == Sensor::Trainer {
            self.last.id = Some(self.id);
        }
        self.last
    }
}

/// The trainer that a check has, or gets as soon as nobody else has a link to
/// it.
struct Checked {
    /// `None`: a ride has it, or has not let go of it yet.
    id: Option<String>,
    /// The way to a trainer that is checked in its place, until it is told.
    link: Option<Linker>,
    /// `None`: the check was told that the trainer is free.
    free: Option<oneshot::Sender<Free>>,
    /// The check ends when this is dropped.
    _stays: watch::Sender<()>,
    /// What the check says of it.
    last: Last,
    /// The check takes over what is not known of it: it is no other trainer.
    has_doubt: bool,
    /// It has got the trainer. From then on it knows what that holds, and nobody
    /// else does.
    has_it: bool,
    /// The check has closed its last link.
    is_over: bool,
}

impl Checked {
    fn new(link: Option<Linker>, lending: Lending) -> Self {
        Self {
            id: None,
            link,
            free: Some(lending.free),
            _stays: lending.stays,
            // As long as it has nothing, it leaves nothing.
            last: Last::new(Sensor::Trainer, lending.word, Load::default()),
            has_doubt: false,
            has_it: false,
            is_over: false,
        }
    }
}

enum Message {
    /// The check says something, or has closed its last link.
    Checked(Option<DeviceEvent>),
    /// The ride of a seat asks, or is over.
    Ride(usize, Option<Command>),
    /// The device in use says something, or its task is gone.
    Own(usize, Option<DeviceEvent>),
    Other(usize, usize, Option<DeviceEvent>),
    /// What one that is put away may hold is something else now.
    Leaves,
    Left(usize),
}

/// In a fixed order, so that a simulated ride repeats exactly.
async fn next_message(
    seats: &mut [Seat],
    leaving: &mut [Leaving],
    checked: &mut Option<Checked>,
) -> Message {
    poll_fn(|cx| {
        if let Some(checked) = checked.as_mut().filter(|own| !own.is_over)
            && let Poll::Ready(event) = checked.last.events.poll_recv(cx)
        {
            return Poll::Ready(Message::Checked(event));
        }
        for (s, seat) in seats.iter_mut().enumerate() {
            let is_free = seat.link.as_ref().is_none_or(|link| !link.releases);
            if let Some(lent) = seat.lent.as_mut().filter(|lent| !lent.releasing && is_free)
                && let Poll::Ready(command) = lent.commands.poll_recv(cx)
            {
                return Poll::Ready(Message::Ride(s, command));
            }
            if let Some(link) = &mut seat.link
                && let Poll::Ready(event) = link.device.events.poll_recv(cx)
            {
                return Poll::Ready(Message::Own(s, event));
            }
            for (i, link) in seat.others.iter_mut().enumerate() {
                if let Poll::Ready(event) = link.device.events.poll_recv(cx) {
                    return Poll::Ready(Message::Other(s, i, event));
                }
            }
        }
        for (i, left) in leaving.iter_mut().enumerate() {
            while let Poll::Ready(event) = left.last.events.poll_recv(cx) {
                let Some(event) = event else {
                    return Poll::Ready(Message::Left(i));
                };
                let before = left.last.load;
                left.last.hear(&event);
                if left.last.load != before {
                    return Poll::Ready(Message::Leaves);
                }
            }
        }
        Poll::Pending
    })
    .await
}

/// Waits for news of a search; for ever when there is none to come.
async fn news(search: &mut Option<Search>) {
    if let Some(search) = search
        && search.heard.changed().await.is_ok()
    {
        return;
    }
    std::future::pending().await
}

/// Since when nobody knows whether this trainer has let go. Whoever links to it
/// next has to know.
fn doubt_of(doubts: &mut HashMap<String, Since>, leaving: &[Leaving], id: &str) -> Option<Since> {
    let of_a_link = || leaving.iter().find(|left| left.id == id)?.may_hold();
    doubts.remove(id).or_else(of_a_link)
}

/// The task behind [`Connections`].
struct Hub {
    source: Source,
    adapter: watch::Receiver<AdapterState>,
    seats: [Seat; 2],
    /// The searches for the list of each seat.
    searches: [Option<Search>; 2],
    leaving: Vec<Leaving>,
    /// The trainers without a link that have not confirmed that they let go, by
    /// id, and since when.
    doubts: HashMap<String, Since>,
    keeper: Keeper,
    checked: Option<Checked>,
    /// The check after that one.
    next_check: Option<Checked>,
    /// The trainer that was checked last, until something else is asked of it.
    checked_last: Option<String>,
    /// The same one, once the rider has felt that nothing is on its brake.
    felt: Option<String>,
}

impl Hub {
    /// The devices wanted from the start, the trainer first, and whether one
    /// that is not wanted yet is taken by itself. `keeper`: the trainers that an
    /// app before this one has left in doubt.
    fn new(
        source: Source,
        wanted: [Option<(Identity, Rule)>; 2],
        by_itself: bool,
        keeper: Keeper,
    ) -> Self {
        let mut doubts = keeper.all().clone();
        // Before anything is looked for.
        doubts.keys().for_each(|id| source.rest(id));
        let mut seat = |sensor, wanted: Option<(Identity, Rule)>| {
            let by_itself = by_itself && wanted.is_none();
            let often = watch::Sender::new(true);
            let own = wanted.as_ref().filter(|_| sensor == Sensor::Trainer);
            let doubt = own.and_then(|own| doubts.remove(&own.0.id));
            Seat {
                sensor,
                by_itself,
                contested: false,
                before_ride: Vec::new(),
                link: wanted.map(|own| source.link(sensor, own, often.subscribe(), doubt)),
                away: None,
                since: Instant::now(),
                until: Instant::now() + SEARCH_FOR,
                often,
                searching: by_itself,
                waiters: 0,
                lookers: 0,
                rows: Vec::new(),
                others: Vec::new(),
                lent: None,
                waiting: None,
                asking: None,
                asked: false,
                makes: HashMap::new(),
            }
        };
        let [trainer, heart_rate] = wanted;
        let seats = [
            seat(Sensor::Trainer, trainer),
            seat(Sensor::HeartRate, heart_rate),
        ];
        Self {
            seats,
            searches: [None, None],
            adapter: source.adapter(),
            source,
            leaving: Vec::new(),
            doubts,
            keeper,
            checked: None,
            next_check: None,
            checked_last: None,
            felt: None,
        }
    }

    /// Every trainer that may still brake for nobody, and since when. Not the one
    /// of which the rider knows better.
    fn in_doubt(&self) -> HashMap<String, Since> {
        let [trainer, _] = &self.seats;
        let links = trainer.link.iter().chain(&trainer.others);
        let links = links.filter_map(|link| Some((link.identity().id, link.load.doubt()?)));
        let leaving = self.leaving.iter();
        let leaving = leaving.filter_map(|left| Some((left.id.clone(), left.last.load.doubt()?)));
        let checked = self.checked.iter();
        let checked = checked.filter_map(|own| Some((own.id.clone()?, own.last.load.doubt()?)));
        let mut all = self.doubts.clone();
        all.extend(leaving.chain(links).chain(checked));
        all.retain(|id, _| !self.is_felt(id));
        all
    }

    /// Every trainer that has a load of this app, and holds it as it should. Whoever
    /// kills the app leaves it like that.
    fn loaded(&self) -> HashSet<String> {
        let [trainer, _] = &self.seats;
        let links = trainer.link.iter().chain(&trainer.others);
        let links = links.filter(|link| link.load.is_sure());
        let leaving = self.leaving.iter();
        let leaving = leaving.filter(|left| left.last.load.is_sure());
        let checked = self.checked.iter();
        let checked = checked.filter(|own| own.last.load.is_sure());
        links
            .map(|link| link.identity().id)
            .chain(leaving.map(|left| left.id.clone()))
            .chain(checked.filter_map(|own| own.id.clone()))
            .filter(|id| !self.is_felt(id))
            .collect()
    }

    fn is_felt(&self, id: &str) -> bool {
        self.felt.as_deref() == Some(id)
    }

    /// Something new is asked of the trainer in use. What the rider has felt has
    /// ended the old doubt for good, and says nothing of what comes.
    fn asks_anew(&mut self) {
        self.checked_last = None;
        let Some(id) = self.felt.take() else {
            return;
        };
        self.doubts.remove(&id);
        let [trainer, _] = &mut self.seats;
        let links = trainer.link.iter_mut().chain(&mut trainer.others);
        links
            .filter(|link| link.is(&id))
            .for_each(Linked::forget_doubt);
    }

    /// Drops what nobody has to know any more, though not under a ride: that ends
    /// the doubt itself, or is what it counts from.
    fn forget_old(&mut self) {
        self.doubts.retain(|_, since| !since.is_over());
        let [trainer, _] = &mut self.seats;
        let own = trainer.link.iter_mut().filter(|_| trainer.lent.is_none());
        own.chain(&mut trainer.others).for_each(Linked::forget_old);
    }

    /// When [`Hub::forget_old`] has something to do next, or is to look again: a
    /// timer may stand still while the computer sleeps, and a doubt does not.
    fn next_end(&self) -> Option<Instant> {
        // One that is over already waits for the end of a ride and not for a time.
        let all = self.keeper.all().values().filter(|own| !own.is_over());
        let end = all.map(|own| own.ends()).min()?;
        Some(end.min(Instant::now() + LOOKS_AGAIN))
    }

    fn view(&self) -> State {
        let [trainer, heart_rate] = &self.seats;
        State {
            bluetooth: *self.adapter.borrow(),
            trainer: SensorState {
                unsure: !self.in_doubt().is_empty(),
                ..trainer.view()
            },
            heart_rate: heart_rate.view(),
        }
    }

    /// The device that was put away is gone. Whether it has let go or not is the
    /// matter of the link after it, if there is one.
    fn left(&mut self, left: Leaving) {
        // Some trainers pass a heart rate on: that link lets go of nothing.
        if let Some(since) = left.may_hold()
            && self.as_trainer(&left.id).next().is_none()
        {
            self.doubts.insert(left.id, since);
        }
    }

    /// The links to this device as a trainer.
    fn as_trainer<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Linked> {
        let [trainer, _] = &self.seats;
        let links = trainer.link.iter().chain(&trainer.others);
        links.filter(move |link| link.is(id))
    }

    /// Whether this device is a trainer that a ride has, that is to let go or
    /// that is asked for its make just now.
    fn is_busy_trainer(&self, id: &str) -> bool {
        let [trainer, _] = &self.seats;
        let is_used = trainer.link.as_ref().is_some_and(|link| link.is(id));
        let mut leaving = self.leaving.iter();
        is_used && (trainer.lent.is_some() || trainer.asking.is_some() && trainer.asked)
            || self.as_trainer(id).any(|link| link.releases)
            || leaving.any(|own| own.id == id && own.last.sensor == Sensor::Trainer)
    }

    /// Asks the devices of a ride that is over for their make. One that is a
    /// trainer too says it as that, and is not asked before it has let go,
    /// whichever sensor it is.
    fn ask_makes(&mut self) {
        for s in 0..self.seats.len() {
            let seat = &self.seats[s];
            let link = seat.link.as_ref();
            let Some(link) = link.filter(|_| seat.asking.is_some() && !seat.asked) else {
                continue;
            };
            let id = link.identity().id;
            let is_busy = self.is_busy_trainer(&id);
            let may_hold = self.as_trainer(&id).any(|link| link.load.may_hold());
            let seat = &mut self.seats[s];
            if seat.lent.is_some() {
                // The next ride does not wait for it.
                seat.asking = None;
            } else if is_busy {
                continue;
            } else if let Some(make) = seat.make() {
                if let Some(mut asking) = seat.asking.take() {
                    asking.tell(DeviceEvent::Details(make));
                }
            } else if may_hold {
                seat.asking = None;
            } else if let Some(link) = &seat.link {
                link.send(Command::Describe);
                seat.asked = true;
            }
        }
    }

    /// Whether any link to this device is left here.
    fn has_link(&self, id: &str) -> bool {
        let seats = self.seats.iter();
        let mut links = seats.flat_map(|seat| seat.link.iter().chain(&seat.others));
        links.any(|link| link.is(id)) || self.leaving.iter().any(|left| left.id == id)
    }

    /// Gives the trainer to a check and takes it back. Each step waits until it
    /// can be done, so that there are never two links to it.
    fn hand_over(&mut self) {
        let Some(mut checked) = self.checked.take().or_else(|| self.next_check.take()) else {
            return;
        };
        if checked.id.is_none() && !checked.is_over {
            if self.seats.iter().any(|seat| seat.lent.is_some()) {
                self.checked = Some(checked);
                return;
            }
            let Some(own) = self.seats[0].link.as_ref().map(Linked::identity) else {
                // It was forgotten: the check hears that there is none.
                return;
            };
            for seat in &mut self.seats {
                if let Some(link) = seat.link.as_ref().filter(|link| link.is(&own.id)) {
                    seat.away = Some(link.identity());
                    seat.swap(None, &mut self.leaving);
                }
            }
            checked.id = Some(own.id.clone());
            if checked.link.is_none() {
                checked.link = self.source.for_a_check(&own);
                checked.has_doubt = true;
            }
        }
        if checked.id.as_ref().is_some_and(|id| self.has_link(id)) {
            self.checked = Some(checked);
            return;
        }
        if checked.is_over {
            self.take_back(checked);
            // The next one waits already.
            return self.hand_over();
        }
        if let Some(id) = &checked.id
            && let (Some(free), Some(link)) = (checked.free.take(), checked.link.take())
        {
            self.asks_anew();
            self.checked_last = Some(id.clone());
            let doubt = match checked.has_doubt {
                true => doubt_of(&mut self.doubts, &self.leaving, id),
                false => None,
            };
            let may_hold = doubt.is_some();
            // From now on only the check knows what it holds. One that has ended
            // meanwhile leaves everything as it was.
            match free.send(Free { link, may_hold }) {
                Ok(()) => {
                    checked.has_it = true;
                    // It says so before it asks for a target. Until then there is
                    // what the trainer came with.
                    checked.last.load = Load::of(doubt);
                }
                Err(_) => self.doubts.extend(doubt.map(|since| (id.clone(), since))),
            }
        }
        self.checked = Some(checked);
    }

    /// The check has no link any more: the device in use is linked again.
    fn take_back(&mut self, checked: Checked) {
        let Some(id) = checked.id else {
            return;
        };
        let doubt = checked.last.load.at_the_end().doubt();
        // Another one may have been chosen meanwhile, or none.
        self.doubts.extend(doubt.map(|since| (id, since)));
        for seat in &mut self.seats {
            let Some(device) = seat.away.take() else {
                continue;
            };
            let doubt = match seat.sensor {
                Sensor::Trainer => doubt_of(&mut self.doubts, &self.leaving, &device.id),
                Sensor::HeartRate => None,
            };
            seat.hurry();
            let (wanted, often) = (remembered(device), seat.often.subscribe());
            let link = self.source.link(seat.sensor, wanted, often, doubt);
            seat.swap(Some(link), &mut self.leaving);
        }
    }

    async fn run(
        mut self,
        mut asks: mpsc::UnboundedReceiver<Ask>,
        state: watch::Sender<State>,
    ) -> Closing {
        loop {
            let on = *self.adapter.borrow_and_update() == AdapterState::On;
            self.hand_over();
            let checked = self.checked.as_ref().and_then(|own| own.id.as_deref());
            for (seat, search) in self.seats.iter_mut().zip(&mut self.searches) {
                let (leaving, doubts) = (&mut self.leaving, &mut self.doubts);
                seat.tidy(&self.source, on, checked, search, leaving, doubts);
                let now = Instant::now();
                if let Some(next) = &mut seat.waiting {
                    next.warn(seat.link.as_ref());
                }
                seat.settle(Some(now));
            }
            self.ask_makes();
            self.forget_old();
            self.keeper.tell(&self.in_doubt(), &self.loaded());
            let view = self.view();
            state.send_if_modified(|old| {
                let changed = *old != view;
                *old = view;
                changed
            });
            let seats = self.seats.iter().zip(&self.searches);
            let wake = seats
                .filter_map(|(seat, search)| seat.next_wake(search.as_ref()))
                .chain(self.next_end())
                .min();
            let [trainers, heart_rates] = &mut self.searches;
            tokio::select! {
                biased;
                ask = asks.recv() => match ask {
                    Some(ask) => self.ask(ask),
                    None => return self.close(),
                },
                message = next_message(&mut self.seats, &mut self.leaving, &mut self.checked) => {
                    self.message(message);
                }
                Ok(()) = self.adapter.changed() => {
                    if *self.adapter.borrow() == AdapterState::On {
                        self.seats.iter_mut().for_each(Seat::hurry);
                    }
                }
                _ = news(trainers) => {}
                _ = news(heart_rates) => {}
                _ = sleep_until(wake.unwrap_or_else(Instant::now)), if wake.is_some() => {}
            }
        }
    }

    fn ask(&mut self, ask: Ask) {
        let [trainer, heart_rate] = &mut self.seats;
        let seat = |sensor| match sensor {
            Sensor::Trainer => trainer,
            Sensor::HeartRate => heart_rate,
        };
        match ask {
            Ask::Look(Some(sensor)) => {
                let seat = seat(sensor);
                seat.lookers += 1;
                seat.hurry();
            }
            Ask::LookAway(Some(sensor)) => seat(sensor).lookers -= 1,
            Ask::Look(None) => self.seats.iter_mut().for_each(|seat| {
                seat.waiters += 1;
                seat.hurry();
            }),
            Ask::LookAway(None) => self.seats.iter_mut().for_each(|seat| seat.waiters -= 1),
            Ask::Choose(sensor, device) => {
                let seat = seat(sensor);
                let checked = self.checked.as_ref().and_then(|own| own.id.as_ref());
                if checked.is_some_and(|id| sensor == Sensor::Trainer || *id == device.id) {
                    // Only once the check is over.
                    seat.away = Some(device);
                    if seat.link.is_some() {
                        seat.swap(None, &mut self.leaving);
                    }
                    return;
                }
                if seat.link.as_ref().is_some_and(|l| l.is(&device.id)) {
                    return;
                }
                seat.hurry();
                let listened = seat.others.iter().position(|l| l.is(&device.id));
                let link = match listened {
                    Some(i) => seat.others.remove(i),
                    None => {
                        let doubt = match sensor {
                            Sensor::Trainer => {
                                doubt_of(&mut self.doubts, &self.leaving, &device.id)
                            }
                            Sensor::HeartRate => None,
                        };
                        let often = seat.often.subscribe();
                        self.source.link(sensor, remembered(device), often, doubt)
                    }
                };
                seat.swap(Some(link), &mut self.leaving);
            }
            Ask::Forget(sensor) => {
                let seat = seat(sensor);
                seat.by_itself = false;
                seat.away = None;
                seat.swap(None, &mut self.leaving);
            }
            Ask::Lend(sensor, lent) => {
                let seat = seat(sensor);
                seat.hurry();
                seat.lend(lent);
            }
            // One after the other. The one before may have ended just now.
            Ask::Check(link, lending) => self.next_check = Some(Checked::new(link, lending)),
            Ask::Felt => self.felt = self.checked_last.clone(),
        }
    }

    fn message(&mut self, message: Message) {
        let now = Instant::now();
        match message {
            Message::Checked(event) => {
                let Some(checked) = &mut self.checked else {
                    return;
                };
                match event {
                    Some(event) => {
                        checked.last.hear(&event);
                        checked.last.load.settle();
                    }
                    None => checked.is_over = true,
                }
            }
            Message::Ride(s, Some(command)) => {
                if self.seats[s].sensor == Sensor::Trainer {
                    self.asks_anew();
                }
                if let Some(link) = &self.seats[s].link {
                    link.send(command);
                }
            }
            Message::Ride(s, None) => {
                let seat = &mut self.seats[s];
                match (&mut seat.link, &mut seat.lent) {
                    (Some(link), Some(lent)) => {
                        link.load = link.load.ridden_until_now();
                        link.release();
                        lent.releasing = true;
                    }
                    _ => seat.returned(),
                }
            }
            Message::Own(s, Some(event)) => {
                let seat = &mut self.seats[s];
                let Some(link) = &mut seat.link else {
                    return;
                };
                let was_free = !link.releases;
                link.take(now, &event);
                if event == DeviceEvent::Status(Status::Lost) {
                    seat.asking = None;
                    seat.hurry();
                }
                if let (DeviceEvent::Details(own), Some(link)) = (&event, &seat.link) {
                    let id = link.identity().id;
                    // Without a link there was nobody to ask.
                    let counts = link.state() == LinkState::Connected || *own != Details::default();
                    if let Some(mut asking) = seat.asking.take() {
                        asking.tell(event.clone());
                    }
                    if counts {
                        // It may be both sensors.
                        for seat in &mut self.seats {
                            seat.makes.insert(id.clone(), own.clone());
                        }
                    }
                }
                let seat = &mut self.seats[s];
                let make = seat.make();
                match (&mut seat.lent, &seat.link) {
                    (Some(lent), Some(link)) if lent.releasing => {
                        let released = event == DeviceEvent::Released;
                        if released && link.load.may_hold() {
                            // The end of a ride hears only what comes after it.
                            lent.tell(DeviceEvent::Holding(Hold::Unsure));
                        }
                        lent.tell(event);
                        if released {
                            seat.want_make();
                            seat.returned();
                        }
                    }
                    (Some(lent), _) if was_free => {
                        let is_up = event == DeviceEvent::Status(Status::Connected);
                        lent.tell(event);
                        if let Some(make) = make.filter(|_| is_up) {
                            lent.tell(DeviceEvent::Details(make));
                        }
                    }
                    // Now the ride can have it.
                    (Some(lent), link) => lent.introduce(link.as_ref(), make),
                    (None, _) => {}
                }
            }
            // Its task failed: nothing is left to talk to.
            Message::Own(s, None) => {
                let seat = &mut self.seats[s];
                let left = seat.link.take().map(|l| Leaving::new(seat.sensor, l));
                if left.as_ref().is_some_and(|own| own.may_hold().is_some())
                    && let Some(lent) = &mut seat.lent
                {
                    lent.tell(DeviceEvent::Holding(Hold::Unsure));
                }
                seat.swap(None, &mut self.leaving);
                left.into_iter().for_each(|own| self.left(own));
            }
            Message::Other(s, i, Some(event)) => self.seats[s].others[i].take(now, &event),
            Message::Other(s, i, None) => {
                let seat = &mut self.seats[s];
                let left = Leaving::new(seat.sensor, seat.others.remove(i));
                self.left(left);
            }
            // Whoever sits on it is told, as with all that is new.
            Message::Leaves => {}
            Message::Left(i) => {
                let left = self.leaving.remove(i);
                self.left(left);
            }
        }
    }

    /// The app closes: every device shuts down, the ones put away before
    /// included.
    fn close(mut self) -> Closing {
        for seat in &mut self.seats {
            seat.lent = None;
            // Nobody is there to do so later.
            seat.settle(None);
        }
        self.keeper.tell(&self.in_doubt(), &self.loaded());
        let felt = self.felt;
        let is_felt = |id: &str| felt.as_deref() == Some(id);
        self.doubts.retain(|id, _| !is_felt(id));
        let links = self.seats.into_iter().flat_map(|seat| {
            let links = seat.link.into_iter().chain(seat.others);
            links.map(move |link| Leaving::new(seat.sensor, link))
        });
        let leaving = self.leaving.into_iter().chain(links);
        // The rest of it goes, and that ends the check.
        let checked = self.checked.map(|own| {
            let mut last = own.last;
            last.id = own.id.filter(|_| own.has_it);
            last
        });
        let last = leaving.map(Leaving::told).chain(checked).map(|mut last| {
            last.is_felt = last.id.as_deref().is_some_and(is_felt);
            last
        });
        let last = last.collect();
        Closing::of(last, !self.doubts.is_empty(), self.keeper)
    }
}

#[cfg(test)]
mod tests {
    use takeapull_ble::controller::{DOUBT_WITHIN, RESPONSE_TIMEOUT};
    use takeapull_ble::gatt::characteristic as ch;
    use takeapull_ble::memory::{Offered, Said};
    use takeapull_core::device::Request;
    use takeapull_core::session::MemorySink;
    use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
    use takeapull_engine::UserCommand;
    use takeapull_sim::Fault;
    use tokio::time::sleep;

    use super::*;
    use crate::check::{Emulated, Habit, Texts};
    use crate::doubt::DOUBT_FOR;

    const TRAINER: Sensor = Sensor::Trainer;

    fn ride(connections: &Connections) -> Ride<MemorySink> {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.push(Step::steady(StepRole::Work, 600, TargetKind::Watts, 100.0));
        let plan = RidePlan::new(workout, 250, 100, 400).unwrap();
        connections.ride(plan, MemorySink::new()).unwrap()
    }

    /// Take control, stop, reset, and nothing after that.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_is_back_is_asked_to_let_go_until_it_has() {
        let [trainer, other] = [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
        trainer.pedal(85.0);
        let log = trainer.log_handle();
        let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
        let ride = ride(&connections);
        ride.commands.send(UserCommand::Start).unwrap();
        while log.read().load_w.is_none() {
            sleep(Duration::from_millis(100)).await;
        }
        sleep(Duration::from_secs(1)).await;
        log.lose(Some(Duration::from_secs(5)));
        let mut state = connections.state();
        state.wait_for(|own| own.trainer.unsure).await.unwrap();
        ride.commands.send(UserCommand::End).unwrap();
        ride.end().await.unwrap();
        let before = log.read().wrote.len();
        sleep(Duration::from_secs(60)).await;
        let after = log.read();
        let asked = [vec![0x00], vec![0x08, 0x01], vec![0x01]];
        assert_eq!(after.wrote[before..], asked);
        assert_eq!(after.load_w, None);
        assert!(!state.borrow().trainer.unsure);
        connections.close().await.unwrap();
    }

    /// What the last ride has left on the brake is no target of the next one that
    /// has yet to be confirmed: that one hears of it before the trainer is there.
    #[tokio::test(start_paused = true)]
    async fn a_ride_knows_at_once_that_its_trainer_may_still_brake() {
        for is_lost in [false, true] {
            let [trainer, other] =
                [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
            trainer.pedal(85.0);
            let log = trainer.log_handle();
            let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
            let ride = ride(&connections);
            ride.commands.send(UserCommand::Start).unwrap();
            while log.read().load_w.is_none() {
                sleep(Duration::from_millis(100)).await;
            }
            let mut state = connections.state();
            if is_lost {
                log.lose(None);
                state.wait_for(|own| own.trainer.unsure).await.unwrap();
            }
            ride.commands.send(UserCommand::End).unwrap();
            let _ = ride.end().await.unwrap().devices.wait().await;

            let (commands, commands_rx) = mpsc::unbounded_channel();
            let (events, mut heard) = mpsc::unbounded_channel();
            let lent = Lent::new(commands_rx, events);
            connections.asks.send(Ask::Lend(TRAINER, lent)).unwrap();
            sleep(Duration::from_secs(1)).await;
            let first = heard.recv().await.unwrap();
            let unsure = DeviceEvent::Holding(Hold::Unsure);
            assert_eq!(first == unsure, is_lost, "{first:?}");
            if is_lost {
                log.lose(Some(Duration::from_secs(1)));
            }
            let target = Command::SetTargetPower { watts: 120 };
            commands.send(target).unwrap();
            let (mut is_up, mut last) = (!is_lost, first);
            while last != DeviceEvent::Holding(Hold::Power(120)) {
                last = heard.recv().await.unwrap();
                is_up |= last == DeviceEvent::Status(Status::Connected);
                // Only what it confirms takes the doubt away.
                assert_ne!(last, DeviceEvent::Holding(Hold::Nothing));
            }
            assert!(is_up);
            sleep(Duration::from_secs(1)).await;
            assert!(!state.borrow().trainer.unsure);
            drop(commands);
            sleep(Duration::from_secs(5)).await;
            connections.close().await.unwrap();
        }
    }

    /// A trainer that passes a heart rate on, as both sensors. `mute_over`: see
    /// [`Memory`].
    fn both_in_one(mute_over: Option<u16>) -> (Emulated, [Memory; 2]) {
        let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
        trainer.pedal(85.0);
        let memory = Memory {
            mute_over,
            ..trainer.memory()
        };
        let (said, mut heard) = mpsc::unbounded_channel();
        let mut strap = Memory {
            said,
            ..memory.clone()
        };
        let trainer_hears = memory.said.clone();
        strap.characteristics.push(Offered {
            short: ch::HEART_RATE_MEASUREMENT,
            notify: true,
            ..Offered::default()
        });
        tokio::spawn(async move {
            let mut link = None;
            while let Some(said) = heard.recv().await {
                match said {
                    Said::Linked(own) => link = Some(own),
                    Said::Unlinked => link = None,
                    // For its log.
                    Said::Read(_) => trainer_hears.send(said).unwrap(),
                    _ => {}
                }
            }
            drop(link);
        });
        (trainer, [memory, strap])
    }

    /// It has not taken the trainer, and so its word is not about it.
    #[tokio::test(start_paused = true)]
    async fn a_check_that_ends_as_the_trainer_gets_free_takes_no_doubt_along() {
        let [trainer, other] = [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
        trainer.pedal(85.0);
        let log = trainer.log_handle();
        let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
        let ride = ride(&connections);
        ride.commands.send(UserCommand::Start).unwrap();
        while log.read().load_w.is_none() {
            sleep(Duration::from_millis(100)).await;
        }
        log.lose(None);
        let state = connections.state();
        state
            .clone()
            .wait_for(|own| own.trainer.unsure)
            .await
            .unwrap();
        ride.commands.send(UserCommand::End).unwrap();
        let _ = ride.end().await.unwrap().devices.wait().await;

        let (free, gone) = oneshot::channel();
        drop(gone);
        let (word, heard) = mpsc::unbounded_channel();
        let lending = Lending {
            free,
            stays: watch::channel(()).0,
            word: heard,
        };
        connections.asks.send(Ask::Check(None, lending)).unwrap();
        sleep(Duration::from_secs(5)).await;
        for own in [DeviceEvent::Holding(Hold::Nothing), DeviceEvent::Released] {
            word.send(own).unwrap();
        }
        drop(word);
        sleep(Duration::from_secs(1)).await;
        assert!(state.borrow().trainer.unsure);
        assert!(log.read().load_w.is_some());
        log.lose(Some(Duration::from_secs(1)));
        sleep(Duration::from_secs(30)).await;
        assert!(!state.borrow().trainer.unsure);
        assert_eq!(log.read().load_w, None);
        connections.close().await.unwrap();
    }

    /// One link for both is given up and taken back as a whole.
    #[tokio::test(start_paused = true)]
    async fn a_check_gets_both_links_of_a_trainer_that_is_both_sensors() {
        let (trainer, devices) = both_in_one(None);
        let connections = Connections::in_memory(devices, None);
        let mut state = connections.state();
        let both = |own: &State| {
            own.trainer.link == LinkState::Connected && own.heart_rate.link == LinkState::Connected
        };
        state.wait_for(both).await.unwrap();
        let log = trainer.log_handle();
        let check = connections.check(CheckPlan::default()).unwrap();
        check.is_ridden_on(trainer);
        while log.read().load_w.is_none() {
            sleep(Duration::from_millis(100)).await;
        }
        for sensor in [TRAINER, Sensor::HeartRate] {
            let own = state.borrow().sensor(sensor).clone();
            assert_eq!(own.link, LinkState::Checked, "{sensor:?}");
            assert_eq!(own.device.unwrap().id, "simulated", "{sensor:?}");
        }
        check.stopper().stop();
        check.end().await.unwrap();
        assert_eq!(log.read().load_w, None);
        let again = tokio::time::timeout(Duration::from_secs(20), state.wait_for(both));
        again.await.expect("linked again").unwrap();
        assert_eq!(log.read().most_open, 1);
        connections.close().await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_is_both_sensors_lets_go_before_it_is_asked_for_its_make() {
        let sensors = [TRAINER, Sensor::HeartRate];
        // Which of them the ride gives back first, and how long before the other.
        for (first, gap) in [(0, 0), (1, 0), (1, 1)] {
            // It is chosen as the sensor in the middle of the ride, too.
            // Or it is forgotten as the trainer just before the end.
            for (mute_over, joins_late, is_forgotten) in [
                (Some(ch::MANUFACTURER_NAME), false, false),
                (Some(ch::MANUFACTURER_NAME), true, false),
                (Some(ch::MANUFACTURER_NAME), false, true),
                (None, false, false),
            ] {
                let case = (first, gap, mute_over, joins_late, is_forgotten);
                let (trainer, devices) = both_in_one(mute_over);
                let identity = devices[0].identity.clone();
                let log = trainer.log_handle();
                let connections = Connections::in_memory(devices, None);
                if joins_late {
                    connections.forget(Sensor::HeartRate);
                }
                let mut ride = sensors.map(|sensor| {
                    let (commands, commands_rx) = mpsc::unbounded_channel();
                    let (events, heard) = mpsc::unbounded_channel();
                    let lent = Lent::new(commands_rx, events);
                    let _ = connections.asks.send(Ask::Lend(sensor, lent));
                    (Some(commands), heard)
                });
                let target = Command::SetTargetPower { watts: 200 };
                ride[0].0.as_ref().unwrap().send(target).unwrap();
                if joins_late {
                    connections.choose(Sensor::HeartRate, identity);
                }
                sleep(Duration::from_secs(5)).await;
                assert_eq!(log.read().load_w, Some(200), "{case:?}");
                assert_eq!(log.read().wrote.len(), 3);
                if is_forgotten {
                    connections.forget(TRAINER);
                }
                ride[first].0 = None;
                sleep(Duration::from_secs(gap)).await;
                ride[1 - first].0 = None;
                sleep(Duration::from_secs(5)).await;
                assert_eq!(log.read().load_w, None, "{case:?}");
                assert_eq!(log.read().wrote[3..], [vec![0x08, 0x01], vec![0x01]]);
                assert!(!connections.state().borrow().trainer.unsure, "{case:?}");
                // The ride hears its make for both sensors, if it says it.
                for (_, heard) in &mut ride {
                    let mut make = None;
                    while let Some(event) = heard.recv().await {
                        if let DeviceEvent::Details(own) = event {
                            make = Some(own.make);
                        }
                    }
                    let is_said = make.flatten().is_some();
                    assert_eq!(is_said, mute_over.is_none(), "{case:?}");
                }
                let read = log.read().read;
                let times = read.iter().filter(|own| **own == ch::MANUFACTURER_NAME);
                assert_eq!(times.count(), usize::from(mute_over.is_none()));
                connections.close().await.unwrap();
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_sensor_that_is_a_trainer_too_is_asked_when_that_has_let_go() {
        #[derive(Debug, Clone, Copy, PartialEq)]
        enum Trainer {
            HasLetGo,
            LetsGo,
            LetsGoPutAway,
            MayHold,
            HasLetGoButTheNextRideIsThere,
        }
        use Trainer::*;
        for (trainer, waits, is_asked) in [
            (HasLetGo, true, true),
            (LetsGo, true, false),
            (LetsGoPutAway, true, false),
            (MayHold, false, false),
            (HasLetGoButTheNextRideIsThere, false, false),
        ] {
            let me = SimConfig::default();
            let known = remembered(me.trainer_identity.clone());
            let source = Source::Simulator(Room::open(vec![me]));
            let mut hub = Hub::new(
                source,
                [Some(known.clone()), Some(known)],
                true,
                Keeper::default(),
            );
            let lent = || Lent {
                up: true,
                ..Lent::new(mpsc::unbounded_channel().1, mpsc::unbounded_channel().0)
            };
            let [own, strap] = &mut hub.seats;
            let link = own.link.as_mut().unwrap();
            match trainer {
                LetsGo | LetsGoPutAway => link.release(),
                MayHold => link.take(Instant::now(), &DeviceEvent::Holding(Hold::Power(200))),
                HasLetGo => {}
                HasLetGoButTheNextRideIsThere => strap.lent = Some(lent()),
            }
            if trainer == LetsGoPutAway {
                own.others.extend(own.link.take());
            }
            let (commands, mut asked) = mpsc::unbounded_channel();
            strap.link.as_mut().unwrap().device.commands = commands;
            strap.asking = Some(lent());
            hub.ask_makes();
            assert_eq!(hub.seats[1].asking.is_some(), waits, "{trainer:?}");
            let is_told = asked.try_recv() == Ok(Command::Describe);
            assert_eq!(is_told, is_asked, "{trainer:?}");
        }
    }

    /// Its new link knows of the doubt, or nothing it says would end that.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_put_away_in_doubt_and_chosen_again_ends_it_itself() {
        // Its last link is still there, or gone.
        for after in [0, 30].map(Duration::from_secs) {
            let [trainer, other] =
                [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
            trainer.pedal(85.0);
            let log = trainer.log_handle();
            let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
            let ride = ride(&connections);
            ride.commands.send(UserCommand::Start).unwrap();
            while log.read().load_w.is_none() {
                sleep(Duration::from_millis(100)).await;
            }
            log.lose(Some(Duration::from_secs(60)));
            let mut state = connections.state();
            state.wait_for(|own| own.trainer.unsure).await.unwrap();
            connections.forget(TRAINER);
            sleep(after).await;
            assert!(state.borrow().trainer.unsure);
            // Some trainers pass a heart rate on, as this one does. That link
            // knows nothing of the brake.
            connections.forget(Sensor::HeartRate);
            connections.choose(Sensor::HeartRate, trainer.memory().identity);
            sleep(after / 30).await;
            assert!(state.borrow().trainer.unsure);
            connections.choose(TRAINER, trainer.memory().identity);
            sleep(Duration::from_millis(10)).await;
            assert!(state.borrow().trainer.unsure, "{after:?}");
            ride.commands.send(UserCommand::End).unwrap();
            ride.end().await.unwrap();
            // It is away for as long, and may have been looked for just before.
            sleep(Duration::from_secs(75)).await;
            assert_eq!(log.read().load_w, None);
            assert!(!state.borrow().trainer.unsure, "{after:?}");
            connections.close().await.unwrap();
        }
    }

    /// Not without a pause, and one that another app has is left alone until it is
    /// linked again.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_does_not_let_go_is_asked_again_after_a_pause() {
        let me = SimConfig::default();
        let known = remembered(me.trainer_identity.clone());
        let source = Source::Simulator(Room::open(vec![me]));
        let mut hub = Hub::new(source, [Some(known), None], true, Keeper::default());
        let link = hub.seats[0].link.as_mut().unwrap();
        let linked = [
            DeviceEvent::Capabilities(Capabilities::default()),
            DeviceEvent::Status(Status::Connected),
        ];
        let now = Instant::now();
        linked.iter().for_each(|event| link.take(now, event));
        link.take(now, &DeviceEvent::Holding(Hold::Power(200)));
        for pause in [2, 4, 8, 10, 10] {
            link.release();
            assert_eq!(link.is_owed(), None);
            link.take(now, &DeviceEvent::Holding(Hold::Unsure));
            link.take(now, &DeviceEvent::Released);
            let at = now + Duration::from_secs(pause);
            assert!(
                link.load.doubt().is_some() && link.is_owed() == Some(at),
                "{pause}"
            );
        }
        link.release();
        link.take(now, &DeviceEvent::Notice(Notice::ControlLost));
        link.take(now, &DeviceEvent::Released);
        assert!(link.load.doubt().is_some() && link.is_owed().is_none());
        link.take(now, &DeviceEvent::Status(Status::Lost));
        assert_eq!(link.is_owed(), None);
        linked.iter().for_each(|event| link.take(now, event));
        assert_eq!(link.is_owed(), Some(now));
    }

    /// Whoever uses it by now is not disturbed, but one that has not said a word
    /// since is used by nobody.
    #[tokio::test(start_paused = true)]
    async fn an_old_doubt_is_a_reason_to_ask_only_as_long_as_the_trainer_is_deaf() {
        for (reason, is_asked) in [(Refusal::NoResponse, true), (Refusal::NotPermitted, false)] {
            let me = SimConfig::default();
            let known = remembered(me.trainer_identity.clone());
            let source = Source::Simulator(Room::open(vec![me]));
            let mut hub = Hub::new(source, [Some(known), None], true, Keeper::default());
            let link = hub.seats[0].link.as_mut().unwrap();
            let refused = DeviceEvent::Refused {
                request: Request::TakeControl,
                reason,
            };
            for event in [
                DeviceEvent::Capabilities(Capabilities::default()),
                DeviceEvent::Status(Status::Connected),
                DeviceEvent::Holding(Hold::Unsure),
                refused,
                DeviceEvent::Released,
            ] {
                link.take(Instant::now(), &event);
            }
            assert!(link.is_owed().is_some());
            tokio::time::advance(DOUBT_FOR).await;
            assert_eq!(link.is_owed().is_some(), is_asked, "{reason:?}");
        }
    }

    /// It has gone deaf under a load. `closes`: the app is closed as soon as it
    /// answers again.
    async fn answers_again_at_last(closes: bool) {
        let [trainer, other] = [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
        trainer.pedal(85.0);
        let log = trainer.log_handle();
        let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
        let ride = ride(&connections);
        ride.commands.send(UserCommand::Start).unwrap();
        while log.read().load_w.is_none() {
            sleep(Duration::from_millis(100)).await;
        }
        sleep(Duration::from_secs(1)).await;
        log.deafen(true);
        ride.commands.send(UserCommand::End).unwrap();
        let _ = ride.end().await.unwrap().devices.wait().await;
        let state = connections.state();
        let wrote = || log.read().wrote.len();
        // Three times every nine seconds, and at most ten between.
        for _ in 0..12 {
            let before = wrote();
            sleep(Duration::from_secs(20)).await;
            assert!(
                (1..=6).contains(&(wrote() - before)),
                "{:?}",
                log.read().wrote
            );
            assert!(state.borrow().trainer.unsure && log.read().load_w.is_some());
        }
        // Between two rounds: the last question is given up by then.
        let (mut before, mut since) = (wrote(), Instant::now());
        while since.elapsed() < Duration::from_secs(4) {
            sleep(Duration::from_millis(100)).await;
            if wrote() != before {
                (before, since) = (wrote(), Instant::now());
            }
        }
        log.deafen(false);
        let asked = [vec![0x00], vec![0x08, 0x01], vec![0x01]];
        if closes {
            let mut closing = connections.closing().await.unwrap();
            assert!(closing.has_let_go().await);
            closing.wait().await.unwrap();
            assert_eq!(log.read().wrote[before..], asked);
            assert_eq!(log.read().load_w, None);
            return;
        }
        sleep(Duration::from_secs(60)).await;
        assert!(!state.borrow().trainer.unsure && log.read().load_w.is_none());
        assert_eq!(log.read().wrote[before..], asked);
        connections.close().await.unwrap();
    }

    /// The app asks a trainer that does not let go three times, and that takes some
    /// ten seconds. The rider hears of it sooner, and the next program too. So does
    /// the next ride, which waits for that trainer.
    #[tokio::test(start_paused = true)]
    async fn whoever_sits_on_a_trainer_that_does_not_let_go_hears_of_it_soon() {
        for is_deaf in [false, true] {
            let [trainer, other] =
                [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
            trainer.pedal(85.0);
            let log = trainer.log_handle();
            let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
            let ride = ride(&connections);
            ride.commands.send(UserCommand::Start).unwrap();
            while log.read().load_w.is_none() {
                sleep(Duration::from_millis(100)).await;
            }
            sleep(Duration::from_secs(1)).await;
            log.deafen(is_deaf);
            ride.commands.send(UserCommand::End).unwrap();
            let ended = ride.end().await.unwrap();
            let next = self::ride(&connections);
            let state = connections.state();
            let words = || {
                let next = next.snapshots.borrow().erg.unsure;
                [state.borrow().trainer.unsure, next]
            };
            for tenth in 0..80 {
                let is_late = tenth > 31;
                let [unsure, next] = words();
                assert!(unsure == (is_deaf && is_late) || tenth == 31, "{tenth}");
                // It says so with its next second.
                assert!(next == unsure || (!next && tenth < 42), "{tenth}");
                sleep(Duration::from_millis(100)).await;
            }
            log.deafen(false);
            let _ = ended.devices.wait().await;
            sleep(Duration::from_secs(5)).await;
            assert!(words() == [false; 2] && log.read().load_w.is_none());
            next.commands.send(UserCommand::End).unwrap();
            let _ = next.end().await.unwrap().devices.wait().await;
            connections.close().await.unwrap();
        }
    }

    /// It has paused by itself, or set other watts, and then answers nothing more.
    /// The pedals turn on, and it brakes again without a word. Only an answer to
    /// what we asked of it is an end of the load.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_put_its_load_aside_has_not_let_go_by_that() {
        for says in [&[0x02, 0x02][..], &[0x08, 0xC8, 0x00]] {
            for closes in [false, true] {
                let [trainer, other] =
                    [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
                trainer.pedal(85.0);
                let log = trainer.log_handle();
                let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
                let ride = ride(&connections);
                ride.commands.send(UserCommand::Start).unwrap();
                // Until the target stays the same: the next one would be a load again.
                let mut wrote = 0;
                while std::mem::replace(&mut wrote, log.read().wrote.len()) != wrote || wrote < 3 {
                    sleep(Duration::from_secs(5)).await;
                }
                log.say(says);
                sleep(Duration::from_secs(1)).await;
                log.deafen(true);
                let state = connections.state();
                if !closes {
                    ride.commands.send(UserCommand::End).unwrap();
                    let ended = ride.end().await.unwrap();
                    sleep(DOUBT_WITHIN + Duration::from_millis(200)).await;
                    assert!(state.borrow().trainer.unsure, "{says:?}");
                    let _ = ended.devices.wait().await;
                    sleep(Duration::from_secs(15)).await;
                    assert!(state.borrow().trainer.unsure, "{says:?}");
                }
                let mut closing = connections.closing().await.unwrap();
                assert!(!closing.has_let_go().await, "{says:?} {closes}");
                assert!(closing.wait().await.is_err());
                assert!(log.read().load_w.is_some());
            }
        }
    }

    /// Another trainer takes its place while nobody looks at a list, so this one
    /// is in none from then on.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_put_away_that_does_not_let_go_is_a_doubt_as_soon_as_any_other() {
        let [trainer, other] = [1, 2].map(|n| Emulated::start(Habit::Good, Texts::default(), n));
        trainer.pedal(85.0);
        let log = trainer.log_handle();
        let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
        let ride = ride(&connections);
        ride.commands.send(UserCommand::Start).unwrap();
        while log.read().load_w.is_none() {
            sleep(Duration::from_millis(100)).await;
        }
        sleep(Duration::from_secs(1)).await;
        log.deafen(true);
        let state = connections.state();
        connections.forget(TRAINER);
        sleep(RESPONSE_TIMEOUT - Duration::from_millis(100)).await;
        assert!(!state.borrow().trainer.unsure);
        sleep(Duration::from_millis(200)).await;
        assert!(state.borrow().trainer.unsure);
        log.deafen(false);
        sleep(Duration::from_secs(15)).await;
        assert!(!state.borrow().trainer.unsure && log.read().load_w.is_none());
        ride.commands.send(UserCommand::End).unwrap();
        ride.end().await.unwrap();
        connections.close().await.unwrap();
    }

    /// Nobody has measured whether a stop alone takes the load away.
    #[tokio::test(start_paused = true)]
    async fn a_warning_ends_with_the_last_word_and_not_with_the_stop() {
        let [unsure, stopped] = [Hold::Unsure, Hold::Nothing].map(DeviceEvent::Holding);
        let source = Source::Simulator(Room::open(vec![SimConfig::default()]));
        let device = SimConfig::default().trainer_identity;
        let mut link = source.link(TRAINER, remembered(device), watch::channel(false).1, None);
        let now = Instant::now();
        // Nobody has asked it to let go.
        link.take(now, &unsure);
        link.take(now, &stopped);
        assert!(link.load.doubt().is_none());
        link.take(now, &unsure);
        link.release();
        link.take(now, &stopped);
        assert!(link.load.doubt().is_some());
        link.take(now, &DeviceEvent::Released);
        assert!(link.load.doubt().is_none());

        // The same on its way out.
        let events = mpsc::unbounded_channel().1;
        let mut last = Last::new(Sensor::Trainer, events, Load::unknown());
        last.hear(&stopped);
        assert!(last.load.doubt().is_some());
        last.hear(&DeviceEvent::Released);
        assert!(last.load.doubt().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_deaf_trainer_is_asked_until_it_has_let_go() {
        answers_again_at_last(false).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_that_closes_asks_a_trainer_in_doubt_once_more() {
        answers_again_at_last(true).await;
    }

    /// It says its cadence in messages of its own, and its wheel runs on.
    #[tokio::test(start_paused = true)]
    async fn a_wheel_that_runs_on_is_no_pedalling() {
        let source = Source::Simulator(Room::open(vec![SimConfig::default()]));
        let device = SimConfig::default().trainer_identity;
        let often = watch::channel(false).1;
        let mut link = source.link(TRAINER, remembered(device), often, None);
        let says = |cadence_rpm, speed_kph| {
            DeviceEvent::Reading(Reading {
                cadence_rpm,
                speed_kph,
                ..Reading::default()
            })
        };
        let (still, wheel) = (says(Some(0.0), None), says(None, Some(25.0)));
        let begun = Instant::now();
        link.take(begun, &still);
        link.take(begun + READING_HOLD, &wheel);
        assert!(!link.pedalling);
        // An old word about the pedals says nothing.
        link.take(begun + READING_HOLD * 2, &wheel);
        assert!(link.pedalling);
    }

    /// Whatever a link says of itself: to a ride that had one it is a loss.
    #[test]
    fn a_ride_whose_trainer_is_searched_again_has_lost_it() {
        let (events, mut heard) = mpsc::unbounded_channel();
        let mut lent = Lent::new(mpsc::unbounded_channel().1, events);
        let [searched, up, lost] =
            [Status::Connecting, Status::Connected, Status::Reconnecting].map(DeviceEvent::Status);
        for (said, is_heard) in [
            (&searched, &searched),
            (&searched, &searched),
            (&up, &up),
            (&searched, &lost),
        ] {
            lent.tell(said.clone());
            assert_eq!(heard.try_recv().unwrap(), *is_heard);
        }
    }

    /// It may come back under a new id without saying its name at once.
    #[tokio::test(start_paused = true)]
    async fn a_device_keeps_its_name_under_a_new_id() {
        let me = SimConfig::default();
        let known = remembered(me.trainer_identity.clone());
        let source = Source::Simulator(Room::open(vec![me.clone()]));
        let mut hub = Hub::new(source, [Some(known), None], true, Keeper::default());
        let found = Identity {
            id: "new".into(),
            name: None,
        };
        let link = hub.seats[0].link.as_mut().unwrap();
        link.found = watch::channel(Some(found)).1;
        let expected = Identity {
            id: "new".into(),
            name: me.trainer_identity.name,
        };
        assert_eq!(link.identity(), expected);
    }

    /// The link was lost while the question was on its way.
    #[tokio::test(start_paused = true)]
    async fn an_empty_answer_without_a_link_is_not_kept() {
        let me = SimConfig::default();
        let known = remembered(me.trainer_identity.clone());
        let source = Source::Simulator(Room::open(vec![me]));
        let mut hub = Hub::new(source, [Some(known), None], true, Keeper::default());
        for (status, is_kept) in [(Status::Lost, false), (Status::Connected, true)] {
            for event in [
                DeviceEvent::Status(status),
                DeviceEvent::Details(Details::default()),
            ] {
                hub.message(Message::Own(0, Some(event)));
            }
            assert_eq!(hub.seats[0].make().is_some(), is_kept, "{status:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_known_trainer_is_tried_often_while_there_is_a_reason_to_expect_it() {
        let me = SimConfig::default();
        let known = remembered(me.trainer_identity.clone());
        let room = Room::open(vec![me]);
        let faults = room.faults();
        let hub = Hub::new(
            Source::Simulator(room),
            [Some(known), None],
            true,
            Keeper::default(),
        );
        let mut often = hub.seats[0].often.subscribe();
        let awake = often.clone();
        let connections = Connections::open(hub, session::Source::Simulator);
        let mut rests = async |since: Instant| {
            assert!(*often.borrow());
            often.wait_for(|often| !often).await.unwrap();
            // The simulator tells what happened with its next tick.
            let after = since.elapsed().saturating_sub(SEARCH_FOR);
            assert!(after <= takeapull_sim::TICK, "{after:?}");
            // It stays that way.
            sleep(SEARCH_FOR * 2).await;
            assert!(!*often.borrow());
        };
        let moment = Duration::from_millis(200);
        rests(Instant::now()).await;

        let now = Instant::now();
        drop(connections.search());
        sleep(moment).await;
        rests(now).await;

        // No rest while somebody waits, or looks at the list.
        for list in [None, Some(TRAINER)] {
            let guard = connections.look_at(list);
            sleep(SEARCH_FOR * 5).await;
            assert!(*awake.borrow());
            drop(guard);
            sleep(moment).await;
            assert!(!*awake.borrow());
        }

        let now = Instant::now();
        let ride = ride(&connections);
        sleep(moment).await;
        rests(now).await;
        let duration = Duration::from_secs(1);
        let device = SimDevice::Trainer;
        let now = Instant::now();
        faults.put(0, Fault::Disconnect { device, duration });
        sleep(moment).await;
        rests(now).await;
        ride.commands.send(UserCommand::End).unwrap();
        let ended = ride.end().await.unwrap();
        ended.devices.wait().await.unwrap();
        let now = Instant::now();
        sleep(moment).await;
        rests(now).await;

        faults.put(0, Fault::Adapter(AdapterState::Off));
        sleep(SEARCH_FOR * 2).await;
        let now = Instant::now();
        faults.put(0, Fault::Adapter(AdapterState::On));
        sleep(moment).await;
        rests(now).await;

        let now = Instant::now();
        let other = Identity {
            id: "other".into(),
            name: None,
        };
        connections.choose(TRAINER, other);
        sleep(moment).await;
        rests(now).await;
        connections.close().await.unwrap();
    }

    /// It is away for 5 s, 15 s after its first target, and lets nobody take
    /// control again. The window must not say that the trainer has let go.
    #[tokio::test(start_paused = true)]
    async fn a_ride_without_control_after_a_loss_does_not_say_it_has_let_go() {
        for habit in [Habit::TakenOver, Habit::ComesBackSilent] {
            for ends_at_once in [true, false] {
                let what = format!("{habit}, ends at once: {ends_at_once}");
                let [trainer, other] = [1, 2].map(|n| Emulated::start(habit, Texts::default(), n));
                trainer.pedal(85.0);
                let log = trainer.log_handle();
                let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
                let state = connections.state();
                let ride = ride(&connections);
                ride.commands.send(UserCommand::Start).unwrap();
                sleep(Duration::from_secs(if ends_at_once { 17 } else { 60 })).await;
                ride.commands.send(UserCommand::End).unwrap();
                let mut ended = ride.end().await.unwrap();
                assert!(!ended.devices.has_let_go().await, "{what}");
                sleep(Duration::from_secs(60)).await;
                assert!(log.read().load_w.is_some(), "{what}");
                assert!(state.borrow().trainer.unsure, "{what}");
                let mut closing = connections.closing().await.unwrap();
                assert!(!closing.has_let_go().await, "{what}");
                assert!(closing.wait().await.is_err(), "{what}");
            }
        }
    }

    /// Numbers that look random, and are the same in every run.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }

        fn ms(&mut self, most: u64) -> Duration {
            Duration::from_millis(self.below(most))
        }
    }

    /// Up to three rides, one after the other, with losses, pauses and skips
    /// at any moment, and an end of the app at any moment.
    async fn whatever_happens(seed: u64) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            dice.below(2);
        }
        let [trainer, other] =
            [0, 1].map(|n| Emulated::start(Habit::Good, Texts::default(), seed + n));
        let log = trainer.log_handle();
        let holds = || log.read().load_w;
        let connections = Connections::in_memory([trainer.memory(), other.memory()], None);
        let state = connections.state();
        for _ in 0..=dice.below(3) {
            let mut workout = Workout::new(Origin::UserCreated);
            let mut most = 0;
            for _ in 0..=dice.below(4) {
                let watts = 60 + dice.below(200);
                let long = 3 + dice.below(60) as u32;
                most = most.max(watts);
                let kind = TargetKind::Watts;
                workout.push(Step::steady(StepRole::Work, long, kind, watts as f64));
            }
            let plan = RidePlan::new(workout, 250, 100, 400).unwrap();
            let before = log.read().wrote.len();
            let ride = connections.ride(plan, MemorySink::new()).unwrap();
            ride.commands.send(UserCommand::Start).unwrap();
            trainer.pedal(85.0);
            for _ in 0..dice.below(12) {
                let most_ms = [150, 1500, 8000, 30_000][dice.below(4) as usize];
                sleep(dice.ms(most_ms)).await;
                let away = [None, Some(400), Some(9000), Some(100_000)][dice.below(4) as usize];
                let away = away.map(|most| dice.ms(most));
                let command = match dice.below(8) {
                    0 | 1 => {
                        log.lose(away);
                        continue;
                    }
                    2 => {
                        log.lose_before_the_answer(away);
                        continue;
                    }
                    3 => {
                        trainer.pedal(dice.below(2) as f64 * 85.0);
                        continue;
                    }
                    4 | 5 => UserCommand::TogglePause,
                    6 => UserCommand::SkipStep,
                    _ => continue,
                };
                // A ride that is over takes no command.
                let _ = ride.commands.send(command);
            }
            if dice.below(4) == 0 {
                drop(ride);
            } else {
                let _ = ride.commands.send(UserCommand::End);
                let mut ended = ride.end().await.unwrap();
                if dice.below(3) == 0 {
                    log.lose(Some(dice.ms(6000)));
                }
                let has_let_go = match dice.below(2) {
                    0 => ended.devices.has_let_go().await,
                    _ => ended.devices.wait().await.is_ok(),
                };
                assert!(!has_let_go || holds().is_none(), "{seed}: {:?}", holds());
            }
            // The release may be on its way until then.
            sleep(dice.ms(40_000) + Duration::from_secs(25)).await;
            let unsure = state.borrow().trainer.unsure;
            assert!(unsure || holds().is_none(), "{seed}: {:?}", holds());
            for own in log.read().wrote[before..]
                .iter()
                .filter(|own| own[0] == 0x05)
            {
                let watts = u16::from_le_bytes([own[1], own[2]]);
                assert!(u64::from(watts) <= most, "{seed}: {watts} of {most} W");
            }
        }
        let ride = ride(&connections);
        ride.commands.send(UserCommand::Start).unwrap();
        sleep(dice.ms(20_000)).await;
        if dice.below(3) == 0 {
            log.lose(Some(dice.ms(5000)));
            sleep(dice.ms(7000)).await;
        }
        drop(ride);
        let mut closing = connections.closing().await.unwrap();
        let has_let_go = closing.has_let_go().await;
        assert!(!has_let_go || holds().is_none(), "{seed}: {:?}", holds());
        let end = closing.wait().await;
        assert!(end.is_err() || holds().is_none(), "{seed}: {:?}", holds());
        assert!(!has_let_go || end.is_ok(), "{seed}: {end:?}");
        let count = log.read().wrote.len();
        sleep(Duration::from_secs(200)).await;
        assert_eq!(log.read().wrote.len(), count, "{seed}");
    }

    /// "It has let go" is true, and the plan is the most that is asked for.
    #[test]
    fn whatever_happens_in_a_ride_the_word_of_the_brake_is_true() {
        for seed in 1..=50 {
            let mut runtime = tokio::runtime::Builder::new_current_thread();
            let runtime = runtime.enable_all().start_paused(true).build().unwrap();
            runtime.block_on(whatever_happens(seed));
        }
    }
}
