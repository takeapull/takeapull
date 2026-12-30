//! Bluetooth devices behind the device boundary of
//! [`takeapull_core::device`]: each device is a tokio task that takes
//! [`Command`]s and sends [`DeviceEvent`]s.
//!
//! - [`spawn_trainer`]: a smart trainer. Readings from FTMS Indoor Bike Data,
//!   or from Cycling Power when the trainer has no Fitness Machine service.
//!   Control through the Fitness Machine Control Point, driven by
//!   [`FtmsController`].
//! - [`spawn_heart_rate`]: a heart-rate sensor (strap, armband or watch
//!   broadcast). Read-only: it takes no commands, and nothing is ever
//!   written to it.
//! - [`spawn_later`]: either of them, not found yet: it keeps looking, and
//!   joins when it appears.
//!
//! Both keep their link up on their own: when it drops they report
//! [`Status::Lost`], then reconnect with a growing pause between attempts,
//! for as long as they run. Whoever drives them decides what a long loss
//! means, and with [`Often`] when the radio may rest. A device stays [`Status::Connecting`] until its first link is
//! up, and is [`Status::Reconnecting`] only after a loss.
//!
//! - Every step of setting up a link has a time limit: a call that hangs
//!   is a failed attempt, and the next one follows.
//! - So has a request on a link that is up. With an answer owed a link takes no
//!   other request, because no system sends the next one before that answer,
//!   also when nobody waits for it any more. Where a link can be ended then,
//!   that is done at once, and the next one follows. Where it cannot, on
//!   Windows, nothing is closed and nothing more is sent: the readings go on,
//!   the load is unknown, and the system breaks the link after 30 s. See
//!   [`crate::aside::ENDS_AT_ONCE`].
//! - [`Status::Lost`] is said before the link is closed: closing can take half
//!   a minute. It keeps nobody waiting but the next link to the same device,
//!   which begins once the old one is gone, and the end of the task for
//!   [`CLOSE_WAIT`] at most. See [`crate::aside`].
//! - A value that did not come in time is not asked for again: the next link
//!   does without it, or with what the device said on an earlier one.
//! - Every attempt after the first finds the device again and takes a new
//!   handle to it: on macOS the one from before the link dropped is dead
//!   until the system has handed the device out again. See [`link_up`] for
//!   how: by the id it had, and at the same time by a scan that also finds it
//!   under a new id, by the rule the rider gave and never a wider one (see
//!   [`crate::search`]).
//! - The adapter's power state is watched. Switched off, a link is lost at
//!   once and no attempt is made; switched on, the next attempt starts at
//!   once.
//!
//! One device can be both, a trainer that passes a heart rate on: its two tasks
//! share one link. A heart-rate sensor never takes it from the trainer, and a
//! trainer that goes leaves it up, unless only its end is sure to make the
//! trainer let go. See [`crate::role`].
//!
//! Which device a link is up with is handed out as an [`Identity`], so
//! that a client can remember it, also under a new id.
//!
//! A trainer is only listened to until the first command, which takes
//! control. [`Command::Release`] gives it back and keeps the link; a trainer
//! that does not confirm that in time is let go by dropping its link. Then
//! nobody links to it again before that link is gone for certain, neither this
//! task nor another one: see [`crate::role::REST`]. A link that went by itself
//! has no such rest.
//!
//! Dropping the command sender shuts a device down; for a trainer that means
//! stop, reset (which gives control back), [`DeviceEvent::Released`] and
//! disconnect. The event channel closes when the task is done.
//!
//! The only characteristic ever written is the Fitness Machine Control
//! Point, through a single write function. Subscribing to
//! notifications sets the client configuration descriptor through the
//! platform's subscribe call, as the probe does.
//!
//! A device is subscribed to what the app reads and to nothing else: for a
//! trainer the control point, the machine status and one source of
//! readings. A device whose traffic is captured is also subscribed to the
//! rest of what its profile knows, so that the capture shows it.
//!
//! A device is asked for its make when somebody wants to know it
//! ([`Command::Describe`]) and not by itself: one that does not answer costs
//! the link. Never for its serial number: see [`crate::details`].
//!
//! What the task does with its link can be followed as [`Trace`] records:
//! statuses, attempts, the strategy of each and why they failed, what each
//! scan saw, the adapter's state, and what is asked of a trainer and what it
//! says to that. They name the device's role and never its name or id, and no
//! reading is among them.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use btleplug::api::{CharPropFlags, Characteristic, Peripheral as _, WriteType};
use btleplug::platform::Peripheral;
use futures::{Stream, StreamExt};
use takeapull_core::device::{
    Absence, AdapterState, CadenceCheck, Command, Details, DeviceEvent, Identity, Refusal, Request,
    Status,
};
use takeapull_core::session::ControlProtocol;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, sleep, sleep_until, timeout};
use uuid::Uuid;

use crate::adapter;
use crate::aside::{Aside, ENDS_AT_ONCE, Thread};
use crate::control_point::{ControlRequest, ControlResponse, ResultCode, op_code_name};
use crate::controller::{self, FtmsController, Input, Output};
use crate::decode::FitnessMachineStatus;
use crate::decode::ftms::status_name;
use crate::details;
use crate::gatt::{self, characteristic as ch, service};
use crate::probe::{Bluetooth, Device, ProbeError, name_on_the_air};
use crate::readings::{self, PowerSource, TrainerReadings};
use crate::role::{End, REST, Role};
use crate::search::{Candidate, Rule, ScanReport, Sightings, Target, Verdict};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const DISCOVER_TIMEOUT: Duration = Duration::from_secs(20);
/// A read, a subscription, opening the notification stream, a link check,
/// retrieving a device by its id.
const OPERATION_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a scan looks for a device while an attempt finds it again.
/// Long enough for a sensor that advertises once a second or slower.
pub const SCAN_WINDOW: Duration = Duration::from_secs(10);
/// How long a control point write may take to be acknowledged.
const WRITE_TIMEOUT: Duration = controller::RESPONSE_TIMEOUT;
/// How often the link is checked while it is up.
const LINK_CHECK: Duration = Duration::from_secs(1);
/// How long a trainer may take to confirm that it lets go, on a release or a
/// shutdown, before the link is closed anyway.
const RELEASE_TIMEOUT: Duration = Duration::from_secs(10);
/// A link that stayed up this long resets the reconnect pause.
const STABLE_LINK: Duration = Duration::from_secs(30);
/// How long the end of the task waits until its link is closed. The trainer has
/// let go before that, or has not said so in its time. BlueZ takes about two
/// seconds.
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// Closing that takes longer than this is noted in the trace.
const LONG_CLOSING: Duration = Duration::from_secs(1);
/// The longest pause between reconnect attempts.
const MAX_BACKOFF: Duration = Duration::from_secs(10);
/// How long a device may take to say its make, all of it together.
const DETAILS_TIMEOUT: Duration = Duration::from_secs(2);
/// Longest pause while nobody waits for the device.
const MAX_REST: Duration = Duration::from_secs(30);

/// A running device.
pub struct DeviceTask {
    /// Commands to the device. Drop it to shut the device down.
    pub commands: mpsc::UnboundedSender<Command>,
    /// Events from the device. Closed when the task has ended.
    pub events: mpsc::UnboundedReceiver<DeviceEvent>,
    /// The device the link is up with, set before each
    /// [`Status::Connected`]: it changes when the device comes back under a
    /// new id. Local only.
    pub found: watch::Receiver<Option<Identity>>,
    /// The task. It ends once shutdown is done.
    pub task: JoinHandle<()>,
}

/// Which kind of device a [`Traffic`] or [`Trace`] record comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Trainer,
    HeartRate,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Trainer => "trainer",
            Self::HeartRate => "heart_rate",
        }
    }

    /// The services a device of this kind has, to find it among the devices
    /// connected to this computer already.
    pub fn services(self) -> &'static [u16] {
        match self {
            Self::Trainer => &[service::FITNESS_MACHINE, service::CYCLING_POWER],
            Self::HeartRate => &[service::HEART_RATE],
        }
    }

    /// The service that a device of this kind is known by when nobody has
    /// named it. A power meter has Cycling Power too, and is no trainer.
    pub fn advertises(self) -> u16 {
        match self {
            Self::Trainer => service::FITNESS_MACHINE,
            Self::HeartRate => service::HEART_RATE,
        }
    }
}

/// What a [`Traffic`] record is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrafficKind {
    /// A notification or an indication from the device.
    Notification,
    /// A write about to be sent.
    Write,
    /// A write that failed, and why.
    WriteFailed(String),
    /// A value read once the link was up.
    Read,
    /// A service the device has: its UUID, and no value.
    Service,
}

/// One value on the air, for captures: every notification and indication
/// received and every write sent, and once per link what the device offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Traffic {
    pub at: Instant,
    pub device: DeviceKind,
    pub kind: TrafficKind,
    pub characteristic: Uuid,
    pub value: Vec<u8>,
}

/// Where [`Traffic`] records go.
pub type TrafficSender = mpsc::UnboundedSender<Traffic>;

/// A step of setting up a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Finding the device in a scan, for want of a handle to it.
    Find,
    Connect,
    Discover,
    Notifications,
    Read(u16),
    Subscribe(u16),
    /// The subscriptions as a whole: none could be made.
    Subscriptions,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Find => f.write_str("find"),
            Self::Connect => f.write_str("connect"),
            Self::Discover => f.write_str("service discovery"),
            Self::Notifications => f.write_str("notification stream"),
            Self::Read(short) => write!(f, "read {short:#06X}"),
            Self::Subscribe(short) => write!(f, "subscribe {short:#06X}"),
            Self::Subscriptions => f.write_str("subscriptions"),
        }
    }
}

/// Why a link that was up is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossCause {
    /// The notification stream ended.
    StreamEnded,
    /// The periodic check found the link down.
    NotConnected,
    /// The adapter was switched off.
    AdapterOff,
    /// A read failed, and the link was down; or it was not answered in time.
    ReadFailed(String),
    /// The same of a control point write.
    WriteFailed(String),
    /// Given up by this app: the trainer did not confirm that it lets go.
    NotReleased,
}

impl fmt::Display for LossCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StreamEnded => f.write_str("notification stream ended"),
            Self::NotConnected => f.write_str("link check: not connected"),
            Self::AdapterOff => f.write_str("adapter off"),
            Self::ReadFailed(err) => write!(f, "read failed: {err}"),
            Self::WriteFailed(err) => write!(f, "write failed: {err}"),
            Self::NotReleased => {
                f.write_str("given up by this app, because the release was not confirmed")
            }
        }
    }
}

/// How an attempt gets the handle it connects to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// The handle the search at launch found.
    FromLaunch,
    /// A handle retrieved by the id the device had last, connecting while a
    /// scan looks for the device under any id.
    ByIdAndScan,
    /// A scan first, then a connect to what it found: there is no id to
    /// retrieve by, or the system handed out no handle for it.
    ScanFirst,
}

impl fmt::Display for Strategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FromLaunch => "handle from the search at launch",
            Self::ByIdAndScan => "retrieved by id, scan alongside",
            Self::ScanFirst => "scan first",
        })
    }
}

/// What a device task did with its link.
#[derive(Debug, Clone, PartialEq)]
pub enum TraceKind {
    /// The status sent to the engine.
    Status(Status),
    /// An attempt to set up the link begins, counted from 1, and how it
    /// gets its handle.
    Attempt(u32, Strategy),
    /// A step failed, which fails the attempt.
    Failed { step: Step, error: String },
    /// A read or a subscription was refused; the attempt goes on without
    /// it.
    Skipped { step: Step, error: String },
    /// The link that was up is gone.
    Lost(LossCause),
    /// The adapter's power state changed.
    Adapter(AdapterState),
    /// The adapter is not on: no attempt until it is.
    WaitingForAdapter,
    /// The search at launch, before the task started.
    LaunchScan(ScanReport),
    /// What a scan of an attempt saw.
    Scan(ScanReport),
    /// A scan could not run.
    ScanFailed(String),
    /// The system handed out no handle for the id the device had last.
    NotRetrieved(String),
    /// The device was accepted under an id it had not had: by its name, as
    /// the only device nearby with it.
    NewId,
    /// The old link took this long to close, and the next attempt waited.
    Closed(Duration),
    /// The old link was closed to make the trainer let go: no attempt for this
    /// long.
    Rests(Duration),
    /// An answer did not come in time, on a link that cannot be ended for that:
    /// nothing more is sent on it.
    Blocked,
    /// The answer has come after all.
    Unblocked,
    /// The next attempt follows after this pause.
    Retry(Duration),
    /// The adapter came on during the pause: the next attempt starts now.
    RetryNow,
    /// Somebody waits for the device again: the next attempt starts now.
    Wanted,
    /// This goes to the control point now. `attempt`: 1 for the first try.
    Write {
        request: ControlRequest,
        attempt: u8,
    },
    /// It did not get there.
    WriteFailed {
        request: ControlRequest,
        error: String,
    },
    /// The trainer has answered on the control point.
    Answer {
        op_code: u8,
        result: ResultCode,
        /// The write that waited for it, and for how long since its last try.
        /// `None`: no write of that kind waits.
        to: Option<(ControlRequest, Duration)>,
    },
    /// The answer to this did not come in time.
    NoAnswer {
        request: ControlRequest,
        after: Duration,
    },
    /// What the trainer says by itself of its state: Fitness Machine Status.
    Machine(FitnessMachineStatus),
    /// Something on one of these two that cannot be read, and its first byte.
    Unread {
        characteristic: u16,
        code: Option<u8>,
    },
}

impl fmt::Display for TraceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(f, "status {}", status_label(*status)),
            Self::Attempt(n, strategy) => write!(f, "attempt {n}: {strategy}"),
            Self::Failed { step, error } => write!(f, "attempt failed: {step}: {error}"),
            Self::Skipped { step, error } => write!(f, "skipped {step}: {error}"),
            Self::Lost(cause) => write!(f, "link lost: {cause}"),
            Self::Adapter(state) => write!(f, "adapter {}", adapter::label(*state)),
            Self::WaitingForAdapter => f.write_str("waiting for the adapter to be on"),
            Self::LaunchScan(report) => write!(f, "launch scan {report}"),
            Self::Scan(report) => write!(f, "scan {report}"),
            Self::ScanFailed(error) => write!(f, "scan failed: {error}"),
            Self::NotRetrieved(error) => write!(f, "not retrieved by id: {error}"),
            Self::NewId => f.write_str("found by scan under a new id"),
            Self::Closed(took) => write!(f, "closed after {:.1} s", took.as_secs_f64()),
            Self::Rests(rest) => write!(
                f,
                "no attempt for {:.1} s, so that the trainer loses its link and lets go",
                rest.as_secs_f64()
            ),
            Self::Blocked => f.write_str("no answer in time; nothing more is sent on this link"),
            Self::Unblocked => f.write_str("answered after all"),
            Self::Retry(pause) => write!(f, "next attempt in {} s", pause.as_secs()),
            Self::RetryNow => f.write_str("adapter on: next attempt now"),
            Self::Wanted => f.write_str("wanted: next attempt now"),
            Self::Write {
                request,
                attempt: 1,
            } => write!(f, "writes {request}"),
            Self::Write { request, attempt } => write!(f, "writes {request} again, try {attempt}"),
            Self::WriteFailed { request, error } => write!(f, "could not write {request}: {error}"),
            Self::Answer {
                op_code,
                result,
                to,
            } => {
                match to {
                    Some((request, after)) => {
                        write!(f, "answer to {request} after {} ms: ", after.as_millis())
                    }
                    None => write!(
                        f,
                        "answer to {} (0x{op_code:02X}), for which nothing waits: ",
                        op_code_name(*op_code)
                    ),
                }?;
                match result {
                    ResultCode::Reserved(code) => write!(f, "unknown result 0x{code:02X}"),
                    own => f.write_str(own.name()),
                }
            }
            Self::NoAnswer { request, after } => {
                let after = after.as_millis();
                write!(f, "no answer in time to {request}, after {after} ms")
            }
            Self::Machine(own) => {
                f.write_str("machine status: ")?;
                machine_status(own, f)
            }
            Self::Unread {
                characteristic,
                code,
            } => {
                write!(f, "0x{characteristic:04X} sent what cannot be read")?;
                code.map_or(Ok(()), |own| write!(f, ", code 0x{own:02X}"))
            }
        }
    }
}

fn machine_status(own: &FitnessMachineStatus, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let code = match own {
        FitnessMachineStatus::TargetPowerChanged { watts } => {
            return write!(f, "target power changed, {watts} W");
        }
        FitnessMachineStatus::StoppedOrPausedByUser { paused } => {
            let what = if *paused { "paused" } else { "stopped" };
            return write!(f, "{what} by the user");
        }
        FitnessMachineStatus::Other {
            op_code,
            name: "reserved",
            ..
        } => return write!(f, "unknown 0x{op_code:02X}"),
        FitnessMachineStatus::Other { op_code, .. } => *op_code,
        FitnessMachineStatus::Reset => 0x01,
        FitnessMachineStatus::StoppedBySafetyKey => 0x03,
        FitnessMachineStatus::StartedOrResumedByUser => 0x04,
        FitnessMachineStatus::IndoorBikeSimulationParametersChanged { .. } => 0x12,
        FitnessMachineStatus::ControlPermissionLost => 0xFF,
    };
    f.write_str(status_name(code))
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Connecting => "connecting",
        Status::Connected => "connected",
        Status::InControl => "in_control",
        Status::Lost => "lost",
        Status::Reconnecting => "reconnecting",
    }
}

/// One thing a device task did, for a trace of a hardware test. Names the
/// device's role, never its name or id.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub at: Instant,
    pub device: DeviceKind,
    pub kind: TraceKind,
}

/// Where [`Trace`] records go.
pub type TraceSender = mpsc::UnboundedSender<Trace>;

/// What a device task hands out besides its events, when asked, and what it is
/// told of the trainer.
#[derive(Debug, Clone, Default)]
pub struct Taps {
    /// Every value on the air. The trainer is then subscribed to the
    /// characteristics the app does not read as well: Training Status, and
    /// Cycling Power and CSC beside Indoor Bike Data.
    pub traffic: Option<TrafficSender>,
    /// Hands `traffic` out and subscribes to nothing for it: the device is
    /// then treated as in a ride.
    pub only_listen_in: bool,
    /// What the task does with its link.
    pub trace: Option<TraceSender>,
    /// The trainer may still brake for a target of an earlier task, which is
    /// gone without having let go.
    pub may_hold: bool,
    /// Whether the end of the task cuts the link, for whoever wants to see
    /// whether the trainer comes back.
    pub cut: Cut,
}

/// Once set, the end of a task cuts its link: for every role of the device, and
/// the next one is made only when this one is really down. Windows keeps it for a
/// while: see [`crate::role`]. [`Status::Connecting`] comes after that, so whoever
/// takes the time counts from there.
#[derive(Debug, Clone, Default)]
pub struct Cut(Arc<AtomicBool>);

impl Cut {
    pub fn set(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn is_set(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Starts a trainer task on a device found by
/// [`crate::probe::Bluetooth::find`] or [`crate::probe::Bluetooth::search`].
pub fn spawn_trainer(device: &Device, taps: Taps) -> DeviceTask {
    let link = Aside::new(BtLink::found(device, DeviceKind::Trainer));
    spawn_trainer_on(link, taps)
}

/// Starts a trainer task on a link that is not over the air; see
/// [`crate::memory`].
pub(crate) fn spawn_trainer_on<L: Link>(link: L, taps: Taps) -> DeviceTask {
    spawn(link, Trainer::left(taps.may_hold), taps)
}

/// Starts a heart-rate sensor task. Read-only: commands are refused.
pub fn spawn_heart_rate(device: &Device, taps: Taps) -> DeviceTask {
    let link = Aside::new(BtLink::found(device, DeviceKind::HeartRate));
    spawn_heart_rate_on(link, taps)
}

/// The same as [`spawn_trainer_on`] for a heart-rate sensor.
pub(crate) fn spawn_heart_rate_on<L: Link>(link: L, taps: Taps) -> DeviceTask {
    spawn(link, HeartRateStrap, taps)
}

/// Whether a device that does not answer is tried almost without a break, or
/// with pauses that grow to [`MAX_REST`]. Each `true` that is sent ends such a
/// pause: the next attempt starts at once. It stays as it is when the sender
/// is gone.
pub type Often = watch::Receiver<bool>;

/// An [`Often`] for a device that somebody waits for until its task ends.
pub fn always_often() -> Often {
    watch::channel(true).1
}

/// Starts the task of a device that was not found yet, with Bluetooth on or
/// not. It keeps looking for it by `rule`, as it looks for a device after a
/// loss, and connects once it appears; until then its status is
/// [`Status::Connecting`].
pub fn spawn_later(
    bluetooth: &Bluetooth,
    kind: DeviceKind,
    rule: Rule,
    often: Often,
    taps: Taps,
) -> DeviceTask {
    let link = Aside::new(BtLink::later(bluetooth, rule, kind));
    match kind {
        DeviceKind::Trainer => start(link, Trainer::left(taps.may_hold), often, taps),
        DeviceKind::HeartRate => start(link, HeartRateStrap, often, taps),
    }
}

fn spawn<L: Link, P: Profile>(link: L, profile: P, taps: Taps) -> DeviceTask {
    start(link, profile, always_often(), taps)
}

fn start<L: Link, P: Profile>(link: L, profile: P, often: Often, taps: Taps) -> DeviceTask {
    let (commands, command_rx) = mpsc::unbounded_channel();
    let (event_tx, events) = mpsc::unbounded_channel();
    let (found_tx, found) = watch::channel(None);
    let ctx = Ctx {
        profile,
        commands: command_rx,
        events: event_tx,
        found: found_tx,
        last_status: None,
        last_absence: None,
        only_listen_in: taps.only_listen_in,
        traffic: taps.traffic,
        tracer: Tracer {
            tx: taps.trace,
            device: P::KIND,
        },
        power: Power::new(link.power()),
        clock: Instant::now(),
        make: None,
        releasing: false,
        shutting_down: false,
        cut: taps.cut,
    };
    let task = tokio::spawn(run(link, ctx, often));
    DeviceTask {
        commands,
        events,
        found,
        task,
    }
}

/// The pause before reconnect attempt `attempt` (from 1): 1, 2, 4, 8, then
/// 10 s.
pub fn backoff(attempt: u32) -> Duration {
    doubled(attempt.saturating_sub(1)).min(MAX_BACKOFF)
}

/// The pause before attempt `rest` (from 1) while the radio rests: 2, 4, 8,
/// 16, then 30 s.
fn resting(rest: u32) -> Duration {
    doubled(rest).min(MAX_REST)
}

fn doubled(times: u32) -> Duration {
    Duration::from_secs(1 << times.min(6))
}

// ---- link -------------------------------------------------------------

/// A link error, as text: it is only reported, and never matched on but for
/// [`LinkError::still_up`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub(crate) struct LinkError(String);

impl LinkError {
    pub(crate) fn new(text: &str) -> Self {
        Self(text.into())
    }

    /// The system still has the link that a trainer had before it was to let go.
    /// It is closed for that, and nothing is wrong with the trainer.
    pub(crate) fn still_up() -> Self {
        Self::new("the link that was closed is still up")
    }
}

fn timed_out(limit: Duration) -> LinkError {
    LinkError(format!("timed out after {} s", limit.as_secs()))
}

/// `fut`, failed once `limit` has passed.
async fn limited<T>(
    limit: Duration,
    fut: impl Future<Output = Result<T, LinkError>>,
) -> Result<T, LinkError> {
    timeout(limit, fut)
        .await
        .unwrap_or_else(|_| Err(timed_out(limit)))
}

/// A characteristic with a 16-bit UUID, and what it allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CharInfo {
    pub short: u16,
    pub read: bool,
    /// Notify or indicate.
    pub notify: bool,
    pub write: bool,
}

pub(crate) type NotificationStream = Pin<Box<dyn Stream<Item = (Uuid, Vec<u8>)> + Send>>;

/// What the device loop needs from a Bluetooth peripheral. There is no
/// general write: the Fitness Machine Control Point is the only
/// characteristic that can be written.
///
/// The calls that set up a link, and the write, have no time limit of their
/// own: the loop puts one around each.
pub(crate) trait Link: Send + Sync + 'static {
    /// What a scan hands out to connect to.
    type Handle: Send + 'static;

    /// Whether there is a handle to connect to: there is none for a device
    /// not found yet.
    fn has_handle(&self) -> bool;
    /// Connects, if not connected. Without a time limit, as the platform
    /// does: a handle to a device that is not advertising under its id
    /// waits.
    fn connect(&self) -> impl Future<Output = Result<(), LinkError>> + Send;
    /// Discovers services and characteristics, once connected.
    fn discover(&self) -> impl Future<Output = Result<(), LinkError>> + Send;
    /// Leaves the link, which ends as `end` says: see [`crate::role`].
    fn disconnect(&self, end: End) -> impl Future<Output = ()> + Send;
    /// Until when nobody links to the device, or looks for it at the system:
    /// see [`End::rest`].
    fn rests_until(&self) -> Option<Instant>;
    /// Whether [`Link::disconnect`] ends the link also while the device owes an
    /// answer: see [`crate::aside::ENDS_AT_ONCE`].
    fn ends_at_once(&self) -> bool;
    fn is_connected(&self) -> impl Future<Output = bool> + Send;
    /// The characteristics with a 16-bit UUID, after [`Link::discover`].
    fn characteristics(&self) -> Vec<CharInfo>;
    /// The services, after [`Link::discover`].
    fn services(&self) -> Vec<Uuid>;
    fn read(&self, short: u16) -> impl Future<Output = Result<Vec<u8>, LinkError>> + Send;
    fn subscribe(&self, short: u16) -> impl Future<Output = Result<(), LinkError>> + Send;
    /// Every notification and indication from now on.
    fn notifications(&self) -> impl Future<Output = Result<NotificationStream, LinkError>> + Send;
    /// Writes to the Fitness Machine Control Point, with response.
    fn write_control_point(
        &self,
        value: &[u8],
    ) -> impl Future<Output = Result<(), LinkError>> + Send;
    /// Takes a fresh handle to the device, by the id it had last, from the
    /// system and without scanning. A guess: the device may not be around,
    /// or no longer be under that id, and then a connect to it waits.
    fn retrieve(&mut self) -> impl Future<Output = Result<(), LinkError>> + Send;
    /// Looks for the device for up to `limit`, under any id, noting what it
    /// sees in `seen`. Ends early once `seen` has decided.
    fn scan(
        &self,
        limit: Duration,
        seen: &Mutex<Sightings<Self::Handle>>,
    ) -> impl Future<Output = Result<(), LinkError>> + Send;
    /// Connects to the device a scan found from now on. A connect still
    /// pending on the handle it replaces, under another id, is cancelled.
    fn adopt(&mut self, found: Candidate<Self::Handle>);
    /// Which device the link is up with, once connected.
    fn identity(&mut self) -> impl Future<Output = Option<Identity>> + Send;
    /// The adapter's power state, kept up to date.
    fn power(&self) -> watch::Receiver<AdapterState>;
}

/// [`Link`] on btleplug. Its calls can block: see [`crate::aside`].
#[derive(Clone)]
struct BtLink {
    /// `None` until the device is found.
    peripheral: Option<Peripheral>,
    /// This task's place on the connection to `peripheral`.
    role: Role,
    bluetooth: Bluetooth,
    /// What the device is known by. Everything in it is kept out of error
    /// texts, which may end up in a trace.
    target: Target,
    /// What a device of this kind has, to find it among the devices
    /// connected to this computer already.
    services: &'static [u16],
}

impl BtLink {
    fn found(device: &Device, kind: DeviceKind) -> Self {
        Self {
            peripheral: Some(device.peripheral.clone()),
            role: Role::new(device.bluetooth.connection(device.peripheral.id())),
            bluetooth: device.bluetooth.clone(),
            target: device.target.clone(),
            services: kind.services(),
        }
    }

