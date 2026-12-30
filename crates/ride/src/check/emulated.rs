//! A simulated trainer for the check that speaks FTMS byte by byte, with a
//! rider on it. The bytes go through the code of a real ride: the device
//! task, the control point and the decoders of `takeapull-ble`.
//!
//! Power, cadence and their noise are those of `takeapull-sim`, a trainer like
//! the Cycplus T2. What the trainer makes of the control point is told here,
//! and so is what is wrong with it: its [`Habit`].

use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use takeapull_ble::gatt::{characteristic as ch, service, uuid16};
use takeapull_ble::memory::{Memory, Notify, Offered, Said};
use takeapull_core::device::{Command, DeviceEvent, Identity, Reading, ResistanceRange};
use takeapull_sim::{Fault, Output, SimConfig, SimDevice, World};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep, sleep_until};

/// How long the trainer takes to answer on its control point.
const ANSWERS_AFTER: Duration = Duration::from_millis(60);
/// How long one that lets itself be found again stays off the air after its
/// link was closed.
const BACK_AFTER: Duration = Duration::from_millis(1500);
/// A trainer that brakes far too hard: this many times what it was asked.
const FAR_TOO_HARD: u16 = 3;
/// One that always gives less: this share of what it was asked. It is further
/// away than the band of a ride, and closer than a check minds.
const LESS: f64 = 0.92;
/// How long after its first target one that goes away does so.
const GOES_AWAY_AFTER: Duration = Duration::from_secs(15);
/// What a wheel that runs on loses from one reading to the next, in km/h.
const RUNS_DOWN_KPH: f64 = 0.5;
/// A rider who shifts down does so above this cadence, and the wheel then turns
/// as it does at the other one.
const SHIFTS_ABOVE_RPM: f64 = 95.0;
const SHIFTS_TO_RPM: f64 = 85.0;
/// The drag of a rider on a flat road, in W for each (m/s)^3.
const DRAG: f64 = 0.2;
/// How long one that comes back by itself is away.
pub(super) const AWAY_FOR: Duration = Duration::from_secs(5);

/// What the simulated trainer is like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Habit {
    /// It does what it is asked, like the Cycplus T2.
    Good,
    /// It says yes to every target and does not follow.
    NeverFollows,
    /// The same, and its rider finds a brake for every target that gives the
    /// watts: at the usual cadence it looks as if it followed.
    RiderMatches,
    /// The same, and to turn the pedals faster the rider shifts down: watts and
    /// wheel stay as they were.
    ShiftsDown,
    /// It holds its targets, and its speed is not that of a wheel: it computes
    /// what a rider on a flat road would do with these watts.
    ComputedSpeed,
    /// It answers "not supported" to every target.
    NotSupported,
    /// It does not answer on its control point.
    NeverAnswers,
    /// It has no Fitness Machine service, only Cycling Power.
    PowerOnly,
    /// It sends no power.
    NoPower,
    /// Its readings have no cadence.
    NoCadence,
    /// It sends a cadence of 0, whatever the pedals do.
    CadenceAtZero,
    /// Its readings have neither a cadence nor a speed.
    NoRhythm,
    /// It sends nothing while the pedals stand still.
    SilentWhenStill,
    /// Its wheel runs on for half a minute after the pedals, and its cadence
    /// comes in messages of its own.
    WheelRunsOn,
    /// It states a power range of 0 to 0 W.
    RangeOfZero,
    /// It states that 200 W is the least it can be asked for.
    RangeTooHigh,
    /// Once the app has dropped the link, it is not found again.
    StaysAway,
    /// It goes away in the middle of a target and does not come back.
    GoesAway,
    /// It goes away in the middle of a target, once, and still brakes for it
    /// when it comes back.
    ComesBack,
    /// The same, but another app has it by then: it refuses control.
    TakenOver,
    /// The same, but it does not answer any more.
    ComesBackSilent,
    /// It never lets itself be linked.
    NoLink,
    /// It takes targets, and answers neither stop nor reset.
    KeepsTheLoad,
    /// It confirms every stop, and never answers a reset.
    SilentReset,
    /// It brakes three times as hard as it is asked.
    Overshoots,
    /// It always gives some per cent less than it is asked.
    GivesLess,
    /// Once the pedals have stood still it does not brake again, until it is told
    /// a target anew.
    StaysOff,
}

