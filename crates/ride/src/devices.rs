//! Finding the devices a command names, and shutting devices down. A bench
//! gets its devices here, bare; a ride has them from [`Connections`].
//!
//! [`Connections`]: crate::Connections

use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;

use takeapull_ble::device::{self, DeviceKind, DeviceTask, Taps, Trace, TraceKind, TraceSender};
use takeapull_ble::probe::{Bluetooth, Device, ProbeError, Searched};
use takeapull_ble::search::Rule;
use takeapull_core::device::{Details, DeviceEvent, Hold, Identity};
use takeapull_core::session::Sensor;
use takeapull_engine::DeviceLink;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout_at};

use crate::doubt::{Keeper, Kept, Load, Watched, in_doubt};

/// How long to wait for Bluetooth to be ready, which on macOS includes
/// answering the permission prompt on first use.
pub const BLUETOOTH_READY_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for the trainer to confirm the stop and disconnect.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(20);

/// A device to look for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    /// A device id, or part of the name of a fitness device.
    pub query: String,
    /// Whether it is the device remembered from an earlier ride, not one
    /// the rider just named.
    pub remembered: bool,
    /// For a remembered device, the full name it advertised: it finds the
    /// device again under a new id. Local only.
    pub name: Option<String>,
}

impl Wanted {
    /// A device the rider named.
    pub fn named(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            remembered: false,
            name: None,
        }
    }

    /// The device remembered from an earlier ride: its id, and its name if
    /// it is known.
    pub fn remembered(id: impl Into<String>, name: Option<String>) -> Self {
        Self {
            query: id.into(),
            remembered: true,
            name,
        }
    }

    /// The rule that tells it from the other devices nearby.
    pub(crate) fn rule(&self) -> Rule {
        if self.remembered {
            Rule::Remembered {
                id: self.query.clone(),
                name: self.name.clone(),
            }
        } else {
            Rule::Named(self.query.clone())
        }
    }
}

/// The devices a command wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceChoice {
    pub trainer: Wanted,
    pub heart_rate: Option<Wanted>,
    /// How long to look for each device.
    pub scan: Duration,
}

/// What the search at launch saw, into the trace if one is kept. Names no
/// device.
fn trace_search(trace: Option<&TraceSender>, device: DeviceKind, searched: &Searched) {
    let Some(trace) = trace else {
        return;
    };
    let at = Instant::now();
    let _ = trace.send(Trace {
        at,
        device,
        kind: TraceKind::LaunchScan(searched.report),
    });
    if searched.device.is_some() && searched.report.wanted.is_some_and(|w| w.new_id) {
        let _ = trace.send(Trace {
            at,
            device,
            kind: TraceKind::NewId,
        });
    }
}

/// What the rider knows a wanted device by, for an error.
fn label(wanted: &Wanted) -> String {
    match &wanted.name {
        Some(name) if wanted.remembered => name.clone(),
        _ => wanted.query.clone(),
    }
}

/// What happens while the devices are opened, for the client to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenProgress {
    Looking {
        sensor: Sensor,
        wanted: Wanted,
    },
    Found {
        sensor: Sensor,
        device: Identity,
    },
    /// The sensor is not around yet: the ride starts without it, and it
    /// joins when it appears.
    Later {
        sensor: Sensor,
    },
}

/// Bluetooth is not usable, or a device was not found.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
pub struct OpenError {
    /// The device that was looked for; `None` when Bluetooth itself failed.
    pub sensor: Option<Sensor>,
    #[source]
    pub source: ProbeError,
}

/// Bluetooth, and the devices of a [`DeviceChoice`] there.
pub(crate) struct AtHand {
    pub bluetooth: Bluetooth,
    pub trainer: Device,
    /// One that is not around yet is still only wanted.
    pub heart_rate: Option<Result<Device, Wanted>>,
}