    fn later(bluetooth: &Bluetooth, rule: Rule, kind: DeviceKind) -> Self {
        let target = Target::new(rule);
        let known = target.id().map(|id| bluetooth.connection_of(id));
        Self {
            peripheral: None,
            role: Role::new(known.unwrap_or_default()),
            bluetooth: bluetooth.clone(),
            target,
            services: kind.services(),
        }
    }

    fn error(&self, err: impl fmt::Display) -> LinkError {
        LinkError(scrub(&err.to_string(), &self.target.private()))
    }

    fn peripheral(&self) -> Result<&Peripheral, LinkError> {
        self.peripheral
            .as_ref()
            .ok_or_else(|| LinkError("not found yet".into()))
    }

    /// Takes `peripheral` from now on. Returns the one that it replaces, and
    /// the place there, if that has another id.
    fn take(&mut self, peripheral: Peripheral) -> Option<(Peripheral, Role)> {
        let id = peripheral.id();
        let old = self.peripheral.replace(peripheral);
        if old.as_ref().is_some_and(|old| old.id() == id) {
            return None;
        }
        let role = Role::new(self.bluetooth.connection(id));
        let role = std::mem::replace(&mut self.role, role);
        old.map(|old| (old, role))
    }

    fn find(&self, short: u16, any_of: CharPropFlags) -> Option<Characteristic> {
        self.peripheral
            .as_ref()?
            .characteristics()
            .into_iter()
            .find(|c| gatt::short(&c.uuid) == Some(short) && c.properties.intersects(any_of))
    }
}

async fn is_up(peripheral: &Peripheral) -> bool {
    matches!(
        timeout(OPERATION_TIMEOUT, peripheral.is_connected()).await,
        Ok(Ok(true))
    )
}

/// Ends the connection, whoever uses it. Also cancels one still pending.
async fn close(peripheral: &Peripheral) {
    let _ = timeout(OPERATION_TIMEOUT, peripheral.disconnect()).await;
}

/// `text` with every one of `private`, in any case, replaced by
/// `<device>`. Words shorter than two characters are left alone.
fn scrub(text: &str, private: &[String]) -> String {
    let mut text = text.to_string();
    for word in private {
        let word = word.to_ascii_lowercase();
        if word.chars().count() < 2 {
            continue;
        }
        // ASCII lower case keeps every byte where it was, so positions
        // found in the lower-case copy hold in the text.
        let lower = text.to_ascii_lowercase();
        let mut scrubbed = String::with_capacity(text.len());
        let mut rest = 0;
        for (at, _) in lower.match_indices(&word) {
            scrubbed.push_str(&text[rest..at]);
            scrubbed.push_str("<device>");
            rest = at + word.len();
        }
        scrubbed.push_str(&text[rest..]);
        text = scrubbed;
    }
    text
}

impl Link for BtLink {
    type Handle = Peripheral;

    fn has_handle(&self) -> bool {
        self.peripheral.is_some()
    }

    async fn connect(&self) -> Result<(), LinkError> {
        let peripheral = self.peripheral()?;
        let connect = async { peripheral.connect().await.map_err(|e| self.error(e)) };
        self.role
            .join(is_up(peripheral), close(peripheral), connect)
            .await
    }

    async fn discover(&self) -> Result<(), LinkError> {
        self.peripheral()?
            .discover_services()
            .await
            .map_err(|e| self.error(e))
    }

    async fn disconnect(&self, end: End) {
        if let Some(peripheral) = &self.peripheral {
            self.role.leave(end, close(peripheral)).await;
        }
    }

    fn rests_until(&self) -> Option<Instant> {
        self.role.rests_until()
    }

    fn ends_at_once(&self) -> bool {
        ENDS_AT_ONCE
    }

    async fn is_connected(&self) -> bool {
        match &self.peripheral {
            Some(peripheral) => self.role.is_on() && is_up(peripheral).await,
            None => false,
        }
    }

    fn characteristics(&self) -> Vec<CharInfo> {
        self.peripheral
            .iter()
            .flat_map(|p| p.characteristics())
            .filter_map(|c| {
                Some(CharInfo {
                    short: gatt::short(&c.uuid)?,
                    read: c.properties.contains(CharPropFlags::READ),
                    notify: c
                        .properties
                        .intersects(CharPropFlags::NOTIFY | CharPropFlags::INDICATE),
                    write: c.properties.contains(CharPropFlags::WRITE),
                })
            })
            .collect()
    }

    fn services(&self) -> Vec<Uuid> {
        let services = self.peripheral.iter().flat_map(|p| p.services());
        services.map(|s| s.uuid).collect()
    }

    async fn read(&self, short: u16) -> Result<Vec<u8>, LinkError> {
        let c = self
            .find(short, CharPropFlags::READ)
            .ok_or_else(|| LinkError(format!("no readable {short:#06X}")))?;
        self.peripheral()?.read(&c).await.map_err(|e| self.error(e))
    }

    async fn subscribe(&self, short: u16) -> Result<(), LinkError> {
        let c = self
            .find(short, CharPropFlags::NOTIFY | CharPropFlags::INDICATE)
            .ok_or_else(|| LinkError(format!("no notifying {short:#06X}")))?;
        let peripheral = self.peripheral()?;
        let ask = async { peripheral.subscribe(&c).await.map_err(|e| self.error(e)) };
        self.role.subscribe(short, ask).await
    }

    async fn notifications(&self) -> Result<NotificationStream, LinkError> {
        let stream = self
            .peripheral()?
            .notifications()
            .await
            .map_err(|e| self.error(e))?;
        Ok(Box::pin(stream.map(|n| (n.uuid, n.value))))
    }

    async fn write_control_point(&self, value: &[u8]) -> Result<(), LinkError> {
        let c = self
            .find(ch::FITNESS_MACHINE_CONTROL_POINT, CharPropFlags::WRITE)
            .ok_or_else(|| LinkError("no writable Fitness Machine Control Point".into()))?;
        // The lookup above is by this UUID; check it once more right where
        // the write happens.
        if c.uuid != gatt::uuid16(ch::FITNESS_MACHINE_CONTROL_POINT) {
            return Err(LinkError("refusing to write elsewhere".into()));
        }
        self.peripheral()?
            .write(&c, value, WriteType::WithResponse)
            .await
            .map_err(|e| self.error(e))
    }

    async fn retrieve(&mut self) -> Result<(), LinkError> {
        let Some(id) = self.target.id().map(str::to_string) else {
            return Err(LinkError("no id known yet".into()));
        };
        match self.bluetooth.retrieve(&id).await {
            Ok(peripheral) => {
                // The handle it replaces had its pending connect cancelled
                // when the last attempt ended.
                self.take(peripheral);
                Ok(())
            }
            // It names the device; say what happened instead.
            Err(ProbeError::NotFound(_)) => {
                Err(LinkError("the system has no device under that id".into()))
            }
            Err(err) => Err(self.error(err)),
        }
    }

    async fn scan(
        &self,
        limit: Duration,
        seen: &Mutex<Sightings<Peripheral>>,
    ) -> Result<(), LinkError> {
        self.bluetooth
            .look(&self.target, self.services, limit, seen)
            .await
            .map_err(|e| self.error(e))
    }

    fn adopt(&mut self, found: Candidate<Peripheral>) {
        self.target.found(&found.id, found.name.as_deref());
        if let Some((old, role)) = self.take(found.handle) {
            // The connect to it was dropped, which cancels it unless the link
            // came up just then: nothing else would close that link. The new
            // handle need not wait for that.
            Thread::new().start(async move { role.leave(End::WithTheLast, close(&old)).await });
        }
    }

    async fn identity(&mut self) -> Option<Identity> {
        let peripheral = self.peripheral.as_ref()?;
        let id = peripheral.id().to_string();
        // The name a scan saw is kept: the system's own may be another,
        // shorter one, which would not find the device by name again.
        let reported = if self.target.name().is_none() {
            match peripheral.properties().await {
                Ok(Some(p)) => name_on_the_air(&p),
                _ => None,
            }
        } else {
            None
        };
        self.target.found(&id, reported.as_deref());
        Some(Identity {
            id,
            name: self.target.name().map(str::to_string),
        })
    }

    fn power(&self) -> watch::Receiver<AdapterState> {
        self.bluetooth.power()
    }
}

// ---- profiles ---------------------------------------------------------

/// What a link offers after connecting.
#[derive(Debug, Clone, Default)]
pub(crate) struct Connected {
    /// Values read, by characteristic: on this link, or on an earlier one if
    /// they did not come on this one.
    pub reads: HashMap<u16, Vec<u8>>,
    /// Characteristics subscribed to.
    pub subscribed: Vec<u16>,
    /// The Fitness Machine Control Point is writable and indicates.
    pub control_point: bool,
}

/// What a kind of device does with its link: what to read and subscribe to
/// on connect, and how to turn inputs into writes and events. No I/O.
pub(crate) trait Profile: Send + 'static {
    const KIND: DeviceKind;
    /// Characteristics read after every connect, when present. One that never
    /// answers costs a link, once in the life of the task, and on Windows the
    /// 30 s that its end takes. That is accepted: a ride needs these values,
    /// and a Fitness Machine has to give them.
    const READS: &'static [u16];
    /// The characteristics the profile knows, in the order they are
    /// subscribed to after every connect, when present.
    const SUBSCRIBES: &'static [u16];

    /// Whether the profile reads what `characteristic`, one of
    /// [`Profile::SUBSCRIBES`], notifies, given those `subscribed` to before
    /// it. One that is not read is subscribed to only for a capture.
    fn uses(_characteristic: u16, _subscribed: &[u16]) -> bool {
        true
    }

    fn connected(&mut self, now: Duration, link: &Connected) -> Vec<Output>;
    fn disconnected(&mut self, now: Duration) -> Vec<Output>;
    fn notification(&mut self, now: Duration, characteristic: u16, value: &[u8]) -> Vec<Output>;
    fn command(&mut self, now: Duration, command: Command) -> Vec<Output>;
    fn write_failed(&mut self, now: Duration) -> Vec<Output>;
    /// The link stays up and takes nothing more, until it is gone or
    /// [`Profile::connected`] comes again.
    fn blocked(&mut self, now: Duration) -> Vec<Output>;
    fn tick(&mut self, now: Duration) -> Vec<Output>;
    /// See [`Input::Doubt`].
    fn doubt(&mut self, _now: Duration) -> Vec<Output> {
        Vec::new()
    }
    fn shutdown(&mut self, now: Duration) -> Vec<Output>;
    /// The how manieth try the write is that was handed out last.
    fn attempt(&self) -> u8 {
        1
    }
    /// When to call [`Profile::tick`] next.
    fn next_deadline(&self) -> Option<Duration>;
    /// When to call [`Profile::doubt`] next.
    fn doubts_by(&self) -> Option<Duration> {
        None
    }
    /// Whether the link has to end for every role of the device, now that this
    /// one goes. `silent`: it goes because the device gave no answer, or the
    /// link was lost.
    fn ends_for_all(&self, silent: bool) -> bool;
}

/// A smart trainer: readings from its power source, control through FTMS.
struct Trainer {
    control: FtmsController,
    readings: TrainerReadings,
    /// Kept over a lost link.
    cadence: CadenceCheck,
}

impl Trainer {
    #[cfg(test)]
    fn new() -> Self {
        Self::left(false)
    }

    /// `may_hold`: see [`Taps::may_hold`].
    fn left(may_hold: bool) -> Self {
        let control = FtmsController::new();
        Self {
            control: match may_hold {
                true => control.left_with_a_load(),
                false => control,
            },
            readings: TrainerReadings::new(PowerSource::IndoorBikeData),
            cadence: CadenceCheck::default(),
        }
    }
}

impl Profile for Trainer {
    const KIND: DeviceKind = DeviceKind::Trainer;
    const READS: &'static [u16] = &[
        ch::FITNESS_MACHINE_FEATURE,
        ch::SUPPORTED_POWER_RANGE,
        ch::SUPPORTED_RESISTANCE_LEVEL_RANGE,
    ];
    const SUBSCRIBES: &'static [u16] = &[
        ch::FITNESS_MACHINE_CONTROL_POINT,
        ch::FITNESS_MACHINE_STATUS,
        ch::INDOOR_BIKE_DATA,
        ch::TRAINING_STATUS,
        ch::CYCLING_POWER_MEASUREMENT,
        ch::CSC_MEASUREMENT,
    ];

    fn uses(characteristic: u16, subscribed: &[u16]) -> bool {
        match characteristic {
            // Readings come from one source. Cycling Power and CSC stand in
            // for Indoor Bike Data, and beside it they are thrown away.
            ch::CYCLING_POWER_MEASUREMENT | ch::CSC_MEASUREMENT => {
                !subscribed.contains(&ch::INDOOR_BIKE_DATA)
            }
            // Nothing is read from it.
            ch::TRAINING_STATUS => false,
            _ => true,
        }
    }

    fn connected(&mut self, now: Duration, link: &Connected) -> Vec<Output> {
        let source = if link.subscribed.contains(&ch::INDOOR_BIKE_DATA) {
            PowerSource::IndoorBikeData
        } else {
            PowerSource::CyclingPower
        };
        self.readings = TrainerReadings::new(source);
        let read = |short: u16| link.reads.get(&short).map(Vec::as_slice);
        let mut capabilities = readings::trainer_capabilities(
            read(ch::FITNESS_MACHINE_FEATURE),
            read(ch::SUPPORTED_POWER_RANGE),
            read(ch::SUPPORTED_RESISTANCE_LEVEL_RANGE),
        );
        if !link.control_point {
            capabilities.target_power = false;
            capabilities.target_resistance = false;
        }
        capabilities.control_protocol = Some(if link.control_point {
            ControlProtocol::Ftms
        } else {
            ControlProtocol::None
        });
        // Cycling Power alone may as well come from a crank or from pedals.
        capabilities.power_source = (source == PowerSource::IndoorBikeData)
            .then_some(takeapull_core::session::PowerSource::Trainer);
        let mut out = vec![Output::Event(DeviceEvent::Capabilities(capabilities))];
        out.extend(self.control.handle(
            now,
            Input::Connected {
                capabilities,
                control_point: link.control_point,
            },
        ));
        out
    }

    fn disconnected(&mut self, now: Duration) -> Vec<Output> {
        self.control.handle(now, Input::Disconnected)
    }

    fn notification(&mut self, now: Duration, characteristic: u16, value: &[u8]) -> Vec<Output> {
        match characteristic {
            ch::FITNESS_MACHINE_CONTROL_POINT => self
                .control
                .handle(now, Input::ControlPointIndication(value)),
            ch::FITNESS_MACHINE_STATUS => self.control.handle(now, Input::MachineStatus(value)),
            _ => self
                .readings
                .reading(characteristic, value)
                .map(|r| Output::Event(DeviceEvent::Reading(self.cadence.check(r))))
                .into_iter()
                .collect(),
        }
    }

    fn command(&mut self, now: Duration, command: Command) -> Vec<Output> {
        self.control.handle(now, Input::Command(command))
    }

    fn write_failed(&mut self, now: Duration) -> Vec<Output> {
        self.control.handle(now, Input::WriteFailed)
    }

    fn blocked(&mut self, now: Duration) -> Vec<Output> {
        self.control.handle(now, Input::Blocked)
    }

    fn tick(&mut self, now: Duration) -> Vec<Output> {
        self.control.handle(now, Input::Tick)
    }

    fn shutdown(&mut self, now: Duration) -> Vec<Output> {
        self.control.handle(now, Input::Shutdown)
    }

    fn attempt(&self) -> u8 {
        self.control.attempt().unwrap_or(1)
    }

    fn doubt(&mut self, now: Duration) -> Vec<Output> {
        self.control.handle(now, Input::Doubt)
    }

    fn next_deadline(&self) -> Option<Duration> {
        self.control.next_deadline()
    }

    fn doubts_by(&self) -> Option<Duration> {
        self.control.doubts_by()
    }

    fn ends_for_all(&self, silent: bool) -> bool {
        silent || self.control.holds_on()
    }
}

/// A heart-rate sensor. Never produces a write.
struct HeartRateStrap;

impl Profile for HeartRateStrap {
    const KIND: DeviceKind = DeviceKind::HeartRate;
    const READS: &'static [u16] = &[];
    const SUBSCRIBES: &'static [u16] = &[ch::HEART_RATE_MEASUREMENT];

    fn connected(&mut self, _: Duration, _: &Connected) -> Vec<Output> {
        Vec::new()
    }

    fn disconnected(&mut self, _: Duration) -> Vec<Output> {
        Vec::new()
    }

    fn notification(&mut self, _: Duration, characteristic: u16, value: &[u8]) -> Vec<Output> {
        if characteristic != ch::HEART_RATE_MEASUREMENT {
            return Vec::new();
        }
        readings::heart_rate_reading(value)
            .map(|r| Output::Event(DeviceEvent::Reading(r)))
            .into_iter()
            .collect()
    }

    fn command(&mut self, _: Duration, command: Command) -> Vec<Output> {
        vec![Output::Event(match command {
            // It never holds anything.
            Command::Release => DeviceEvent::Released,
            _ => DeviceEvent::Refused {
                request: Request::Command(command),
                reason: Refusal::NotSupported,
            },
        })]
    }

    fn write_failed(&mut self, _: Duration) -> Vec<Output> {
        Vec::new()
    }

    fn blocked(&mut self, _: Duration) -> Vec<Output> {
        Vec::new()
    }

    fn tick(&mut self, _: Duration) -> Vec<Output> {
        Vec::new()
    }

    fn shutdown(&mut self, _: Duration) -> Vec<Output> {
        vec![Output::Finished]
    }

    fn next_deadline(&self) -> Option<Duration> {
        None
    }

    /// It never takes the link from a trainer.
    fn ends_for_all(&self, _: bool) -> bool {
        false
    }
}

// ---- the device loop --------------------------------------------------

/// Sends [`Trace`] records, if anyone asked for them.
#[derive(Clone)]
struct Tracer {
    tx: Option<TraceSender>,
    device: DeviceKind,
}

impl Tracer {
    fn send(&self, kind: TraceKind) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Trace {
                at: Instant::now(),
                device: self.device,
                kind,
            });
        }
    }
}

/// What goes to and fro between the app and the control point of a trainer, for
/// the trace: each line with the time at which it went out or came in. It only
/// listens, and does nothing if nobody asked for a trace.
struct Talk {
    tracer: Tracer,
    /// The write that waits for its answer, and since when.
    asked: Option<(ControlRequest, Instant)>,
}

impl Talk {
    fn new(tracer: &Tracer) -> Self {
        Self {
            tracer: tracer.clone(),
            asked: None,
        }
    }

    fn writes(&mut self, request: ControlRequest, attempt: u8) {
        self.asked = Some((request, Instant::now()));
        self.tracer.send(TraceKind::Write { request, attempt });
    }

    fn write_failed(&mut self, error: &LinkError) {
        if let Some((request, _)) = self.asked.take() {
            let error = error.0.clone();
            self.tracer.send(TraceKind::WriteFailed { request, error });
        }
    }

    fn no_answer(&mut self) {
        if let Some((request, at)) = self.asked.take() {
            let after = at.elapsed();
            self.tracer.send(TraceKind::NoAnswer { request, after });
        }
    }