impl Habit {
    pub const ALL: [Self; 27] = [
        Self::Good,
        Self::NeverFollows,
        Self::RiderMatches,
        Self::ShiftsDown,
        Self::ComputedSpeed,
        Self::NotSupported,
        Self::NeverAnswers,
        Self::PowerOnly,
        Self::NoPower,
        Self::NoCadence,
        Self::CadenceAtZero,
        Self::NoRhythm,
        Self::SilentWhenStill,
        Self::WheelRunsOn,
        Self::RangeOfZero,
        Self::RangeTooHigh,
        Self::StaysAway,
        Self::GoesAway,
        Self::ComesBack,
        Self::TakenOver,
        Self::ComesBackSilent,
        Self::NoLink,
        Self::KeepsTheLoad,
        Self::SilentReset,
        Self::Overshoots,
        Self::GivesLess,
        Self::StaysOff,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::NeverFollows => "never-follows",
            Self::RiderMatches => "rider-matches",
            Self::ShiftsDown => "shifts-down",
            Self::ComputedSpeed => "computed-speed",
            Self::NotSupported => "not-supported",
            Self::NeverAnswers => "never-answers",
            Self::PowerOnly => "power-only",
            Self::NoPower => "no-power",
            Self::NoCadence => "no-cadence",
            Self::CadenceAtZero => "cadence-at-zero",
            Self::NoRhythm => "no-rhythm",
            Self::SilentWhenStill => "silent-when-still",
            Self::WheelRunsOn => "wheel-runs-on",
            Self::RangeOfZero => "range-of-zero",
            Self::RangeTooHigh => "range-too-high",
            Self::StaysAway => "stays-away",
            Self::GoesAway => "goes-away",
            Self::ComesBack => "comes-back",
            Self::TakenOver => "taken-over",
            Self::ComesBackSilent => "comes-back-silent",
            Self::NoLink => "no-link",
            Self::KeepsTheLoad => "keeps-the-load",
            Self::SilentReset => "silent-reset",
            Self::Overshoots => "overshoots",
            Self::GivesLess => "gives-less",
            Self::StaysOff => "stays-off",
        }
    }
}

impl fmt::Display for Habit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Habit {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut all = Self::ALL.into_iter();
        all.find(|own| own.name() == text).ok_or_else(|| {
            let names = Self::ALL.map(Self::name);
            format!("no such trainer; there are {}", names.join(", "))
        })
    }
}

/// What has been done to a simulated trainer.
#[derive(Debug, Clone, Default)]
pub struct Log {
    /// Every value written to its control point.
    pub wrote: Vec<Vec<u8>>,
    /// Every characteristic whose value was read.
    pub read: Vec<u16>,
    pub subscribed: Vec<u16>,
    /// How many messages of Indoor Bike Data have gone out.
    pub sent: u32,
    /// The target it brakes for now, as it was asked, linked or not.
    pub load_w: Option<u16>,
    pub links: u32,
    /// Links that the app has and has not closed, also one that went by itself,
    /// and the most of them at one time.
    pub open: u32,
    pub most_open: u32,
    /// It takes what is written to its control point, but neither does nor answers
    /// it, and goes on braking.
    pub is_deaf: bool,
}

/// A link that goes by itself.
#[derive(Debug, Clone, Copy)]
struct Loss {
    /// How long the trainer is away; `None`: for good.
    away: Option<Duration>,
    /// Not at once, but when the next target has reached the trainer and
    /// before it can answer.
    before_the_answer: bool,
}

/// A running simulated trainer and its rider.
pub struct Emulated {
    memory: Memory,
    log: LogHandle,
    pedals: watch::Sender<f64>,
}

/// What a trainer says of its make.
#[derive(Debug, Clone)]
pub struct Texts {
    /// What it calls itself on the air.
    pub name: String,
    /// Values of the Device Information Service, by characteristic.
    pub information: Vec<(u16, String)>,
}

impl Default for Texts {
    fn default() -> Self {
        let own = |short, text: &str| (short, text.to_string());
        Self {
            name: "Simulator 04711".into(),
            information: vec![
                own(ch::MANUFACTURER_NAME, "Take a Pull"),
                own(ch::MODEL_NUMBER, "Simulator"),
                own(ch::FIRMWARE_REVISION, "1.0"),
                own(ch::HARDWARE_REVISION, "1"),
                own(ch::SERIAL_NUMBER, "SIM-000004711"),
            ],
        }
    }
}