/// Waits for Bluetooth and finds the devices. Both are looked for at the same
/// time, for up to the scan time each; see [`Bluetooth::search`]. `left`: the
/// ids of trainers in doubt, see [`Bluetooth::rest`].
///
/// The trainer has to be found. A heart-rate sensor not around yet never holds
/// anything back: it can join when it appears.
pub(crate) async fn find(
    choice: DeviceChoice,
    left: Vec<String>,
    trace: Option<&TraceSender>,
    mut progress: impl FnMut(OpenProgress),
) -> Result<AtHand, OpenError> {
    let DeviceChoice {
        trainer,
        heart_rate,
        scan,
    } = choice;
    let bluetooth = Bluetooth::open(BLUETOOTH_READY_TIMEOUT)
        .await
        .map_err(|source| OpenError {
            sensor: None,
            source,
        })?;
    left.iter().for_each(|id| bluetooth.rest(id));
    if let Some(wanted) = &heart_rate {
        progress(OpenProgress::Looking {
            sensor: Sensor::HeartRate,
            wanted: wanted.clone(),
        });
    }
    progress(OpenProgress::Looking {
        sensor: Sensor::Trainer,
        wanted: trainer.clone(),
    });
    let look =
        |wanted: &Wanted, kind: DeviceKind| bluetooth.search(wanted.rule(), kind.services(), scan);
    let (trainer_search, strap_search) = tokio::join!(look(&trainer, DeviceKind::Trainer), async {
        match &heart_rate {
            Some(wanted) => Some(look(wanted, DeviceKind::HeartRate).await),
            None => None,
        }
    });

    let error = |sensor| {
        move |source| OpenError {
            sensor: Some(sensor),
            source,
        }
    };
    let trainer_search = trainer_search.map_err(error(Sensor::Trainer))?;
    trace_search(trace, DeviceKind::Trainer, &trainer_search);
    let Searched {
        device, ambiguous, ..
    } = trainer_search;
    let trainer = match device {
        Some(device) => device,
        None if !ambiguous.is_empty() => {
            return Err(error(Sensor::Trainer)(ProbeError::Ambiguous {
                query: label(&trainer),
                candidates: ambiguous,
            }));
        }
        None => {
            return Err(error(Sensor::Trainer)(ProbeError::NotFound(trainer.query)));
        }
    };
    let heart_rate = match (heart_rate, strap_search) {
        (Some(wanted), Some(searched)) => {
            let searched = searched.map_err(error(Sensor::HeartRate))?;
            trace_search(trace, DeviceKind::HeartRate, &searched);
            match searched.device {
                Some(device) => Some(Ok(device)),
                // Named by part of a name that fits more than one: the
                // rider has to say which.
                None if !searched.ambiguous.is_empty() && !wanted.remembered => {
                    return Err(error(Sensor::HeartRate)(ProbeError::Ambiguous {
                        query: wanted.query,
                        candidates: searched.ambiguous,
                    }));
                }
                None => Some(Err(wanted)),
            }
        }
        _ => None,
    };

    progress(OpenProgress::Found {
        sensor: Sensor::Trainer,
        device: trainer.identity(),
    });
    match &heart_rate {
        Some(Ok(device)) => progress(OpenProgress::Found {
            sensor: Sensor::HeartRate,
            device: device.identity(),
        }),
        Some(Err(_)) => progress(OpenProgress::Later {
            sensor: Sensor::HeartRate,
        }),
        None => {}
    }
    Ok(AtHand {
        bluetooth,
        trainer,
        heart_rate,
    })
}

/// The devices of a bench, running.
pub struct Devices {
    pub trainer: DeviceLink,
    pub heart_rate: Option<DeviceLink>,
    /// Has to hear every event of the trainer.
    pub watched: Watched,
}

impl Devices {
    /// Finds the devices and opens them. The trainer has to be found; a
    /// heart-rate sensor joins when it appears. What `taps` hands out closes
    /// once both have shut down. `kept`: as in [`Connections::find`].
    ///
    /// [`Connections::find`]: crate::Connections::find
    pub async fn open(
        choice: DeviceChoice,
        mut kept: Kept,
        taps: Taps,
        progress: impl FnMut(OpenProgress),
    ) -> Result<Self, OpenError> {
        let left = in_doubt(&mut kept);
        let at_hand = find(choice, left, taps.trace.as_ref(), progress).await?;
        let heart_rate = at_hand.heart_rate.map(|strap| match strap {
            Ok(device) => device::spawn_heart_rate(&device, taps.clone()),
            Err(wanted) => device::spawn_later(
                &at_hand.bluetooth,
                DeviceKind::HeartRate,
                wanted.rule(),
                device::always_often(),
                taps.clone(),
            ),
        });
        Ok(Self {
            watched: Watched::new(&at_hand.trainer.identity().id, kept),
            trainer: link(device::spawn_trainer(&at_hand.trainer, taps)),
            heart_rate: heart_rate.map(link),
        })
    }
}

/// The channels of a Bluetooth device, as the engine takes them.
pub(crate) fn link(task: DeviceTask) -> DeviceLink {
    DeviceLink {
        commands: task.commands,
        events: task.events,
    }
}

