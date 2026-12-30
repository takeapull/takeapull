//! The simulated rider, trainer and heart-rate sensor as one model with no
//! I/O, on a clock of 100 ms ticks.
//!
//! Time is passed in, so the model runs as fast as it is driven. The
//! physics moves one tick at a time and the random numbers are drawn in a
//! fixed order, so the same configuration and the same commands at the same
//! times give the same readings, whatever drives the model.

use std::collections::VecDeque;
use std::time::Duration;

use takeapull_core::device::{
    Absence, AdapterState, CadenceCheck, Capabilities, Command, Details, DeviceEvent, HeartRate,
    Hold, Identity, PowerRange, Reading, Refusal, Request, ResistanceRange, Status,
};

use takeapull_core::session::PowerSource;

use crate::rng::Rng;

/// One step of the model clock.
pub const TICK: Duration = Duration::from_millis(100);
const TICK_S: f64 = 0.1;

/// Ticks between trainer readings: 2 Hz, as the Cycplus T2 sends.
const TRAINER_EVERY: u64 = 5;
/// Ticks between heart-rate readings: 1 Hz, with an offset so they do not
/// arrive with the trainer's.
const HR_EVERY: u64 = 10;
const HR_PHASE: u64 = 3;

/// From the start of a connection to readings.
pub const CONNECT_DELAY: Duration = Duration::from_secs(1);
/// How long a device that is not there is tried before that is said, about
/// the length of a scan.
pub const MISSING_AFTER: Duration = Duration::from_secs(10);
/// From the first command to control granted.
pub const CONTROL_DELAY: Duration = Duration::from_millis(500);
/// From a command to the trainer acting on it.
pub const RESPONSE_DELAY: Duration = Duration::from_millis(200);
/// How long an ignored command takes to be refused: the Bluetooth
/// controller sends it three times, waiting 3 s for an answer each time.
pub const NO_RESPONSE_AFTER: Duration = Duration::from_secs(9);
/// How long after an ignored command nobody knows any more what it holds, as with a
/// real one, and how long after it was asked to let go and has not.
const DOUBT_AFTER: Duration = Duration::from_secs(4);
const LETS_GO_WITHIN: Duration = Duration::from_secs(3);

/// Time constant of power following its target, in seconds. With
/// [`RESPONSE_DELAY`], the 3-second average of a 50 W step is half way after
/// 2 to 3 s and within 5 % after 3 to 4 s, as on the T2
/// (`tests/t2_calibration.rs`).
const POWER_TAU_S: f64 = 0.6;
/// A slow brake, see [`SimConfig::slow_brake`]: for so many seconds it has only
/// this share of a rise. A change of a few watts, as in a ramp, is no rise.
const SLOW_FOR: Duration = Duration::from_secs(2);
const SLOW_SHARE: f64 = 0.33;
const RISE_W: f64 = 5.0;
/// Standard deviation of reported power around true power: a share of the
/// power plus a floor. The T2 scattered by 7 to 20 W at 100 to 200 W.
const NOISE_SD_SHARE: f64 = 0.085;
const NOISE_SD_FLOOR_W: f64 = 1.0;
/// AR(2) coefficients of the power noise, one value per reading. They give
/// the small positive lag-1 and negative lag-2 correlation of the T2's
/// ERG loop, which keeps 3-second averages steadier than white noise would.
const NOISE_A1: f64 = 0.19;
const NOISE_A2: f64 = -0.28;
/// Below this cadence the trainer cannot hold an ERG target.
const FULL_POWER_RPM: f64 = 50.0;
/// Outside ERG, the brake's power is given at this cadence.
const REFERENCE_RPM: f64 = 85.0;
/// Cadence level follows the rider's chosen cadence with this time
/// constant; around it, cadence wanders with the next two.
const CADENCE_TAU_S: f64 = 0.7;
const WANDER_TAU_S: f64 = 4.0;
const WANDER_SD_RPM: f64 = 1.2;
/// In a sprint the legs turn faster; [`spin`] says by how much, and they
/// need this time constant for it.
const SPIN_TAU_S: f64 = 2.0;
/// The effort, as a share of FTP, from which on that is so.
const SPIN_FROM: f64 = 1.05;
/// Share of the cadence that a whole FTP more adds from there, and the most
/// that they turn.
const SPIN_SLOPE: f64 = 0.32;
const SPIN_MOST: f64 = 1.25;
/// The heart hears of the work with this time constant. That is why it goes
/// on rising for some seconds after a sprint.
const HR_LAG_TAU_S: f64 = 6.0;
/// Heart rate rises with this time constant and falls with the next.
const HR_RISE_TAU_S: f64 = 30.0;
const HR_FALL_TAU_S: f64 = 50.0;
/// The most a heart is driven to, as a share of its rate at FTP: a sprint
/// at twice the FTP asks for no more than a hard climb does.
const HR_MOST_SHARE: f64 = 1.1;
/// Cardiac drift: beats per minute added per 10 minutes of pedalling.
const HR_DRIFT_PER_10_MIN: f64 = 1.5;
const HR_NOISE_BPM: f64 = 0.6;
/// Speed per rpm, as a flywheel in a middle gear: 85 rpm is about 31 km/h.
const KPH_PER_RPM: f64 = 0.36;

/// A simulated device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimDevice {
    Trainer,
    HeartRate,
}

/// What a trainer sends of the cadence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CadenceSensor {
    Works,
    /// It sends 0, whatever the pedals do.
    Dead,
    /// Its readings have no cadence.
    Missing,
}

/// Something that goes wrong, or that the rider does, during a ride.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// The device keeps its link but sends no readings for `duration`, as
    /// an armband that loses skin contact.
    Dropout {
        device: SimDevice,
        duration: Duration,
    },
    /// The link drops. The device reconnects after `duration`, then takes
    /// [`CONNECT_DELAY`] to send readings again.
    Disconnect {
        device: SimDevice,
        duration: Duration,
    },
    /// The rider pedals at this cadence from now on; 0 stops pedalling.
    Cadence { rpm: f64 },
    /// The rider stops pedalling for `duration`, then pedals on at the
    /// configured cadence.
    StopPedalling { duration: Duration },
    /// The trainer ignores the next `count` commands: it does not act on
    /// them, and each is refused with [`Refusal::NoResponse`] after
    /// [`NO_RESPONSE_AFTER`]. After a [`Command::Release`] that it ignores
    /// the link is dropped, as over Bluetooth.
    IgnoreCommands { count: u32 },
    /// From now on the trainer refuses control, or grants it again. Control
    /// it has granted already stays.
    RefuseControl { refuse: bool },
    /// What the trainer sends of the cadence from now on.
    CadenceSensor(CadenceSensor),
    /// From now on the trainer refuses every resistance level, whatever it
    /// states.
    RefuseResistance,
    /// The device cannot be linked until [`Fault::Present`], and a link to it
    /// drops. [`Absence::NotSeen`] is a trainer asleep or in use by another
    /// app, [`Absence::NoAnswer`] one that is heard and does not let itself
    /// be linked.
    Absent { device: SimDevice, why: Absence },
    /// The device is there again: a trainer woken by its pedals, say.
    Present { device: SimDevice },
    /// The link drops, and the device comes back under another id.
    NewId { device: SimDevice },
    /// The computer's Bluetooth changes, for the whole room.
    Adapter(AdapterState),
}

/// A fault and when it happens, in model time from the start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scripted {
    pub at: Duration,
    pub fault: Fault,
}