impl Emulated {
    /// Starts it on tokio's clock. `seed` seeds the noise of its power.
    pub fn start(habit: Habit, texts: Texts, seed: u64) -> Self {
        let sends = match habit {
            Habit::NoCadence => Sends::Speed,
            Habit::NoRhythm => Sends::Neither,
            _ => Sends::Both,
        };
        Self::sending(sends, habit, texts, seed)
    }

    /// The same for one that leaves something out, whatever its habit is.
    pub(super) fn sending(sends: Sends, habit: Habit, texts: Texts, seed: u64) -> Self {
        let (said, heard) = mpsc::unbounded_channel();
        let (on_air, is_on_air) = watch::channel(habit != Habit::NoLink);
        let (pedals, turns) = watch::channel(0.0);
        let log = Arc::new(Mutex::new(Log::default()));
        let (lose, losses) = mpsc::unbounded_channel();
        let (says, sayings) = mpsc::unbounded_channel();
        let mut characteristics = characteristics(habit);
        let information = texts.information.into_iter();
        characteristics.extend(information.map(|(short, text)| Offered {
            short,
            value: Some(text.into_bytes()),
            ..Offered::default()
        }));
        let own = [service::DEVICE_INFORMATION, service::CYCLING_POWER];
        let machine = (habit != Habit::PowerOnly).then_some(service::FITNESS_MACHINE);
        let services = machine.into_iter().chain(own).map(uuid16).collect();
        let memory = Memory {
            identity: Identity {
                id: "simulated".into(),
                name: Some(texts.name),
            },
            services,
            characteristics,
            on_air: is_on_air,
            said,
            blocks: None,
            silent: watch::Sender::new(false),
            mute_over: None,
            rests_until: watch::Sender::default(),
        };
        let mut world = World::new(SimConfig {
            seed,
            heart_rate: false,
            cadence_rpm: 0.0,
            // Any brake that a gear can make of it.
            resistance_range: Some(ResistanceRange {
                min: 0.0,
                max: 10.0,
                step: 0.001,
            }),
            ..SimConfig::default()
        });
        world.open(Duration::ZERO, SimDevice::Trainer);
        let machine = Machine {
            habit,
            sends,
            world,
            begun: Instant::now(),
            log: log.clone(),
            on_air,
            notify: None,
            subscribed: Vec::new(),
            asked_at: None,
            has_gone: false,
            goes_at_target: None,
            stays_away: matches!(habit, Habit::StaysAway | Habit::GoesAway),
            back: None,
            wheel_kph: 0.0,
            gear: 1.0,
            crank: (0.0, 0),
            last_reading: None,
        };
        tokio::spawn(machine.run(heard, turns, losses, sayings));
        Self {
            memory,
            log: LogHandle { log, lose, says },
            pedals,
        }
    }

    /// The way to it for a trainer task.
    pub fn memory(&self) -> Memory {
        self.memory.clone()
    }

    /// The rider turns the pedals at this cadence from now on.
    pub fn pedal(&self, rpm: f64) {
        self.pedals.send_if_modified(|own| {
            let changed = *own != rpm;
            *own = rpm;
            changed
        });
    }

    /// What is done to it, also once a check has taken it over.
    pub fn log_handle(&self) -> LogHandle {
        self.log.clone()
    }
}

/// The way to the [`Log`] of a simulated trainer, and to its link.
#[derive(Debug, Clone)]
pub struct LogHandle {
    log: Arc<Mutex<Log>>,
    lose: mpsc::UnboundedSender<Loss>,
    says: mpsc::UnboundedSender<Vec<u8>>,
}

impl LogHandle {
    pub fn read(&self) -> Log {
        lock(&self.log).clone()
    }

    /// From now on: see [`Log::is_deaf`].
    pub fn deafen(&self, is_deaf: bool) {
        lock(&self.log).is_deaf = is_deaf;
    }

    /// The link goes now, and the trainer goes on braking for its target. It
    /// is there again after `away`, or never.
    pub fn lose(&self, away: Option<Duration>) {
        let before_the_answer = false;
        let _ = self.lose.send(Loss {
            away,
            before_the_answer,
        });
    }

    /// The same once the next target has reached the trainer, before it can
    /// answer.
    pub fn lose_before_the_answer(&self, away: Option<Duration>) {
        let before_the_answer = true;
        let _ = self.lose.send(Loss {
            away,
            before_the_answer,
        });
    }