/// The devices would not shut down in time.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShutdownError {
    #[error(
        "the trainer did not confirm the stop within {} s; stop pedalling, it lets go once the \
         link closes",
        .0.as_secs()
    )]
    Timeout(Duration),
    /// Every link is closed, and that should make it let go, but the trainer
    /// itself never said so.
    #[error(
        "the trainer did not confirm that it let go and may still brake; if the pedals are heavy, \
         stop pedalling and unplug it"
    )]
    NotReleased,
    #[error("the connections failed")]
    Connections,
}

/// A device that shuts down.
#[derive(Debug)]
pub(crate) struct Last {
    pub sensor: Sensor,
    /// Of a trainer that a [`Keeper`] is to hear of.
    pub id: Option<String>,
    pub events: mpsc::UnboundedReceiver<DeviceEvent>,
    /// What it may still brake for.
    pub load: Load,
    /// The rider has felt since that nothing is on its brake. Nothing was asked
    /// of it after that, so what it does not confirm is no doubt.
    pub is_felt: bool,
    /// It has said its last word.
    is_done: bool,
}

impl Last {
    /// Its command channel is closed. `load`: what it was left with before.
    pub fn new(sensor: Sensor, events: mpsc::UnboundedReceiver<DeviceEvent>, load: Load) -> Self {
        Self {
            sensor,
            id: None,
            events,
            load,
            is_felt: false,
            is_done: false,
        }
    }

    pub fn hear(&mut self, event: &DeviceEvent) {
        self.is_done |= *event == DeviceEvent::Released;
        self.load.note(event);
        if self.is_done {
            self.load.settle();
        }
    }

    /// Whether it may still brake, for whoever links to it next.
    fn tell(&self, keeper: &mut Keeper) {
        match &self.id {
            Some(id) if self.is_felt => keeper.end(id),
            Some(id) => keeper.set(id, self.load),
            None => {}
        }
    }

    /// Whether anybody has to wait until it lets go.
    fn counts(&self) -> bool {
        self.sensor == Sensor::Trainer && !self.is_felt
    }
}

/// Devices on their way out. Their command channels are closed, which
/// stops and releases the trainer; what is left is to wait until each
/// device has confirmed and disconnected, for at most [`SHUTDOWN_WAIT`].
/// A device lent by [`Connections`] is only given back: its link stays, and it
/// may still say its make.
///
/// Dropping it gives up waiting: the devices still shut down by
/// themselves.
///
/// [`Connections`]: crate::Connections
pub struct Closing {
    devices: Vec<Last>,
    /// A trainer has gone and has not confirmed that it let go.
    unsure: bool,
    /// Writes down which one, for the next program.
    keeper: Keeper,
    deadline: Instant,
}

impl Closing {
    /// Closes the command channels of the devices given.
    pub fn new(trainer: Option<DeviceLink>, heart_rate: Option<DeviceLink>) -> Self {
        // Dropping the sender is the shutdown request.
        let events =
            |sensor| move |link: DeviceLink| Last::new(sensor, link.events, Load::default());
        let trainer = trainer.map(events(Sensor::Trainer));
        let heart_rate = heart_rate.map(events(Sensor::HeartRate));
        let devices = trainer.into_iter().chain(heart_rate).collect();
        Self::of(devices, false, Keeper::default())
    }

    /// The same for a trainer whose events were heard before: what it was left
    /// with then counts until it says otherwise, and is written down.
    pub fn after(mut self, heard: Watched) -> Self {
        let trainer = |last: &&mut Last| last.sensor == Sensor::Trainer;
        if let Some(last) = self.devices.iter_mut().find(trainer) {
            last.load = heard.load;
            last.id = Some(heard.trainer.clone());
            self.keeper = heard.given_up();
        }
        self
    }

    /// Devices whose command channels are closed. `unsure`: a trainer has gone
    /// before them and had not confirmed that it let go.
    pub(crate) fn of(devices: Vec<Last>, unsure: bool, mut keeper: Keeper) -> Self {
        // A program that is ended while it waits leaves that behind.
        devices.iter().for_each(|last| last.tell(&mut keeper));
        Self {
            devices,
            unsure,
            keeper,
            deadline: Instant::now() + SHUTDOWN_WAIT,
        }
    }