    fn hears(&mut self, characteristic: u16, value: &[u8]) {
        if self.tracer.tx.is_none() {
            return;
        }
        let said = match characteristic {
            ch::FITNESS_MACHINE_CONTROL_POINT => ControlResponse::decode(value).map(|own| {
                let op_code = own.request_op_code;
                let waits = self.asked.take_if(|(own, _)| own.op_code() == op_code);
                TraceKind::Answer {
                    op_code,
                    result: own.result,
                    to: waits.map(|(request, at)| (request, at.elapsed())),
                }
            }),
            ch::FITNESS_MACHINE_STATUS => {
                let status = FitnessMachineStatus::decode(value);
                status.ok().map(TraceKind::Machine)
            }
            // A reading is nothing for a trace.
            _ => return,
        };
        self.tracer.send(said.unwrap_or(TraceKind::Unread {
            characteristic,
            code: value.first().copied(),
        }));
    }
}

/// The adapter's power state, as last seen.
struct Power {
    rx: watch::Receiver<AdapterState>,
    state: AdapterState,
    /// Whether anyone still reports it.
    open: bool,
}

impl Power {
    fn new(mut rx: watch::Receiver<AdapterState>) -> Self {
        let state = *rx.borrow_and_update();
        Self {
            rx,
            state,
            open: true,
        }
    }

    /// The next change of state. Pending forever once nobody reports it.
    async fn change(&mut self) -> AdapterState {
        loop {
            if !self.open {
                return std::future::pending().await;
            }
            if self.rx.changed().await.is_err() {
                self.open = false;
                continue;
            }
            let state = *self.rx.borrow_and_update();
            if state != self.state {
                self.state = state;
                return state;
            }
        }
    }
}

struct Ctx<P> {
    profile: P,
    commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<DeviceEvent>,
    /// The device the link is up with.
    found: watch::Sender<Option<Identity>>,
    /// The status sent last.
    last_status: Option<Status>,
    /// Why the last attempt failed, as sent last.
    last_absence: Option<Absence>,
    traffic: Option<TrafficSender>,
    only_listen_in: bool,
    tracer: Tracer,
    power: Power,
    /// The origin of the profile's time.
    clock: Instant,
    /// The question for its make, as long as it is not answered.
    make: Option<Make>,
    /// A release is under way: not answered yet.
    releasing: bool,
    shutting_down: bool,
    cut: Cut,
}

impl<P: Profile> Ctx<P> {
    fn now(&self) -> Duration {
        self.clock.elapsed()
    }

    fn emit(&mut self, event: DeviceEvent) {
        match event {
            DeviceEvent::Status(status) => {
                self.tracer.send(TraceKind::Status(status));
                self.last_status = Some(status);
            }
            DeviceEvent::Released => self.releasing = false,
            _ => {}
        }
        // Nobody listening is not an error: the device still shuts down
        // properly.
        let _ = self.events.send(event);
    }

    /// Sends `status`, unless it is the status sent last: attempt after
    /// attempt to find a device is one status, not one each.
    fn status(&mut self, status: Status) {
        if self.last_status != Some(status) {
            self.emit(DeviceEvent::Status(status));
        }
    }

    /// Says why an attempt failed, unless the one before failed for the same
    /// reason.
    fn absent(&mut self, absence: Absence) {
        if self.last_absence.replace(absence) != Some(absence) {
            self.emit(DeviceEvent::Absent(absence));
        }
    }

    /// Emits the events among `outputs`. For when there is no link, so
    /// there is nothing to write.
    fn emit_events(&mut self, outputs: Vec<Output>) {
        for output in outputs {
            if let Output::Event(event) = output {
                self.emit(event);
            }
        }
    }

    fn record(&self, kind: TrafficKind, characteristic: Uuid, value: &[u8]) {
        if let Some(traffic) = &self.traffic {
            let _ = traffic.send(Traffic {
                at: Instant::now(),
                device: P::KIND,
                kind,
                characteristic,
                value: value.to_vec(),
            });
        }
    }

    /// Answers the question for the make, if there was one, with what the
    /// device has said of it.
    fn described(&mut self) {
        if let Some(make) = self.make.take() {
            let name = self
                .found
                .borrow()
                .as_ref()
                .and_then(|own| own.name.clone());
            let own = details::details(&make.said, name.as_deref());
            self.emit(DeviceEvent::Details(own));
        }
    }

    fn command(&mut self, command: Command) -> Vec<Output> {
        if command == Command::Describe {
            // There is nobody to ask.
            return vec![Output::Event(DeviceEvent::Details(Details::default()))];
        }
        self.releasing |= command == Command::Release;
        let now = self.now();
        self.profile.command(now, command)
    }

    fn start_shutdown(&mut self) -> Vec<Output> {
        self.shutting_down = true;
        let now = self.now();
        self.profile.shutdown(now)
    }
}

/// The question for the make of a device.
struct Make {
    /// What is still to be read.
    left: VecDeque<u16>,
    said: HashMap<u16, Vec<u8>>,
    /// When it is over, whatever has come.
    until: Instant,
}

impl Make {
    fn new<L: Link>(link: &L) -> Self {
        let present = link.characteristics();
        let has = |short: &u16| present.iter().any(|own| own.short == *short && own.read);
        Self {
            left: details::READS.into_iter().filter(has).collect(),
            said: HashMap::new(),
            until: Instant::now() + DETAILS_TIMEOUT,
        }
    }
}

/// What a device was asked for on its links so far.
#[derive(Default)]
struct Asked {
    /// The values it gave, by characteristic.
    reads: HashMap<u16, Vec<u8>>,
    /// The characteristics whose value did not come in time.
    silent: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    /// Shutdown is done.
    Finished,
    /// The link dropped.
    Lost(LossCause),
    /// The link could not be set up: this step failed.
    Failed(Step),
}

/// How waiting alongside commands ended.
enum Run<T> {
    Done(T),
    /// The command channel closed.
    Shutdown,
    /// The adapter changed to a state that ends the wait.
    Adapter,
}

/// Waits until somebody asks for the device.
async fn wanted(often: &mut Often) {
    while often.changed().await.is_ok() {
        if *often.borrow_and_update() {
            return;
        }
    }
    std::future::pending().await
}

async fn run<L: Link, P: Profile>(mut link: L, mut ctx: Ctx<P>, mut often: Often) {
    // Attempts so far, and failed ones in a row for the pause: all, and those
    // while the radio may rest.
    let mut attempt: u32 = 0;
    let mut failures: u32 = 0;
    let mut rests: u32 = 0;
    // Whether a link has been up: before that the device is connecting,
    // after a loss it is reconnecting.
    let mut linked = false;
    let mut asked = Asked::default();
    // How the link last left has to end.
    let mut end = End::WithTheLast;
    loop {
        if let Some(until) = link.rests_until() {
            ctx.tracer.send(TraceKind::Rests(until - Instant::now()));
            if let Run::Shutdown = alongside(sleep_until(until), &mut ctx, |_| false).await {
                break;
            }
        }
        // From here on it is looked for.
        ctx.status(if linked {
            Status::Reconnecting
        } else {
            Status::Connecting
        });
        if ctx.power.state != AdapterState::On {
            // Off or not to be had: nothing can connect until it is on.
            // Neither on nor off, as while the system restarts Bluetooth: on
            // is near, so wait for it, though not for longer than the longest
            // pause.
            ctx.tracer.send(TraceKind::WaitingForAdapter);
            let limit = (ctx.power.state == AdapterState::Unknown).then_some(MAX_BACKOFF);
            let waiting = async move {
                match limit {
                    Some(limit) => sleep(limit).await,
                    None => std::future::pending().await,
                }
            };
            match alongside(waiting, &mut ctx, |s| s == AdapterState::On).await {
                Run::Shutdown => break,
                Run::Adapter => failures = 0,
                Run::Done(()) => {}
            }
        }
        attempt += 1;
        let begun = Instant::now();
        let capture = ctx.traffic.is_some() && !ctx.only_listen_in;
        let tracer = ctx.tracer.clone();
        let opening = open::<L, P>(&mut link, attempt, capture, &tracer, &mut asked);
        let outcome = match alongside(opening, &mut ctx, |s| s == AdapterState::Off).await {
            Run::Shutdown => Outcome::Finished,
            Run::Adapter => {
                tracer.send(TraceKind::Failed {
                    step: Step::Connect,
                    error: "adapter off".into(),
                });
                Outcome::Failed(Step::Connect)
            }
            Run::Done(Err(failure)) => {
                tracer.send(TraceKind::Failed {
                    step: failure.step,
                    error: failure.error.0,
                });
                failure.absence.into_iter().for_each(|own| ctx.absent(own));
                Outcome::Failed(failure.step)
            }
            Run::Done(Ok((stream, connected))) => {
                linked = true;
                ctx.last_absence = None;
                // Before the status, so that whoever sees it connected can
                // tell which device it is.
                if let Some(identity) = link.identity().await {
                    ctx.found.send_replace(Some(identity));
                }
                ctx.emit(DeviceEvent::Status(Status::Connected));
                let started = Instant::now();
                let outcome = session(&link, stream, &connected, &mut ctx).await;
                if started.elapsed() >= STABLE_LINK {
                    failures = 0;
                }
                outcome
            }
        };
        let is_broken = match outcome {
            Outcome::Finished => false,
            Outcome::Lost(_) => true,
            Outcome::Failed(step) => {
                !matches!(step, Step::Find | Step::Connect | Step::Subscriptions)
            }
        };
        let holds_on = ctx.profile.ends_for_all(false);
        let is_to_let_go = holds_on && (ctx.releasing || ctx.shutting_down);
        end = match ctx.profile.ends_for_all(is_broken) {
            // One that is down already went by itself.
            true if is_to_let_go && link.is_connected().await => End::ToLetGo,
            _ if ctx.shutting_down && ctx.cut.is_set() => End::Cut(match link.ends_at_once() {
                true => Duration::ZERO,
                false => REST,
            }),
            true => End::ForAll,
            false => End::WithTheLast,
        };
        let lost = match outcome {
            Outcome::Finished => break,
            Outcome::Lost(cause) => {
                if ctx.make.as_ref().is_some_and(|own| own.said.is_empty()) {
                    // It had no time to answer: somebody may ask once more.
                    ctx.make = None;
                }
                ctx.described();
                ctx.tracer.send(TraceKind::Lost(cause));
                true
            }
            Outcome::Failed(_) => false,
        };
        let now = ctx.now();
        let outputs = ctx.profile.disconnected(now);
        let (left, after) = outputs.into_iter().partition(of_the_brake);
        // What it is left with comes first: whoever hears that the link is lost
        // knows then whether the trainer may still brake.
        ctx.emit_events(left);
        if lost {
            ctx.emit(DeviceEvent::Status(Status::Lost));
        }
        ctx.emit_events(after);
        // Also cancels a connection attempt still pending, unless another role
        // of the device waits for it. There is no new link before the old one is
        // gone, however long that takes.
        let (was, closes) = (ctx.power.state, Instant::now());
        if let Run::Shutdown = alongside(link.disconnect(end), &mut ctx, |_| false).await {
            break;
        }
        let took = closes.elapsed();
        if took >= LONG_CLOSING {
            ctx.tracer.send(TraceKind::Closed(took));
        }
        if was != AdapterState::On && ctx.power.state == AdapterState::On {
            ctx.tracer.send(TraceKind::RetryNow);
            failures = 0;
            continue;
        }
        failures += 1;
        let rest = !*often.borrow_and_update() && !lost;
        rests = if rest { rests + 1 } else { 0 };
        let pause = if rest {
            resting(rests)
        } else {
            // Counted from the start of the attempt: one that waited long for
            // a device asleep need not pause as well, and miss that it wakes
            // up.
            let pause = backoff(failures).saturating_sub(begun.elapsed());
            pause.max(backoff(1))
        };
        ctx.tracer.send(TraceKind::Retry(pause));
        let pausing = async {
            tokio::select! {
                () = sleep(pause) => false,
                () = wanted(&mut often), if rest => true,
            }
        };
        let now = match alongside(pausing, &mut ctx, |s| s == AdapterState::On).await {
            Run::Shutdown => break,
            Run::Adapter => Some(TraceKind::RetryNow),
            Run::Done(true) => Some(TraceKind::Wanted),
            Run::Done(false) => None,
        };
        if let Some(why) = now {
            ctx.tracer.send(why);
            failures = 0;
        }
    }
    // Whether it has confirmed or not: whoever waits for that need not wait for
    // the link. What it is left with has been said before.
    let now = ctx.now();
    let mut left = ctx.profile.disconnected(now);
    left.retain(of_the_brake);
    ctx.emit_events(left);
    ctx.emit(DeviceEvent::Released);
    let _ = timeout(CLOSE_WAIT, link.disconnect(end)).await;
}

/// What the trainer holds.
fn of_the_brake(own: &Output) -> bool {
    matches!(own, Output::Event(DeviceEvent::Holding(_)))
}

/// Runs `fut` while passing commands to the profile and following the
/// adapter's state. Ends early when the command channel closes, which is
/// shutdown with no link to shut down on, or when the adapter changes to a
/// state `ends` says.
async fn alongside<F: Future, P: Profile>(
    fut: F,
    ctx: &mut Ctx<P>,
    ends: fn(AdapterState) -> bool,
) -> Run<F::Output> {
    if ctx.shutting_down {
        return Run::Shutdown;
    }
    tokio::pin!(fut);
    loop {
        tokio::select! {
            output = &mut fut => return Run::Done(output),
            command = ctx.commands.recv() => match command {
                Some(command) => {
                    let outputs = ctx.command(command);
                    ctx.emit_events(outputs);
                }
                None => {
                    let outputs = ctx.start_shutdown();
                    ctx.emit_events(outputs);
                    return Run::Shutdown;
                }
            },
            state = ctx.power.change() => {
                ctx.tracer.send(TraceKind::Adapter(state));
                if ends(state) {
                    return Run::Adapter;
                }
            }
        }
    }
}

/// Why an attempt failed.
struct Failure {
    step: Step,
    error: LinkError,
    /// `None`: it is this program that has yet to be done with an old link.
    absence: Option<Absence>,
}

impl Failure {
    /// The device was not found.
    fn missing(absence: Absence, error: &str) -> Self {
        Self {
            step: Step::Find,
            error: LinkError(error.into()),
            absence: Some(absence),
        }
    }

    /// The device is there, and `step` failed.
    fn unanswered(step: Step, error: LinkError) -> Self {
        let is_ours = error == LinkError::still_up();
        Self {
            step,
            error,
            absence: (!is_ours).then_some(Absence::NoAnswer),
        }
    }
}

/// Sets up a link for attempt `attempt`: connects (see [`link_up`]), then
/// reads and subscribes.
async fn open<L: Link, P: Profile>(
    link: &mut L,
    attempt: u32,
    capture: bool,
    tracer: &Tracer,
    asked: &mut Asked,
) -> Result<(NotificationStream, Connected), Failure> {
    link_up(link, attempt, tracer).await?;
    prepare::<L, P>(link, capture, tracer, asked).await
}

/// Connects, for attempt `attempt`.
///
/// The first attempt connects to the handle the search at launch found, if
/// there is one. Every other attempt takes a new handle, since one from
/// before a loss is dead by itself, and does not count on the id the device
/// had, since a device can come back under a new one:
///
/// - With an id the system hands out a handle for, it connects to that
///   handle while a scan looks for the device under any id. The connect
///   goes through as soon as the device advertises under that id, which is
///   how a trainer comes back. If instead the scan finds the device under a
///   new id, the connect by id is given up for one to the device found.
/// - Without one, the scan comes first, and the connect follows when it
///   found the device.
///
/// Either way a device that advertises is found in the attempt, whatever
/// its id does, and a device that does not is caught by the connect by id
/// whenever it starts to, in this attempt or the next.
async fn link_up<L: Link>(link: &mut L, attempt: u32, tracer: &Tracer) -> Result<(), Failure> {
    if attempt == 1 && link.has_handle() {
        tracer.send(TraceKind::Attempt(attempt, Strategy::FromLaunch));
        return connect_within(link).await;
    }
    if let Err(err) = limited(OPERATION_TIMEOUT, link.retrieve()).await {
        tracer.send(TraceKind::NotRetrieved(err.0));
        tracer.send(TraceKind::Attempt(attempt, Strategy::ScanFirst));
        return scan_then_connect(link, tracer).await;
    }
    tracer.send(TraceKind::Attempt(attempt, Strategy::ByIdAndScan));
    by_id_and_scan(link, tracer).await
}

async fn connect_within<L: Link>(link: &L) -> Result<(), Failure> {
    limited(CONNECT_TIMEOUT, link.connect())
        .await
        .map_err(|err| Failure::unanswered(Step::Connect, err))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// A scan, then a connect to the device it found.
async fn scan_then_connect<L: Link>(link: &mut L, tracer: &Tracer) -> Result<(), Failure> {
    let seen = Mutex::new(Sightings::new(Instant::now()));
    if let Err(err) = link.scan(SCAN_WINDOW, &seen).await {
        tracer.send(TraceKind::ScanFailed(err.0.clone()));
        return Err(Failure::missing(Absence::NotSeen, &err.0));
    }
    let seen = seen.into_inner().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    tracer.send(TraceKind::Scan(seen.report(now)));
    let found = match seen.verdict(now) {
        Verdict::Known(found) => found,
        Verdict::New(found) => {
            tracer.send(TraceKind::NewId);
            found
        }
        Verdict::Ambiguous => {
            return Err(Failure::missing(
                Absence::Ambiguous,
                "more than one device matches by name",
            ));
        }
        Verdict::Nothing => {
            return Err(Failure::missing(
                Absence::NotSeen,
                &format!("not seen in a scan of {} s", SCAN_WINDOW.as_secs()),
            ));
        }
    };
    link.adopt(found);
    connect_within(link).await
}

/// A connect to the handle retrieved by id, while a scan looks for the
/// device under any id; a connect to the device under a new id instead, if
/// the scan finds it so. A connect by id that fails before the scan is over
/// fails the attempt only once the scan has not found the device under a
/// new id.
async fn by_id_and_scan<L: Link>(link: &mut L, tracer: &Tracer) -> Result<(), Failure> {
    let seen = Mutex::new(Sightings::new(Instant::now()));
    {
        let connecting = connect_within(link);
        let scanning = link.scan(SCAN_WINDOW, &seen);
        tokio::pin!(connecting, scanning);
        let mut scanned = false;
        let mut failed = None;
        loop {
            tokio::select! {
                connected = &mut connecting, if failed.is_none() => match connected {
                    Ok(()) => {
                        if !scanned {
                            tracer.send(TraceKind::Scan(lock(&seen).report(Instant::now())));
                        }
                        return Ok(());
                    }
                    Err(err) if scanned => return Err(as_seen(err, &seen)),
                    // Waits for the scan.
                    Err(err) => failed = Some(err),
                },
                result = &mut scanning, if !scanned => {
                    scanned = true;
                    if let Err(err) = result {
                        tracer.send(TraceKind::ScanFailed(err.0));
                    }
                    let now = Instant::now();
                    tracer.send(TraceKind::Scan(lock(&seen).report(now)));
                    if lock(&seen).is_new(now) {
                        break;
                    }
                    if let Some(err) = failed {
                        return Err(as_seen(err, &seen));
                    }
                    // Seen under its id, or not seen, or more than one
                    // device by its name: the connect by id goes on.
                }
            }
        }
    }
    let seen = seen.into_inner().unwrap_or_else(|e| e.into_inner());
    let Verdict::New(found) = seen.verdict(Instant::now()) else {
        return Err(Failure::missing(
            Absence::NotSeen,
            "the scan changed its verdict",
        ));
    };
    tracer.send(TraceKind::NewId);
    // Gives up the connect by id, still pending.
    link.adopt(found);
    connect_within(link).await
}

/// A connect by id that failed, with what the scan alongside knows of it: the
/// handle is a guess, so by itself the failure does not say that the device is
/// there.
fn as_seen<H>(failure: Failure, seen: &Mutex<Sightings<H>>) -> Failure {
    let report = lock(seen).report(Instant::now());
    let absence = match report.wanted {
        _ if report.ambiguous => Absence::Ambiguous,
        Some(_) => Absence::NoAnswer,
        None => Absence::NotSeen,
    };
    Failure {
        absence: failure.absence.map(|_| absence),
        ..failure
    }
}

/// Discovers, reads and subscribes, once connected: to what the profile
/// uses, and with `capture` to everything it knows. A refused read or
/// subscription is left out; one that does not answer in time fails the
/// attempt.
async fn prepare<L: Link, P: Profile>(
    link: &L,
    capture: bool,
    tracer: &Tracer,
    asked: &mut Asked,
) -> Result<(NotificationStream, Connected), Failure> {
    let at = |step: Step| move |err: LinkError| Failure::unanswered(step, err);
    limited(DISCOVER_TIMEOUT, link.discover())
        .await
        .map_err(at(Step::Discover))?;
    // Take the stream before subscribing, so no notification is missed.
    let stream = limited(OPERATION_TIMEOUT, link.notifications())
        .await
        .map_err(at(Step::Notifications))?;
    let present = link.characteristics();
    let has = |short: u16, allows: fn(&CharInfo) -> bool| {
        present.iter().any(|c| c.short == short && allows(c))
    };
    for &short in P::READS {
        if !has(short, |c| c.read) || asked.silent.contains(&short) {
            continue;
        }
        let step = Step::Read(short);
        match timeout(OPERATION_TIMEOUT, link.read(short)).await {
            Ok(Ok(value)) => {
                asked.reads.insert(short, value);
            }
            Ok(Err(err)) => tracer.send(TraceKind::Skipped { step, error: err.0 }),
            Err(_) => {
                asked.silent.push(short);
                return Err(at(step)(timed_out(OPERATION_TIMEOUT)));
            }
        }
    }
    let mut connected = Connected {
        reads: asked.reads.clone(),
        ..Connected::default()
    };
    for &short in P::SUBSCRIBES {
        let wanted = capture || P::uses(short, &connected.subscribed);
        if !wanted || !has(short, |c| c.notify) {
            continue;
        }
        let step = Step::Subscribe(short);
        match timeout(OPERATION_TIMEOUT, link.subscribe(short)).await {
            Ok(Ok(())) => connected.subscribed.push(short),
            Ok(Err(err)) => tracer.send(TraceKind::Skipped { step, error: err.0 }),
            Err(_) => return Err(at(step)(timed_out(OPERATION_TIMEOUT))),
        }
    }
    if connected.subscribed.is_empty() {
        return Err(at(Step::Subscriptions)(LinkError(
            "nothing to subscribe to".into(),
        )));
    }
    connected.control_point = connected
        .subscribed
        .contains(&ch::FITNESS_MACHINE_CONTROL_POINT)
        && has(ch::FITNESS_MACHINE_CONTROL_POINT, |c| c.write);
    Ok((stream, connected))
}

/// One connection, from connected to lost or shut down.
///
/// Nothing in its loop waits for the device but the loop itself: a reading, a
/// deadline or the end of the link is taken in while a request is under way,
/// also while one hangs.
async fn session<L: Link, P: Profile>(
    link: &L,
    mut stream: NotificationStream,
    connected: &Connected,
    ctx: &mut Ctx<P>,
) -> Outcome {
    for service in link.services() {
        ctx.record(TrafficKind::Service, service, &[]);
    }
    for short in P::READS {
        if let Some(value) = connected.reads.get(short) {
            ctx.record(TrafficKind::Read, gatt::uuid16(*short), value);
        }
    }
    let now = ctx.now();
    let mut outputs = ctx.profile.connected(now, connected);
    let control_point = gatt::uuid16(ch::FITNESS_MACHINE_CONTROL_POINT);
    let gone = gone(link);
    tokio::pin!(gone);
    // The request under way, and the writes that wait for it.
    let mut owed: Option<Owed<'_>> = None;
    let mut unsent: VecDeque<(ControlRequest, u8)> = VecDeque::new();
    let mut talk = Talk::new(&ctx.tracer);
    // When the trainer has to have let go.
    let mut release_deadline: Option<Instant> = None;
    loop {
        for output in outputs {
            match output {
                Output::Event(event) => ctx.emit(event),
                Output::Write(request) => unsent.push_back((request, ctx.profile.attempt())),
                Output::Disconnect => return Outcome::Lost(LossCause::NotReleased),
                Output::Finished => return Outcome::Finished,
            }
        }
        if !ctx.releasing && !ctx.shutting_down {
            release_deadline = None;
        }
        if owed.is_none() {
            if let Some((request, attempt)) = unsent.pop_front() {
                talk.writes(request, attempt);
                let value = request.encode();
                ctx.record(TrafficKind::Write, control_point, &value);
                let due = Instant::now() + WRITE_TIMEOUT;
                owed = Some(Owed::new(link, Sent::Write(value), due));
            } else if let Some(make) = &mut ctx.make {
                match make.left.pop_front() {
                    Some(short) => {
                        owed = Some(Owed::new(link, Sent::Read(short), make.until));
                    }
                    None => ctx.described(),
                }
            }
        }
        // The trainer has nothing to answer before a write has arrived.
        let answer_deadline = ctx.profile.next_deadline().map(|d| ctx.clock + d);
        let answer_deadline = answer_deadline.filter(|_| owed.is_none());
        let due = owed.as_ref().and_then(|own| own.due);
        // Nobody waits longer for that because a write hangs.
        let doubt_deadline = ctx.profile.doubts_by().map(|d| ctx.clock + d);
        let deadlines = [answer_deadline, doubt_deadline, release_deadline, due];
        let wake = deadlines.into_iter().flatten().min();
        outputs = tokio::select! {
            notification = stream.next() => {
                let Some((uuid, value)) = notification else {
                    return Outcome::Lost(LossCause::StreamEnded);
                };
                // The stream has what another role of the device asked for too.
                let short = gatt::short(&uuid);
                match short.filter(|short| connected.subscribed.contains(short)) {
                    Some(short) => {
                        talk.hears(short, &value);
                        ctx.record(TrafficKind::Notification, uuid, &value);
                        let now = ctx.now();
                        ctx.profile.notification(now, short, &value)
                    }
                    None => Vec::new(),
                }
            }
            command = ctx.commands.recv(), if !ctx.shutting_down => match command {
                Some(Command::Describe) if due.is_some() || owed.is_none() => {
                    ctx.make = Some(Make::new(link));
                    Vec::new()
                }
                Some(command) => {
                    if let Some(make) = &mut ctx.make {
                        // What a ride wants goes first.
                        make.left.clear();
                    }
                    if command == Command::Release {
                        release_deadline = Some(Instant::now() + RELEASE_TIMEOUT);
                    }
                    ctx.command(command)
                }
                None => {
                    release_deadline = Some(Instant::now() + RELEASE_TIMEOUT);
                    ctx.start_shutdown()
                }
            },
            answer = async { (&mut owed.as_mut().expect("a request").answer).await },
                if owed.is_some() =>
            {
                let Owed { sent, due, .. } = owed.take().expect("a request");
                let now = ctx.now();
                match (sent, answer) {
                    // The link has stood still for this one, and is good again.
                    (_, Ok(_)) if due.is_none() => {
                        ctx.tracer.send(TraceKind::Unblocked);
                        ctx.profile.connected(now, connected)
                    }
                    (Sent::Write(_), Ok(_)) => Vec::new(),
                    (Sent::Read(short), Ok(value)) => {
                        if let Some(make) = &mut ctx.make {
                            make.said.insert(short, value);
                        }
                        Vec::new()
                    }
                    (sent, Err(Failed { error, gone })) => {
                        if let Sent::Write(value) = &sent {
                            talk.write_failed(&error);
                            let kind = TrafficKind::WriteFailed(error.0.clone());
                            ctx.record(kind, control_point, value);
                        }
                        if gone || due.is_none() {
                            return Outcome::Lost(sent.lost(error));
                        }
                        match sent {
                            Sent::Write(_) => {
                                // The profile sends again what is still wanted.
                                unsent.clear();
                                ctx.profile.write_failed(now)
                            }
                            Sent::Read(short) => {
                                let step = Step::Read(short);
                                ctx.tracer.send(TraceKind::Skipped { step, error: error.0 });
                                Vec::new()
                            }
                        }
                    }
                }
            }
            _ = sleep_until(wake.unwrap_or_else(far_future)), if wake.is_some() => {
                let has_passed = |at: Option<Instant>| at.is_some_and(|d| d <= Instant::now());
                let is_over = has_passed(release_deadline);
                let can_end = owed.is_none() || link.ends_at_once();
                if is_over && can_end {
                    // It says nothing, so the link is all there is left to take from
                    // it. Whether it lets go then, nobody knows: the doubt stays.
                    ctx.emit(DeviceEvent::Refused {
                        request: Request::Release,
                        reason: Refusal::NoResponse,
                    });
                    return if ctx.shutting_down {
                        Outcome::Finished
                    } else {
                        Outcome::Lost(LossCause::NotReleased)
                    };
                }
                let now = ctx.now();
                match owed.as_mut().filter(|_| is_over || has_passed(due)) {
                    None if has_passed(answer_deadline) => {
                        talk.no_answer();
                        ctx.profile.tick(now)
                    }
                    None => ctx.profile.doubt(now),
                    Some(own) if link.ends_at_once() => {
                        let error = own.sent.timed_out();
                        if let Sent::Write(value) = &own.sent {
                            talk.no_answer();
                            let kind = TrafficKind::WriteFailed(error.0.clone());
                            ctx.record(kind, control_point, value);
                        } else {
                            // That is its answer, and what the link is lost over.
                            ctx.described();
                        }
                        return Outcome::Lost(own.sent.lost(error));
                    }
                    Some(own) => {
                        // The request is kept too, as it was in the trial.
                        own.due = None;
                        if matches!(own.sent, Sent::Write(_)) {
                            talk.no_answer();
                        }
                        unsent.clear();
                        ctx.tracer.send(TraceKind::Blocked);
                        ctx.described();
                        ctx.profile.blocked(now)
                    }
                }
            }
            () = &mut gone => return Outcome::Lost(LossCause::NotConnected),
            state = ctx.power.change() => {
                ctx.tracer.send(TraceKind::Adapter(state));
                // Every link on it is gone: no need to wait for the check.
                if state == AdapterState::Off {
                    return Outcome::Lost(LossCause::AdapterOff);
                }
                Vec::new()
            }
        };
    }
}

fn far_future() -> Instant {
    Instant::now() + Duration::from_secs(86_400)
}

/// Checks the link every [`LINK_CHECK`], and returns once it is down.
async fn gone<L: Link>(link: &L) {
    let mut check = tokio::time::interval(LINK_CHECK);
    check.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        check.tick().await;
        if !link.is_connected().await {
            return;
        }
    }
}