    /// It says this of itself, as a value of the Fitness Machine Status, and goes
    /// on braking for its target.
    pub fn say(&self, status: &[u8]) {
        let _ = self.says.send(status.to_vec());
    }
}

/// What the readings have of the rhythm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sends {
    Both,
    /// No cadence.
    Speed,
    Neither,
}

fn lock(log: &Mutex<Log>) -> MutexGuard<'_, Log> {
    log.lock().unwrap_or_else(|e| e.into_inner())
}

fn characteristics(habit: Habit) -> Vec<Offered> {
    let read = |short, value: &[u8]| Offered {
        short,
        value: Some(value.to_vec()),
        ..Offered::default()
    };
    let notify = |short| Offered {
        short,
        notify: true,
        ..Offered::default()
    };
    if habit == Habit::PowerOnly {
        return vec![notify(ch::CYCLING_POWER_MEASUREMENT)];
    }
    // Range and features as the Cycplus T2 states them.
    let range: [u8; 6] = match habit {
        Habit::RangeOfZero => [0; 6],
        Habit::RangeTooHigh => [200, 0, 0xD0, 0x07, 1, 0],
        _ => [0, 0, 0xD0, 0x07, 1, 0],
    };
    vec![
        read(
            ch::FITNESS_MACHINE_FEATURE,
            &[0x82, 0x40, 0, 0, 0x0C, 0x60, 0, 0],
        ),
        read(ch::SUPPORTED_POWER_RANGE, &range),
        read(ch::SUPPORTED_RESISTANCE_LEVEL_RANGE, &[1, 0, 0x0A, 0, 1, 0]),
        notify(ch::INDOOR_BIKE_DATA),
        notify(ch::FITNESS_MACHINE_STATUS),
        notify(ch::CYCLING_POWER_MEASUREMENT),
        Offered {
            write: true,
            ..notify(ch::FITNESS_MACHINE_CONTROL_POINT)
        },
    ]
}

/// How fast a rider is on a flat road.
fn road_kph(power_w: i32) -> f64 {
    (f64::from(power_w.max(0)) / DRAG).cbrt() * 3.6
}

struct Machine {
    habit: Habit,
    sends: Sends,
    world: World,
    /// When model time began.
    begun: Instant,
    log: Arc<Mutex<Log>>,
    on_air: watch::Sender<bool>,
    /// The link that is up.
    notify: Option<Notify>,
    subscribed: Vec<u16>,
    /// When it was first asked for a target.
    asked_at: Option<Instant>,
    /// It went away by itself.
    has_gone: bool,
    /// It goes when the next target comes: for how long.
    goes_at_target: Option<Option<Duration>>,
    /// Once its link is closed it is not on the air again by itself.
    stays_away: bool,
    /// When it is there again, and what waits for that.
    back: Option<(Instant, AbortHandle)>,
    /// The speed of a wheel that runs on.
    wheel_kph: f64,
    /// How often the pedals turn for one turn in the gear at the start.
    gear: f64,
    /// Turns of the crank so far, and the time of the last whole one in
    /// 1/1024 s.
    crank: (f64, u16),
    last_reading: Option<Instant>,
}

impl Machine {
    async fn run(
        mut self,
        mut heard: mpsc::UnboundedReceiver<Said>,
        mut turns: watch::Receiver<f64>,
        mut losses: mpsc::UnboundedReceiver<Loss>,
        mut sayings: mpsc::UnboundedReceiver<Vec<u8>>,
    ) {
        loop {
            let wake = self.begun + self.world.next_wake();
            tokio::select! {
                said = heard.recv() => match said {
                    Some(said) => self.hear(said).await,
                    None => return,
                },
                Some(loss) = losses.recv() => match loss.before_the_answer {
                    true => self.goes_at_target = Some(loss.away),
                    false => self.go(loss.away),
                },
                Some(status) = sayings.recv() => {
                    self.notify(ch::FITNESS_MACHINE_STATUS, status);
                }
                Ok(()) = turns.changed() => {
                    let rpm = *turns.borrow_and_update();
                    let shifts = self.habit == Habit::ShiftsDown && rpm > SHIFTS_ABOVE_RPM;
                    self.gear = if shifts { rpm / SHIFTS_TO_RPM } else { 1.0 };
                    let now = self.now();
                    let rpm = rpm / self.gear;
                    let outputs = self.world.put(now, Fault::Cadence { rpm });
                    self.send(outputs);
                    if self.habit == Habit::StaysOff && rpm <= 0.0 {
                        lock(&self.log).load_w = None;
                        self.command(Command::Release);
                    }
                }
                () = sleep_until(wake) => {
                    let now = self.now();
                    let outputs = self.world.advance(now);
                    self.send(outputs);
                }
            }
            let gone = |at: Instant| at.elapsed() >= GOES_AWAY_AFTER;
            let comes_back = matches!(
                self.habit,
                Habit::ComesBack | Habit::TakenOver | Habit::ComesBackSilent
            );
            let goes = comes_back || self.habit == Habit::GoesAway;
            if goes && !self.has_gone && self.asked_at.is_some_and(gone) {
                self.has_gone = true;
                self.go(comes_back.then_some(AWAY_FOR));
            }
        }
    }