    /// The next thing a device says while it shuts down. `Ok(None)` once
    /// every device is gone. A heart-rate sensor that is still there at
    /// the deadline is left alone; a trainer is an error, because it may
    /// still hold a load. So is one that is gone without having confirmed
    /// that it let go: that is said once, when all are gone.
    pub async fn next(&mut self) -> Result<Option<(Sensor, DeviceEvent)>, ShutdownError> {
        while !self.devices.is_empty() {
            if let Some(own) = self.hear().await? {
                return Ok(Some(own));
            }
        }
        if std::mem::take(&mut self.unsure) {
            return Err(ShutdownError::NotReleased);
        }
        Ok(None)
    }

    /// What one of the devices says, or `None` if one is gone or was given up.
    async fn hear(&mut self) -> Result<Option<(Sensor, DeviceEvent)>, ShutdownError> {
        let devices = &mut self.devices;
        let next = poll_fn(|cx| {
            for (i, last) in devices.iter_mut().enumerate() {
                if let Poll::Ready(event) = last.events.poll_recv(cx) {
                    return Poll::Ready((i, event));
                }
            }
            Poll::Pending
        });
        match timeout_at(self.deadline, next).await {
            Ok((i, Some(event))) => {
                let last = &mut self.devices[i];
                last.hear(&event);
                if last.is_done {
                    last.tell(&mut self.keeper);
                }
                return Ok(Some((last.sensor, event)));
            }
            Ok((i, None)) => {
                let mut last = self.devices.remove(i);
                // Nobody hears of it any more.
                last.load.is_out_of_sight();
                last.tell(&mut self.keeper);
                // One whose task ended before it had let go counts too.
                self.unsure |= last.counts() && last.load.may_hold();
            }
            Err(_) if self.devices.iter().any(Last::counts) => {
                let silent = self.devices.iter_mut();
                for last in silent.filter(|last| last.counts() && !last.is_done) {
                    last.load.becomes(Hold::Unsure);
                    last.tell(&mut self.keeper);
                }
                return Err(ShutdownError::Timeout(SHUTDOWN_WAIT));
            }
            Err(_) => self.devices.clear(),
        }
        Ok(None)
    }

    /// Whether every trainer has confirmed that it let go, as soon as that is
    /// known. The links may still be there then, and closing one can take
    /// seconds: [`Closing::wait`] says the same once they are gone.
    pub async fn has_let_go(&mut self) -> bool {
        loop {
            let mut trainers = self.devices.iter().filter(|last| last.counts());
            if self.unsure || trainers.clone().any(|l| l.is_done && l.load.may_hold()) {
                return false;
            }
            if trainers.all(|l| l.is_done) {
                return true;
            }
            if self.hear().await.is_err() {
                return false;
            }
        }
    }

    /// Waits until it is written down whether a trainer may still brake: for
    /// whoever has taken every word of [`Closing::next`].
    pub async fn finish(self) {
        self.keeper.finish().await;
    }

    /// Waits until every device is gone, and then until it is written down if a
    /// trainer may still brake. The disk comes last.
    pub async fn wait(self) -> Result<(), ShutdownError> {
        self.told().await.1
    }