/// A request on a link that is up.
enum Sent {
    /// To the control point.
    Write(Vec<u8>),
    Read(u16),
}

impl Sent {
    fn timed_out(&self) -> LinkError {
        timed_out(match self {
            Self::Write(_) => WRITE_TIMEOUT,
            Self::Read(_) => DETAILS_TIMEOUT,
        })
    }

    /// Why the link is lost, if it is lost over this.
    fn lost(&self, error: LinkError) -> LossCause {
        match self {
            Self::Write(_) => LossCause::WriteFailed(error.0),
            Self::Read(_) => LossCause::ReadFailed(error.0),
        }
    }
}

/// A request that the device owes an answer to.
struct Owed<'a> {
    sent: Sent,
    /// Until when the answer has to come. `None` once that has passed and the
    /// link was kept all the same: it takes nothing more until then.
    due: Option<Instant>,
    /// The value, for a read.
    answer: Pin<Box<dyn Future<Output = Result<Vec<u8>, Failed>> + Send + 'a>>,
}

/// A request that failed.
struct Failed {
    error: LinkError,
    /// The link is down.
    gone: bool,
}

impl<'a> Owed<'a> {
    fn new<L: Link>(link: &'a L, sent: Sent, due: Instant) -> Self {
        let (value, short) = match &sent {
            Sent::Write(value) => (value.clone(), None),
            Sent::Read(short) => (Vec::new(), Some(*short)),
        };
        let answer = async move {
            let answer = match short {
                Some(short) => link.read(short).await,
                None => link.write_control_point(&value).await.map(|()| value),
            };
            match answer {
                Ok(value) => Ok(value),
                Err(error) => Err(Failed {
                    error,
                    gone: !link.is_connected().await,
                }),
            }
        };
        Self {
            sent,
            due: Some(due),
            answer: Box::pin(answer),
        }
    }
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::{Capabilities, Hold, PowerRange, Reading};
    use tokio::sync::Semaphore;
    use tokio::time::timeout;

    use super::*;
    use crate::probe::ScannedDevice;
    use crate::role::Connection;
    use crate::search::{NAME_SETTLE, Sighting};

    /// A device nearby, as a scan would see it.
    #[derive(Debug, Clone)]
    struct Nearby {
        id: String,
        name: Option<String>,
        services: Vec<u16>,
        advertising: bool,
    }

    impl Nearby {
        fn new(id: &str, name: &str, services: &[u16]) -> Self {
            Self {
                id: id.into(),
                name: Some(name.into()),
                services: services.to_vec(),
                advertising: true,
            }
        }

        fn scanned(&self) -> ScannedDevice {
            ScannedDevice {
                id: self.id.clone(),
                name: self.name.clone(),
                rssi: Some(-63),
                services: self.services.iter().map(|&s| gatt::uuid16(s)).collect(),
            }
        }
    }

    /// A trainer or strap in memory, and the devices around it. Answers
    /// control point writes the way FTMS says, unless told otherwise.
    #[derive(Default)]
    struct FakeState {
        queue: Queue,
        /// How long each answer takes.
        pace: Duration,
        connected: bool,
        /// How long a connect takes, and whether one is under way: like BlueZ,
        /// the system refuses another one meanwhile.
        connecting: Duration,
        is_connecting: bool,
        /// Connect attempts still to fail.
        failing_connects: u32,
        /// Connect attempts still to hang, never answered.
        hanging_connects: u32,
        connects: u32,
        disconnects: u32,
        /// How long the end of a link takes.
        closing: Duration,
        /// Like Windows: with an answer owed the link cannot be ended.
        lingers: bool,
        /// The task ends, and closes even such a link.
        may_linger: bool,
        /// Linked, and not closed yet, whether the link is still up or not.
        open: bool,
        closed_at: Option<Instant>,
        /// Like Windows: it calls a link closed at once, and keeps it for this
        /// long. A connect until then gets the old one.
        keeps: Duration,
        kept_until: Option<Instant>,
        /// How often that has happened.
        kept: u32,
        /// Like a handle on macOS: once the link drops, the handle never
        /// connects again, until a retrieval or a scan hands out a new one.
        stale_after_drop: bool,
        stale: bool,
        /// Retrievals by id still to fail.
        failing_retrieves: u32,
        retrieves: u32,
        scans: u32,
        /// The devices nearby; the first is the wanted one, until a test
        /// moves it.
        nearby: Vec<Nearby>,
        /// The id the handle stands for; `None` before the device is found.
        handle: Option<String>,
        /// Handles given up for one under a new id.
        given_up: u32,
        present: Vec<CharInfo>,
        reads: HashMap<u16, Vec<u8>>,
        /// Characteristics whose value never comes.
        hanging_reads: Vec<u16>,
        /// Characteristics that never answer a subscription.
        hanging_subscribes: Vec<u16>,
        /// Op codes the control point never acknowledges.
        hanging_writes: Vec<u8>,
        /// Writes still to fail, with the link up.
        failing_writes: u32,
        /// Characteristics over whose reading the device drops its link.
        dropping_reads: Vec<u16>,
        /// What was asked for its value, in order.
        asked: Vec<u16>,
        subscribed: Vec<u16>,
        /// Characteristics that refuse a subscription.
        refusing_subscribe: Vec<u16>,
        /// Like macOS and Windows: the streams outlast the link.
        streams_outlast: bool,
        /// The streams of the link: each has everything the device sends.
        notify: Vec<mpsc::UnboundedSender<(Uuid, Vec<u8>)>>,
        writes: Vec<Vec<u8>>,
        /// Result code per op code; `None` takes the write and says nothing.
        /// Missing op codes succeed.
        answers: HashMap<u8, Option<u8>>,
    }

    impl FakeState {
        /// The link is gone, and with it everything that waits for an answer.
        fn unlink(&mut self) {
            self.connected = false;
            if !self.streams_outlast {
                self.notify.clear();
            }
            self.subscribed.clear();
            self.queue.0.close();
        }

        fn send(&self, short: u16, value: &[u8]) {
            for stream in &self.notify {
                let _ = stream.send((gatt::uuid16(short), value.to_vec()));
            }
        }
    }

    /// The requests to a device, one at a time, as every system has them: the
    /// next goes out once the one before was answered. That holds as well
    /// when nobody waits for that answer any more, as BlueZ does it: only the
    /// end of the link frees the queue.
    struct Queue(Arc<Semaphore>);

    impl Default for Queue {
        fn default() -> Self {
            Self(Arc::new(Semaphore::new(1)))
        }
    }

    #[derive(Clone)]
    struct FakeLink {
        state: Arc<Mutex<FakeState>>,
        role: Role,
        connection: Arc<Connection>,
        power: Arc<watch::Sender<AdapterState>>,
        /// What the task knows the device by; the test's clone is not
        /// kept up to date.
        target: Target,
    }