    /// The link goes, and the brake stays as it is.
    fn go(&mut self, away: Option<Duration>) {
        self.on_air.send_replace(false);
        self.notify = None;
        self.stays_off_air();
        match away {
            Some(away) => self.back_on_air(Instant::now() + away),
            None => self.stays_away = true,
        }
    }

    /// Model time now.
    fn now(&self) -> Duration {
        self.begun.elapsed().max(self.world.now())
    }

    fn back_on_air(&mut self, at: Instant) {
        self.stays_off_air();
        let on_air = self.on_air.clone();
        let waits = tokio::spawn(async move {
            sleep_until(at).await;
            on_air.send_replace(true);
        });
        self.back = Some((at, waits.abort_handle()));
    }

    fn stays_off_air(&mut self) {
        if let Some((_, waits)) = self.back.take() {
            waits.abort();
        }
    }

    fn command(&mut self, command: Command) {
        let now = self.now();
        let outputs = self.world.command(now, SimDevice::Trainer, command);
        self.send(outputs);
    }

    async fn hear(&mut self, said: Said) {
        match said {
            Said::Linked(notify) => {
                self.notify = Some(notify);
                self.subscribed.clear();
                let mut log = lock(&self.log);
                log.links += 1;
                log.open += 1;
                log.most_open = log.most_open.max(log.open);
            }
            Said::Unlinked => {
                lock(&self.log).open -= 1;
                // What it brakes for it goes on braking for: the worst case.
                self.notify = None;
                self.on_air.send_replace(false);
                if !self.stays_away {
                    // One that is away for longer does not come back sooner
                    // because the app has closed its end as well.
                    let at = Instant::now() + BACK_AFTER;
                    let away = self.back.as_ref().map(|(at, _)| *at);
                    self.back_on_air(away.map_or(at, |own| own.max(at)));
                }
            }
            Said::Read(short) => lock(&self.log).read.push(short),
            Said::Subscribed(short) => {
                self.subscribed.push(short);
                lock(&self.log).subscribed.push(short);
            }
            Said::Wrote(value) => {
                lock(&self.log).wrote.push(value.clone());
                self.wrote(&value).await;
            }
        }
    }

    /// The control point, as FTMS describes it.
    async fn wrote(&mut self, value: &[u8]) {
        const SUCCESS: u8 = 0x01;
        const NOT_SUPPORTED: u8 = 0x02;
        const FAILED: u8 = 0x04;
        let op_code = value[0];
        let lets_go = matches!(op_code, 0x01 | 0x08);
        if self.habit == Habit::NeverAnswers
            || self.habit == Habit::KeepsTheLoad && lets_go
            || self.habit == Habit::SilentReset && op_code == 0x01
            || self.habit == Habit::ComesBackSilent && self.has_gone
            || lock(&self.log).is_deaf
        {
            return;
        }
        let result = match *value {
            _ if self.habit == Habit::TakenOver && self.has_gone => FAILED,
            [0x05, ..] if self.habit == Habit::NotSupported => NOT_SUPPORTED,
            [0x05, low, high] => {
                let watts = u16::from_le_bytes([low, high]);
                self.asked_at.get_or_insert_with(Instant::now);
                lock(&self.log).load_w = Some(watts);
                match self.habit {
                    Habit::NeverFollows => {}
                    // The brake that gives these watts at the usual cadence.
                    Habit::RiderMatches | Habit::ShiftsDown => {
                        self.command(Command::SetResistance {
                            level: (f64::from(watts) - 30.0) / 250.0,
                        })
                    }
                    Habit::Overshoots => self.command(Command::SetTargetPower {
                        watts: watts * FAR_TOO_HARD,
                    }),
                    Habit::GivesLess => self.command(Command::SetTargetPower {
                        watts: (f64::from(watts) * LESS).round() as u16,
                    }),
                    _ => self.command(Command::SetTargetPower { watts }),
                }
                SUCCESS
            }
            [0x00] => SUCCESS,
            [0x07] => {
                self.command(Command::Start);
                SUCCESS
            }
            [0x08, _] => {
                lock(&self.log).load_w = None;
                self.command(Command::Stop);
                SUCCESS
            }
            [0x01] => {
                lock(&self.log).load_w = None;
                self.command(Command::Release);
                SUCCESS
            }
            _ => NOT_SUPPORTED,
        };
        if op_code == 0x05
            && let Some(away) = self.goes_at_target.take()
        {
            return self.go(away);
        }
        sleep(ANSWERS_AFTER).await;
        let answer = vec![0x80, op_code, result];
        self.notify(ch::FITNESS_MACHINE_CONTROL_POINT, answer);
    }