/// What to simulate.
#[derive(Debug, Clone, PartialEq)]
pub struct SimConfig {
    /// Seeds every random number.
    pub seed: u64,
    /// The rider's usual cadence, in rpm. It is up to a quarter higher in a
    /// sprint.
    pub cadence_rpm: f64,
    /// The rider's FTP, which sets how heart rate responds to power, and
    /// from where on it is a sprint.
    pub ftp_w: u32,
    pub hr_rest_bpm: f64,
    /// Heart rate held at FTP before drift.
    pub hr_threshold_bpm: f64,
    /// Whether there is a heart-rate sensor.
    pub heart_rate: bool,
    /// Whether that sends beat-to-beat intervals, as chest straps do.
    pub rr_intervals: bool,
    /// What the devices are called; the ids tell them apart in a [`Room`].
    ///
    /// [`Room`]: crate::Room
    pub trainer_identity: Identity,
    pub heart_rate_identity: Identity,
    /// What they say of their make when they are asked.
    pub trainer_details: Details,
    pub heart_rate_details: Details,
    /// What the trainer sends as power, at the least, also when nobody
    /// pedals.
    pub idle_w: u16,
    /// `None` for a trainer that does not say.
    pub power_range: Option<PowerRange>,
    /// `None` for a trainer that takes no resistance level.
    pub resistance_range: Option<ResistanceRange>,
    /// Whether the brake needs some seconds for a higher target, as one step
    /// of the first ride on a T2 had it. Those measured before it did not.
    pub slow_brake: bool,
    pub script: Vec<Scripted>,
}

impl Default for SimConfig {
    /// A trainer like the Cycplus T2, a rider at 85 rpm with an FTP of
    /// 250 W, and a heart-rate sensor.
    fn default() -> Self {
        let identity = |id: &str, name: &str| Identity {
            id: id.into(),
            name: Some(name.into()),
        };
        Self {
            trainer_identity: identity("sim-trainer", "Simulated trainer"),
            heart_rate_identity: identity("sim-heart-rate", "Simulated strap"),
            trainer_details: Details::default(),
            heart_rate_details: Details::default(),
            seed: 1,
            cadence_rpm: 85.0,
            ftp_w: 250,
            hr_rest_bpm: 60.0,
            hr_threshold_bpm: 165.0,
            heart_rate: true,
            rr_intervals: false,
            idle_w: 0,
            power_range: Some(PowerRange {
                min_w: 0,
                max_w: 2000,
                step_w: 1,
            }),
            resistance_range: Some(ResistanceRange {
                min: 0.1,
                max: 1.0,
                step: 0.1,
            }),
            slow_brake: false,
            script: Vec::new(),
        }
    }
}

impl SimConfig {
    /// The same configuration with one more fault.
    pub fn with(mut self, at: Duration, fault: Fault) -> Self {
        self.script.push(Scripted { at, fault });
        self
    }
}

/// An event from one of the devices.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Trainer(DeviceEvent),
    HeartRate(DeviceEvent),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Power(u16),
    Resistance(f64),
}