    /// A connect of the system, until it is through or given up.
    struct UnderWay<'a>(&'a FakeLink);

    impl Drop for UnderWay<'_> {
        fn drop(&mut self) {
            lock(&self.0.state).is_connecting = false;
        }
    }

    const WANTED_ID: &str = "id-1";
    const WANTED_NAME: &str = "Device 1234";

    impl FakeLink {
        /// The wanted device, advertising `services`, found at launch and
        /// remembered by id and name.
        fn with(services: &[u16]) -> Self {
            let connection = Arc::<Connection>::default();
            let fake = Self {
                state: Arc::default(),
                role: Role::new(connection.clone()),
                connection,
                power: Arc::new(watch::channel(AdapterState::On).0),
                target: Target::new(Rule::Remembered {
                    id: WANTED_ID.into(),
                    name: Some(WANTED_NAME.into()),
                }),
            };
            {
                let mut s = fake.state();
                s.nearby = vec![Nearby::new(WANTED_ID, WANTED_NAME, services)];
                s.handle = Some(WANTED_ID.into());
            }
            fake
        }
    }

    impl Default for FakeLink {
        fn default() -> Self {
            Self::with(&[service::CYCLING_POWER])
        }
    }

    fn char_info(short: u16, read: bool, notify: bool, write: bool) -> CharInfo {
        CharInfo {
            short,
            read,
            notify,
            write,
        }
    }

    impl FakeLink {
        /// Like the Cycplus T2: FTMS, Cycling Power and CSC.
        fn t2() -> Self {
            let fake = Self::with(&[service::FITNESS_MACHINE, service::CYCLING_POWER]);
            {
                let mut s = fake.state();
                s.present = vec![
                    char_info(ch::FITNESS_MACHINE_FEATURE, true, false, false),
                    char_info(ch::INDOOR_BIKE_DATA, false, true, false),
                    char_info(ch::SUPPORTED_RESISTANCE_LEVEL_RANGE, true, false, false),
                    char_info(ch::SUPPORTED_POWER_RANGE, true, false, false),
                    char_info(ch::FITNESS_MACHINE_CONTROL_POINT, false, true, true),
                    char_info(ch::FITNESS_MACHINE_STATUS, false, true, false),
                    char_info(ch::CYCLING_POWER_MEASUREMENT, false, true, false),
                    char_info(ch::CYCLING_POWER_CONTROL_POINT, false, true, true),
                    char_info(ch::CSC_MEASUREMENT, false, true, false),
                    char_info(ch::SC_CONTROL_POINT, false, true, true),
                ];
                s.reads = HashMap::from([
                    (
                        ch::FITNESS_MACHINE_FEATURE,
                        vec![0x82, 0x40, 0, 0, 0x0C, 0x60, 0, 0],
                    ),
                    (ch::SUPPORTED_POWER_RANGE, vec![0, 0, 0xD0, 0x07, 1, 0]),
                    (
                        ch::SUPPORTED_RESISTANCE_LEVEL_RANGE,
                        vec![1, 0, 10, 0, 1, 0],
                    ),
                ]);
            }
            fake
        }

        fn strap() -> Self {
            let fake = Self::with(&[service::HEART_RATE]);
            fake.state().present = vec![
                char_info(ch::HEART_RATE_MEASUREMENT, false, true, false),
                char_info(ch::BODY_SENSOR_LOCATION, true, false, false),
                char_info(ch::HEART_RATE_CONTROL_POINT, false, false, true),
            ];
            fake
        }

        /// With a Device Information Service, serial number and all.
        fn with_information(self, texts: [&str; 4]) -> Self {
            {
                let mut s = self.state();
                let [make, model, firmware, hardware] = texts;
                for (short, value) in [
                    (ch::SYSTEM_ID, "12345678"),
                    (ch::MANUFACTURER_NAME, make),
                    (ch::MODEL_NUMBER, model),
                    (ch::SERIAL_NUMBER, "000123456"),
                    (ch::FIRMWARE_REVISION, firmware),
                    (ch::HARDWARE_REVISION, hardware),
                ] {
                    s.present.push(char_info(short, true, false, false));
                    s.reads.insert(short, value.into());
                }
            }
            self
        }

        fn state(&self) -> MutexGuard<'_, FakeState> {
            self.state.lock().unwrap()
        }

        /// Gone stale as a handle on macOS after a drop.
        fn stale_after_drop(self) -> Self {
            self.state().stale_after_drop = true;
            self
        }

        /// Not found at launch: no handle, and the device not advertising.
        /// The task looks for it by `rule`.
        fn missing(mut self, rule: Rule) -> Self {
            self.target = Target::new(rule);
            let mut s = self.state();
            s.handle = None;
            s.nearby[0].advertising = false;
            drop(s);
            self
        }

        /// Whether the device under `id` advertises.
        fn advertise(&self, id: &str, on: bool) {
            for device in &mut self.state().nearby {
                if device.id == id {
                    device.advertising = on;
                }
            }
        }

        /// The wanted device comes back under `id`: its old id no longer
        /// advertises, and a handle to the old id never connects.
        fn readdress(&self, id: &str) {
            let mut s = self.state();
            let device = &mut s.nearby[0];
            device.id = id.into();
            device.advertising = true;
        }

        /// Another device nearby.
        fn add(&self, device: Nearby) {
            self.state().nearby.push(device);
        }

        /// The adapter is switched off: like btleplug on macOS, every link
        /// on it drops and every handle goes stale. The link is not seen
        /// down by a check yet: only the adapter's state tells.
        fn power_off(&self) {
            self.state().stale = true;
            self.power.send_replace(AdapterState::Off);
        }

        fn power_on(&self) {
            self.state().connected = false;
            self.power.send_replace(AdapterState::On);
        }

        /// The device notifies, if it was subscribed to: a device sends
        /// nothing that was not asked for.
        fn notify(&self, short: u16, value: &[u8]) {
            let state = self.state();
            if state.subscribed.contains(&short) {
                state.send(short, value);
            }
        }

        /// The link drops: the stream ends.
        fn drop_link(&self) {
            let mut s = self.state();
            s.unlink();
            if s.stale_after_drop {
                s.stale = true;
            }
        }

        /// A request that waits its turn and then for its answer. One that
        /// `hangs` gets none and ends with the link, as on Windows.
        async fn request(
            &self,
            hangs: bool,
            sent: impl FnOnce(&mut FakeState),
        ) -> Result<(), LinkError> {
            let gone = || LinkError("the link has been closed".into());
            let (queue, pace) = {
                let s = self.state();
                (s.queue.0.clone(), s.pace)
            };
            let turn = queue.clone().acquire_owned().await.map_err(|_| gone())?;
            {
                let mut s = self.state();
                if !s.connected {
                    return Err(gone());
                }
                sent(&mut s);
            }
            if hangs {
                turn.forget();
                return queue.acquire().await.map(drop).map_err(|_| gone());
            }
            if !pace.is_zero() {
                // It holds up the next one, whether this one is waited for or
                // not.
                let answered = tokio::spawn(async move {
                    sleep(pace).await;
                    drop(turn);
                });
                let _ = answered.await;
            }
            match queue.is_closed() {
                true => Err(gone()),
                false => Ok(()),
            }
        }

        /// The answer that a request has waited for comes after all.
        fn answer(&self) {
            self.state().queue.0.add_permits(1);
        }

        /// Another role of the same device.
        fn other_role(&self) -> Self {
            Self {
                role: Role::new(self.connection.clone()),
                ..self.clone()
            }
        }

        /// Like the system: a connect waits until the device advertises
        /// under the handle's id.
        async fn open(&self) -> Result<(), LinkError> {
            let (hang, takes, id) = {
                let mut s = self.state();
                s.connects += 1;
                if *self.power.borrow() == AdapterState::Off {
                    return Err(LinkError("adapter off".into()));
                }
                if s.stale {
                    return Err(LinkError("Peripheral no longer available".into()));
                }
                let Some(id) = s.handle.clone() else {
                    return Err(LinkError("not found yet".into()));
                };
                if s.failing_connects > 0 {
                    s.failing_connects -= 1;
                    return Err(LinkError("out of range".into()));
                }
                let hang = s.hanging_connects > 0;
                s.hanging_connects = s.hanging_connects.saturating_sub(1);
                if std::mem::replace(&mut s.is_connecting, true) {
                    return Err(LinkError("In Progress".into()));
                }
                (hang, s.connecting, id)
            };
            let _under_way = UnderWay(self);
            sleep(takes).await;
            if hang {
                std::future::pending::<()>().await;
            }
            loop {
                {
                    let mut s = self.state();
                    if s.nearby.iter().any(|d| d.id == id && d.advertising) {
                        let closed = !s.open && s.closed_at.is_none_or(|at| at <= Instant::now());
                        assert!(closed, "a link before the old one is gone");
                        s.open = true;
                        s.connected = true;
                        let is_kept = s.kept_until.take().is_some_and(|at| Instant::now() < at);
                        s.kept += u32::from(is_kept);
                        s.queue = Queue::default();
                        return Ok(());
                    }
                }
                sleep(Duration::from_millis(100)).await;
            }
        }

        /// Like the system: the link is gone for every role.
        async fn close(&self) {
            let closed_at = {
                let mut s = self.state();
                s.disconnects += 1;
                let is_owed = s.queue.0.available_permits() == 0 && s.connected;
                assert!(
                    !(s.lingers && is_owed) || s.may_linger,
                    "closed with an answer owed"
                );
                if s.connected {
                    s.kept_until = Some(Instant::now() + s.keeps);
                }
                s.unlink();
                if std::mem::take(&mut s.open) {
                    s.closed_at = Some(Instant::now() + s.closing);
                }
                s.closed_at
            };
            if let Some(at) = closed_at {
                sleep_until(at).await;
            }
        }

        fn writes(&self) -> Vec<Vec<u8>> {
            self.state().writes.clone()
        }

        fn clear_writes(&self) {
            self.state().writes.clear();
        }
    }

    impl Link for FakeLink {
        /// The id of the device the handle stands for.
        type Handle = String;

        fn has_handle(&self) -> bool {
            self.state().handle.is_some()
        }

        async fn connect(&self) -> Result<(), LinkError> {
            let is_up = async { self.state().connected };
            self.role.join(is_up, self.close(), self.open()).await
        }

        async fn discover(&self) -> Result<(), LinkError> {
            Ok(())
        }

        /// Like the system: a handle for any id it knows, around or not.
        async fn retrieve(&mut self) -> Result<(), LinkError> {
            let id = self.target.id().map(str::to_string);
            let mut s = self.state();
            s.retrieves += 1;
            if s.failing_retrieves > 0 {
                s.failing_retrieves -= 1;
                return Err(LinkError("not retrieved".into()));
            }
            let id = id.ok_or_else(|| LinkError("no id known yet".into()))?;
            s.handle = Some(id);
            s.stale = false;
            Ok(())
        }

        async fn scan(
            &self,
            limit: Duration,
            seen: &Mutex<Sightings<String>>,
        ) -> Result<(), LinkError> {
            self.state().scans += 1;
            let deadline = Instant::now() + limit;
            loop {
                let advertising: Vec<ScannedDevice> = self
                    .state()
                    .nearby
                    .iter()
                    .filter(|d| d.advertising)
                    .map(Nearby::scanned)
                    .collect();
                let now = Instant::now();
                {
                    let mut seen = lock(seen);
                    for device in &advertising {
                        seen.saw(&self.target, device, device.id.clone());
                    }
                    if now >= deadline || seen.decided(now) {
                        return Ok(());
                    }
                }
                sleep(Duration::from_millis(250)).await;
            }
        }

        fn adopt(&mut self, found: Candidate<String>) {
            self.target.found(&found.id, found.name.as_deref());
            let mut s = self.state();
            if s.handle.as_ref().is_some_and(|old| *old != found.handle) {
                s.given_up += 1;
            }
            s.handle = Some(found.handle);
            s.stale = false;
        }

        async fn identity(&mut self) -> Option<Identity> {
            let (id, name) = {
                let s = self.state();
                let id = s.handle.clone()?;
                let name = s
                    .nearby
                    .iter()
                    .find(|d| d.id == id)
                    .and_then(|d| d.name.clone());
                (id, name)
            };
            let name = name.filter(|_| self.target.name().is_none());
            self.target.found(&id, name.as_deref());
            Some(Identity {
                id,
                name: self.target.name().map(str::to_string),
            })
        }

        fn power(&self) -> watch::Receiver<AdapterState> {
            self.power.subscribe()
        }

        async fn disconnect(&self, end: End) {
            self.role.leave(end, self.close()).await;
        }

        fn rests_until(&self) -> Option<Instant> {
            self.role.rests_until()
        }

        fn ends_at_once(&self) -> bool {
            !self.state().lingers
        }

        async fn is_connected(&self) -> bool {
            self.role.is_on() && self.state().connected
        }

        fn characteristics(&self) -> Vec<CharInfo> {
            self.state().present.clone()
        }

        fn services(&self) -> Vec<Uuid> {
            let state = self.state();
            let services = state.nearby.iter().flat_map(|d| &d.services);
            services.map(|&s| gatt::uuid16(s)).collect()
        }

        async fn read(&self, short: u16) -> Result<Vec<u8>, LinkError> {
            let hangs = self.state().hanging_reads.contains(&short);
            self.request(hangs, |s| s.asked.push(short)).await?;
            let drops = self.state().dropping_reads.contains(&short);
            if drops {
                self.drop_link();
                return Err(LinkError("the link has been closed".into()));
            }
            self.state()
                .reads
                .get(&short)
                .cloned()
                .ok_or(LinkError("not readable".into()))
        }

        async fn subscribe(&self, short: u16) -> Result<(), LinkError> {
            let ask = async {
                let hangs = self.state().hanging_subscribes.contains(&short);
                self.request(hangs, |_| {}).await?;
                let mut s = self.state();
                if s.refusing_subscribe.contains(&short) {
                    return Err(LinkError("subscription refused".into()));
                }
                s.subscribed.push(short);
                Ok(())
            };
            self.role.subscribe(short, ask).await
        }

        async fn notifications(&self) -> Result<NotificationStream, LinkError> {
            let (tx, rx) = mpsc::unbounded_channel();
            self.state().notify.push(tx);
            Ok(Box::pin(futures::stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|item| (item, rx))
            })))
        }

        async fn write_control_point(&self, value: &[u8]) -> Result<(), LinkError> {
            let op_code = value[0];
            let hangs = {
                let mut s = self.state();
                if s.failing_writes > 0 {
                    s.failing_writes -= 1;
                    return Err(LinkError("not now".into()));
                }
                s.hanging_writes.contains(&op_code)
            };
            let sent = |s: &mut FakeState| s.writes.push(value.to_vec());
            self.request(hangs, sent).await?;
            let s = self.state();
            let answer = s.answers.get(&op_code).copied().unwrap_or(Some(0x01));
            if let Some(result) = answer {
                s.send(ch::FITNESS_MACHINE_CONTROL_POINT, &[0x80, op_code, result]);
            }
            Ok(())
        }
    }

    async fn next(device: &mut DeviceTask) -> Option<DeviceEvent> {
        timeout(Duration::from_secs(300), device.events.recv())
            .await
            .expect("an event within 300 s")
    }

    /// Events until one matches, that one included.
    async fn until(
        device: &mut DeviceTask,
        wanted: impl Fn(&DeviceEvent) -> bool,
    ) -> Vec<DeviceEvent> {
        let mut seen = Vec::new();
        loop {
            let event = next(device)
                .await
                .expect("events end before the wanted one");
            let done = wanted(&event);
            seen.push(event);
            if done {
                return seen;
            }
        }
    }

    fn is_status(status: Status) -> impl Fn(&DeviceEvent) -> bool {
        move |e| *e == DeviceEvent::Status(status)
    }

    /// A trainer that is asked for something from the start.
    fn asked_trainer(fake: &FakeLink, taps: Taps) -> DeviceTask {
        let trainer = spawn(fake.clone(), Trainer::new(), taps);
        trainer.commands.send(Command::Start).unwrap();
        trainer
    }

    /// Lets the device task run until it waits for something.
    async fn settle() {
        sleep(Duration::from_millis(100)).await;
    }

    const IBD_152_W: [u8; 8] = [0x44, 0x00, 0x30, 0x0C, 0xB1, 0x00, 0x98, 0x00];

    #[test]
    fn a_device_is_searched_by_a_service_that_it_has_and_others_have_not() {
        let has = |fake: &FakeLink, short| fake.state().nearby[0].services.contains(&short);
        let (trainer, strap, power_meter) =
            (FakeLink::t2(), FakeLink::strap(), FakeLink::default());
        for (kind, own, others) in [
            (DeviceKind::Trainer, &trainer, [&strap, &power_meter]),
            (DeviceKind::HeartRate, &strap, [&trainer, &power_meter]),
        ] {
            assert!(has(own, kind.advertises()));
            assert!(kind.services().iter().any(|short| has(own, *short)));
            assert!(!others.iter().any(|other| has(other, kind.advertises())));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn trainer_takes_control_and_holds_target() {
        let fake = FakeLink::t2();
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        let seen = until(&mut trainer, is_status(Status::InControl)).await;
        assert_eq!(seen[0], DeviceEvent::Status(Status::Connecting));
        assert!(seen.contains(&DeviceEvent::Capabilities(Capabilities {
            target_power: true,
            target_resistance: true,
            power_range: Some(PowerRange {
                min_w: 0,
                max_w: 2000,
                step_w: 1
            }),
            resistance_range: Some(takeapull_core::device::ResistanceRange {
                min: 0.1,
                max: 1.0,
                step: 0.1
            }),
            control_protocol: Some(ControlProtocol::Ftms),
            power_source: Some(takeapull_core::session::PowerSource::Trainer),
        })));
        settle().await;
        assert_eq!(
            fake.writes(),
            [vec![0x00], vec![0x07], vec![0x05, 0x96, 0x00]]
        );
        // Subscribed to what is read and to nothing else: the control
        // point, the status and one source of readings. Not to Cycling
        // Power and CSC, which repeat it, nor to the other control points.
        assert_eq!(
            fake.state().subscribed,
            [
                ch::FITNESS_MACHINE_CONTROL_POINT,
                ch::FITNESS_MACHINE_STATUS,
                ch::INDOOR_BIKE_DATA
            ]
        );
        // Training Status, which this trainer does not have, is never read.
        assert!(!Trainer::uses(ch::TRAINING_STATUS, &[]));
        for hold in [Hold::Coming, Hold::Power(150)] {
            assert_eq!(next(&mut trainer).await, Some(DeviceEvent::Holding(hold)));
        }

        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        let readings: Vec<Reading> = {
            let mut r = Vec::new();
            for _ in 0..2 {
                match next(&mut trainer).await.unwrap() {
                    DeviceEvent::Reading(reading) => r.push(reading),
                    other => panic!("{other:?}"),
                }
            }
            r
        };
        assert!(readings.iter().all(|r| r.power_w == Some(152)
            && r.cadence_rpm == Some(88.5)
            && r.speed_kph == Some(31.2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_takes_control_away_is_heard() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.notify(ch::FITNESS_MACHINE_STATUS, &[0xFF]);
        let lost = DeviceEvent::Notice(takeapull_core::device::Notice::ControlLost);
        until(&mut trainer, |e| *e == lost).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_that_fails_is_sent_again_at_once() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.state().failing_writes = 1;
        let begun = Instant::now();
        let target = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(target).unwrap();
        let held = DeviceEvent::Holding(Hold::Power(150));
        until(&mut trainer, |e| *e == held).await;
        assert!(begun.elapsed() < Duration::from_secs(1));
    }

    fn is_details(event: &DeviceEvent) -> bool {
        matches!(event, DeviceEvent::Details(_))
    }

    /// Every request of the task has to be over within this on a link that
    /// answers: it is not the time limits that end one.
    const PACE: Duration = Duration::from_millis(60);

    const TEXTS: [&str; 4] = ["Cycplus", "T2", "1.2.5", "2.2"];

    #[tokio::test(start_paused = true)]
    async fn a_device_says_its_make_when_asked_and_never_its_serial_number() {
        let texts = ["Cycplus", "T2", "1.2.5", "Device 1234"];
        let fake = FakeLink::t2().with_information(texts);
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        sleep(Duration::from_secs(20)).await;
        // Not by itself.
        assert_eq!(fake.state().asked, Trainer::READS);
        // Asked once it has let go, as after a ride: asked sooner, it may say
        // the two in either order.
        trainer.commands.send(Command::Release).unwrap();
        until(&mut trainer, |e| *e == DeviceEvent::Released).await;
        trainer.commands.send(Command::Describe).unwrap();
        let seen = until(&mut trainer, is_details).await;
        // The last text is what the device calls itself on the air.
        assert_eq!(
            seen.last(),
            Some(&DeviceEvent::Details(Details {
                make: Some("Cycplus".into()),
                model: Some("T2".into()),
                firmware: Some("1.2.5".into()),
                hardware: None,
            }))
        );
        let mut read = Trainer::READS.to_vec();
        read.extend(details::READS);
        assert_eq!(fake.state().asked, read);

        // The same for a strap.
        let fake = FakeLink::strap().with_information(["Polar", "H10", "3.1.1", "00760690.03"]);
        let mut strap = spawn(fake.clone(), HeartRateStrap, Taps::default());
        until(&mut strap, is_status(Status::Connected)).await;
        strap.commands.send(Command::Describe).unwrap();
        let said = until(&mut strap, is_details).await.pop().unwrap();
        let DeviceEvent::Details(said) = said else {
            unreachable!()
        };
        assert_eq!(said.model.as_deref(), Some("H10"));
        assert_eq!(said.hardware, None, "it may be a number of its own");
        assert_eq!(fake.state().asked, details::READS);
        // Without a link there is an answer too.
        fake.advertise(WANTED_ID, false);
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        strap.commands.send(Command::Describe).unwrap();
        let empty = DeviceEvent::Details(Details::default());
        until(&mut strap, |e| *e == empty).await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_question_for_the_make_is_over_in_two_seconds() {
        for lingers in [false, true] {
            let fake = FakeLink::strap().with_information(TEXTS);
            // Each answer comes in time, and all four together do not.
            fake.state().pace = Duration::from_millis(600);
            fake.state().lingers = lingers;
            let mut strap = spawn(fake.clone(), HeartRateStrap, Taps::default());
            until(&mut strap, is_status(Status::Connected)).await;
            let begun = Instant::now();
            strap.commands.send(Command::Describe).unwrap();
            let said = until(&mut strap, is_details).await.pop();
            assert_eq!(begun.elapsed(), DETAILS_TIMEOUT);
            // What it did say is known.
            let known = Details {
                make: Some("Cycplus".into()),
                model: Some("T2".into()),
                firmware: Some("1.2.5".into()),
                hardware: None,
            };
            assert_eq!(said, Some(DeviceEvent::Details(known)));
            // The last answer comes a moment later, where somebody still waits.
            sleep(Duration::from_secs(60)).await;
            let state = fake.state();
            assert_eq!(state.connects, if lingers { 1 } else { 2 });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_ride_does_not_wait_for_the_question() {
        let fake = FakeLink::t2().with_information(TEXTS);
        fake.state().pace = PACE;
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        until(&mut trainer, is_status(Status::Connected)).await;
        trainer.commands.send(Command::Describe).unwrap();
        sleep(PACE / 2).await;
        let begun = Instant::now();
        let command = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(command).unwrap();
        let held = DeviceEvent::Holding(Hold::Power(150));
        let seen = until(&mut trainer, |e| *e == held).await;
        // The value under way, control, start and target.
        assert!(begun.elapsed() < 5 * PACE, "{:?}", begun.elapsed());
        let known = Details {
            make: Some("Cycplus".into()),
            ..Details::default()
        };
        assert!(seen.contains(&DeviceEvent::Details(known)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_question_without_an_answer_costs_the_link_and_no_more() {
        for hangs in [true, false] {
            let fake = FakeLink::t2().with_information(TEXTS);
            match hangs {
                true => fake.state().hanging_reads = vec![ch::MODEL_NUMBER],
                false => fake.state().dropping_reads = vec![ch::MODEL_NUMBER],
            }
            let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
            until(&mut trainer, is_status(Status::Connected)).await;
            trainer.commands.send(Command::Describe).unwrap();
            // The answer first, so that it still belongs to the ride.
            let seen = until(&mut trainer, is_status(Status::Lost)).await;
            assert!(seen.iter().any(is_details));
            until(&mut trainer, is_status(Status::Connected)).await;
            sleep(Duration::from_secs(60)).await;
            let state = fake.state();
            assert_eq!((state.connects, state.connected), (2, true));
            let asked = |short| state.asked.iter().filter(|own| **own == short).count();
            assert_eq!(asked(ch::MODEL_NUMBER), 1);
            assert_eq!(asked(ch::FIRMWARE_REVISION), 0);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_that_drops_over_the_first_question_is_no_answer() {
        for hangs in [true, false] {
            let fake = FakeLink::t2().with_information(TEXTS);
            match hangs {
                true => fake.state().hanging_reads = vec![ch::MANUFACTURER_NAME],
                false => fake.state().dropping_reads = vec![ch::MANUFACTURER_NAME],
            }
            let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
            until(&mut trainer, is_status(Status::Connected)).await;
            trainer.commands.send(Command::Describe).unwrap();
            let seen = until(&mut trainer, is_status(Status::Lost)).await;
            // Two seconds of silence are one.
            assert_eq!(seen.iter().any(is_details), hangs, "{seen:?}");
        }
    }

    /// The readings among `seen`.
    fn readings_in(seen: &[DeviceEvent]) -> usize {
        let readings = seen.iter().filter(|e| matches!(e, DeviceEvent::Reading(_)));
        readings.count()
    }

    /// Two readings a second, as long as it is subscribed to.
    fn pedal(fake: &FakeLink) -> JoinHandle<()> {
        let fake = fake.clone();
        tokio::spawn(async move {
            loop {
                sleep(Duration::from_millis(500)).await;
                fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
            }
        })
    }

    #[tokio::test(start_paused = true)]
    async fn readings_come_in_while_a_target_hangs_and_the_target_gets_there() {
        let fake = FakeLink::t2();
        fake.state().pace = PACE;
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        let riding = pedal(&fake);
        let target = |watts| Command::SetTargetPower { watts };
        let held = |watts| DeviceEvent::Holding(Hold::Power(watts));
        trainer.commands.send(target(150)).unwrap();
        until(&mut trainer, |e| *e == held(150)).await;
        // In mid-ride, on a link that has long been good.
        sleep(STABLE_LINK).await;
        while trainer.events.try_recv().is_ok() {}

        fake.state().hanging_writes = vec![0x05];
        fake.clear_writes();
        let begun = Instant::now();
        trainer.commands.send(target(200)).unwrap();
        let seen = until(&mut trainer, is_status(Status::Lost)).await;
        assert_eq!(begun.elapsed(), WRITE_TIMEOUT);
        assert!(readings_in(&seen) >= 5, "{seen:?}");
        // Sent once, and nobody knows what the trainer made of it.
        assert!(seen.contains(&DeviceEvent::Holding(Hold::Unsure)));
        assert_eq!(fake.writes(), [vec![0x05, 200, 0]]);
        fake.state().hanging_writes.clear();
        until(&mut trainer, |e| *e == held(200)).await;
        let took = begun.elapsed();
        // The link is closed, a pause, and nine requests.
        let expected = WRITE_TIMEOUT + backoff(1) + 9 * PACE;
        assert!(took >= expected && took < expected + PACE, "{took:?}");
        riding.abort();
    }

    /// The second try does not even get out. Whoever sits on it hears of the first
    /// one all the same.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_does_not_wait_for_a_write_that_hangs() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        let target = |watts| Command::SetTargetPower { watts };
        trainer.commands.send(target(150)).unwrap();
        let held = DeviceEvent::Holding(Hold::Power(150));
        until(&mut trainer, |e| *e == held).await;
        fake.state().answers.insert(0x05, None);
        let begun = Instant::now();
        trainer.commands.send(target(200)).unwrap();
        settle().await;
        fake.state().hanging_writes = vec![0x05];
        until(&mut trainer, |e| *e == DeviceEvent::Holding(Hold::Unsure)).await;
        assert_eq!(begun.elapsed(), controller::DOUBT_WITHIN);
    }

    /// When the system breaks a link on Windows that owes an answer.
    const BREAKS: Duration = Duration::from_secs(30);

    #[tokio::test(start_paused = true)]
    async fn a_link_that_cannot_be_ended_is_left_alone_until_the_system_breaks_it() {
        let fake = FakeLink::t2();
        fake.state().lingers = true;
        let (taps, mut trace) = traced();
        let mut trainer = asked_trainer(&fake, taps);
        let target = |watts| Command::SetTargetPower { watts };
        let held = |watts| DeviceEvent::Holding(Hold::Power(watts));
        trainer.commands.send(target(150)).unwrap();
        until(&mut trainer, |e| *e == held(150)).await;
        let riding = pedal(&fake);
        fake.state().hanging_writes = vec![0x05];
        fake.clear_writes();
        let begun = Instant::now();
        trainer.commands.send(target(200)).unwrap();
        let refused = |watts| DeviceEvent::Refused {
            request: Request::Command(target(watts)),
            reason: Refusal::NoResponse,
        };
        let seen = until(&mut trainer, |e| *e == refused(200)).await;
        assert_eq!(begun.elapsed(), WRITE_TIMEOUT);
        assert!(readings_in(&seen) >= 5, "{seen:?}");
        // What it holds is said before that.
        let of_the_link = seen
            .iter()
            .filter(|e| !matches!(e, DeviceEvent::Reading(_)));
        let doubt = DeviceEvent::Holding(Hold::Unsure);
        let connected = DeviceEvent::Status(Status::Connected);
        let expected = [&connected, &doubt, &DeviceEvent::Blocked, &refused(200)];
        assert_eq!(of_the_link.collect::<Vec<_>>(), expected);
        // The ride goes on asking, and hears each time that it is no use.
        trainer.commands.send(target(180)).unwrap();
        until(&mut trainer, |e| *e == refused(180)).await;
        sleep((begun + BREAKS).duration_since(Instant::now())).await;
        // Nothing was closed and nothing sent, and no reading is missing.
        assert_eq!(fake.writes(), [vec![0x05, 200, 0]]);
        assert_eq!(fake.state().disconnects, 0);
        let mut seen = Vec::new();
        while let Ok(event) = trainer.events.try_recv() {
            seen.push(event);
        }
        let expected = (BREAKS - WRITE_TIMEOUT).as_millis() / 500;
        assert!(readings_in(&seen) + 1 >= expected as usize, "{seen:?}");
        assert!(!seen.contains(&DeviceEvent::Status(Status::Lost)));

        // The system breaks it, and it is linked again as after any loss.
        fake.state().hanging_writes.clear();
        fake.drop_link();
        let begun = Instant::now();
        until(&mut trainer, |e| *e == held(180)).await;
        assert!(begun.elapsed() < backoff(1) + PACE);
        let trace = trace_of(&mut trace);
        assert!(trace.contains(&TraceKind::Blocked) && !trace.contains(&TraceKind::Unblocked));
        riding.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_that_comes_late_frees_the_link() {
        let fake = FakeLink::t2();
        fake.state().lingers = true;
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        fake.state().hanging_writes = vec![0x05];
        let target = |watts| Command::SetTargetPower { watts };
        trainer.commands.send(target(150)).unwrap();
        until(&mut trainer, is_status(Status::Connected)).await;
        trainer.commands.send(target(180)).unwrap();
        sleep(Duration::from_secs(5)).await;
        fake.state().hanging_writes.clear();
        fake.answer();
        let held = DeviceEvent::Holding(Hold::Power(180));
        until(&mut trainer, |e| *e == held).await;
        let state = fake.state();
        assert_eq!((state.connects, state.disconnects), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_release_on_a_link_that_cannot_be_ended_is_not_confirmed_at_once() {
        let unconfirmed = DeviceEvent::Refused {
            request: Request::Release,
            reason: Refusal::NoResponse,
        };
        // The target hangs before the release, or the stop does that is part
        // of it.
        for op_code in [0x05, 0x08] {
            for closes in [false, true] {
                let fake = FakeLink::t2();
                fake.state().lingers = true;
                fake.state().closing = BREAKS;
                let mut trainer = asked_trainer(&fake, Taps::default());
                let target = |watts| Command::SetTargetPower { watts };
                trainer.commands.send(target(150)).unwrap();
                let held = DeviceEvent::Holding(Hold::Power(150));
                until(&mut trainer, |e| *e == held).await;
                fake.state().hanging_writes = vec![op_code];
                if op_code == 0x05 {
                    trainer.commands.send(target(200)).unwrap();
                    until(&mut trainer, is_status(Status::Connected)).await;
                }
                let begun = Instant::now();
                if !closes {
                    trainer.commands.send(Command::Release).unwrap();
                    let seen = until(&mut trainer, |e| *e == DeviceEvent::Released).await;
                    assert!(seen.contains(&unconfirmed), "{seen:?}");
                    assert!(begun.elapsed() <= WRITE_TIMEOUT);
                    assert_eq!(fake.state().disconnects, 0);
                    continue;
                }
                fake.state().may_linger = true;
                drop(trainer.commands);
                let mut seen = Vec::new();
                while let Some(event) = trainer.events.recv().await {
                    if event == DeviceEvent::Released {
                        assert!(begun.elapsed() <= WRITE_TIMEOUT);
                    }
                    seen.push(event);
                }
                assert!(seen.contains(&unconfirmed), "{seen:?}");
                assert_eq!(seen.last(), Some(&DeviceEvent::Released));
                assert!(begun.elapsed() <= WRITE_TIMEOUT + CLOSE_WAIT);
            }
        }
    }

    /// It takes three stops without a word, so that the time for the release is
    /// over just after the reset has gone out.
    #[tokio::test(start_paused = true)]
    async fn the_end_of_a_release_leaves_a_link_alone_that_owes_an_answer() {
        let fake = FakeLink::t2();
        fake.state().lingers = true;
        let mut trainer = asked_trainer(&fake, Taps::default());
        let target = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(target).unwrap();
        let held = DeviceEvent::Holding(Hold::Power(150));
        until(&mut trainer, |e| *e == held).await;
        fake.state().answers.insert(0x08, None);
        fake.state().hanging_writes = vec![0x01];
        let begun = Instant::now();
        trainer.commands.send(Command::Release).unwrap();
        let seen = until(&mut trainer, |e| *e == DeviceEvent::Released).await;
        assert_eq!(begun.elapsed(), RELEASE_TIMEOUT);
        let unconfirmed = DeviceEvent::Refused {
            request: Request::Release,
            reason: Refusal::NoResponse,
        };
        assert!(seen.contains(&unconfirmed), "{seen:?}");
        assert_eq!(fake.writes().last(), Some(&vec![0x01]));
        sleep(BREAKS).await;
        let state = fake.state();
        assert_eq!((state.connected, state.disconnects), (true, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_ride_begun_while_a_question_hangs_is_told() {
        let fake = FakeLink::t2().with_information(TEXTS);
        fake.state().lingers = true;
        fake.state().hanging_reads = vec![ch::MODEL_NUMBER];
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        until(&mut trainer, is_status(Status::Connected)).await;
        trainer.commands.send(Command::Describe).unwrap();
        until(&mut trainer, is_details).await;
        let riding = pedal(&fake);
        let command = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(command).unwrap();
        let refused = DeviceEvent::Refused {
            request: Request::Command(command),
            reason: Refusal::NoResponse,
        };
        until(&mut trainer, |e| *e == refused).await;
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Reading(_))).await;
        assert!(!seen.contains(&DeviceEvent::Status(Status::Lost)));
        assert!(fake.writes().is_empty());
        // Asked once more it says at once that it does not know.
        let begun = Instant::now();
        trainer.commands.send(Command::Describe).unwrap();
        until(&mut trainer, is_details).await;
        assert!(begun.elapsed().is_zero());
        fake.drop_link();
        let held = DeviceEvent::Holding(Hold::Power(150));
        until(&mut trainer, |e| *e == held).await;
        riding.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn readings_come_in_while_the_control_point_owes_its_answers() {
        // It takes every write, and never says what became of it.
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.state().answers.insert(0x05, None);
        let riding = pedal(&fake);
        let target = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(target).unwrap();
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Refused { .. })).await;
        // Three times three seconds; the link itself is good.
        assert!(readings_in(&seen) >= 17, "{seen:?}");
        let state = fake.state();
        assert_eq!((state.connects, state.connected), (1, true));
        riding.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_hanging_stop_ends_with_the_link() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.state().hanging_writes = vec![0x08];
        let begun = Instant::now();
        let DeviceTask { commands, task, .. } = trainer;
        drop(commands);
        timeout(Duration::from_secs(60), task)
            .await
            .expect("shutdown ends")
            .unwrap();
        assert!(begun.elapsed() <= WRITE_TIMEOUT);
        assert!(!fake.state().connected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_loss_is_said_before_the_link_is_closed_and_the_next_one_waits() {
        const CLOSING: Duration = Duration::from_secs(27);
        let fake = FakeLink::t2();
        let (taps, mut trace) = traced();
        let mut trainer = asked_trainer(&fake, taps);
        let target = |watts| Command::SetTargetPower { watts };
        let held = |watts| DeviceEvent::Holding(Hold::Power(watts));
        trainer.commands.send(target(150)).unwrap();
        until(&mut trainer, |e| *e == held(150)).await;
        fake.state().closing = CLOSING;
        fake.state().hanging_writes = vec![0x05];
        let begun = Instant::now();
        trainer.commands.send(target(200)).unwrap();
        // Lost when the link is given up, and the load is not known from there.
        let seen = until(&mut trainer, is_status(Status::Lost)).await;
        assert!(seen.contains(&DeviceEvent::Holding(Hold::Unsure)));
        assert_eq!(begun.elapsed(), WRITE_TIMEOUT);
        // It still listens to the ride.
        fake.state().hanging_writes.clear();
        trainer.commands.send(target(180)).unwrap();
        until(&mut trainer, |e| *e == held(180)).await;
        let expected = WRITE_TIMEOUT + CLOSING + backoff(1);
        assert!(begun.elapsed() >= expected && begun.elapsed() < expected + PACE);
        assert!(trace_of(&mut trace).contains(&TraceKind::Closed(CLOSING)));
    }

    #[tokio::test(start_paused = true)]
    async fn the_end_does_not_wait_until_a_link_is_closed() {
        for is_lost in [false, true] {
            let fake = FakeLink::t2();
            let mut trainer = asked_trainer(&fake, Taps::default());
            until(&mut trainer, is_status(Status::InControl)).await;
            settle().await;
            fake.clear_writes();
            fake.state().closing = Duration::from_secs(30);
            if is_lost {
                fake.drop_link();
                until(&mut trainer, is_status(Status::Lost)).await;
                sleep(Duration::from_secs(5)).await;
            }
            let begun = Instant::now();
            drop(trainer.commands);
            // Whoever waits for its last word does not wait for the link.
            let mut events = trainer.events;
            while events.recv().await.expect("a last word") != DeviceEvent::Released {}
            assert!(begun.elapsed() < Duration::from_millis(500));
            trainer.task.await.unwrap();
            assert_eq!(begun.elapsed(), CLOSE_WAIT);
            assert_eq!(events.try_recv().ok(), None);
            // It has let go before that, if anybody could ask it to.
            let ops: Vec<u8> = fake.writes().iter().map(|own| own[0]).collect();
            assert_eq!(ops, if is_lost { vec![] } else { vec![0x08, 0x01] });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_adapter_that_comes_on_while_a_link_closes_is_not_missed() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        fake.state().closing = Duration::from_secs(4);
        fake.power_off();
        until(&mut trainer, is_status(Status::Lost)).await;
        let begun = Instant::now();
        sleep(Duration::from_secs(1)).await;
        fake.power_on();
        until(&mut trainer, is_status(Status::Connected)).await;
        // Without the pause that comes after a loss.
        assert!(begun.elapsed() < Duration::from_millis(4500));
    }

    #[tokio::test(start_paused = true)]
    async fn a_value_that_never_comes_is_done_without() {
        let fake = FakeLink::t2();
        let silent = [ch::FITNESS_MACHINE_FEATURE, ch::SUPPORTED_POWER_RANGE];
        fake.state().hanging_reads = silent.to_vec();
        let begun = Instant::now();
        let mut trainer = asked_trainer(&fake, Taps::default());
        let seen = until(&mut trainer, is_status(Status::InControl)).await;
        // One link for each, and the one that is up.
        assert_eq!(fake.state().connects, 3);
        assert!(begun.elapsed() < Duration::from_secs(15));
        let able = seen.iter().find_map(|e| match e {
            DeviceEvent::Capabilities(own) => Some(own),
            _ => None,
        });
        let able = able.unwrap();
        assert!(able.target_power && able.power_range.is_none());
        assert!(able.resistance_range.is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_value_it_gave_before_is_not_lost_with_an_answer() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        fake.state().hanging_reads = vec![ch::SUPPORTED_POWER_RANGE];
        fake.drop_link();
        let seen = until(&mut trainer, is_status(Status::InControl)).await;
        let ranges = seen.iter().filter_map(|e| match e {
            DeviceEvent::Capabilities(own) => Some(own.power_range.is_some()),
            _ => None,
        });
        assert_eq!(ranges.collect::<Vec<_>>(), [true]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_subscription_that_hangs_closes_the_link_until_it_answers() {
        for short in [ch::FITNESS_MACHINE_CONTROL_POINT, ch::INDOOR_BIKE_DATA] {
            let fake = FakeLink::t2();
            fake.state().hanging_subscribes = vec![short];
            let mut trainer = asked_trainer(&fake, Taps::default());
            let absent = DeviceEvent::Absent(Absence::NoAnswer);
            until(&mut trainer, |e| *e == absent).await;
            // Not ridden without it: it is tried again and again.
            sleep(Duration::from_secs(60)).await;
            assert!(fake.state().connects > 3 && fake.writes().is_empty());
            fake.state().hanging_subscribes.clear();
            until(&mut trainer, is_status(Status::InControl)).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn trainer_reconnects_retakes_control_and_resends_target() {
        let fake = FakeLink::t2();
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.clear_writes();

        fake.drop_link();
        let seen = until(&mut trainer, is_status(Status::Lost)).await;
        assert_eq!(seen[0], DeviceEvent::Holding(Hold::Coming));
        // A new target while the link is down is kept for the reconnect.
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 200 })
            .unwrap();
        let seen = until(&mut trainer, is_status(Status::InControl)).await;
        assert_eq!(seen[0], DeviceEvent::Status(Status::Reconnecting));
        settle().await;
        assert_eq!(
            fake.writes(),
            [vec![0x00], vec![0x07], vec![0x05, 0xC8, 0x00]]
        );
    }

    /// It has paused by itself and goes on with the load at the next stroke.
    /// Whoever hears of the loss knows that already.
    #[tokio::test(start_paused = true)]
    async fn what_a_trainer_is_left_with_is_said_before_the_loss() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        let target = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(target).unwrap();
        let held = DeviceEvent::Holding(Hold::Power(150));
        until(&mut trainer, |e| *e == held).await;
        fake.notify(ch::FITNESS_MACHINE_STATUS, &[0x02, 0x02]);
        let paused = DeviceEvent::Holding(Hold::Aside);
        until(&mut trainer, |e| *e == paused).await;
        fake.drop_link();
        let seen = until(&mut trainer, is_status(Status::Lost)).await;
        assert!(
            seen.contains(&DeviceEvent::Holding(Hold::Unsure)),
            "{seen:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn one_link_serves_one_ride_after_another() {
        let fake = FakeLink::t2();
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        until(&mut trainer, is_status(Status::Connected)).await;
        settle().await;
        // Before a ride it is listened to, and nothing is written.
        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        until(&mut trainer, |e| matches!(e, DeviceEvent::Reading(_))).await;
        assert!(fake.writes().is_empty());
        for watts in [150, 200] {
            let target = Command::SetTargetPower { watts };
            trainer.commands.send(target).unwrap();
            let held = DeviceEvent::Holding(Hold::Power(watts));
            until(&mut trainer, |e| *e == held).await;
            trainer.commands.send(Command::Release).unwrap();
            until(&mut trainer, |e| *e == DeviceEvent::Released).await;
            let ops: Vec<u8> = fake.writes().iter().map(|w| w[0]).collect();
            assert_eq!(ops, [0x00, 0x07, 0x05, 0x08, 0x01]);
            fake.clear_writes();
        }
        let s = fake.state();
        assert!(s.connected && s.connects == 1 && s.disconnects == 0);
    }

    fn not_released() -> DeviceEvent {
        DeviceEvent::Refused {
            request: Request::Release,
            reason: Refusal::NoResponse,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_does_not_confirm_the_release_is_let_go_by_its_link() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.state().answers = HashMap::from([(0x08, None), (0x01, None)]);
        let start = Instant::now();
        trainer.commands.send(Command::Release).unwrap();
        let seen = until(&mut trainer, |e| *e == DeviceEvent::Released).await;
        let at = |event| seen.iter().position(|e| *e == event).unwrap();
        assert!(at(not_released()) < at(DeviceEvent::Status(Status::Lost)));
        assert!(start.elapsed() <= RELEASE_TIMEOUT);
        assert!(!fake.state().connected);
        // It comes back by itself, and is only listened to.
        fake.clear_writes();
        until(&mut trainer, is_status(Status::Connected)).await;
        sleep(Duration::from_secs(60)).await;
        assert!(fake.state().connected && fake.writes().is_empty());
    }

    fn traced() -> (Taps, mpsc::UnboundedReceiver<Trace>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let taps = Taps {
            trace: Some(tx),
            ..Taps::default()
        };
        (taps, rx)
    }

    /// What was traced so far.
    fn trace_of(rx: &mut mpsc::UnboundedReceiver<Trace>) -> Vec<TraceKind> {
        let mut kinds = Vec::new();
        while let Ok(trace) = rx.try_recv() {
            kinds.push(trace.kind);
        }
        kinds
    }

    #[tokio::test(start_paused = true)]
    async fn a_connect_that_hangs_fails_the_attempt_and_the_next_one_goes_on() {
        let fake = FakeLink::t2();
        fake.state().hanging_connects = 1;
        let (taps, mut trace) = traced();
        let start = Instant::now();
        let mut trainer = spawn(fake.clone(), Trainer::new(), taps);
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        let seen = until(&mut trainer, is_status(Status::InControl)).await;
        // Connecting until the first link is up: never linked, never lost.
        assert_eq!(seen[0], DeviceEvent::Status(Status::Connecting));
        assert!(!seen.contains(&DeviceEvent::Status(Status::Reconnecting)));
        // The hung connect for its time limit, then the first pause.
        let waited = start.elapsed();
        let expected = CONNECT_TIMEOUT + backoff(1);
        assert!(
            waited >= expected && waited < expected + Duration::from_secs(1),
            "{waited:?}"
        );
        settle().await;
        {
            let s = fake.state();
            assert_eq!(s.connects, 2);
            // The pending connection was cancelled.
            assert!(s.disconnects >= 1);
        }
        assert_eq!(
            fake.writes(),
            [vec![0x00], vec![0x07], vec![0x05, 0x96, 0x00]]
        );
        let kinds = trace_of(&mut trace);
        assert!(
            kinds.contains(&TraceKind::Failed {
                step: Step::Connect,
                error: "timed out after 20 s".into()
            }),
            "{kinds:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_handle_from_before_a_loss_is_never_used_again() {
        let fake = FakeLink::t2().stale_after_drop();
        let (taps, mut trace) = traced();
        let mut trainer = spawn(fake.clone(), Trainer::new(), taps);
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.clear_writes();
        // The system hands out no handle by id: a scan finds the device
        // instead, and gives a new one.
        fake.state().failing_retrieves = 1;

        let lost = Instant::now();
        fake.drop_link();
        until(&mut trainer, is_status(Status::Lost)).await;
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 200 })
            .unwrap();
        let seen = until(&mut trainer, is_status(Status::InControl)).await;
        assert_eq!(seen[0], DeviceEvent::Status(Status::Reconnecting));
        // In the first attempt after the loss.
        assert!(
            lost.elapsed() < backoff(1) + Duration::from_secs(2),
            "{:?}",
            lost.elapsed()
        );
        settle().await;
        // Control taken again, and the latest target sent.
        assert_eq!(
            fake.writes(),
            [vec![0x00], vec![0x07], vec![0x05, 0xC8, 0x00]]
        );
        assert_eq!(fake.state().retrieves, 1);

        let kinds = trace_of(&mut trace);
        let count = |wanted: &TraceKind| kinds.iter().filter(|k| *k == wanted).count();
        assert_eq!(count(&TraceKind::Lost(LossCause::StreamEnded)), 1);
        assert_eq!(count(&TraceKind::NotRetrieved("not retrieved".into())), 1);
        assert_eq!(count(&TraceKind::Attempt(2, Strategy::ScanFirst)), 1);
        let stale = TraceKind::Failed {
            step: Step::Connect,
            error: "Peripheral no longer available".into(),
        };
        assert_eq!(count(&stale), 0, "{kinds:?}");
        // Seen under its own id: no new id.
        assert!(kinds.iter().any(|k| matches!(
            k,
            TraceKind::Scan(ScanReport {
                wanted: Some(Sighting { new_id: false, .. }),
                ..
            })
        )));
        assert_eq!(count(&TraceKind::NewId), 0);
        assert_eq!(count(&TraceKind::Status(Status::InControl)), 2, "{kinds:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn adapter_off_is_a_loss_at_once_and_on_an_attempt_at_once() {
        let fake = FakeLink::t2();
        let (taps, mut trace) = traced();
        let mut trainer = spawn(fake.clone(), Trainer::new(), taps);
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.clear_writes();

        let off = Instant::now();
        fake.power_off();
        until(&mut trainer, is_status(Status::Lost)).await;
        // Before the link check would have seen it.
        assert!(off.elapsed() < LINK_CHECK / 10, "{:?}", off.elapsed());
        // No attempt while the adapter is off, however long, nor while it
        // is neither off nor on yet, as while the system restarts it.
        let connects = fake.state().connects;
        sleep(Duration::from_secs(60)).await;
        fake.power.send_replace(AdapterState::Unknown);
        sleep(MAX_BACKOFF / 2).await;
        assert_eq!(fake.state().connects, connects);

        // A new target while the adapter is off is kept for the reconnect.
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 200 })
            .unwrap();
        settle().await;
        let on = Instant::now();
        fake.power_on();
        until(&mut trainer, is_status(Status::InControl)).await;
        assert!(on.elapsed() < Duration::from_secs(1), "{:?}", on.elapsed());
        settle().await;
        assert_eq!(
            fake.writes(),
            [vec![0x00], vec![0x07], vec![0x05, 0xC8, 0x00]]
        );

        let kinds = trace_of(&mut trace);
        let at = |wanted: &TraceKind| {
            kinds
                .iter()
                .position(|k| k == wanted)
                .unwrap_or_else(|| panic!("no {wanted:?} in {kinds:?}"))
        };
        assert!(
            at(&TraceKind::Adapter(AdapterState::Off))
                < at(&TraceKind::Lost(LossCause::AdapterOff))
        );
        assert!(at(&TraceKind::WaitingForAdapter) < at(&TraceKind::Adapter(AdapterState::On)));
        assert!(
            at(&TraceKind::Adapter(AdapterState::On))
                < at(&TraceKind::Attempt(2, Strategy::ByIdAndScan))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn adapter_on_cuts_the_pause_before_the_next_attempt_short() {
        let fake = FakeLink::t2();
        fake.state().failing_connects = 5;
        let (taps, mut trace) = traced();
        let mut trainer = spawn(fake.clone(), Trainer::new(), taps);
        // Attempts at 0, 1, 3, 7 and 15 s; the next would be at 25 s.
        sleep(Duration::from_secs(16)).await;
        assert_eq!(fake.state().connects, 5);
        fake.power.send_replace(AdapterState::Off);
        settle().await;
        let on = Instant::now();
        fake.power.send_replace(AdapterState::On);
        until(&mut trainer, is_status(Status::Connected)).await;
        assert!(on.elapsed() < Duration::from_secs(1), "{:?}", on.elapsed());
        assert_eq!(fake.state().connects, 6);
        assert!(trace_of(&mut trace).contains(&TraceKind::RetryNow));
    }

    #[tokio::test(start_paused = true)]
    async fn a_connect_under_way_ends_with_bluetooth_and_begins_anew_with_it() {
        let fake = FakeLink::t2();
        fake.state().hanging_connects = 1;
        let mut trainer = asked_trainer(&fake, Taps::default());
        sleep(Duration::from_secs(1)).await;
        fake.power_off();
        settle().await;
        let on = Instant::now();
        fake.power_on();
        until(&mut trainer, is_status(Status::Connected)).await;
        assert!(on.elapsed() < Duration::from_secs(1), "{:?}", on.elapsed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_that_has_held_is_back_soon_however_often_it_drops() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::Connected)).await;
        for _ in 0..4 {
            sleep(STABLE_LINK * 2).await;
            // The first attempt comes too early.
            fake.state().failing_connects = 1;
            fake.drop_link();
            let lost = Instant::now();
            until(&mut trainer, is_status(Status::Connected)).await;
            let soon = backoff(1) + backoff(2) + Duration::from_secs(1);
            assert!(lost.elapsed() < soon, "{:?}", lost.elapsed());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_whose_control_point_takes_no_writes_is_only_read() {
        let fake = FakeLink::t2();
        let control_point = |own: &&mut CharInfo| own.short == ch::FITNESS_MACHINE_CONTROL_POINT;
        let is_changed = |s: &mut FakeState| {
            let own = s.present.iter_mut().find(control_point);
            own.is_some_and(|own| std::mem::replace(&mut own.write, false))
        };
        assert!(is_changed(&mut fake.state()));
        let mut trainer = asked_trainer(&fake, Taps::default());
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Refused { .. })).await;
        let gives_none = |e: &DeviceEvent| {
            matches!(e, DeviceEvent::Capabilities(own)
                if !own.target_power && own.control_protocol == Some(ControlProtocol::None))
        };
        assert!(seen.iter().any(gives_none), "{seen:?}");
        settle().await;
        assert!(fake.writes().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_adapter_neither_on_nor_off_holds_attempts_back_for_a_while() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        // Not a loss by itself.
        fake.power.send_replace(AdapterState::Unknown);
        settle().await;
        let lost = Instant::now();
        fake.drop_link();
        until(&mut trainer, is_status(Status::Lost)).await;
        until(&mut trainer, is_status(Status::Connected)).await;
        // The first pause, then at most the longest pause for the adapter.
        let waited = lost.elapsed();
        let expected = backoff(1) + MAX_BACKOFF;
        assert!(
            waited >= expected && waited < expected + Duration::from_secs(1),
            "{waited:?}"
        );
    }

    /// A trainer is told to start, gets targets and has to stop. `trace`: whether
    /// somebody wants to read it. Returns the lines and what was written.
    async fn talk(is_traced: bool) -> (Vec<String>, Vec<Vec<u8>>) {
        let fake = FakeLink::t2();
        let (taps, mut trace) = traced();
        let taps = if is_traced { taps } else { Taps::default() };
        let mut trainer = asked_trainer(&fake, taps);
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        let status = |value: &[u8]| fake.notify(ch::FITNESS_MACHINE_STATUS, value);
        let answers = |value: &[u8]| fake.notify(ch::FITNESS_MACHINE_CONTROL_POINT, value);
        let target = |watts| {
            let target = Command::SetTargetPower { watts };
            trainer.commands.send(target).unwrap();
        };
        let wait = |own| sleep(Duration::from_millis(own));

        // The trainer says it before it answers, and then after, with less.
        fake.state().answers.insert(0x05, None);
        target(150);
        wait(40).await;
        status(&[0x08, 0x96, 0x00]);
        wait(44).await;
        answers(&[0x80, 0x05, 0x01]);
        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        settle().await;
        target(200);
        wait(10).await;
        // That belongs to nothing that waits.
        answers(&[0x80, 0x07, 0x01]);
        wait(10).await;
        answers(&[0x80, 0x05, 0x01]);
        wait(1_500).await;
        status(&[0x08, 0xB4, 0x00]);
        settle().await;

        // Refused.
        fake.state().answers.insert(0x05, Some(0x03));
        target(300);
        settle().await;
        // Not answered, and answered when nobody waits any more.
        fake.state().answers.insert(0x05, None);
        target(250);
        wait(9_100).await;
        answers(&[0x80, 0x05, 0x01]);
        // At the same moment the next one could go out before that is heard.
        settle().await;
        // It does not get there at first.
        fake.state().answers.insert(0x05, Some(0x01));
        fake.state().failing_writes = 1;
        target(100);
        settle().await;
        for value in [
            &[0x04][..],
            &[0x02, 0x02],
            &[0x07, 0x0A],
            &[0x42, 0x07, 0x01],
            &[0x08, 0x64],
        ] {
            status(value);
        }
        answers(&[0x80]);
        answers(&[0x80, 0x07, 0x09]);
        settle().await;

        fake.clear_writes();
        drop(trainer.commands);
        while trainer.events.recv().await.is_some() {}
        let kinds = trace_of(&mut trace);
        names_nothing(&kinds);
        let is_link = |own: &TraceKind| {
            use TraceKind::{Attempt, Closed, Status};
            matches!(own, Attempt(..) | Closed(_) | Status(_))
        };
        let lines = kinds.iter().filter(|own| !is_link(own));
        (lines.map(ToString::to_string).collect(), fake.writes())
    }

    /// Every write, every answer and every word of the trainer on its state, in
    /// the order in which they came, and no reading.
    #[tokio::test(start_paused = true)]
    async fn a_trace_has_what_was_asked_and_what_the_trainer_said() {
        let (lines, writes) = talk(true).await;
        assert_eq!(
            lines,
            [
                "writes control",
                "answer to control after 0 ms: success",
                "writes start",
                "answer to start after 0 ms: success",
                "writes target power 150 W",
                "machine status: target power changed, 150 W",
                "answer to target power 150 W after 84 ms: success",
                "writes target power 200 W",
                "answer to start or resume (0x07), for which nothing waits: success",
                "answer to target power 200 W after 20 ms: success",
                "machine status: target power changed, 180 W",
                "writes target power 300 W",
                "answer to target power 300 W after 0 ms: invalid parameter",
                "writes target power 250 W",
                "no answer in time to target power 250 W, after 3000 ms",
                "writes target power 250 W again, try 2",
                "no answer in time to target power 250 W, after 3000 ms",
                "writes target power 250 W again, try 3",
                "no answer in time to target power 250 W, after 3000 ms",
                "answer to set target power (0x05), for which nothing waits: success",
                "writes target power 100 W",
                "could not write target power 100 W: not now",
                "writes target power 100 W again, try 2",
                "answer to target power 100 W after 0 ms: success",
                "machine status: started or resumed by the user",
                "machine status: paused by the user",
                "machine status: target resistance level changed",
                "machine status: unknown 0x42",
                "0x2ADA sent what cannot be read, code 0x08",
                "0x2AD9 sent what cannot be read, code 0x80",
                "answer to start or resume (0x07), for which nothing waits: unknown result 0x09",
                "writes stop",
                "answer to stop after 0 ms: success",
                "writes reset",
                "answer to reset after 0 ms: success",
            ]
        );
        // The link does the same when nobody reads along.
        assert_eq!(talk(false).await, (Vec::new(), writes));
    }

    /// The time in it is that of the air, not of whoever reads it later.
    #[tokio::test(start_paused = true)]
    async fn a_trace_has_the_time_at_which_something_came_in() {
        let fake = FakeLink::t2();
        let (taps, mut trace) = traced();
        let mut trainer = asked_trainer(&fake, taps);
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        while trace.try_recv().is_ok() {}
        let begun = Instant::now();
        fake.notify(ch::FITNESS_MACHINE_STATUS, &[0x08, 0x96, 0x00]);
        sleep(Duration::from_secs(5)).await;
        let own = trace.try_recv().unwrap();
        let changed = FitnessMachineStatus::TargetPowerChanged { watts: 150 };
        assert_eq!(own.kind, TraceKind::Machine(changed));
        assert_eq!(own.at, begun);
        assert!(trace.try_recv().is_err());
    }

    /// No trace line names a device: ids and names of the fakes all start
    /// with these.
    fn names_nothing(kinds: &[TraceKind]) {
        for kind in kinds {
            let line = kind.to_string();
            assert!(!line.contains("id-") && !line.contains("Device"), "{line}");
        }
    }

    fn identity(id: &str) -> Option<Identity> {
        Some(Identity {
            id: id.into(),
            name: Some(WANTED_NAME.into()),
        })
    }

    fn scans(kinds: &[TraceKind]) -> Vec<ScanReport> {
        kinds
            .iter()
            .filter_map(|k| match k {
                TraceKind::Scan(report) => Some(*report),
                _ => None,
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_back_under_a_new_id_is_found_in_the_first_attempt() {
        let fake = FakeLink::strap().stale_after_drop();
        let (taps, mut trace) = traced();
        let mut strap = spawn(fake.clone(), HeartRateStrap, taps);
        until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(*strap.found.borrow(), identity(WANTED_ID));

        // Back with a new random address: the system still hands out a
        // handle by the old id, and a connect to it never goes through.
        let lost = Instant::now();
        fake.readdress("id-2");
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        let seen = until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(seen[0], DeviceEvent::Status(Status::Reconnecting));
        // The first pause, then a scan long enough to trust the name.
        let waited = lost.elapsed();
        assert!(
            waited < backoff(1) + NAME_SETTLE + Duration::from_secs(1),
            "{waited:?}"
        );
        // Handed out under its new id, to be remembered so.
        assert_eq!(*strap.found.borrow(), identity("id-2"));
        {
            let s = fake.state();
            assert_eq!(s.retrieves, 1);
            // The connect by the old id was given up.
            assert_eq!(s.given_up, 1);
        }
        let kinds = trace_of(&mut trace);
        names_nothing(&kinds);
        let at = |wanted: &TraceKind| kinds.iter().position(|k| k == wanted);
        let attempt = at(&TraceKind::Attempt(2, Strategy::ByIdAndScan)).expect("attempt 2");
        let new_id = at(&TraceKind::NewId).expect("found under a new id");
        assert!(attempt < new_id);
        let report = scans(&kinds)[0];
        assert_eq!(
            report.wanted,
            Some(Sighting {
                new_id: true,
                on_system: false,
                rssi: Some(-63)
            })
        );
        assert_eq!((report.seen, report.matched), (1, 1));

        // Lost again: now its new id is the one it is found by.
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(fake.state().retrieves, 2);
        assert_eq!(fake.state().given_up, 1);
        let kinds = trace_of(&mut trace);
        assert!(!kinds.contains(&TraceKind::NewId), "{kinds:?}");
        assert_eq!(*strap.found.borrow(), identity("id-2"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_connect_by_id_that_fails_at_once_still_lets_the_scan_finish() {
        let fake = FakeLink::strap().stale_after_drop();
        let (taps, mut trace) = traced();
        let mut strap = spawn(fake.clone(), HeartRateStrap, taps);
        until(&mut strap, is_status(Status::Connected)).await;

        let lost = Instant::now();
        fake.readdress("id-2");
        fake.state().failing_connects = 1;
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        until(&mut strap, is_status(Status::Connected)).await;
        // Still in the first attempt after the loss.
        let waited = lost.elapsed();
        assert!(
            waited < backoff(1) + NAME_SETTLE + Duration::from_secs(1),
            "{waited:?}"
        );
        assert_eq!(*strap.found.borrow(), identity("id-2"));
        let kinds = trace_of(&mut trace);
        assert!(kinds.contains(&TraceKind::NewId), "{kinds:?}");
        assert!(!kinds.iter().any(|k| matches!(k, TraceKind::Failed { .. })));
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_silent_for_a_while_is_found_once_it_advertises_again() {
        let fake = FakeLink::strap().stale_after_drop();
        let (taps, mut trace) = traced();
        let mut strap = spawn(fake.clone(), HeartRateStrap, taps);
        until(&mut strap, is_status(Status::Connected)).await;

        // Held by another central, say: it does not advertise.
        fake.advertise(WANTED_ID, false);
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        sleep(Duration::from_secs(90)).await;
        assert!(!fake.state().connected);
        let kinds = trace_of(&mut trace);
        names_nothing(&kinds);
        // Every scan says it was not seen, and every attempt waited for
        // it by id.
        let reports = scans(&kinds);
        assert!(reports.len() >= 2, "{kinds:?}");
        assert!(reports.iter().all(|r| r.wanted.is_none() && !r.ambiguous));
        let timed_out = TraceKind::Failed {
            step: Step::Connect,
            error: "timed out after 20 s".into(),
        };
        assert!(kinds.iter().filter(|k| **k == timed_out).count() >= 2);

        // Back, under a new id.
        let back = Instant::now();
        fake.readdress("id-3");
        let seen = until(&mut strap, is_status(Status::Connected)).await;
        // One reconnecting, and one reason, for all the attempts since the
        // loss.
        assert_eq!(
            seen,
            [
                DeviceEvent::Status(Status::Reconnecting),
                DeviceEvent::Absent(Absence::NotSeen),
                DeviceEvent::Status(Status::Connected)
            ]
        );
        // At worst the rest of a connect by id, the longest pause, and a
        // scan long enough to trust the name.
        let waited = back.elapsed();
        assert!(
            waited <= CONNECT_TIMEOUT + MAX_BACKOFF + NAME_SETTLE + Duration::from_secs(1),
            "{waited:?}"
        );
        assert_eq!(*strap.found.borrow(), identity("id-3"));
        assert!(trace_of(&mut trace).contains(&TraceKind::NewId));
    }

    #[tokio::test(start_paused = true)]
    async fn a_scan_takes_only_the_device_that_matches() {
        let fake = FakeLink::strap();
        let (taps, mut trace) = traced();
        let mut strap = spawn(fake.clone(), HeartRateStrap, taps);
        until(&mut strap, is_status(Status::Connected)).await;

        // Somebody else's sensor nearby, and ours back under a new id.
        fake.add(Nearby::new("id-8", "Device 5678", &[service::HEART_RATE]));
        fake.readdress("id-2");
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(*strap.found.borrow(), identity("id-2"));
        let kinds = trace_of(&mut trace);
        let report = scans(&kinds)[0];
        assert_eq!((report.seen, report.matched), (2, 1), "{kinds:?}");
        assert!(report.wanted.is_some_and(|w| w.new_id));
    }

    #[tokio::test(start_paused = true)]
    async fn two_devices_with_the_wanted_name_are_both_refused() {
        let fake = FakeLink::strap();
        let (taps, mut trace) = traced();
        let mut strap = spawn(fake.clone(), HeartRateStrap, taps);
        until(&mut strap, is_status(Status::Connected)).await;

        // Under new ids, two devices with its name: neither is taken.
        fake.readdress("id-2");
        fake.add(Nearby::new("id-9", WANTED_NAME, &[service::HEART_RATE]));
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        let two = DeviceEvent::Absent(Absence::Ambiguous);
        until(&mut strap, |e| *e == two).await;
        sleep(Duration::from_secs(120)).await;
        {
            let s = fake.state();
            assert!(!s.connected);
            assert_eq!(s.given_up, 0);
            assert_eq!(s.handle.as_deref(), Some(WANTED_ID));
        }
        let kinds = trace_of(&mut trace);
        assert!(!kinds.contains(&TraceKind::NewId));
        let reports = scans(&kinds);
        assert!(!reports.is_empty());
        assert!(reports.iter().all(|r| r.ambiguous && r.matched == 2));

        // Back under its own id: that one, whatever else is around.
        fake.readdress(WANTED_ID);
        until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(*strap.found.borrow(), identity(WANTED_ID));
    }

    #[tokio::test(start_paused = true)]
    async fn a_sensor_missing_at_launch_joins_when_it_appears() {
        let remembered = Rule::Remembered {
            id: WANTED_ID.into(),
            name: Some(WANTED_NAME.into()),
        };
        // Named by part of its name, it has no id to retrieve by.
        let named = Rule::Named("device".into());
        for (rule, strategy) in [
            (remembered, Strategy::ByIdAndScan),
            (named, Strategy::ScanFirst),
        ] {
            let fake = FakeLink::strap().missing(rule);
            let (taps, mut trace) = traced();
            let mut strap = spawn(fake.clone(), HeartRateStrap, taps);
            assert_eq!(
                next(&mut strap).await,
                Some(DeviceEvent::Status(Status::Connecting))
            );
            sleep(Duration::from_secs(45)).await;
            assert!(!fake.state().connected);
            assert_eq!(*strap.found.borrow(), None);

            let appeared = Instant::now();
            fake.advertise(WANTED_ID, true);
            let seen = until(&mut strap, is_status(Status::Connected)).await;
            // Connecting all along: a sensor that was never there was
            // never lost.
            assert_eq!(
                seen,
                [
                    DeviceEvent::Absent(Absence::NotSeen),
                    DeviceEvent::Status(Status::Connected)
                ]
            );
            let waited = appeared.elapsed();
            // At worst it woke up in the shortest pause.
            assert!(
                waited <= backoff(1) + NAME_SETTLE + Duration::from_secs(1),
                "{strategy}: {waited:?}"
            );
            assert_eq!(*strap.found.borrow(), identity(WANTED_ID));
            fake.notify(ch::HEART_RATE_MEASUREMENT, &[0x00, 0x8C]);
            assert!(matches!(
                next(&mut strap).await,
                Some(DeviceEvent::Reading(Reading {
                    heart_rate: Some(_),
                    ..
                }))
            ));
            let kinds = trace_of(&mut trace);
            names_nothing(&kinds);
            assert!(
                kinds.contains(&TraceKind::Attempt(1, strategy)),
                "{kinds:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_waits_for_bluetooth_to_be_allowed_and_on() {
        let fake = FakeLink::t2().missing(Rule::Remembered {
            id: WANTED_ID.into(),
            name: None,
        });
        fake.advertise(WANTED_ID, true);
        for state in [
            AdapterState::NotAllowed,
            AdapterState::Missing,
            AdapterState::Off,
        ] {
            fake.power.send_replace(state);
            let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
            sleep(Duration::from_secs(600)).await;
            let tried = {
                let s = fake.state();
                s.retrieves + s.scans
            };
            assert_eq!(tried, 0, "{state:?}");
            // Nothing was tried, so there is nothing to say of the trainer.
            assert_eq!(
                next(&mut trainer).await,
                Some(DeviceEvent::Status(Status::Connecting))
            );
            fake.power_on();
            let seen = until(&mut trainer, is_status(Status::Connected)).await;
            assert_eq!(seen, [DeviceEvent::Status(Status::Connected)]);
            // Its name is learnt from the device, to find it again by.
            assert_eq!(*trainer.found.borrow(), identity(WANTED_ID));
            assert!(fake.writes().is_empty());
            drop(trainer);
            settle().await;
            let mut s = fake.state();
            (s.retrieves, s.scans, s.handle) = (0, 0, None);
        }
    }

    #[test]
    fn errors_never_name_the_device() {
        let private = ["4C1A-77b0".to_string(), "Cycplus T2".into(), "t2".into()];
        assert_eq!(
            scrub("peripheral 4c1a-77B0 (CYCPLUS T2, t2) gone", &private),
            "peripheral <device> (<device>, <device>) gone"
        );
        // Too short to tell from anything else.
        assert_eq!(scrub("a gone", &["a".to_string()]), "a gone");
    }

    #[test]
    fn trace_lines_read_plainly() {
        let line = |kind: TraceKind| kind.to_string();
        assert_eq!(
            line(TraceKind::Attempt(3, Strategy::ByIdAndScan)),
            "attempt 3: retrieved by id, scan alongside"
        );
        assert_eq!(
            line(TraceKind::Attempt(1, Strategy::FromLaunch)),
            "attempt 1: handle from the search at launch"
        );
        assert_eq!(
            line(TraceKind::Attempt(2, Strategy::ScanFirst)),
            "attempt 2: scan first"
        );
        assert_eq!(line(TraceKind::NewId), "found by scan under a new id");
        let report = ScanReport {
            ran: Duration::from_millis(10_020),
            seen: 9,
            matched: 0,
            wanted: None,
            ambiguous: false,
        };
        assert_eq!(
            line(TraceKind::Scan(report)),
            "scan 10.0 s, 9 devices seen advertising, 0 matching; wanted not seen advertising"
        );
        assert_eq!(
            line(TraceKind::LaunchScan(report)),
            "launch scan 10.0 s, 9 devices seen advertising, 0 matching; wanted not seen \
             advertising"
        );
        assert_eq!(
            line(TraceKind::Failed {
                step: Step::Find,
                error: "not seen in a scan of 10 s".into()
            }),
            "attempt failed: find: not seen in a scan of 10 s"
        );
        assert_eq!(
            line(TraceKind::Failed {
                step: Step::Subscribe(ch::INDOOR_BIKE_DATA),
                error: "timed out after 5 s".into()
            }),
            "attempt failed: subscribe 0x2AD2: timed out after 5 s"
        );
        assert_eq!(
            line(TraceKind::Lost(LossCause::AdapterOff)),
            "link lost: adapter off"
        );
        assert_eq!(
            line(TraceKind::Status(Status::InControl)),
            "status in_control"
        );
        assert_eq!(line(TraceKind::Retry(backoff(4))), "next attempt in 8 s");
    }

    #[tokio::test(start_paused = true)]
    async fn link_loss_is_noticed_without_the_stream_ending() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        let before = Instant::now();
        fake.state().connected = false;
        until(&mut trainer, is_status(Status::Lost)).await;
        assert!(before.elapsed() <= LINK_CHECK + Duration::from_millis(10));
    }

    /// Like BlueZ, which keeps the link of a program that was killed. The app
    /// waits for that and closes it, and a rider who reads that another app may
    /// have the trainer would look for one that is not there.
    #[tokio::test(start_paused = true)]
    async fn an_old_link_that_is_still_up_is_no_trainer_in_use() {
        for (has_handle, is_in_use) in [(true, false), (false, false), (true, true), (false, true)]
        {
            let fake = FakeLink::t2();
            fake.connection.rest();
            fake.state().connected = true;
            if !has_handle {
                fake.state().handle = None;
            }
            fake.state().failing_connects = u32::from(is_in_use);
            let begun = Instant::now();
            let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
            let mut seen = until(&mut trainer, is_status(Status::Connected)).await;
            assert!(begun.elapsed() > REST);
            assert_eq!(fake.state().connects, 1 + u32::from(is_in_use));
            // Another app, after that.
            let absent = DeviceEvent::Absent(Absence::NoAnswer);
            assert_eq!(seen.contains(&absent), is_in_use, "{seen:?}");
            seen.retain(|own| matches!(own, DeviceEvent::Status(_) | DeviceEvent::Absent(_)));
            assert_eq!(seen.len(), 2 + usize::from(is_in_use), "{seen:?}");
        }
    }

    /// Another program of the same computer has it, and links again whenever the
    /// link is closed. Only the first time it may have been an old one of ours.
    #[tokio::test(start_paused = true)]
    async fn a_link_that_comes_back_is_a_trainer_in_use() {
        let fake = FakeLink::t2();
        fake.connection.rest();
        let begun = Instant::now();
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        let other = async {
            loop {
                fake.state().connected = true;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let absent = DeviceEvent::Absent(Absence::NoAnswer);
        tokio::select! {
            () = other => {}
            _ = until(&mut trainer, |own| *own == absent) => {}
        }
        let took = begun.elapsed() - REST;
        assert!(took < Duration::from_secs(10), "said after {took:?}");
        // It is there as soon as the other one gives it up.
        until(&mut trainer, is_status(Status::Connected)).await;
        assert_eq!(fake.state().connects, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn failed_connects_back_off() {
        let fake = FakeLink::t2();
        fake.state().failing_connects = 3;
        let start = Instant::now();
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        let seen = until(&mut trainer, is_status(Status::Connected)).await;
        // One status for all the attempts before the first link.
        assert_eq!(
            seen,
            [
                DeviceEvent::Status(Status::Connecting),
                DeviceEvent::Absent(Absence::NoAnswer),
                DeviceEvent::Status(Status::Connected),
            ]
        );
        // 1 + 2 + 4 s of pauses.
        let waited = start.elapsed();
        assert!(waited >= Duration::from_secs(7) && waited < Duration::from_secs(8));
        assert_eq!(fake.state().connects, 4);
    }

    #[test]
    fn backoff_grows_to_a_cap() {
        let pauses: Vec<u64> = (1..=7).map(|a| backoff(a).as_secs()).collect();
        assert_eq!(pauses, [1, 2, 4, 8, 10, 10, 10]);
        assert_eq!(backoff(u32::MAX), MAX_BACKOFF);
        let rests: Vec<u64> = (1..=6).map(|n| resting(n).as_secs()).collect();
        assert_eq!(rests, [2, 4, 8, 16, 30, 30]);
        assert_eq!(resting(u32::MAX), MAX_REST);
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_nobody_waits_for_is_tried_at_growing_intervals() {
        let fake = FakeLink::t2();
        fake.advertise(WANTED_ID, false);
        let (often, rx) = watch::channel(true);
        let (taps, mut trace) = traced();
        let mut trainer = start(fake.clone(), Trainer::new(), rx, taps);
        let mut pauses = || {
            let kinds = trace_of(&mut trace);
            let pauses = kinds.into_iter().filter_map(|kind| match kind {
                TraceKind::Retry(pause) => Some(pause.as_secs()),
                TraceKind::Wanted => Some(0),
                _ => None,
            });
            pauses.collect::<Vec<_>>()
        };
        // Attempts of 20 s, and almost no break between them.
        sleep(Duration::from_secs(120)).await;
        assert_eq!(pauses(), [1, 1, 1, 1, 1]);
        often.send_replace(false);
        sleep(Duration::from_secs(230)).await;
        assert_eq!(pauses(), [2, 4, 8, 16, 30, 30, 30]);
        // The last of these pauses ends only when it is wanted.
        let scans = fake.state().scans;
        often.send_replace(false);
        settle().await;
        assert_eq!(fake.state().scans, scans);
        often.send_replace(true);
        settle().await;
        assert_eq!(fake.state().scans, scans + 1);
        assert_eq!(pauses(), [0]);

        // The radio rests, and the trainer wakes up: found within a pause.
        often.send_replace(false);
        sleep(Duration::from_secs(300)).await;
        let woken = Instant::now();
        fake.advertise(WANTED_ID, true);
        until(&mut trainer, is_status(Status::Connected)).await;
        assert!(woken.elapsed() <= MAX_REST, "{:?}", woken.elapsed());

        // A link that drops is not left to rest, however short it was.
        for (up, pause) in [(Duration::ZERO, MAX_BACKOFF), (STABLE_LINK, backoff(1))] {
            sleep(up).await;
            let lost = Instant::now();
            fake.drop_link();
            until(&mut trainer, is_status(Status::Lost)).await;
            until(&mut trainer, is_status(Status::Connected)).await;
            assert!(lost.elapsed() < pause + Duration::from_secs(1));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_stops_resets_and_disconnects() {
        let fake = FakeLink::t2();
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        fake.clear_writes();
        let DeviceTask {
            commands,
            mut events,
            task,
            ..
        } = trainer;
        drop(commands);
        timeout(Duration::from_secs(30), task)
            .await
            .expect("shutdown within 30 s")
            .unwrap();
        assert_eq!(fake.writes(), [vec![0x08, 0x01], vec![0x01]]);
        assert!(!fake.state().connected);
        assert!(fake.state().disconnects >= 1);
        // The event channel is closed once the task is done.
        while events.recv().await.is_some() {}
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_gives_up_on_a_silent_trainer() {
        let fake = FakeLink::t2();
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        settle().await;
        {
            let mut s = fake.state();
            s.answers.insert(0x08, None);
            s.answers.insert(0x01, None);
        }
        let start = Instant::now();
        let DeviceTask {
            commands,
            mut events,
            task,
            ..
        } = trainer;
        drop(commands);
        timeout(Duration::from_secs(60), task)
            .await
            .expect("shutdown ends")
            .unwrap();
        assert!(start.elapsed() <= RELEASE_TIMEOUT + Duration::from_secs(1));
        assert!(!fake.state().connected);
        // Whoever closes the app is told.
        let mut seen = Vec::new();
        while let Some(event) = events.recv().await {
            seen.push(event);
        }
        let told = seen.iter().filter(|e| **e == not_released()).count();
        assert_eq!(told, 1, "{seen:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_while_out_of_reach_writes_nothing() {
        let fake = FakeLink::t2();
        fake.state().failing_connects = u32::MAX;
        let trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        // Between attempts, and in one.
        sleep(Duration::from_millis(1500)).await;
        assert!(fake.state().connects >= 2);
        drop(trainer.commands);
        timeout(Duration::from_secs(5), trainer.task)
            .await
            .expect("shutdown at once")
            .unwrap();
        assert!(fake.writes().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn unanswered_target_is_retried_then_refused() {
        let fake = FakeLink::t2();
        fake.state().answers.insert(0x05, None);
        let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
        trainer
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Refused { .. })).await;
        assert_eq!(
            seen.last(),
            Some(&DeviceEvent::Refused {
                request: Request::Command(Command::SetTargetPower { watts: 150 }),
                reason: Refusal::NoResponse
            })
        );
        let target_writes = fake
            .writes()
            .iter()
            .filter(|w| **w == [0x05, 0x96, 0x00])
            .count();
        assert_eq!(target_writes, usize::from(controller::MAX_ATTEMPTS));
    }

    #[tokio::test(start_paused = true)]
    async fn traffic_records_writes_and_notifications() {
        let fake = FakeLink::t2();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut trainer = asked_trainer(
            &fake,
            Taps {
                traffic: Some(tx),
                ..Taps::default()
            },
        );
        until(&mut trainer, is_status(Status::InControl)).await;
        let mut offered = Vec::new();
        let first = loop {
            let next = rx.recv().await.unwrap();
            match next.kind {
                TrafficKind::Service | TrafficKind::Read => offered.push(next.characteristic),
                _ => break next,
            }
        };
        // What it offers comes first, and once.
        let expected = [
            service::FITNESS_MACHINE,
            service::CYCLING_POWER,
            ch::FITNESS_MACHINE_FEATURE,
            ch::SUPPORTED_POWER_RANGE,
            ch::SUPPORTED_RESISTANCE_LEVEL_RANGE,
        ];
        assert_eq!(offered, expected.map(gatt::uuid16));
        assert_eq!(first.device, DeviceKind::Trainer);
        assert_eq!(first.kind, TrafficKind::Write);
        assert_eq!(
            first.characteristic,
            gatt::uuid16(ch::FITNESS_MACHINE_CONTROL_POINT)
        );
        assert_eq!(first.value, [0x00]);
        let answer = rx.recv().await.unwrap();
        assert_eq!(answer.kind, TrafficKind::Notification);
        assert_eq!(answer.value, [0x80, 0x00, 0x01]);

        // For a capture the trainer is subscribed to all it notifies
        // about, read or not.
        assert_eq!(
            fake.state().subscribed,
            [
                ch::FITNESS_MACHINE_CONTROL_POINT,
                ch::FITNESS_MACHINE_STATUS,
                ch::INDOOR_BIKE_DATA,
                ch::CYCLING_POWER_MEASUREMENT,
                ch::CSC_MEASUREMENT
            ]
        );
        // Cycling Power repeats the power of Indoor Bike Data: it is
        // recorded and gives no reading of its own.
        fake.notify(ch::CYCLING_POWER_MEASUREMENT, &[0x00, 0x00, 0x98, 0x00]);
        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Reading(_))).await;
        assert!(
            matches!(seen.last(), Some(DeviceEvent::Reading(r)) if r.cadence_rpm == Some(88.5)),
            "{seen:?}"
        );
        let mut recorded = Vec::new();
        while recorded.last() != Some(&gatt::uuid16(ch::INDOOR_BIKE_DATA)) {
            recorded.push(rx.recv().await.unwrap().characteristic);
        }
        assert!(recorded.contains(&gatt::uuid16(ch::CYCLING_POWER_MEASUREMENT)));
    }

    #[tokio::test(start_paused = true)]
    async fn listening_in_changes_nothing_for_the_trainer() {
        let fake = FakeLink::t2();
        let (tx, _rx) = mpsc::unbounded_channel();
        let taps = Taps {
            traffic: Some(tx),
            only_listen_in: true,
            ..Taps::default()
        };
        let mut trainer = asked_trainer(&fake, taps);
        until(&mut trainer, is_status(Status::InControl)).await;
        let in_a_ride = FakeLink::t2();
        let mut other = asked_trainer(&in_a_ride, Taps::default());
        until(&mut other, is_status(Status::InControl)).await;
        assert_eq!(fake.state().subscribed, in_a_ride.state().subscribed);
        assert_eq!(fake.state().asked, in_a_ride.state().asked);
    }

    #[tokio::test(start_paused = true)]
    async fn refused_indoor_bike_data_falls_back_to_cycling_power() {
        let fake = FakeLink::t2();
        fake.state().refusing_subscribe = vec![ch::INDOOR_BIKE_DATA];
        let mut trainer = asked_trainer(&fake, Taps::default());
        until(&mut trainer, is_status(Status::InControl)).await;
        assert_eq!(
            fake.state().subscribed,
            [
                ch::FITNESS_MACHINE_CONTROL_POINT,
                ch::FITNESS_MACHINE_STATUS,
                ch::CYCLING_POWER_MEASUREMENT,
                ch::CSC_MEASUREMENT
            ]
        );
        fake.notify(ch::CYCLING_POWER_MEASUREMENT, &[0x00, 0x00, 0x98, 0x00]);
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Reading(_))).await;
        assert!(
            matches!(seen.last(), Some(DeviceEvent::Reading(r)) if r.power_w == Some(152)),
            "{seen:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn strap_reads_heart_rate_and_never_writes() {
        let fake = FakeLink::strap();
        let mut strap = spawn(fake.clone(), HeartRateStrap, Taps::default());
        until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(fake.state().subscribed, [ch::HEART_RATE_MEASUREMENT]);

        fake.notify(ch::HEART_RATE_MEASUREMENT, &[0x10, 0x96, 0x90, 0x01]);
        let event = next(&mut strap).await.unwrap();
        let DeviceEvent::Reading(reading) = event else {
            panic!("{event:?}");
        };
        let heart_rate = reading.heart_rate.unwrap();
        assert_eq!(heart_rate.bpm, 150);
        assert_eq!(heart_rate.rr_1024, [400]);

        // Commands are refused, not written.
        strap
            .commands
            .send(Command::SetTargetPower { watts: 150 })
            .unwrap();
        assert_eq!(
            next(&mut strap).await.unwrap(),
            DeviceEvent::Refused {
                request: Request::Command(Command::SetTargetPower { watts: 150 }),
                reason: Refusal::NotSupported
            }
        );

        // It reconnects on its own.
        fake.drop_link();
        until(&mut strap, is_status(Status::Lost)).await;
        until(&mut strap, is_status(Status::Connected)).await;

        drop(strap.commands);
        timeout(Duration::from_secs(5), strap.task)
            .await
            .expect("shutdown at once")
            .unwrap();
        assert!(fake.writes().is_empty());
    }

    #[test]
    fn strap_profile_never_writes() {
        let mut strap = HeartRateStrap;
        let now = Duration::ZERO;
        let connected = Connected {
            control_point: true,
            ..Connected::default()
        };
        let mut outputs = strap.connected(now, &connected);
        for short in [
            ch::HEART_RATE_MEASUREMENT,
            ch::FITNESS_MACHINE_CONTROL_POINT,
            ch::FITNESS_MACHINE_STATUS,
        ] {
            outputs.extend(strap.notification(now, short, &[0x80, 0x00, 0x01]));
        }
        for command in [
            Command::SetTargetPower { watts: 100 },
            Command::SetResistance { level: 1.0 },
            Command::Start,
            Command::Stop,
        ] {
            outputs.extend(strap.command(now, command));
        }
        outputs.extend(strap.write_failed(now));
        outputs.extend(strap.tick(now));
        outputs.extend(strap.disconnected(now));
        outputs.extend(strap.shutdown(now));
        assert!(!outputs.iter().any(|o| matches!(o, Output::Write(_))));
        assert!(HeartRateStrap::READS.is_empty());
        assert_eq!(HeartRateStrap::SUBSCRIBES, [ch::HEART_RATE_MEASUREMENT]);
    }

    #[tokio::test(start_paused = true)]
    async fn trainer_without_fitness_machine_uses_cycling_power() {
        let fake = FakeLink::default();
        fake.state().present = vec![
            char_info(ch::CYCLING_POWER_MEASUREMENT, false, true, false),
            char_info(ch::CSC_MEASUREMENT, false, true, false),
        ];
        let mut trainer = asked_trainer(&fake, Taps::default());
        let seen = until(&mut trainer, |e| matches!(e, DeviceEvent::Refused { .. })).await;
        assert!(seen.contains(&DeviceEvent::Capabilities(Capabilities {
            target_power: false,
            target_resistance: false,
            power_range: None,
            resistance_range: None,
            control_protocol: Some(ControlProtocol::None),
            power_source: None,
        })));
        assert_eq!(
            seen.last(),
            Some(&DeviceEvent::Refused {
                request: Request::TakeControl,
                reason: Refusal::NotSupported
            })
        );
        // Both are read here: power from one, cadence from the other when
        // the first has none.
        assert_eq!(
            fake.state().subscribed,
            [ch::CYCLING_POWER_MEASUREMENT, ch::CSC_MEASUREMENT]
        );
        fake.notify(ch::CYCLING_POWER_MEASUREMENT, &[0x00, 0x00, 0x64, 0x00]);
        let event = next(&mut trainer).await.unwrap();
        assert!(
            matches!(&event, DeviceEvent::Reading(r) if r.power_w == Some(100)),
            "{event:?}"
        );
        assert!(fake.writes().is_empty());
    }

    const BEATS: [u8; 2] = [0x00, 72];

    /// A trainer that passes a heart rate on, in both roles and in a ride.
    /// `taps` are those of the trainer.
    async fn both_roles(fake: &FakeLink, taps: Taps) -> (DeviceTask, DeviceTask) {
        let heart_rate = char_info(ch::HEART_RATE_MEASUREMENT, false, true, false);
        fake.state().present.push(heart_rate);
        let mut trainer = asked_trainer(fake, taps);
        let mut strap = spawn(fake.other_role(), HeartRateStrap, Taps::default());
        let target = Command::SetTargetPower { watts: 150 };
        trainer.commands.send(target).unwrap();
        let held = DeviceEvent::Holding(Hold::Power(150));
        until(&mut trainer, |e| *e == held).await;
        until(&mut strap, is_status(Status::Connected)).await;
        (trainer, strap)
    }

    /// Waits for `span`, and says how often each role has lost its link since
    /// somebody asked last.
    async fn losses<const N: usize>(roles: [&mut DeviceTask; N], span: u64) -> [usize; N] {
        sleep(Duration::from_secs(span)).await;
        roles.map(|role| {
            let events = std::iter::from_fn(|| role.events.try_recv().ok());
            events.filter(is_status(Status::Lost)).count()
        })
    }

    /// Whether each role gets its own readings and nothing else.
    async fn assert_both_read(fake: &FakeLink, trainer: &mut DeviceTask, strap: &mut DeviceTask) {
        losses([trainer, strap], 0).await;
        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        fake.notify(ch::HEART_RATE_MEASUREMENT, &BEATS);
        for (role, power, beats) in [(trainer, Some(152), None), (strap, None, Some(72))] {
            let Some(DeviceEvent::Reading(own)) = next(role).await else {
                panic!("no reading");
            };
            assert_eq!((own.power_w, own.heart_rate.map(|h| h.bpm)), (power, beats));
            settle().await;
            assert!(role.events.try_recv().is_err());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn both_roles_of_a_device_share_one_link_from_the_start() {
        let fake = FakeLink::t2();
        fake.state().connecting = Duration::from_secs(3);
        let (mut trainer, mut strap) = both_roles(&fake, Taps::default()).await;
        assert_eq!(losses([&mut trainer, &mut strap], 60).await, [0, 0]);
        assert_both_read(&fake, &mut trainer, &mut strap).await;
        let state = fake.state();
        assert_eq!((state.connects, state.disconnects), (1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn both_roles_lose_a_link_once_and_come_back_on_one() {
        let fake = FakeLink::t2().stale_after_drop();
        let (mut trainer, mut strap) = both_roles(&fake, Taps::default()).await;
        for drops in 1..=3 {
            // Not always the same one misses it first.
            sleep(Duration::from_millis(300)).await;
            fake.advertise(WANTED_ID, false);
            fake.clear_writes();
            fake.drop_link();
            sleep(Duration::from_secs(3)).await;
            fake.advertise(WANTED_ID, true);
            assert_eq!(losses([&mut trainer, &mut strap], 40).await, [1, 1]);
            assert_eq!(fake.state().connects, 1 + drops);
            assert_eq!(fake.writes().last(), Some(&vec![0x05, 150, 0]));
            assert_both_read(&fake, &mut trainer, &mut strap).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_role_that_fails_leaves_the_link_to_the_other() {
        // It has no heart rate after all.
        let fake = FakeLink::t2();
        let refused = ch::HEART_RATE_MEASUREMENT;
        fake.state().refusing_subscribe = vec![refused];
        let mut trainer = asked_trainer(&fake, Taps::default());
        let (trace, mut traced) = mpsc::unbounded_channel();
        let taps = Taps {
            trace: Some(trace),
            ..Taps::default()
        };
        let _strap = spawn(fake.other_role(), HeartRateStrap, taps);
        until(&mut trainer, is_status(Status::InControl)).await;
        assert_eq!(losses([&mut trainer], 60).await, [0]);
        let attempts = std::iter::from_fn(|| traced.try_recv().ok())
            .filter(|own| matches!(own.kind, TraceKind::Attempt(..)));
        assert!(attempts.count() > 3);

        // It is no trainer.
        let fake = FakeLink::strap();
        let mut strap = spawn(fake.clone(), HeartRateStrap, Taps::default());
        let _trainer = spawn(fake.other_role(), Trainer::new(), Taps::default());
        until(&mut strap, is_status(Status::Connected)).await;
        assert_eq!(losses([&mut strap], 60).await, [0]);
        assert_eq!(fake.state().connects, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_owed_to_the_strap_costs_the_trainer_nothing_until_it_writes() {
        let fake = FakeLink::t2().with_information(TEXTS);
        let (mut trainer, mut strap) = both_roles(&fake, Taps::default()).await;
        fake.state().hanging_reads = vec![ch::MANUFACTURER_NAME];
        strap.commands.send(Command::Describe).unwrap();
        assert_eq!(losses([&mut trainer, &mut strap], 5).await, [0, 1]);
        // Nothing gets through to it: that is for the trainer to find out.
        let target = Command::SetTargetPower { watts: 200 };
        trainer.commands.send(target).unwrap();
        assert_eq!(losses([&mut trainer], 60).await, [1]);
        assert_eq!(fake.writes().last(), Some(&vec![0x05, 200, 0]));
        assert_both_read(&fake, &mut trainer, &mut strap).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_owed_to_the_trainer_ends_the_link_for_both_roles() {
        for on_connect in [true, false] {
            let fake = FakeLink::t2().with_information(TEXTS);
            let heart_rate = char_info(ch::HEART_RATE_MEASUREMENT, false, true, false);
            fake.state().present.push(heart_rate);
            let mut strap = spawn(fake.other_role(), HeartRateStrap, Taps::default());
            until(&mut strap, is_status(Status::Connected)).await;
            fake.state().hanging_reads = match on_connect {
                true => vec![ch::FITNESS_MACHINE_FEATURE],
                false => vec![ch::MANUFACTURER_NAME],
            };
            // It is only listened to: there is no load to let go of.
            let mut trainer = spawn(fake.clone(), Trainer::new(), Taps::default());
            until(&mut trainer, is_status(Status::Connected)).await;
            trainer.commands.send(Command::Describe).unwrap();
            let lost = losses([&mut trainer, &mut strap], 6).await;
            assert_eq!(lost, [usize::from(!on_connect), 1]);
            assert_eq!(fake.state().connects, 2);
            assert_both_read(&fake, &mut trainer, &mut strap).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_role_misses_its_link_also_when_the_other_has_a_new_one_already() {
        let fake = FakeLink::t2();
        fake.state().streams_outlast = true;
        let (_trainer, mut strap) = both_roles(&fake, Taps::default()).await;
        settle().await;
        // Between two checks of the link.
        fake.drop_link();
        fake.other_role().connect().await.unwrap();
        assert_eq!(losses([&mut strap], 30).await, [1]);
        fake.notify(ch::HEART_RATE_MEASUREMENT, &BEATS);
        until(&mut strap, |e| matches!(e, DeviceEvent::Reading(_))).await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_traffic_of_a_role_is_its_own() {
        let fake = FakeLink::t2();
        let (traffic, mut recorded) = mpsc::unbounded_channel();
        let taps = Taps {
            traffic: Some(traffic),
            ..Taps::default()
        };
        let _roles = both_roles(&fake, taps).await;
        fake.notify(ch::HEART_RATE_MEASUREMENT, &BEATS);
        fake.notify(ch::INDOOR_BIKE_DATA, &IBD_152_W);
        settle().await;
        let heard: Vec<Uuid> = std::iter::from_fn(|| recorded.try_recv().ok())
            .filter(|own| own.kind == TrafficKind::Notification)
            .map(|own| own.characteristic)
            .collect();
        assert!(heard.contains(&gatt::uuid16(ch::INDOOR_BIKE_DATA)));
        assert!(!heard.contains(&gatt::uuid16(ch::HEART_RATE_MEASUREMENT)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_role_that_is_forgotten_leaves_the_link_and_the_last_one_closes_it() {
        let fake = FakeLink::t2();
        let (mut trainer, strap) = both_roles(&fake, Taps::default()).await;
        let asked_for = fake.state().subscribed.clone();
        // The heart rate, in a ride.
        drop(strap.commands);
        strap.task.await.unwrap();
        assert_eq!(losses([&mut trainer], 10).await, [0]);
        let mut strap = spawn(fake.other_role(), HeartRateStrap, Taps::default());
        until(&mut strap, is_status(Status::Connected)).await;
        assert_both_read(&fake, &mut trainer, &mut strap).await;
        assert_eq!(fake.state().subscribed, asked_for);
        // The trainer, which lets go.
        fake.clear_writes();
        drop(trainer.commands);
        trainer.task.await.unwrap();
        assert_eq!(fake.writes(), [[0x08, 0x01].to_vec(), vec![0x01]]);
        assert_eq!(losses([&mut strap], 10).await, [0]);
        {
            let state = fake.state();
            assert_eq!((state.connects, state.disconnects), (1, 0));
        }
        drop(strap.commands);
        strap.task.await.unwrap();
        assert!(!fake.state().connected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_trainer_in_doubt_loses_its_link_for_both_roles() {
        // It does not confirm the reset, or answers nothing any more.
        for silent in [false, true] {
            let fake = FakeLink::t2();
            let (trainer, mut strap) = both_roles(&fake, Taps::default()).await;
            fake.state().closing = Duration::from_secs(2);
            match silent {
                true => fake.state().hanging_writes = vec![0x08],
                false => fake.state().answers = HashMap::from([(0x01, None)]),
            }
            drop(trainer.commands);
            trainer.task.await.unwrap();
            assert_eq!(fake.state().disconnects, 1);
            // The strap comes back once the old link is gone.
            assert_eq!(losses([&mut strap], 30).await, [1]);
            let state = fake.state();
            assert!(state.connected);
            assert_eq!((state.connects, state.disconnects), (2, 1));
        }
    }

    /// It confirms no reset, and Windows keeps the link that is closed for that.
    #[tokio::test(start_paused = true)]
    async fn nobody_links_again_before_the_trainer_has_lost_its_link() {
        // It gives control back, is put away and taken again, or both at once.
        for (releases, is_put_away) in [(true, false), (false, true), (true, true)] {
            for has_strap in [false, true] {
                let case = (releases, is_put_away, has_strap);
                let fake = FakeLink::t2();
                let (mut trainer, mut strap) = both_roles(&fake, Taps::default()).await;
                if !has_strap {
                    drop(strap.commands);
                    strap.task.await.unwrap();
                    strap = spawn(FakeLink::strap(), HeartRateStrap, Taps::default());
                }
                {
                    let mut state = fake.state();
                    state.keeps = Duration::from_millis(3100);
                    state.answers = HashMap::from([(0x01, None)]);
                }
                if releases {
                    trainer.commands.send(Command::Release).unwrap();
                }
                if is_put_away {
                    let again = spawn(fake.other_role(), Trainer::left(true), Taps::default());
                    drop(std::mem::replace(&mut trainer, again));
                }
                while fake.state().disconnects == 0 {
                    sleep(Duration::from_millis(10)).await;
                }
                let (closed, retrieves) = (Instant::now(), fake.state().retrieves);
                while closed.elapsed() < REST - Duration::from_millis(100) {
                    let tried = {
                        let state = fake.state();
                        (state.connects, state.retrieves)
                    };
                    assert_eq!(tried, (1, retrieves), "{case:?}");
                    settle().await;
                }
                losses([&mut trainer, &mut strap], 3).await;
                let state = fake.state();
                assert!(state.connected && state.connects == 2, "{case:?}");
                assert_eq!(state.kept, 0, "{case:?}");
            }
        }
    }

    /// To see whether it comes back. It has let go of everything before.
    #[tokio::test(start_paused = true)]
    async fn after_a_cut_the_trainer_is_looked_for_once_it_has_lost_its_link() {
        // As on Windows and as elsewhere, and with a heart rate over the same link.
        for (lingers, has_strap) in [(true, false), (true, true), (false, false), (false, true)] {
            let case = (lingers, has_strap);
            let fake = FakeLink::t2();
            let taps = Taps::default();
            let cut = taps.cut.clone();
            let (mut trainer, mut strap) = both_roles(&fake, taps).await;
            if !has_strap {
                drop(strap.commands);
                strap.task.await.unwrap();
                strap = spawn(FakeLink::strap(), HeartRateStrap, Taps::default());
            }
            trainer.commands.send(Command::Release).unwrap();
            until(&mut trainer, |e| *e == DeviceEvent::Released).await;
            {
                let mut state = fake.state();
                state.lingers = lingers;
                if lingers {
                    state.keeps = Duration::from_millis(3100);
                }
            }
            cut.set();
            drop(trainer.commands);
            trainer.task.await.unwrap();
            let is_cut = Instant::now();
            assert!(!fake.state().connected, "{case:?}");
            let mut again = spawn(fake.other_role(), Trainer::new(), Taps::default());
            until(&mut again, is_status(Status::Connecting)).await;
            let rest = if lingers { REST } else { Duration::ZERO };
            assert_eq!(is_cut.elapsed(), rest, "{case:?}");
            until(&mut again, is_status(Status::Connected)).await;
            assert!(is_cut.elapsed() < rest + Duration::from_secs(3), "{case:?}");
            sleep(Duration::from_secs(5)).await;
            let state = fake.state();
            assert_eq!((state.connects, state.kept), (2, 0), "{case:?}");
            assert!(state.connected && !strap.task.is_finished());
        }
    }

    /// Nobody asked to cut it: the heart rate goes on.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_is_put_away_leaves_the_link_to_the_heart_rate() {
        let fake = FakeLink::t2();
        let (mut trainer, mut strap) = both_roles(&fake, Taps::default()).await;
        trainer.commands.send(Command::Release).unwrap();
        until(&mut trainer, |e| *e == DeviceEvent::Released).await;
        losses([&mut strap], 0).await;
        drop(trainer.commands);
        trainer.task.await.unwrap();
        assert_eq!(losses([&mut strap], 20).await, [0]);
        assert_eq!(fake.state().connects, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_that_goes_by_itself_is_back_at_once() {
        // In a ride, and while the trainer is to let go.
        for releases in [false, true] {
            let fake = FakeLink::t2();
            let (mut trainer, mut strap) = both_roles(&fake, Taps::default()).await;
            fake.state().answers = HashMap::from([(0x01, None)]);
            if releases {
                trainer.commands.send(Command::Release).unwrap();
                settle().await;
            }
            fake.drop_link();
            assert_eq!(losses([&mut trainer, &mut strap], 3).await, [1, 1]);
            assert_eq!(fake.state().connects, 2);
        }
    }
}