    fn notify(&self, short: u16, value: Vec<u8>) {
        if let Some(notify) = &self.notify
            && self.subscribed.contains(&short)
            && notify.send((short, value)).is_ok()
            && short == ch::INDOOR_BIKE_DATA
        {
            lock(&self.log).sent += 1;
        }
    }

    fn send(&mut self, outputs: Vec<Output>) {
        for output in outputs {
            if let Output::Trainer(DeviceEvent::Reading(reading)) = output {
                self.reading(&reading);
            }
        }
    }

    /// One message of Indoor Bike Data: a flag says that there is no speed, and
    /// others that there are cadence and power.
    fn bike_data(&self, speed_kph: Option<f64>, cadence_rpm: Option<f64>, power_w: Option<i16>) {
        let mut flags: u16 = 0;
        let mut rest = Vec::new();
        match speed_kph {
            Some(kph) => rest.extend(((kph * 100.0) as u16).to_le_bytes()),
            None => flags |= 1,
        }
        if let Some(rpm) = cadence_rpm {
            flags |= 1 << 2;
            rest.extend(((rpm * 2.0) as u16).to_le_bytes());
        }
        if let Some(watts) = power_w {
            flags |= 1 << 6;
            rest.extend(watts.to_le_bytes());
        }
        let value = [flags.to_le_bytes().to_vec(), rest].concat();
        self.notify(ch::INDOOR_BIKE_DATA, value);
    }

    fn reading(&mut self, reading: &Reading) {
        let now = Instant::now();
        let passed = self
            .last_reading
            .replace(now)
            .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f64());
        let rpm = reading.cadence_rpm.unwrap_or_default() * self.gear;
        if self.habit == Habit::SilentWhenStill && rpm <= 0.0 {
            return;
        }
        let power = reading.power_w.unwrap_or_default() as i16;
        let power = (self.habit != Habit::NoPower).then_some(power);
        let turned_kph = reading.speed_kph.unwrap_or_default();
        self.wheel_kph = match self.habit {
            Habit::WheelRunsOn => turned_kph.max(self.wheel_kph - RUNS_DOWN_KPH),
            Habit::ComputedSpeed => road_kph(reading.power_w.unwrap_or_default()),
            _ => turned_kph,
        };
        let cadence = (self.sends == Sends::Both).then_some(match self.habit {
            Habit::CadenceAtZero => 0.0,
            _ => rpm,
        });
        let speed = (self.sends != Sends::Neither).then_some(self.wheel_kph);
        if self.habit == Habit::WheelRunsOn {
            self.bike_data(None, cadence, None);
            self.bike_data(speed, None, power);
        } else {
            self.bike_data(speed, cadence, power);
        }
        let power = power.unwrap_or_default();

        let (turns, _) = self.crank;
        let now_turned = turns + rpm / 60.0 * passed;
        if now_turned.floor() > turns.floor() {
            let ms = now.saturating_duration_since(self.begun).as_millis();
            self.crank.1 = (ms * 1024 / 1000) as u16;
        }
        self.crank.0 = now_turned;
        let mut value = vec![0x20, 0x00];
        value.extend(power.to_le_bytes());
        value.extend((self.crank.0 as u16).to_le_bytes());
        value.extend(self.crank.1.to_le_bytes());
        self.notify(ch::CYCLING_POWER_MEASUREMENT, value);
    }
}