impl Output {
    pub(crate) fn of(device: SimDevice, event: DeviceEvent) -> Self {
        match device {
            SimDevice::Trainer => Self::Trainer(event),
            SimDevice::HeartRate => Self::HeartRate(event),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    /// Tried since this tick.
    Connecting {
        since: u64,
    },
    Connected,
    /// Reconnecting starts at this tick.
    Lost {
        until: u64,
    },
    /// Nobody asked for a link, or it was shut down.
    Closed,
}

/// One device on the air and the link to it.
#[derive(Debug)]
struct Radio {
    device: SimDevice,
    identity: Identity,
    link: Link,
    /// Why it cannot be linked now.
    absent: Option<Absence>,
    /// The absence sent last.
    said: Option<Absence>,
    dropout_until: u64,
}

impl Radio {
    fn new(device: SimDevice, identity: Identity) -> Self {
        Self {
            device,
            identity,
            link: Link::Closed,
            absent: None,
            said: None,
            dropout_until: 0,
        }
    }

    fn event(&self, event: DeviceEvent, out: &mut Vec<Output>) {
        out.push(Output::of(self.device, event));
    }

    /// Drops the link, if there is one, for `ticks`. Says whether it did.
    fn lose(&mut self, tick: u64, ticks: u64, out: &mut Vec<Output>) -> bool {
        match &mut self.link {
            Link::Closed => return false,
            Link::Lost { until } => {
                *until = tick + ticks;
                return false;
            }
            Link::Connecting { since } => {
                *since = tick + ticks;
                return false;
            }
            Link::Connected => {}
        }
        self.link = Link::Lost {
            until: tick + ticks,
        };
        self.event(DeviceEvent::Status(Status::Lost), out);
        true
    }

    /// Starts an attempt under way again: something has changed.
    fn try_again(&mut self, tick: u64) {
        if let Link::Connecting { since } = &mut self.link {
            *since = tick;
        }
    }

    /// Moves the link on by a tick. Says whether it has just come up.
    fn advance(&mut self, tick: u64, out: &mut Vec<Output>) -> bool {
        match (self.link, self.absent) {
            (Link::Lost { until }, _) if tick >= until => {
                self.link = Link::Connecting { since: tick };
                self.event(DeviceEvent::Status(Status::Reconnecting), out);
            }
            (Link::Connecting { since }, None) if tick >= since + ticks(CONNECT_DELAY) => {
                self.link = Link::Connected;
                self.said = None;
                return true;
            }
            (Link::Connecting { since }, Some(why))
                if tick >= since + ticks(MISSING_AFTER) && self.said != Some(why) =>
            {
                self.said = Some(why);
                self.event(DeviceEvent::Absent(why), out);
            }
            _ => {}
        }
        false
    }

    /// When [`Radio::advance`] has something to do.
    fn next(&self) -> Option<u64> {
        match (self.link, self.absent) {
            (Link::Lost { until }, _) => Some(until),
            (Link::Connecting { since }, None) => Some(since + ticks(CONNECT_DELAY)),
            (Link::Connecting { since }, Some(why)) if self.said != Some(why) => {
                Some(since + ticks(MISSING_AFTER))
            }
            _ => None,
        }
    }

    fn reads(&self, tick: u64) -> bool {
        self.link == Link::Connected && tick >= self.dropout_until
    }
}

#[derive(Debug)]
struct Trainer {
    radio: Radio,
    /// Something was asked of it since it was last released.
    asked: bool,
    refuses_control: bool,
    refuses_resistance: bool,
    cadence_sensor: CadenceSensor,
    cadence: CadenceCheck,
    /// Control is granted at this tick, while connected.
    control_at: Option<u64>,
    in_control: bool,
    /// What the app asked for.
    wanted: Option<Target>,
    wanted_running: bool,
    /// What the trainer acts on.
    applied: Option<Target>,
    running: bool,
    /// Commands on their way to being acted on.
    pending: VecDeque<(u64, Option<Target>, bool)>,
    ignore: u32,
    refusals: VecDeque<(u64, Request)>,
    /// Whether it has confirmed what was asked last.
    confirmed: bool,
    /// It owes an answer for so long that nobody knows.
    is_overdue: bool,
    /// What the last [`DeviceEvent::Holding`] said.
    holding: Hold,
    /// When a release is done, and whether the trainer confirms it.
    releasing: Option<(u64, bool)>,
    /// The power the trainer's brake is set for at full cadence, in watts.
    /// It follows the target with a lag.
    brake_w: f64,
    /// The target that the brake goes for, and the last rise of it: what the
    /// brake had then, and when that was.
    aim_w: f64,
    rise: Option<(f64, u64)>,
    /// True power, in watts: the brake at the rider's cadence.
    power: f64,
    /// AR(2) noise state, unit variance.
    noise: (f64, f64),
}

impl Trainer {
    fn say_what_it_holds(&mut self, out: &mut Vec<Output>) {
        let is_target =
            |request: &Request| matches!(request, Request::Command(Command::SetTargetPower { .. }));
        // Sent, and not answered yet.
        let mut pending = self.pending.iter();
        let is_under_way = pending.any(|(_, own, on)| *on && matches!(own, Some(Target::Power(_))))
            || self.refusals.iter().any(|(_, own)| is_target(own));
        let is_first = matches!(self.holding, Hold::Nothing | Hold::Coming);
        let is_coming =
            is_first && is_under_way && !self.is_overdue && self.radio.link == Link::Connected;
        let is_sure = self.confirmed && !self.is_overdue;
        let holds = match self.applied {
            None if is_coming => Hold::Coming,
            // Its link went, and with it the way to know.
            _ if !self.in_control && self.holding != Hold::Nothing => Hold::Unsure,
            Some(Target::Power(_)) if self.in_control && self.running && !is_sure => Hold::Unsure,
            Some(Target::Power(watts)) if self.in_control && self.running => Hold::Power(watts),
            _ if is_under_way => Hold::Unsure,
            // It never answered, and may have taken it.
            _ if self.holding != Hold::Nothing && !self.confirmed => Hold::Unsure,
            _ => Hold::Nothing,
        };
        if holds != self.holding {
            self.holding = holds;
            out.push(Output::Trainer(DeviceEvent::Holding(holds)));
        }
    }

    /// When it owes an answer for too long.
    fn doubted_at(&self) -> Option<u64> {
        let before = |at: u64, by| at.saturating_sub(ticks(NO_RESPONSE_AFTER - by));
        let release = self.releasing.filter(|(_, confirms)| !confirms);
        let release = release.map(|(at, _)| before(at, LETS_GO_WITHIN));
        let command = self
            .refusals
            .front()
            .map(|(at, _)| before(*at, DOUBT_AFTER));
        release.into_iter().chain(command).min()
    }

    /// Nothing is asked of it any more.
    fn released(&mut self, out: &mut Vec<Output>) {
        self.asked = false;
        self.control_at = None;
        self.wanted = None;
        self.wanted_running = true;
        self.applied = None;
        self.running = true;
        self.pending.clear();
        self.refusals.clear();
        self.releasing = None;
        self.say_what_it_holds(out);
        if std::mem::take(&mut self.in_control) && self.radio.link == Link::Connected {
            out.push(Output::Trainer(DeviceEvent::Status(Status::Connected)));
        }
        out.push(Output::Trainer(DeviceEvent::Released));
    }

    /// The link is down: nobody knows what it holds, and what was asked is
    /// sent again on the next one. What it is left with comes before `lost`, the
    /// word of the loss, as with a real one.
    fn unlinked(&mut self, lost: Vec<Output>, out: &mut Vec<Output>) {
        self.control_at = None;
        self.in_control = false;
        self.pending.clear();
        // What it holds on the next link it has to say anew.
        self.confirmed = false;
        self.say_what_it_holds(out);
        out.extend(lost);
        if self.releasing.is_some() {
            self.released(out);
        }
    }
}

#[derive(Debug)]
struct Rider {
    /// The cadence the rider aims for.
    set_rpm: f64,
    level_rpm: f64,
    /// What the effort makes of it, as a share of it.
    spin: f64,
    wander_rpm: f64,
    cadence_rpm: f64,
    /// The heart rate that the work of the last seconds asks for.
    driven_bpm: f64,
    hr_bpm: f64,
    drift_bpm: f64,
}

/// The model. See the module documentation.
#[derive(Debug)]
pub struct World {
    config: SimConfig,
    tick: u64,
    adapter: AdapterState,
    rider: Rider,
    trainer: Trainer,
    hr: Option<Radio>,
    /// Time since the last beat that was sent, in 1/1024 s.
    since_beat: u32,
    /// Faults by tick, in order.
    script: VecDeque<(u64, Fault)>,
    cadence_rng: Rng,
    power_rng: Rng,
    hr_rng: Rng,
}

fn ticks(d: Duration) -> u64 {
    let tick = TICK.as_nanos();
    u64::try_from(d.as_nanos().div_ceil(tick)).unwrap_or(u64::MAX)
}

fn ticks_floor(d: Duration) -> u64 {
    u64::try_from(d.as_nanos() / TICK.as_nanos()).unwrap_or(u64::MAX)
}

fn time(tick: u64) -> Duration {
    TICK.saturating_mul(u32::try_from(tick).unwrap_or(u32::MAX))
}

/// The share `1 - e^(-dt / tau)` by which a first-order lag closes its gap
/// in one tick.
fn lag(tau_s: f64) -> f64 {
    1.0 - (-TICK_S / tau_s).exp()
}

/// How much faster than usual the legs turn at an effort, a share of FTP.
/// Judgement, not measured. Up to FTP they keep the rider's cadence, whatever
/// the target is.
fn spin(effort: f64) -> f64 {
    (1.0 + SPIN_SLOPE * (effort - SPIN_FROM).max(0.0)).min(SPIN_MOST)
}

impl World {
    /// A rider on a trainer, with no link to either device yet.
    pub fn new(config: SimConfig) -> Self {
        let mut script: Vec<(u64, Fault)> = config
            .script
            .iter()
            .map(|s| (ticks(s.at), s.fault))
            .collect();
        // Stable: faults at the same tick keep their order.
        script.sort_by_key(|(tick, _)| *tick);
        let seed = config.seed;
        let mut world = Self {
            rider: Rider {
                set_rpm: config.cadence_rpm,
                level_rpm: 0.0,
                spin: 1.0,
                wander_rpm: 0.0,
                cadence_rpm: 0.0,
                driven_bpm: config.hr_rest_bpm + 10.0,
                hr_bpm: config.hr_rest_bpm + 10.0,
                drift_bpm: 0.0,
            },
            trainer: Trainer {
                radio: Radio::new(SimDevice::Trainer, config.trainer_identity.clone()),
                asked: false,
                refuses_control: false,
                refuses_resistance: false,
                cadence_sensor: CadenceSensor::Works,
                cadence: CadenceCheck::default(),
                control_at: None,
                in_control: false,
                wanted: None,
                wanted_running: true,
                applied: None,
                running: true,
                pending: VecDeque::new(),
                ignore: 0,
                refusals: VecDeque::new(),
                confirmed: true,
                is_overdue: false,
                holding: Hold::Nothing,
                releasing: None,
                brake_w: 0.0,
                aim_w: 0.0,
                rise: None,
                power: 0.0,
                noise: (0.0, 0.0),
            },
            hr: config
                .heart_rate
                .then(|| Radio::new(SimDevice::HeartRate, config.heart_rate_identity.clone())),
            since_beat: 0,
            script: script.into(),
            cadence_rng: Rng::new(seed ^ 0xCAD0),
            power_rng: Rng::new(seed ^ 0x9A77),
            hr_rng: Rng::new(seed ^ 0x4EA7),
            tick: 0,
            adapter: AdapterState::On,
            config,
        };
        // What the script has for the start holds from the start.
        world.scripted(&mut Vec::new());
        world
    }

    /// Model time now.
    pub fn now(&self) -> Duration {
        time(self.tick)
    }

    fn radio(&self, device: SimDevice) -> Option<&Radio> {
        match device {
            SimDevice::Trainer => Some(&self.trainer.radio),
            SimDevice::HeartRate => self.hr.as_ref(),
        }
    }

    fn radio_mut(&mut self, device: SimDevice) -> Option<&mut Radio> {
        match device {
            SimDevice::Trainer => Some(&mut self.trainer.radio),
            SimDevice::HeartRate => self.hr.as_mut(),
        }
    }

    /// What the device is called now; `None` when the rider has none.
    pub fn identity(&self, device: SimDevice) -> Option<&Identity> {
        self.radio(device).map(|r| &r.identity)
    }

    /// Whether a search hears the device: one that is linked does not
    /// advertise.
    pub fn is_heard(&self, device: SimDevice) -> bool {
        self.adapter == AdapterState::On
            && self
                .radio(device)
                .is_some_and(|r| r.link != Link::Connected && r.absent != Some(Absence::NotSeen))
    }

    /// The computer's Bluetooth, as the rider's script has it.
    pub fn adapter(&self) -> AdapterState {
        self.adapter
    }

    /// Whether the device has a link, or one is on its way.
    pub fn is_open(&self, device: SimDevice) -> bool {
        self.radio(device).is_some_and(|r| r.link != Link::Closed)
    }

    /// Starts linking to a device at `now`. Runs the model up to `now`
    /// first.
    pub fn open(&mut self, now: Duration, device: SimDevice) -> Vec<Output> {
        let mut out = self.advance(now);
        let tick = self.tick;
        if let Some(radio) = self.radio_mut(device)
            && radio.link == Link::Closed
        {
            radio.link = Link::Connecting { since: tick };
            radio.said = None;
            radio.event(DeviceEvent::Status(Status::Connecting), &mut out);
        }
        out
    }

    /// The trainer may still brake for a target of an earlier link: that counts
    /// until it confirms that it has let go.
    pub fn left_with_a_load(&mut self) {
        (self.trainer.holding, self.trainer.confirmed) = (Hold::Unsure, false);
    }

    /// Shuts a device down: it holds nothing and sends nothing more, until
    /// it is opened again.
    pub fn close(&mut self, device: SimDevice) {
        if let Some(radio) = self.radio_mut(device) {
            radio.link = Link::Closed;
        }
        if device == SimDevice::Trainer {
            self.trainer.confirmed = true;
            self.trainer.released(&mut Vec::new());
        }
    }

    /// Lets something happen at `now`, beside what the script has. Runs the
    /// model up to `now` first.
    pub fn put(&mut self, now: Duration, fault: Fault) -> Vec<Output> {
        let mut out = self.advance(now);
        self.fault(fault, &mut out);
        out
    }

    /// When the next event can happen, in model time. Readings come every
    /// half second, so this is never far off while the trainer is open.
    pub fn next_wake(&self) -> Duration {
        let after = self.tick + 1;
        let next_multiple = |every: u64, phase: u64| {
            let k = after.saturating_sub(phase).div_ceil(every);
            k * every + phase
        };
        let mut wake = u64::MAX;
        if self.is_open(SimDevice::Trainer) {
            wake = wake.min(next_multiple(TRAINER_EVERY, 0));
        }
        if self.is_open(SimDevice::HeartRate) {
            wake = wake.min(next_multiple(HR_EVERY, HR_PHASE));
        }
        let mut at = |tick: u64| wake = wake.min(tick.max(after));
        if let Some((tick, _)) = self.script.front() {
            at(*tick);
        }
        if self.adapter == AdapterState::On {
            [Some(&self.trainer.radio), self.hr.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(Radio::next)
                .for_each(&mut at);
        }
        if let Some(t) = self.trainer.control_at {
            at(t);
        }
        if let Some((t, _)) = self.trainer.releasing {
            at(t);
        }
        if let Some(t) = self.trainer.doubted_at().filter(|at| *at > self.tick) {
            at(t);
        }
        if let Some((t, _)) = self.trainer.refusals.front() {
            at(*t);
        }
        if let Some((t, _, _)) = self.trainer.pending.front() {
            at(*t);
        }
        if wake == u64::MAX {
            // Nothing will ever happen; wake now and then anyway.
            wake = after + 10 * HR_EVERY;
        }
        time(wake)
    }

    /// Runs the model up to `to` and returns what the devices sent on the
    /// way, in order.
    pub fn advance(&mut self, to: Duration) -> Vec<Output> {
        let mut out = Vec::new();
        let target = ticks_floor(to);
        while self.tick < target {
            self.tick += 1;
            self.step(&mut out);
        }
        out
    }

    /// A command to a device at `now`. Runs the model up to `now` first.
    pub fn command(&mut self, now: Duration, device: SimDevice, command: Command) -> Vec<Output> {
        let mut out = self.advance(now);
        if command == Command::Describe {
            if let Some(radio) = self.radio(device).filter(|own| own.link != Link::Closed) {
                let own = match device {
                    _ if radio.link != Link::Connected => Details::default(),
                    SimDevice::Trainer => self.config.trainer_details.clone(),
                    SimDevice::HeartRate => self.config.heart_rate_details.clone(),
                };
                radio.event(DeviceEvent::Details(own), &mut out);
            }
            return out;
        }
        match device {
            SimDevice::Trainer => self.trainer_command(command, &mut out),
            SimDevice::HeartRate => {
                if self.is_open(SimDevice::HeartRate) {
                    out.push(Output::HeartRate(match command {
                        Command::Release => DeviceEvent::Released,
                        _ => DeviceEvent::Refused {
                            request: Request::Command(command),
                            reason: Refusal::NotSupported,
                        },
                    }));
                }
            }
        }
        out
    }

    fn trainer_command(&mut self, command: Command, out: &mut Vec<Output>) {
        if !self.is_open(SimDevice::Trainer) {
            return;
        }
        let t = &mut self.trainer;
        if t.releasing.is_some() {
            return;
        }
        // Control may still be on its way.
        let control_at = t.control_at.or(t.in_control.then_some(self.tick));
        let ignored = t.ignore > 0 && (control_at.is_some() || command != Command::Release);
        if ignored {
            t.ignore -= 1;
        }
        if command == Command::Release {
            if let Some(at) = control_at {
                let after = if ignored {
                    NO_RESPONSE_AFTER
                } else {
                    RESPONSE_DELAY
                };
                t.releasing = Some((at + ticks(after), !ignored));
            } else {
                t.released(out);
            }
            return;
        }
        t.asked = true;
        if t.radio.link == Link::Connected && !t.in_control && t.control_at.is_none() {
            t.control_at = Some(self.tick + ticks(CONTROL_DELAY));
        }
        if ignored {
            t.refusals.push_back((
                self.tick + ticks(NO_RESPONSE_AFTER),
                Request::Command(command),
            ));
            t.say_what_it_holds(out);
            return;
        }
        match command {
            Command::SetTargetPower { watts } => {
                let range = self.config.power_range;
                let applied = range.map_or(watts, |r| r.clamp(watts));
                if applied != watts {
                    out.push(Output::Trainer(DeviceEvent::TargetClamped {
                        requested_w: watts,
                        applied_w: applied,
                    }));
                }
                t.wanted = Some(Target::Power(applied));
            }
            Command::SetResistance { level } => {
                let range = self.config.resistance_range;
                let Some(range) = range.filter(|_| !t.refuses_resistance) else {
                    out.push(Output::Trainer(DeviceEvent::Refused {
                        request: Request::Command(command),
                        reason: Refusal::NotSupported,
                    }));
                    return;
                };
                t.wanted = Some(Target::Resistance(range.clamp(level)));
            }
            Command::Start => t.wanted_running = true,
            Command::Stop => t.wanted_running = false,
            Command::Release | Command::Describe => {}
        }
        if t.in_control {
            t.pending.push_back((
                self.tick + ticks(RESPONSE_DELAY),
                t.wanted,
                t.wanted_running,
            ));
            t.say_what_it_holds(out);
        }
    }

    /// The faults of the script that are due.
    fn scripted(&mut self, out: &mut Vec<Output>) {
        while let Some(&(at, fault)) = self.script.front() {
            if at > self.tick {
                break;
            }
            self.script.pop_front();
            self.fault(fault, out);
        }
    }

    fn step(&mut self, out: &mut Vec<Output>) {
        let tick = self.tick;
        self.physics();
        self.scripted(out);
        self.links(out);
        let t = &mut self.trainer;
        while let Some(&(at, target, running)) = t.pending.front() {
            if at > tick {
                break;
            }
            t.pending.pop_front();
            if t.in_control {
                t.applied = target;
                t.running = running;
                t.confirmed = true;
            }
        }
        while let Some(&(at, request)) = t.refusals.front() {
            if at > tick {
                break;
            }
            t.refusals.pop_front();
            t.confirmed = false;
            out.push(Output::Trainer(DeviceEvent::Refused {
                request,
                reason: Refusal::NoResponse,
            }));
        }
        t.is_overdue = t.doubted_at().is_some_and(|at| tick >= at);
        t.say_what_it_holds(out);
        if let Some((at, confirmed)) = t.releasing
            && tick >= at
        {
            if confirmed {
                t.confirmed = true;
                t.released(out);
            } else {
                // Only the end of the link makes it let go.
                out.push(Output::Trainer(DeviceEvent::Refused {
                    request: Request::Release,
                    reason: Refusal::NoResponse,
                }));
                let mut lost = Vec::new();
                t.radio.lose(tick, ticks(CONNECT_DELAY), &mut lost);
                t.unlinked(lost, out);
            }
        }
        if tick.is_multiple_of(TRAINER_EVERY) && self.trainer.radio.reads(tick) {
            let reading = self.trainer_reading();
            out.push(Output::Trainer(DeviceEvent::Reading(reading)));
        }
        if tick % HR_EVERY == HR_PHASE && self.hr.as_ref().is_some_and(|hr| hr.reads(tick)) {
            let bpm = (self.rider.hr_bpm + HR_NOISE_BPM * self.hr_rng.normal())
                .round()
                .clamp(30.0, 230.0) as u16;
            out.push(Output::HeartRate(DeviceEvent::Reading(Reading {
                heart_rate: Some(HeartRate {
                    bpm,
                    rr_1024: self.intervals(bpm),
                }),
                ..Reading::default()
            })));
        }
    }

    /// The beats since the reading before this one, for a strap that sends
    /// them.
    fn intervals(&mut self, bpm: u16) -> Vec<u16> {
        let mut intervals = Vec::new();
        if self.config.rr_intervals {
            let beat = 60 * 1024 / u32::from(bpm);
            self.since_beat += HR_EVERY as u32 * 1024 / 10;
            while self.since_beat >= beat {
                self.since_beat -= beat;
                intervals.push(beat as u16);
            }
        }
        intervals
    }

    fn physics(&mut self) {
        let ftp = f64::from(self.config.ftp_w.max(1));
        let r = &mut self.rider;
        r.level_rpm += (r.set_rpm - r.level_rpm) * lag(CADENCE_TAU_S);
        r.spin += (spin(self.trainer.power / ftp) - r.spin) * lag(SPIN_TAU_S);
        let keep = (-TICK_S / WANDER_TAU_S).exp();
        r.wander_rpm = r.wander_rpm * keep
            + WANDER_SD_RPM * (1.0 - keep * keep).sqrt() * self.cadence_rng.normal();
        r.cadence_rpm = if r.set_rpm <= 0.0 && r.level_rpm < 3.0 {
            0.0
        } else {
            let wander = r.wander_rpm * (r.level_rpm / 20.0).min(1.0);
            (r.level_rpm * r.spin + wander).max(0.0)
        };
        let cadence = r.cadence_rpm;

        // The brake follows the target with a lag; power is the brake at
        // the rider's cadence, so it falls as soon as the rider stops.
        let t = &mut self.trainer;
        let (brake_target, erg) = match (t.running, t.applied) {
            (true, Some(Target::Power(watts))) => (f64::from(watts), true),
            (true, Some(Target::Resistance(level))) => (30.0 + 250.0 * level, false),
            // No target: the flywheel's own drag.
            _ => (REFERENCE_RPM / 2.0, false),
        };
        if brake_target != t.aim_w {
            let rises = erg && brake_target > t.aim_w + RISE_W;
            t.rise = rises.then_some((t.brake_w, self.tick));
            t.aim_w = brake_target;
        }
        let slow = t.rise.filter(|_| self.config.slow_brake);
        let aim = match slow {
            Some((from, at)) if time(self.tick - at) < SLOW_FOR => {
                from + SLOW_SHARE * (brake_target - from)
            }
            _ => brake_target,
        };
        t.brake_w += (aim - t.brake_w) * lag(POWER_TAU_S);
        t.power = if cadence <= 0.0 {
            0.0
        } else if erg {
            // ERG holds power whatever the cadence, down to a point.
            t.brake_w * (cadence / FULL_POWER_RPM).min(1.0)
        } else {
            t.brake_w * cadence / REFERENCE_RPM
        };

        let (rest, threshold) = (self.config.hr_rest_bpm, self.config.hr_threshold_bpm);
        let steady = rest + (threshold - rest) * t.power / ftp + r.drift_bpm;
        let steady = steady.min(HR_MOST_SHARE * threshold);
        r.driven_bpm += (steady - r.driven_bpm) * lag(HR_LAG_TAU_S);
        let tau = if r.driven_bpm > r.hr_bpm {
            HR_RISE_TAU_S
        } else {
            HR_FALL_TAU_S
        };
        r.hr_bpm += (r.driven_bpm - r.hr_bpm) * lag(tau);
        if cadence > 0.0 {
            r.drift_bpm += HR_DRIFT_PER_10_MIN * TICK_S / 600.0;
        }
    }

    fn trainer_reading(&mut self) -> Reading {
        let t = &mut self.trainer;
        let (x1, x2) = t.noise;
        // Scaled so the noise has unit variance once settled.
        let innovation_sd = 0.95;
        let x = NOISE_A1 * x1 + NOISE_A2 * x2 + innovation_sd * self.power_rng.normal();
        t.noise = (x, x1);
        let power = if t.power < 1.0 {
            0
        } else {
            let sd = NOISE_SD_SHARE * t.power + NOISE_SD_FLOOR_W;
            (t.power + sd * x).round().max(0.0) as i32
        };
        let cadence = self.rider.cadence_rpm;
        let sent = match t.cadence_sensor {
            CadenceSensor::Works => Some(cadence),
            CadenceSensor::Dead => Some(0.0),
            CadenceSensor::Missing => None,
        };
        t.cadence.check(Reading {
            power_w: Some(power.max(i32::from(self.config.idle_w))),
            // FTMS reports cadence in half rpm.
            cadence_rpm: sent.map(|rpm| (rpm * 2.0).round() / 2.0),
            speed_kph: Some((cadence * KPH_PER_RPM * 100.0).round() / 100.0),
            heart_rate: None,
        })
    }

    /// Drops the link to a device for `duration`, if there is one.
    fn lose(&mut self, device: SimDevice, duration: Duration, out: &mut Vec<Output>) {
        let tick = self.tick;
        let mut lost = Vec::new();
        let is_down = self
            .radio_mut(device)
            .is_some_and(|r| r.lose(tick, ticks(duration), &mut lost));
        if is_down && device == SimDevice::Trainer {
            self.trainer.unlinked(lost, out);
        } else {
            out.extend(lost);
        }
    }

    fn fault(&mut self, fault: Fault, out: &mut Vec<Output>) {
        let tick = self.tick;
        match fault {
            Fault::Dropout { device, duration } => {
                if let Some(radio) = self.radio_mut(device) {
                    radio.dropout_until = tick + ticks(duration);
                }
            }
            Fault::Disconnect { device, duration } => self.lose(device, duration, out),
            Fault::Cadence { rpm } => self.rider.set_rpm = rpm.max(0.0),
            Fault::StopPedalling { duration } => {
                self.rider.set_rpm = 0.0;
                let back = tick + ticks(duration);
                let rpm = self.config.cadence_rpm;
                let i = self.script.partition_point(|(t, _)| *t <= back);
                self.script.insert(i, (back, Fault::Cadence { rpm }));
            }
            Fault::IgnoreCommands { count } => self.trainer.ignore += count,
            Fault::RefuseControl { refuse } => self.trainer.refuses_control = refuse,
            Fault::RefuseResistance => self.trainer.refuses_resistance = true,
            Fault::CadenceSensor(sensor) => self.trainer.cadence_sensor = sensor,
            Fault::Absent { device, why } => {
                if let Some(radio) = self.radio_mut(device) {
                    radio.absent = Some(why);
                }
                self.lose(device, Duration::ZERO, out);
            }
            Fault::Present { device } => {
                if let Some(radio) = self.radio_mut(device) {
                    radio.absent = None;
                    radio.try_again(tick);
                }
            }
            Fault::NewId { device } => {
                if let Some(radio) = self.radio_mut(device) {
                    radio.identity.id.push_str("-new");
                }
                self.lose(device, Duration::ZERO, out);
            }
            Fault::Adapter(state) => {
                self.adapter = state;
                for device in [SimDevice::Trainer, SimDevice::HeartRate] {
                    if state != AdapterState::On {
                        self.lose(device, Duration::ZERO, out);
                    } else if let Some(radio) = self.radio_mut(device) {
                        radio.try_again(tick);
                    }
                }
            }
        }
    }

    fn links(&mut self, out: &mut Vec<Output>) {
        if self.adapter != AdapterState::On {
            return;
        }
        let tick = self.tick;
        let t = &mut self.trainer;
        if t.radio.advance(tick, out) {
            let capabilities = Capabilities {
                target_power: true,
                target_resistance: self.config.resistance_range.is_some(),
                power_range: self.config.power_range,
                resistance_range: self.config.resistance_range,
                control_protocol: None,
                power_source: Some(PowerSource::Trainer),
            };
            out.push(Output::Trainer(DeviceEvent::Capabilities(capabilities)));
            out.push(Output::Trainer(DeviceEvent::Status(Status::Connected)));
            t.control_at = t.asked.then_some(tick + ticks(CONTROL_DELAY));
        }
        if t.control_at.is_some_and(|at| tick >= at) {
            t.control_at = None;
            if t.refuses_control {
                out.push(Output::Trainer(DeviceEvent::Refused {
                    request: Request::TakeControl,
                    reason: Refusal::NotPermitted,
                }));
            } else {
                t.in_control = true;
                out.push(Output::Trainer(DeviceEvent::Status(Status::InControl)));
                // Like the Bluetooth controller, send what the app wants
                // again. If that is nothing, nothing is confirmed either.
                if t.wanted.is_some() || !t.wanted_running {
                    t.pending
                        .push_back((tick + ticks(RESPONSE_DELAY), t.wanted, t.wanted_running));
                }
            }
        }
        if let Some(hr) = &mut self.hr
            && hr.advance(tick, out)
        {
            hr.event(DeviceEvent::Status(Status::Connected), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    fn trainer_readings(out: &[Output]) -> Vec<Reading> {
        out.iter()
            .filter_map(|o| match o {
                Output::Trainer(DeviceEvent::Reading(r)) => Some(r.clone()),
                _ => None,
            })
            .collect()
    }

    fn hr_readings(out: &[Output]) -> Vec<u16> {
        out.iter()
            .filter_map(|o| match o {
                Output::HeartRate(DeviceEvent::Reading(r)) => r.heart_rate.as_ref().map(|h| h.bpm),
                _ => None,
            })
            .collect()
    }

    fn statuses(out: &[Output], device: SimDevice) -> Vec<Status> {
        out.iter()
            .filter_map(|o| match (o, device) {
                (Output::Trainer(DeviceEvent::Status(s)), SimDevice::Trainer)
                | (Output::HeartRate(DeviceEvent::Status(s)), SimDevice::HeartRate) => Some(*s),
                _ => None,
            })
            .collect()
    }

    /// Both devices linked from the start.
    fn linked(config: SimConfig) -> World {
        let mut world = World::new(config);
        world.open(Duration::ZERO, SimDevice::Trainer);
        world.open(Duration::ZERO, SimDevice::HeartRate);
        world
    }

    fn mean(values: &[f64]) -> f64 {
        values.iter().sum::<f64>() / values.len() as f64
    }

    #[test]
    fn connects_and_reads_at_two_hertz() {
        let mut w = World::new(SimConfig::default());
        assert!(w.is_heard(SimDevice::Trainer) && !w.is_open(SimDevice::Trainer));
        let mut out = w.open(secs(0.0), SimDevice::Trainer);
        out.extend(w.open(secs(0.0), SimDevice::HeartRate));
        out.extend(w.advance(secs(3.0)));
        // Control is not taken until something is asked.
        assert_eq!(
            statuses(&out, SimDevice::Trainer),
            [Status::Connecting, Status::Connected]
        );
        assert!(!w.is_heard(SimDevice::Trainer));
        assert_eq!(
            statuses(&out, SimDevice::HeartRate),
            [Status::Connecting, Status::Connected]
        );
        assert!(
            out.contains(&Output::Trainer(DeviceEvent::Capabilities(Capabilities {
                target_power: true,
                target_resistance: true,
                power_range: SimConfig::default().power_range,
                resistance_range: SimConfig::default().resistance_range,
                control_protocol: None,
                power_source: Some(PowerSource::Trainer),
            })))
        );
        // Connected at 1 s; readings at 1.0, 1.5, ..., 3.0.
        assert_eq!(trainer_readings(&out).len(), 5);
        // Heart rate at 1.3, 2.3.
        assert_eq!(hr_readings(&out).len(), 2);
        assert_eq!(w.now(), secs(3.0));
    }

    #[test]
    fn power_follows_the_target_with_lag_and_noise() {
        let mut w = linked(SimConfig::default());
        w.advance(secs(2.0));
        w.command(
            secs(2.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 200 },
        );
        let out = w.advance(secs(62.0));
        let power: Vec<f64> = trainer_readings(&out)
            .iter()
            .map(|r| f64::from(r.power_w.unwrap()))
            .collect();
        // Settled after 10 s: mean on target, scattered like the T2.
        let late = &power[20..];
        let m = mean(late);
        let sd = (late.iter().map(|p| (p - m).powi(2)).sum::<f64>() / late.len() as f64).sqrt();
        assert!((m - 200.0).abs() < 4.0, "mean {m}");
        assert!((10.0..25.0).contains(&sd), "sd {sd}");
        let cadence: Vec<f64> = trainer_readings(&out)
            .iter()
            .map(|r| r.cadence_rpm.unwrap())
            .collect();
        let c = mean(&cadence[20..]);
        assert!((c - 85.0).abs() < 3.0, "cadence {c}");
        assert!(cadence[20..].iter().any(|&x| x != 85.0), "cadence wanders");
    }

    #[test]
    fn same_seed_same_ride() {
        let run = |seed| {
            let mut w = linked(SimConfig {
                seed,
                ..SimConfig::default()
            });
            let mut out = w.advance(secs(1.7));
            out.extend(w.command(
                secs(1.73),
                SimDevice::Trainer,
                Command::SetTargetPower { watts: 180 },
            ));
            out.extend(w.advance(secs(600.0)));
            out
        };
        assert_eq!(run(5), run(5));
        assert_ne!(run(5), run(6));
    }

    #[test]
    fn heart_rate_follows_power_slowly() {
        let mut w = linked(SimConfig::default());
        w.command(
            secs(0.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 250 },
        );
        let first = hr_readings(&w.advance(secs(10.0)));
        let later = hr_readings(&w.advance(secs(300.0)));
        assert!(*first.last().unwrap() < 110, "{first:?}");
        // At FTP for 5 min: close to the threshold heart rate.
        let end = f64::from(*later.last().unwrap());
        assert!((158.0..172.0).contains(&end), "{end}");
        w.command(
            secs(300.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 100 },
        );
        let after = hr_readings(&w.advance(secs(320.0)));
        let drop = end - f64::from(*after.last().unwrap());
        // Falls, but not at once.
        assert!(drop > 5.0 && drop < 50.0, "{drop}");
    }

    /// The mean of so many readings that end at the last one.
    fn end(values: &[f64], last: usize) -> f64 {
        mean(&values[values.len() - last..])
    }

    /// Fifteen seconds at 160 % of FTP after an easy half minute, and an easy
    /// minute after them.
    #[test]
    fn a_sprint_lifts_the_legs_at_once_and_the_heart_after_it() {
        for seed in 1..=20 {
            let mut w = linked(SimConfig {
                seed,
                ..SimConfig::default()
            });
            let mut ride = |watts, from: f64, to: f64| {
                let own = Command::SetTargetPower { watts };
                let mut out = w.command(secs(from), SimDevice::Trainer, own);
                out.extend(w.advance(secs(to)));
                let hr: Vec<f64> = hr_readings(&out).into_iter().map(f64::from).collect();
                let rpm = trainer_readings(&out);
                let rpm: Vec<f64> = rpm.iter().map(|r| r.cadence_rpm.unwrap()).collect();
                (hr, rpm)
            };
            let (easy_hr, easy) = ride(160, 0.0, 30.0);
            let (hr, sprint) = ride(400, 30.0, 45.0);
            let (after_hr, after) = ride(110, 45.0, 105.0);
            // The legs: from 85 to about 100 within some seconds, and back.
            let (easy, sprint, after) = (end(&easy, 20), end(&sprint, 16), end(&after, 60));
            assert!((82.0..88.0).contains(&easy), "{easy}");
            assert!((95.0..107.0).contains(&sprint), "{sprint}");
            assert!((82.0..88.0).contains(&after), "{after}");
            // The heart: 15 to 35 beats in the sprint, never more than 4 at once,
            // some more in the seconds after it, and then slowly down.
            let before = end(&easy_hr, 2);
            let climbed = end(&hr, 2) - before;
            assert!((15.0..35.0).contains(&climbed), "{climbed}");
            let whole: Vec<f64> = [&easy_hr[..], &hr, &after_hr].concat();
            assert!(whole.windows(2).all(|own| (own[1] - own[0]).abs() <= 4.0));
            let highest = after_hr.iter().copied().fold(0.0, f64::max);
            let at = after_hr.iter().position(|own| *own == highest).unwrap();
            assert!((2..=14).contains(&at), "highest after {at} s");
            assert!(highest - end(&hr, 2) >= 3.0);
            let fallen = highest - end(&after_hr, 3);
            assert!((8.0..25.0).contains(&fallen), "{fallen}");
        }
    }

    #[test]
    fn a_heart_has_a_highest_rate() {
        let mut w = linked(SimConfig::default());
        let own = Command::SetTargetPower { watts: 600 };
        w.command(secs(0.0), SimDevice::Trainer, own);
        let out = hr_readings(&w.advance(secs(600.0)));
        let highest = out.iter().max().copied().unwrap();
        assert!((178..=185).contains(&highest), "{highest}");
    }

    #[test]
    fn targets_are_clamped_and_reported() {
        let mut w = linked(SimConfig {
            power_range: Some(PowerRange {
                min_w: 0,
                max_w: 300,
                step_w: 1,
            }),
            ..SimConfig::default()
        });
        let out = w.command(
            secs(0.5),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 400 },
        );
        assert_eq!(
            out.last(),
            Some(&Output::Trainer(DeviceEvent::TargetClamped {
                requested_w: 400,
                applied_w: 300
            }))
        );
        let out = w.advance(secs(80.0));
        let late: Vec<f64> = trainer_readings(&out)[40..]
            .iter()
            .map(|r| f64::from(r.power_w.unwrap()))
            .collect();
        assert!((mean(&late) - 300.0).abs() < 6.0, "{}", mean(&late));
    }

    #[test]
    fn heart_rate_sensor_refuses_commands() {
        let mut w = linked(SimConfig::default());
        let out = w.command(secs(2.0), SimDevice::HeartRate, Command::Start);
        assert_eq!(
            out.last(),
            Some(&Output::HeartRate(DeviceEvent::Refused {
                request: Request::Command(Command::Start),
                reason: Refusal::NotSupported
            }))
        );
        let mut none = linked(SimConfig {
            heart_rate: false,
            ..SimConfig::default()
        });
        let out = none.advance(secs(5.0));
        assert!(hr_readings(&out).is_empty());
        assert!(!none.is_open(SimDevice::HeartRate));
    }

    #[test]
    fn dropout_stops_readings_but_keeps_the_link() {
        let config = SimConfig::default().with(
            secs(10.0),
            Fault::Dropout {
                device: SimDevice::HeartRate,
                duration: secs(20.0),
            },
        );
        let mut w = linked(config);
        let before = w.advance(secs(10.0));
        assert_eq!(hr_readings(&before).len(), 9);
        let during = w.advance(secs(30.0));
        assert!(hr_readings(&during).is_empty());
        assert!(statuses(&during, SimDevice::HeartRate).is_empty());
        let after = w.advance(secs(40.0));
        assert_eq!(hr_readings(&after).len(), 10);
        // The trainer is not affected.
        assert_eq!(trainer_readings(&during).len(), 40);
    }

    #[test]
    fn disconnect_reconnects_and_takes_control_again() {
        let config = SimConfig::default().with(
            secs(20.0),
            Fault::Disconnect {
                device: SimDevice::Trainer,
                duration: secs(5.0),
            },
        );
        let mut w = linked(config);
        w.command(
            secs(0.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 150 },
        );
        w.advance(secs(19.9));
        let out = w.advance(secs(30.0));
        assert_eq!(
            statuses(&out, SimDevice::Trainer),
            [
                Status::Lost,
                Status::Reconnecting,
                Status::Connected,
                Status::InControl
            ]
        );
        // No readings from 20 s until connected again at 26 s.
        let readings = trainer_readings(&out);
        assert_eq!(readings.len(), 9, "26.0 to 30.0 s");
        // The target holds after the reconnect.
        let out = w.advance(secs(60.0));
        let late: Vec<f64> = trainer_readings(&out)[20..]
            .iter()
            .map(|r| f64::from(r.power_w.unwrap()))
            .collect();
        assert!((mean(&late) - 150.0).abs() < 5.0, "{}", mean(&late));
    }

    #[test]
    fn rider_stops_and_starts_pedalling() {
        let config = SimConfig::default().with(
            secs(30.0),
            Fault::StopPedalling {
                duration: secs(10.0),
            },
        );
        let mut w = linked(config);
        w.command(
            secs(0.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 200 },
        );
        w.advance(secs(30.0));
        let stopped = trainer_readings(&w.advance(secs(40.0)));
        // Within 3 s cadence and power are 0.
        let tail = &stopped[6..];
        assert!(tail.iter().all(|r| r.cadence_rpm == Some(0.0)), "{tail:?}");
        assert!(tail.iter().all(|r| r.power_w == Some(0)), "{tail:?}");
        let again = trainer_readings(&w.advance(secs(50.0)));
        assert!(again[10..].iter().all(|r| r.cadence_rpm.unwrap() > 70.0));
    }

    #[test]
    fn low_cadence_cannot_hold_the_target() {
        let config = SimConfig::default().with(secs(20.0), Fault::Cadence { rpm: 30.0 });
        let mut w = linked(config);
        w.command(
            secs(0.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 300 },
        );
        w.advance(secs(20.0));
        let out = trainer_readings(&w.advance(secs(40.0)));
        let late: Vec<f64> = out[20..]
            .iter()
            .map(|r| f64::from(r.power_w.unwrap()))
            .collect();
        assert!(mean(&late) < 200.0, "{}", mean(&late));
        assert!(out[20..].iter().all(|r| r.cadence_rpm.unwrap() < 40.0));
    }

    #[test]
    fn ignored_command_is_refused_later() {
        let config = SimConfig::default().with(secs(5.0), Fault::IgnoreCommands { count: 1 });
        let mut w = linked(config);
        w.command(
            secs(0.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 100 },
        );
        w.advance(secs(5.0));
        let out = w.command(
            secs(5.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 250 },
        );
        assert!(out.is_empty());
        let out = w.advance(secs(13.9));
        let refused = Output::Trainer(DeviceEvent::Refused {
            request: Request::Command(Command::SetTargetPower { watts: 250 }),
            reason: Refusal::NoResponse,
        });
        assert!(!out.contains(&refused));
        let mut out = w.advance(secs(14.0));
        assert_eq!(out.first(), Some(&refused));
        out.extend(w.advance(secs(40.0)));
        // The trainer stayed at 100 W.
        let held: Vec<f64> = trainer_readings(&out)
            .iter()
            .map(|r| f64::from(r.power_w.unwrap()))
            .collect();
        assert!((mean(&held) - 100.0).abs() < 4.0, "{}", mean(&held));
        // The next command is taken.
        w.command(
            secs(40.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 250 },
        );
        let out = trainer_readings(&w.advance(secs(80.0)));
        let late: Vec<f64> = out[20..]
            .iter()
            .map(|r| f64::from(r.power_w.unwrap()))
            .collect();
        assert!((mean(&late) - 250.0).abs() < 6.0, "{}", mean(&late));
    }

    #[test]
    fn closed_devices_go_quiet() {
        let mut w = linked(SimConfig::default());
        w.advance(secs(3.0));
        w.close(SimDevice::Trainer);
        w.close(SimDevice::HeartRate);
        assert!(w.advance(secs(10.0)).is_empty());
        assert!(
            w.command(secs(10.0), SimDevice::Trainer, Command::Start)
                .is_empty()
        );
    }

    #[test]
    fn next_wake_is_the_next_reading_or_event() {
        let mut w = linked(SimConfig::default());
        // The first heart-rate slot; the sensor is still connecting.
        assert_eq!(w.next_wake(), secs(0.3));
        w.advance(secs(1.0));
        // A reading at 1.5 s, heart rate at 1.3 s.
        assert_eq!(w.next_wake(), secs(1.3));
        w.advance(secs(1.3));
        assert_eq!(w.next_wake(), secs(1.5));
    }

    #[test]
    fn an_hour_runs_fast() {
        let started = std::time::Instant::now();
        let mut w = linked(SimConfig::default());
        w.command(
            secs(0.0),
            SimDevice::Trainer,
            Command::SetTargetPower { watts: 200 },
        );
        let out = w.advance(secs(3600.0));
        assert_eq!(trainer_readings(&out).len(), 2 * 3600 - 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }

    fn trainer_events(out: &[Output]) -> Vec<DeviceEvent> {
        out.iter()
            .filter_map(|o| match o {
                Output::Trainer(DeviceEvent::Reading(_) | DeviceEvent::Capabilities(_))
                | Output::HeartRate(_) => None,
                Output::Trainer(event) => Some(event.clone()),
            })
            .collect()
    }

    const TARGET: Command = Command::SetTargetPower { watts: 150 };

    #[test]
    fn a_release_ends_the_target_and_keeps_the_link() {
        let mut w = linked(SimConfig::default());
        w.advance(secs(5.0));
        for start in [5.0, 25.0] {
            let mut out = w.command(secs(start), SimDevice::Trainer, TARGET);
            out.extend(w.command(secs(start + 10.0), SimDevice::Trainer, Command::Release));
            // Nothing is taken while it is on its way.
            out.extend(w.command(secs(start + 10.0), SimDevice::Trainer, TARGET));
            out.extend(w.advance(secs(start + 20.0)));
            assert_eq!(
                trainer_events(&out),
                [
                    DeviceEvent::Status(Status::InControl),
                    DeviceEvent::Holding(Hold::Coming),
                    DeviceEvent::Holding(Hold::Power(150)),
                    DeviceEvent::Holding(Hold::Nothing),
                    DeviceEvent::Status(Status::Connected),
                    DeviceEvent::Released,
                ]
            );
            // Read all along.
            assert_eq!(trainer_readings(&out).len(), 40);
        }
        // Nothing to release: said at once.
        let out = w.command(secs(50.0), SimDevice::Trainer, Command::Release);
        assert_eq!(trainer_events(&out), [DeviceEvent::Released]);
    }

    #[test]
    fn a_release_not_confirmed_drops_the_link() {
        let mut w = linked(SimConfig::default());
        w.command(secs(0.0), SimDevice::Trainer, TARGET);
        w.put(secs(10.0), Fault::IgnoreCommands { count: 1 });
        let mut out = w.command(secs(10.0), SimDevice::Trainer, Command::Release);
        out.extend(w.advance(secs(12.9)));
        assert_eq!(trainer_events(&out), []);
        // The tries go on for longer than whoever sits on it waits for a word.
        let out = w.advance(secs(13.0));
        assert_eq!(trainer_events(&out), [DeviceEvent::Holding(Hold::Unsure)]);
        let out = w.advance(secs(30.0));
        assert_eq!(
            trainer_events(&out),
            [
                DeviceEvent::Refused {
                    request: Request::Release,
                    reason: Refusal::NoResponse,
                },
                DeviceEvent::Status(Status::Lost),
                DeviceEvent::Released,
                DeviceEvent::Status(Status::Reconnecting),
                DeviceEvent::Status(Status::Connected),
            ]
        );
    }

    /// On the next link it has control before it has answered anything.
    #[test]
    fn a_trainer_that_came_back_holds_nothing_only_once_it_has_said_so() {
        for confirms in [false, true] {
            let mut w = linked(SimConfig::default());
            w.command(secs(0.0), SimDevice::Trainer, TARGET);
            let duration = Duration::from_secs(5);
            w.put(
                secs(10.0),
                Fault::Disconnect {
                    device: SimDevice::Trainer,
                    duration,
                },
            );
            w.advance(secs(12.0));
            w.command(secs(12.0), SimDevice::Trainer, Command::Release);
            w.advance(secs(30.0));
            let count = if confirms { 0 } else { 100 };
            w.put(secs(30.0), Fault::IgnoreCommands { count });
            let mut out = w.command(secs(30.0), SimDevice::Trainer, Command::Stop);
            out.extend(w.command(secs(30.0), SimDevice::Trainer, Command::Release));
            out.extend(w.advance(secs(50.0)));
            let holds_nothing = Output::Trainer(DeviceEvent::Holding(Hold::Nothing));
            assert_eq!(out.contains(&holds_nothing), confirms, "{out:?}");
        }
    }

    #[test]
    fn control_can_be_refused() {
        let mut w = linked(SimConfig::default());
        w.put(secs(2.0), Fault::RefuseControl { refuse: true });
        let refused = DeviceEvent::Refused {
            request: Request::TakeControl,
            reason: Refusal::NotPermitted,
        };
        // Every command is a new attempt.
        for at in [2.0, 5.0] {
            let mut out = w.command(secs(at), SimDevice::Trainer, TARGET);
            out.extend(w.advance(secs(at + 2.0)));
            assert_eq!(trainer_events(&out), std::slice::from_ref(&refused));
        }
        w.put(secs(8.0), Fault::RefuseControl { refuse: false });
        let mut out = w.command(secs(8.0), SimDevice::Trainer, TARGET);
        out.extend(w.advance(secs(10.0)));
        assert_eq!(
            trainer_events(&out),
            [
                DeviceEvent::Status(Status::InControl),
                DeviceEvent::Holding(Hold::Coming),
                DeviceEvent::Holding(Hold::Power(150))
            ]
        );
    }

    #[test]
    fn a_trainer_that_is_not_there_says_so_and_joins_later() {
        let device = SimDevice::Trainer;
        for why in [Absence::NotSeen, Absence::NoAnswer] {
            let mut w =
                World::new(SimConfig::default().with(secs(0.0), Fault::Absent { device, why }));
            let mut out = w.open(secs(0.1), device);
            out.extend(w.advance(secs(60.0)));
            assert_eq!(
                trainer_events(&out),
                [
                    DeviceEvent::Status(Status::Connecting),
                    DeviceEvent::Absent(why)
                ]
            );
            assert_eq!(w.is_heard(device), why == Absence::NoAnswer);
            let mut out = w.put(secs(60.0), Fault::Present { device });
            out.extend(w.advance(secs(61.0)));
            assert_eq!(
                trainer_events(&out),
                [DeviceEvent::Status(Status::Connected)]
            );
        }
    }

    #[test]
    fn bluetooth_off_and_a_new_id_drop_the_links() {
        let mut w = linked(SimConfig::default());
        w.advance(secs(5.0));
        let out = w.put(secs(5.0), Fault::Adapter(AdapterState::Off));
        assert_eq!(
            out,
            [
                Output::Trainer(DeviceEvent::Status(Status::Lost)),
                Output::HeartRate(DeviceEvent::Status(Status::Lost))
            ]
        );
        assert!(w.advance(secs(60.0)).is_empty());
        w.put(secs(60.0), Fault::Adapter(AdapterState::On));
        let back = [
            DeviceEvent::Status(Status::Reconnecting),
            DeviceEvent::Status(Status::Connected),
        ];
        assert_eq!(trainer_events(&w.advance(secs(62.0))), back);

        let device = SimDevice::Trainer;
        let before = w.identity(device).unwrap().clone();
        w.put(secs(62.0), Fault::NewId { device });
        assert_eq!(trainer_events(&w.advance(secs(64.0))), back);
        let after = w.identity(device).unwrap();
        assert!(after.id != before.id && after.name == before.name);
    }
}