    /// The same, with what the devices of a ride have said of their make
    /// meanwhile. The session of the ride is over by then and does not have it.
    pub async fn told(mut self) -> (Vec<(Sensor, Details)>, Result<(), ShutdownError>) {
        let mut said = Vec::new();
        let gone = loop {
            match self.next().await {
                Ok(Some((sensor, DeviceEvent::Details(own)))) => {
                    if own != Details::default() {
                        said.push((sensor, own));
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        };
        self.finish().await;
        (said, gone)
    }
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::{Command, Refusal, Request, Status};

    use super::*;

    /// A device that says "connected" when its commands close, `after`
    /// later, and is gone; or never answers.
    fn fake(after: Option<Duration>) -> DeviceLink {
        let (commands, mut command_rx) = mpsc::unbounded_channel::<Command>();
        let (event_tx, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while command_rx.recv().await.is_some() {}
            match after {
                Some(after) => {
                    tokio::time::sleep(after).await;
                    let _ = event_tx.send(DeviceEvent::Status(Status::Connected));
                }
                None => std::future::pending().await,
            }
        });
        DeviceLink { commands, events }
    }

    /// It answered the question for control, and not that for the end.
    #[test]
    fn a_trainer_that_is_done_and_holds_something_leaves_a_doubt() {
        let mut load = Load::unknown();
        load.hear(&DeviceEvent::Status(Status::InControl));
        // Control alone says nothing of its brake.
        assert!(load.is_unsure());
        load.hear(&DeviceEvent::Released);
        assert!(load.is_unsure());
        load.hear(&DeviceEvent::Holding(Hold::Nothing));
        load.hear(&DeviceEvent::Released);
        assert!(!load.may_hold());
    }

    /// Only the word of the trainer counts, and the device task has said it before
    /// anything else that it tells of.
    #[test]
    fn what_a_trainer_holds_is_what_it_says_last() {
        let request = Request::Command(Command::Stop);
        let reason = Refusal::NoResponse;
        for (says, may_hold, unsure) in [
            (Hold::Nothing, false, false),
            (Hold::Coming, true, false),
            (Hold::Power(150), true, false),
            (Hold::Aside, true, false),
            (Hold::Unsure, true, true),
        ] {
            let mut load = Load::default();
            load.hear(&DeviceEvent::Holding(says));
            load.hear(&DeviceEvent::Refused { request, reason });
            load.hear(&DeviceEvent::Status(Status::InControl));
            load.hear(&DeviceEvent::Released);
            assert_eq!(
                (load.may_hold(), load.is_unsure()),
                (may_hold, unsure),
                "{says:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn closing_passes_the_last_events_on_and_ends() {
        let start = Instant::now();
        let mut closing = Closing::new(
            Some(fake(Some(Duration::from_secs(2)))),
            Some(fake(Some(Duration::from_secs(1)))),
        );
        let connected = DeviceEvent::Status(Status::Connected);
        assert_eq!(
            closing.next().await,
            Ok(Some((Sensor::HeartRate, connected.clone())))
        );
        assert_eq!(closing.next().await, Ok(Some((Sensor::Trainer, connected))));
        assert_eq!(closing.next().await, Ok(None));
        assert_eq!(start.elapsed(), Duration::from_secs(2));
        // Asking again is harmless.
        assert_eq!(closing.next().await, Ok(None));
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_never_confirms_is_an_error() {
        let start = Instant::now();
        let closing = Closing::new(Some(fake(None)), None);
        let err = closing.wait().await.unwrap_err();
        assert_eq!(err, ShutdownError::Timeout(SHUTDOWN_WAIT));
        assert!(err.to_string().contains("within 20 s"), "{err}");
        assert_eq!(start.elapsed(), SHUTDOWN_WAIT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_did_not_confirm_is_named_once_everything_is_gone() {
        let refused = |reason| DeviceEvent::Refused {
            request: Request::Release,
            reason,
        };
        let holds =
            |watts: Option<u16>| DeviceEvent::Holding(watts.map_or(Hold::Nothing, Hold::Power));
        let unsure = DeviceEvent::Holding(Hold::Unsure);
        let control = DeviceEvent::Status(Status::InControl);
        let lost = DeviceEvent::Status(Status::Lost);
        let connected = DeviceEvent::Status(Status::Connected);
        for (events, lets_go) in [
            (vec![DeviceEvent::Released], true),
            (vec![holds(Some(200)), holds(None)], true),
            // It has stopped, and does not know the reset, or never answers it.
            (vec![holds(None), refused(Refusal::NotSupported)], true),
            (vec![holds(None), refused(Refusal::NoResponse)], true),
            (vec![holds(None), refused(Refusal::Failed)], true),
            (
                vec![holds(Some(200)), refused(Refusal::NotSupported)],
                false,
            ),
            // A later ride that it let go of.
            (vec![refused(Refusal::NoResponse), control.clone()], true),
            // The link went under load, and with it the way to know.
            (vec![holds(Some(200)), lost.clone(), unsure.clone()], false),
            (vec![holds(Some(200)), lost.clone(), connected], false),
            // It is asked again, and has not said yet that it has stopped.
            (vec![holds(Some(200)), lost.clone(), control.clone()], false),
            (
                vec![
                    holds(Some(200)),
                    lost.clone(),
                    control.clone(),
                    lost.clone(),
                ],
                false,
            ),
            (
                vec![holds(Some(200)), lost.clone(), control, holds(None)],
                true,
            ),
            // The link went before the first target was answered.
            (vec![unsure.clone(), lost.clone()], false),
            // Its task ended under load, without a word.
            (vec![holds(Some(200))], false),
            // The one after it was not answered, and then the link went.
            (vec![holds(Some(200)), unsure.clone(), lost.clone()], false),
            // Not answered, but stopped.
            (
                vec![holds(Some(200)), unsure, holds(None), lost.clone()],
                true,
            ),
            // It held nothing.
            (vec![holds(Some(200)), holds(None), lost], true),
        ] {
            let (commands, _) = mpsc::unbounded_channel();
            let (event_tx, link) = mpsc::unbounded_channel();
            for event in &events {
                event_tx.send(event.clone()).unwrap();
            }
            drop(event_tx);
            let trainer = DeviceLink {
                commands,
                events: link,
            };
            // Whether that came before or after the end makes no difference.
            let mut before = Watched::default();
            events.iter().for_each(|event| before.hear(event));
            let gone = Closing::new(Some(fake(Some(Duration::ZERO))), None).after(before);
            let expected = lets_go.then_some(()).ok_or(ShutdownError::NotReleased);
            assert_eq!(gone.wait().await, expected, "{events:?}");

            let mut closing = Closing::new(Some(trainer), Some(fake(Some(SHUTDOWN_WAIT / 2))));
            let mut heard = 0;
            let closed = loop {
                match closing.next().await {
                    Ok(Some(_)) => heard += 1,
                    Ok(None) => break Ok(()),
                    Err(error) => break Err(error),
                }
            };
            assert_eq!((closed, heard), (expected, events.len() + 1), "{events:?}");
            // It is said once.
            assert_eq!(closing.next().await, Ok(None));
        }
    }

    /// The links take their time, that of the sensor even longer.
    #[tokio::test(start_paused = true)]
    async fn whether_a_trainer_has_let_go_is_known_before_the_links_are_gone() {
        let holds = |hold| DeviceEvent::Holding(hold);
        let silent = DeviceEvent::Refused {
            request: Request::Release,
            reason: Refusal::NoResponse,
        };
        for (events, lets_go) in [
            (vec![holds(Hold::Power(200)), holds(Hold::Nothing)], true),
            (vec![], true),
            (vec![holds(Hold::Power(200)), silent], false),
            (vec![holds(Hold::Power(200)), holds(Hold::Unsure)], false),
        ] {
            let (commands, mut command_rx) = mpsc::unbounded_channel::<Command>();
            let (event_tx, link) = mpsc::unbounded_channel();
            let said = events.clone();
            tokio::spawn(async move {
                while command_rx.recv().await.is_some() {}
                for event in said.into_iter().chain([DeviceEvent::Released]) {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    event_tx.send(event).unwrap();
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            });
            let trainer = DeviceLink {
                commands,
                events: link,
            };
            let begun = Instant::now();
            let mut closing = Closing::new(Some(trainer), Some(fake(Some(SHUTDOWN_WAIT / 2))));
            assert_eq!(closing.has_let_go().await, lets_go, "{events:?}");
            let known = Duration::from_secs(1 + events.len() as u64);
            assert_eq!(begun.elapsed(), known, "{events:?}");
            // It is known from now on, and said once more at the end.
            assert_eq!(closing.has_let_go().await, lets_go);
            let expected = lets_go.then_some(()).ok_or(ShutdownError::NotReleased);
            assert_eq!(closing.wait().await, expected);
            assert_eq!(begun.elapsed(), SHUTDOWN_WAIT / 2);
        }
        // One whose task ends without a word is not waited for longer, and one
        // before it that had not let go is known at once.
        let mut nobody = Closing::new(None, Some(fake(None)));
        assert!(nobody.has_let_go().await);
        let mut before = Closing::of(Vec::new(), true, Keeper::default());
        assert!(!before.has_let_go().await);
        assert_eq!(before.wait().await, Err(ShutdownError::NotReleased));
        let gone = Closing::new(Some(fake(Some(Duration::ZERO))), Some(fake(None)));
        let mut before = Watched::default();
        before.load = Load::unknown();
        assert!(!gone.after(before).has_let_go().await);
        let begun = Instant::now();
        let mut hangs = Closing::new(Some(fake(None)), None);
        assert!(!hangs.has_let_go().await);
        assert_eq!(begun.elapsed(), SHUTDOWN_WAIT);
        let hung = Err(ShutdownError::Timeout(SHUTDOWN_WAIT));
        assert_eq!(hangs.wait().await, hung);
    }

    #[tokio::test(start_paused = true)]
    async fn a_sensor_that_never_confirms_is_left_alone() {
        let start = Instant::now();
        let closing = Closing::new(Some(fake(Some(Duration::from_secs(1)))), Some(fake(None)));
        assert_eq!(closing.wait().await, Ok(()));
        assert_eq!(start.elapsed(), SHUTDOWN_WAIT);
    }
}
