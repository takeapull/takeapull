//! The engine as a state machine with no I/O.
//!
//! [`Engine::handle`] takes one [`Input`] at a time, with the time it
//! happened, and returns commands for the trainer and events for clients.
//! Time is a [`Duration`] since any fixed origin, so tests drive the engine
//! by hand and a driver can run it on a sped-up clock.
//!
//! ## Clocks
//!
//! The session clock starts at the first pedal stroke after
//! [`UserCommand::Start`] and runs to the end, pauses included: session
//! second `n` is `[n, n + 1)` from that start, and becomes stream row `n`.
//! The workout clock counts the workout seconds played: it moves one second
//! with every session second outside a pause, and jumps on a skip. Each
//! session second is decided as it begins: which workout second it plays,
//! or whether it is paused, and the target that goes with it. A pause, a
//! skip or an intensity change in the middle of a second takes effect on
//! the trainer at once, and in the recording from the next second.
//!
//! ## ERG
//!
//! The target of a workout second comes from [`Workout::target_w_at`], so a
//! ramp moves one second at a time. A target is rounded to whole watts,
//! limited to the trainer's range and to the safety cap, and sent only when
//! it changes; the device handles control, retries and reconnects. In a
//! pause the trainer holds half the target, so pedalling can start again,
//! and after it the target comes back over [`EASE_S`] seconds. A step without
//! a power target turns ERG off and sets the lowest resistance. A trainer that
//! takes no resistance level would go on holding the last target, so it gets the
//! lowest power it takes instead.
//!
//! A brake takes seconds to reach a higher target, and with a short effort most
//! of it would be over by then. So the trainer is asked for the target of the
//! next step [`LEAD_S`] before it begins, if that is higher. It is told
//! so and nothing else changes: the target of these seconds, in the recording
//! and for clients, is still that of their own step. A lower one comes with its
//! step, because nobody's rest begins early and brakes let go faster.
//!
//! A trainer that refuses its target is asked again with the next second, and
//! from then on at growing intervals of up to ten seconds, until it holds one. A
//! new step, another intensity and a pause are asked for at once. That it
//! refuses is an event once, and again only after it has held a target.
//!
//! A target makes a brake pull the harder the slower the pedals turn, so
//! none of the workout is sent while the engine waits for the first stroke:
//! the trainer then holds the lowest power it takes, [`WAITING_W`] or the
//! lower end of its range. That is a target like any other to it, so it is
//! in control and in ERG mode by the first stroke, and one that refuses has
//! said so before the ride. From the first stroke on the target comes as
//! after a pause.
//!
//! What the workout asks for and what the trainer holds are two things: a
//! trainer that refuses control, or has given it to another app, holds
//! nothing. Only what the device confirms ([`DeviceEvent::Holding`]) counts
//! as held.
//!
//! ## Pauses
//!
//! Whether the pedals turn is told by the cadence, the power and the speed
//! together, as a trainer may be late with its cadence: see `Legs`.
//!
//! A pause for want of pedalling ends with the next pedal stroke. One made
//! by hand ends by hand, and by pedalling once the pedals have stood still
//! for [`PEDAL_TIMEOUT`] in it: a rider who gets off and on again does not
//! have to press anything.

use std::time::Duration;

use takeapull_core::device::{
    Capabilities, Command, DeviceEvent, Hold, Notice, Reading, Refusal, Request, Status,
};
use takeapull_core::metrics::Power3s;
use takeapull_core::session::{
    Background, CadenceSource, EndReason, Event, PauseCause, PowerSource, RrRow, Sample, Sensor,
    Session, SessionSink, SessionTotals, Setup, Source, StartTime,
};
use takeapull_core::workout::{Position, Scaling, StepCursor, Workout, WorkoutError};

use crate::event::{CommandRefusal, EngineEvent, EventKind, RideState, RideSummary, UserCommand};
use crate::legs::{Legs, Said};
use crate::view::{DeviceView, ErgView, Metrics, ResumeBy, Snapshot, StepView};

/// No pedalling for this long pauses the ride, and lets pedalling end a pause
/// made by hand.
pub const PEDAL_TIMEOUT: Duration = Duration::from_secs(3);
/// A connected device that sends nothing for this long has dropped.
pub const SENSOR_TIMEOUT: Duration = Duration::from_secs(5);
/// A reading this old still stands in for a second without one, and still
/// shows.
pub const READING_HOLD: Duration = Duration::from_secs(2);
/// The longest pause before a trainer that refuses its target, or control, is
/// asked again.
const MAX_QUIET: Duration = Duration::from_secs(10);
/// Seconds over which the target comes at the start, and back after a pause.
pub const EASE_S: u32 = 5;
/// Seconds before a step with a higher target in which the trainer is asked for
/// it. On the simulator a quick brake, as measured on a T2, then has 82 % of the
/// rise in the first second of the step, and 20 % without it. With 2 s it would
/// have as much in the last second of the rest. A slow brake has 86 % in the
/// third second, and 44 % without it.
pub const LEAD_S: u32 = 1;
/// The power asked for before the first pedal stroke, limited to the
/// trainer's range like every target.
pub const WAITING_W: u16 = 0;
/// Share of the target held during a pause, and where easing starts.
pub const PAUSE_SHARE: f64 = 0.5;
/// Cadence under a power target below this, for [`STALL_S`] seconds in a
/// row, is a stall.
pub const STALL_RPM: f64 = 40.0;
pub const STALL_S: u32 = 3;
/// After a stall, cadence has to come back to this before another counts.
pub const STALL_REARM_RPM: f64 = 60.0;
/// Riding seconds after the start, a resume or the start of a step in which
/// low cadence is not counted towards a stall: the rider is getting the
/// legs going, or the trainer is settling on a new target.
pub const STALL_GRACE_S: u32 = 10;
/// Limits of intensity scaling, in percent.
pub const MIN_INTENSITY_PCT: u32 = 50;
pub const MAX_INTENSITY_PCT: u32 = 150;

/// What to ride.
#[derive(Debug, Clone, PartialEq)]
pub struct RideConfig {
    pub workout: Workout,
    /// FTP and the intensity scaling chosen before the start.
    pub scaling: Scaling,
    /// No target above this is sent, whatever the workout and the intensity
    /// scaling say.
    pub max_target_w: Option<u16>,
    pub session_id: String,
    pub source: Source,
    pub setup: Setup,
    pub background: Background,
    /// Whether a heart-rate sensor is part of the ride.
    pub heart_rate: bool,
}

/// Reads the wall clock when the session starts.
pub type WallClock = Box<dyn FnMut() -> StartTime + Send>;

/// The local wall clock.
pub fn system_clock() -> WallClock {
    use chrono::{Datelike, Timelike};
    Box::new(|| {
        let now = chrono::Local::now();
        StartTime {
            started_at: now
                .with_timezone(&chrono::Utc)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
            date: now.format("%Y-%m-%d").to_string(),
            weekday: u8::try_from(now.weekday().number_from_monday()).unwrap_or(1),
            local_hour: u8::try_from(now.hour()).unwrap_or(0),
        }
    })
}

/// What happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    User(UserCommand),
    Trainer(DeviceEvent),
    HeartRate(DeviceEvent),
    /// Time passed; see [`Engine::next_deadline`].
    Tick,
    /// The computer slept: for `length` nothing was measured. The engine's
    /// own clock went on by `counted` of it, all of it or next to nothing.
    /// To be told before the first input after it.
    ClockGap {
        length: Duration,
        counted: Duration,
    },
}

/// What to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// Send to the trainer.
    Trainer(Command),
    /// Tell the clients.
    Event(EngineEvent),
}

/// Readings of one quantity: those of the second in progress, and the
/// last one.
#[derive(Debug, Clone, Copy, Default)]
struct Channel {
    sum: f64,
    count: u32,
    last: Option<(Duration, f64)>,
}

impl Channel {
    fn add(&mut self, now: Duration, value: f64) {
        if value.is_finite() {
            self.sum += value;
            self.count += 1;
            self.last = Some((now, value));
        }
    }

    /// The last reading, if it is recent.
    fn fresh(&self, now: Duration) -> Option<f64> {
        self.last
            .filter(|(at, _)| now.saturating_sub(*at) <= READING_HOLD)
            .map(|(_, v)| v)
    }

    /// The value of the second that ends at `now`, and a fresh start for
    /// the next. `count` says before that how many readings made it.
    fn take(&mut self, now: Duration) -> Option<f64> {
        let value = if self.count > 0 {
            Some(self.sum / f64::from(self.count))
        } else {
            self.fresh(now)
        };
        self.sum = 0.0;
        self.count = 0;
        value
    }

    fn clear_second(&mut self) {
        self.sum = 0.0;
        self.count = 0;
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Track {
    status: Option<Status>,
    last_reading: Option<Duration>,
    /// When the link last came up: a device silent since then for long
    /// enough drops, not one that has only just joined. In a session,
    /// `None` until the device joins it.
    linked_at: Option<Duration>,
    /// Session second of the drop, while dropped.
    dropped_at: Option<u32>,
}

impl Track {
    fn linked(&self) -> bool {
        matches!(self.status, Some(Status::Connected | Status::InControl))
    }

    fn set_status(&mut self, now: Duration, status: Status) {
        let was_linked = self.linked();
        self.status = Some(status);
        if self.linked() && !was_linked {
            self.linked_at = Some(now);
        }
    }

    /// The session starts. A device that is not there now joins it with its
    /// next link, and has not dropped before that.
    fn begin(&mut self) {
        if !self.linked() {
            self.linked_at = None;
            self.last_reading = None;
        }
    }

    /// It has been part of the session.
    fn joined(&self) -> bool {
        self.linked_at.is_some() || self.last_reading.is_some()
    }

    /// Since when it has been silent, in a session started at `start`.
    fn silent_since(&self, start: Duration) -> Duration {
        [self.last_reading, self.linked_at]
            .into_iter()
            .flatten()
            .fold(start, Duration::max)
    }

    fn view(&self) -> DeviceView {
        DeviceView {
            status: self.status,
            dropped: self.dropped_at.is_some(),
        }
    }
}

/// The second in progress, as it began.
#[derive(Debug, Clone, Copy, Default)]
struct Plan {
    step_index: Option<u32>,
    target_w: Option<u16>,
    paused: bool,
    /// The trainer has held a power target of ours all through it.
    held: bool,
}

/// The workout engine. See the module documentation.
pub struct Engine<S> {
    workout: Workout,
    duration_s: u32,
    ftp_w: u32,
    max_target_w: Option<u16>,
    sink: S,
    clock: WallClock,
    /// Of the input under way.
    now: Duration,
    session: Session,
    totals: SessionTotals,
    sink_failed: bool,

    state: RideState,
    /// Engine time of session second 0.
    start_at: Option<Duration>,
    /// The session second in progress.
    second: u32,
    /// The next workout second to play.
    workout_s: u32,
    /// The step the workout is in, so that finding a second does not walk
    /// the steps from the first.
    cursor: StepCursor,
    /// The workout second played in the session second in progress, unless
    /// a pause or a skip came since.
    playing: Option<u32>,
    plan: Plan,
    announced_step: Option<usize>,
    intensity_pct: u32,
    /// Share of the target sent: below 1 in a pause and while easing.
    factor: f64,
    ease_left: u32,
    /// First paused session second of the pause under way.
    pause_since: u32,
    /// Since when the pedals have stood still in the pause under way.
    still_since: Option<Duration>,

    capabilities: Option<Capabilities>,
    /// What the trainer was last told.
    sent: Option<Command>,
    /// It has refused a resistance level.
    refuses_resistance: bool,
    /// So many times in a row it has refused control or a power target, and
    /// until when it is asked for no other.
    refused: u32,
    quiet_until: Duration,
    /// What it has refused since it held a target last, as far as that was told.
    told: Vec<Request>,
    /// The workout asks for a power target.
    erg_on: bool,
    /// The power target it asks for now, as sent.
    target_w: Option<u16>,
    /// What the trainer holds, as it says itself.
    holding: Hold,
    /// Why it did not take control or the last power target, until it holds one or
    /// its link goes.
    refusal: Option<Refusal>,
    clamping: bool,
    stall_run: u32,
    stall_armed: bool,
    /// Riding seconds of stall grace left; see [`STALL_GRACE_S`].
    stall_grace: u32,

    trainer: Track,
    heart_rate: Option<Track>,
    power: Channel,
    cadence: Channel,
    speed: Channel,
    hr: Channel,
    /// 3-second power over the rows recorded: what the `Second` event and
    /// the snapshot both show.
    power_3s: Power3s,
    /// The step and the target of the last second.
    shown: (Option<u32>, Option<u16>),
    legs: Legs,
}

fn secs(s: u32) -> Duration {
    Duration::from_secs(u64::from(s))
}

impl<S: SessionSink> Engine<S> {
    /// An engine ready to start. Fails if the workout cannot be played.
    pub fn new(config: RideConfig, sink: S, clock: WallClock) -> Result<Self, WorkoutError> {
        config.workout.validate()?;
        let mut session = Session::starting(
            config.session_id,
            &config.workout,
            config.scaling,
            config.source,
            config.setup,
        );
        session.background = config.background;
        session.target_lead_s = LEAD_S;
        Ok(Self {
            duration_s: config.workout.duration_s(),
            workout: config.workout,
            ftp_w: config.scaling.ftp_w,
            max_target_w: config.max_target_w,
            sink,
            clock,
            now: Duration::ZERO,
            session,
            totals: SessionTotals::for_ftp(config.scaling.ftp_w),
            sink_failed: false,
            state: RideState::Ready,
            start_at: None,
            second: 0,
            workout_s: 0,
            cursor: StepCursor::new(),
            playing: None,
            plan: Plan::default(),
            announced_step: None,
            intensity_pct: config
                .scaling
                .intensity_scale_pct
                .clamp(MIN_INTENSITY_PCT, MAX_INTENSITY_PCT),
            factor: 1.0,
            ease_left: 0,
            pause_since: 0,
            still_since: None,
            capabilities: None,
            sent: None,
            refuses_resistance: false,
            refused: 0,
            quiet_until: Duration::ZERO,
            told: Vec::new(),
            erg_on: false,
            target_w: None,
            holding: Hold::Nothing,
            refusal: None,
            clamping: false,
            stall_run: 0,
            stall_armed: true,
            stall_grace: 0,
            trainer: Track::default(),
            heart_rate: config.heart_rate.then(Track::default),
            power: Channel::default(),
            cadence: Channel::default(),
            speed: Channel::default(),
            hr: Channel::default(),
            power_3s: Power3s::new(),
            shown: (None, None),
            legs: Legs::default(),
        })
    }

    pub fn state(&self) -> RideState {
        self.state
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.state, RideState::Finished(_))
    }

    /// The session as recorded so far.
    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }

    pub fn into_sink(self) -> S {
        self.sink
    }

    /// When to send [`Input::Tick`] next: the end of the session second in
    /// progress. `None` while no session is recorded.
    pub fn next_deadline(&self) -> Option<Duration> {
        if !self.state.is_active() {
            return None;
        }
        Some(self.start_at? + secs(self.second + 1))
    }

    /// Handles one input at `now`. Seconds that ended before `now` are
    /// closed first, so a reading always lands in the second it came in.
    pub fn handle(&mut self, now: Duration, input: Input) -> Vec<Output> {
        let mut out = Vec::new();
        if let Input::ClockGap { length, counted } = input {
            // Before any second is closed: it began in the one in progress.
            self.clock_gap(length, counted, &mut out);
            return out;
        }
        self.now = now;
        self.tick(now, &mut out);
        match input {
            Input::Tick | Input::ClockGap { .. } => {}
            Input::User(command) => self.user(now, command, &mut out),
            Input::Trainer(event) => self.trainer_event(now, event, &mut out),
            Input::HeartRate(event) => self.heart_rate_event(now, event, &mut out),
        }
        out
    }

    // ---- inputs -------------------------------------------------------

    fn user(&mut self, now: Duration, command: UserCommand, out: &mut Vec<Output>) {
        match (command, self.state) {
            (UserCommand::Start, RideState::Ready) => {
                self.state = RideState::Starting;
                self.apply(out);
            }
            (UserCommand::End, RideState::Ready | RideState::Starting) => {
                self.state = RideState::Finished(EndReason::StoppedEarly);
                self.emit(out, EventKind::Finished { summary: None });
            }
            (UserCommand::End, RideState::Riding | RideState::Paused(_)) => {
                let lost = self.trainer.dropped_at.is_some() || self.trainer_lost();
                let reason = if lost {
                    EndReason::DeviceLost
                } else {
                    EndReason::StoppedEarly
                };
                self.finish(now, reason, true, out);
            }
            (UserCommand::Pause | UserCommand::TogglePause, RideState::Riding) => {
                self.pause(PauseCause::Manual, out);
            }
            (UserCommand::Pause, RideState::Paused(cause)) if cause != PauseCause::Manual => {
                // Held by hand from now on.
                self.state = RideState::Paused(PauseCause::Manual);
                self.still_since = None;
            }
            (UserCommand::Resume | UserCommand::TogglePause, RideState::Paused(_)) => {
                if self.trainer_lost() {
                    // The clock would run with nothing to ride on. The ride
                    // stays paused, and resumes when the trainer is back.
                    self.emit(
                        out,
                        EventKind::CommandRefused {
                            command,
                            reason: CommandRefusal::TrainerLost,
                        },
                    );
                } else {
                    self.resume(now, out);
                }
            }
            (UserCommand::SkipStep, RideState::Riding | RideState::Paused(_)) => self.skip(out),
            (UserCommand::IntensityUp, _) => self.change_intensity(1, out),
            (UserCommand::IntensityDown, _) => self.change_intensity(-1, out),
            _ => {}
        }
    }

    fn trainer_event(&mut self, now: Duration, event: DeviceEvent, out: &mut Vec<Output>) {
        match event {
            DeviceEvent::Holding(hold) => {
                self.holding = hold;
                if self.holds() {
                    self.ask_at_once();
                    self.told.clear();
                    self.refusal = None;
                }
            }
            DeviceEvent::Status(Status::Lost | Status::Reconnecting) => {
                if self.holding != Hold::Nothing {
                    self.holding = Hold::Unsure;
                }
                self.refusal = None;
            }
            _ => {}
        }
        self.plan.held &= self.holds();
        if self.is_finished() {
            if let DeviceEvent::Status(status) = event {
                self.trainer.set_status(now, status);
                self.emit(
                    out,
                    EventKind::DeviceStatus {
                        sensor: Sensor::Trainer,
                        status,
                    },
                );
            }
            return;
        }
        match event {
            DeviceEvent::Reading(reading) => self.trainer_reading(now, &reading, out),
            DeviceEvent::Status(status) => {
                self.trainer.set_status(now, status);
                self.emit(
                    out,
                    EventKind::DeviceStatus {
                        sensor: Sensor::Trainer,
                        status,
                    },
                );
                if matches!(status, Status::Lost | Status::Reconnecting) {
                    // The device keeps the target for the reconnect; sending
                    // it again does no harm.
                    self.sent = None;
                    self.ask_at_once();
                    if self.state.is_active() {
                        self.drop_sensor(Sensor::Trainer, out);
                    }
                    if self.state == RideState::Riding {
                        self.pause(PauseCause::TrainerLost, out);
                    }
                }
            }
            DeviceEvent::Capabilities(capabilities) => {
                self.session.setup.control_protocol = capabilities.control_protocol;
                self.session.setup.power_source = capabilities.power_source;
                self.capabilities = Some(capabilities);
                self.apply(out);
            }
            DeviceEvent::TargetClamped {
                requested_w,
                applied_w,
            } => {
                // Only before the trainer's range is known: later targets
                // are clamped here before they are sent. Before the first
                // stroke it is not a target of the workout.
                if self.state != RideState::Starting {
                    self.clamp_event(requested_w, applied_w, out);
                }
            }
            DeviceEvent::Refused { request, reason } => {
                if matches!(request, Request::Command(_) | Request::TakeControl) {
                    // Sent again with the next second, or when it is quiet no
                    // longer. Control is asked for with a command: the one
                    // that was sent last goes out once more for it, because
                    // a target that stays the same would never ask again.
                    self.sent = None;
                }
                // The same for every value.
                let mut what = request;
                match &mut what {
                    Request::Command(Command::SetResistance { level }) => {
                        self.refuses_resistance = true;
                        *level = 0.0;
                    }
                    Request::Command(Command::SetTargetPower { watts }) => {
                        self.keep_quiet(now);
                        self.refusal = Some(reason);
                        *watts = 0;
                    }
                    Request::TakeControl => {
                        self.keep_quiet(now);
                        self.refusal = Some(reason);
                    }
                    _ => {}
                }
                if !self.told.contains(&what) {
                    self.told.push(what);
                    self.emit(
                        out,
                        EventKind::DeviceRefused {
                            sensor: Sensor::Trainer,
                            request,
                            reason,
                        },
                    );
                }
            }
            DeviceEvent::Notice(notice) => {
                if matches!(notice, Notice::ControlLost | Notice::Reset) {
                    // The next command takes control back.
                    self.sent = None;
                }
                self.emit(out, EventKind::DeviceNotice { notice });
            }
            DeviceEvent::Details(own) => self.session.setup.set_details(Sensor::Trainer, own),
            // What was asked over a link that stands still is refused as well.
            DeviceEvent::Blocked
            | DeviceEvent::Holding(_)
            | DeviceEvent::Released
            | DeviceEvent::Absent(_) => {}
        }
    }

    fn trainer_reading(&mut self, now: Duration, reading: &Reading, out: &mut Vec<Output>) {
        let setup = &mut self.session.setup;
        if setup.power_source == Some(PowerSource::Trainer)
            && reading.cadence_rpm.is_some_and(|rpm| rpm > 0.0)
        {
            setup.cadence_source = Some(CadenceSource::TrainerEstimate);
        }
        let cadence_rpm = reading.cadence_rpm.or(self.cadence.fresh(now));
        let pedalling = self.legs.read(
            now,
            Said {
                pedalling: reading.pedalling(cadence_rpm),
                cadence_rpm,
                power_w: reading.power_w.map(f64::from).or(self.power.fresh(now)),
                speed_kph: reading.speed_kph.or(self.speed.fresh(now)),
                held_w: self.holding.watts(),
            },
        );
        if pedalling && self.state == RideState::Starting {
            self.start_session(now, out);
        }
        self.trainer.last_reading = Some(now);
        if let Some(power) = reading.power_w {
            self.power.add(now, f64::from(power));
        }
        if let Some(cadence) = reading.cadence_rpm {
            self.cadence.add(now, cadence);
        }
        if let Some(speed) = reading.speed_kph {
            self.speed.add(now, speed);
        }
        if let Some(hr) = &reading.heart_rate {
            self.hr.add(now, f64::from(hr.bpm));
        }
        self.reconnect_sensor(Sensor::Trainer, out);
        if let RideState::Paused(_) = self.state {
            if !pedalling {
                self.still_since.get_or_insert(now);
            } else if self.pedalling_resumes(now) {
                self.resume(now, out);
            } else {
                self.still_since = None;
            }
        }
    }

    /// Whether the next pedal stroke ends the pause under way.
    fn pedalling_resumes(&self, now: Duration) -> bool {
        match self.state {
            RideState::Paused(PauseCause::Manual) => self
                .still_since
                .is_some_and(|since| now.saturating_sub(since) >= PEDAL_TIMEOUT),
            RideState::Paused(_) => true,
            _ => false,
        }
    }

    fn heart_rate_event(&mut self, now: Duration, event: DeviceEvent, out: &mut Vec<Output>) {
        let Some(track) = &mut self.heart_rate else {
            return;
        };
        match event {
            DeviceEvent::Status(status) => {
                track.set_status(now, status);
                self.emit(
                    out,
                    EventKind::DeviceStatus {
                        sensor: Sensor::HeartRate,
                        status,
                    },
                );
                if matches!(status, Status::Lost | Status::Reconnecting) && self.state.is_active() {
                    self.drop_sensor(Sensor::HeartRate, out);
                }
            }
            DeviceEvent::Reading(reading) => {
                if let Some(hr) = reading.heart_rate
                    && !matches!(self.state, RideState::Finished(_))
                {
                    track.last_reading = Some(now);
                    self.hr.add(now, f64::from(hr.bpm));
                    self.reconnect_sensor(Sensor::HeartRate, out);
                    if !hr.rr_1024.is_empty() && self.state.is_active() {
                        let row = RrRow {
                            t_s: self.second,
                            rr_1024: hr.rr_1024,
                        };
                        if let Err(err) = self.sink.rr(&row) {
                            self.sink_failed(&err, out);
                        }
                    }
                }
            }
            DeviceEvent::Details(own) => self.session.setup.set_details(Sensor::HeartRate, own),
            _ => {}
        }
    }

    // ---- the clock ----------------------------------------------------

    /// Closes every session second that ended by `now`.
    fn tick(&mut self, now: Duration, out: &mut Vec<Output>) {
        while let Some(deadline) = self.next_deadline() {
            if now < deadline {
                break;
            }
            self.boundary(deadline, out);
        }
    }

    /// The session second in progress ends at `at`: record it, check on
    /// the rider and the devices, and begin the next.
    fn boundary(&mut self, at: Duration, out: &mut Vec<Output>) {
        self.close_second(at, out);
        self.second += 1;
        if self.workout_s >= self.duration_s {
            self.finish(at, EndReason::Completed, false, out);
            return;
        }
        if self.state == RideState::Riding && self.legs.rest(at) {
            self.pause(PauseCause::NoPedaling, out);
            // Paused from the second that begins now.
            self.pause_since = self.second;
        }
        let start = self.start_at.unwrap_or_default();
        for sensor in [Sensor::Trainer, Sensor::HeartRate] {
            let Some(&track) = self.track(sensor) else {
                continue;
            };
            let since = track.silent_since(start);
            if track.dropped_at.is_none()
                && track.linked()
                && at.saturating_sub(since) > SENSOR_TIMEOUT
            {
                self.drop_sensor(sensor, out);
            }
        }
        self.plan_second(out);
    }

    fn start_session(&mut self, now: Duration, out: &mut Vec<Output>) {
        self.start_at = Some(now);
        self.second = 0;
        self.workout_s = 0;
        let start = (self.clock)();
        self.session.set_start_time(&start);
        self.session.intensity_scale_pct = Some(self.intensity_pct);
        // Riding from here on: what follows happens in second 0.
        self.state = RideState::Riding;
        if let Err(err) = self.sink.start(&self.session) {
            self.sink_failed(&err, out);
        }
        self.legs.count_from(now);
        for channel in [
            &mut self.power,
            &mut self.cadence,
            &mut self.speed,
            &mut self.hr,
        ] {
            channel.clear_second();
        }
        self.trainer.begin();
        if let Some(track) = &mut self.heart_rate {
            track.begin();
        }
        self.ease_left = EASE_S;
        self.stall_grace = STALL_GRACE_S;
        self.emit(out, EventKind::Started);
        self.plan_second(out);
    }

    /// Decides the session second that begins now.
    fn plan_second(&mut self, out: &mut Vec<Output>) {
        match self.state {
            RideState::Riding => {
                let w = self.workout_s;
                self.playing = Some(w);
                self.workout_s += 1;
                self.factor = if self.ease_left > 0 {
                    let f = 1.0 - PAUSE_SHARE * f64::from(self.ease_left - 1) / f64::from(EASE_S);
                    self.ease_left -= 1;
                    f
                } else {
                    1.0
                };
                if let Some(pos) = self.cursor.seek(&self.workout, w)
                    && self.announced_step != Some(pos.step_index)
                {
                    self.announced_step = Some(pos.step_index);
                    self.stall_grace = STALL_GRACE_S;
                    self.ask_at_once();
                    self.emit(
                        out,
                        EventKind::StepStarted {
                            index: pos.step_index,
                        },
                    );
                }
            }
            RideState::Paused(_) => {
                self.playing = None;
                self.factor = PAUSE_SHARE;
            }
            _ => return,
        }
        let target_w = self.apply(out);
        self.plan = Plan {
            step_index: self.step_index().map(|i| i as u32),
            target_w,
            paused: self.state != RideState::Riding,
            held: self.holds(),
        };
    }

    /// Records the session second in progress, as of `at`.
    fn close_second(&mut self, at: Duration, out: &mut Vec<Output>) {
        // A half goes to the even neighbour. The mean of two whole readings
        // ends in a half as often as not, and rounding those up every time
        // would lift what is recorded by a quarter of a unit.
        let round_to = |v: f64, scale: f64| (v * scale).round_ties_even() / scale;
        let power_readings = Some(self.power.count);
        let sample = Sample {
            t_s: self.second,
            step_index: self.plan.step_index,
            target_power_w: self.plan.target_w,
            power_w: self.power.take(at).map(|p| round_to(p, 1.0) as i32),
            hr_bpm: self
                .hr
                .take(at)
                .map(|h| round_to(h, 1.0).clamp(0.0, 255.0) as u16),
            cadence_rpm: self.cadence.take(at).map(|c| round_to(c, 10.0)),
            speed_kph: self.speed.take(at).map(|s| round_to(s, 100.0)),
            paused: self.plan.paused,
            erg_on: self.plan.held,
            power_readings,
        };
        self.totals.push_sample(&sample);
        if let Err(err) = self.sink.sample(&sample) {
            self.sink_failed(&err, out);
        }
        self.check_stall(&sample, out);
        // What is shown under a new target has nothing of the old one in it.
        let shown = (sample.step_index, sample.target_power_w);
        let last = std::mem::replace(&mut self.shown, shown);
        if shown.0 != last.0 && shown.1 != last.1 {
            self.power_3s = Power3s::new();
        }
        let power_3s_w = self
            .power_3s
            .push_second(sample.t_s, sample.power_w.filter(|_| !sample.paused))
            // What the trainer said before it was lost is not shown as
            // what it says now.
            .filter(|_| !self.trainer_lost());
        self.emit(
            out,
            EventKind::Second {
                sample,
                power_3s_w,
                state: self.state,
            },
        );
    }

    fn finish(&mut self, now: Duration, reason: EndReason, partial: bool, out: &mut Vec<Output>) {
        if partial && self.start_at.is_some_and(|s| now > s + secs(self.second)) {
            self.close_second(now, out);
            self.second += 1;
        }
        // Over from here on: what follows is stamped with the last second.
        self.state = RideState::Finished(reason);
        let last = self.totals.elapsed_s().saturating_sub(1);
        self.record(Event::stop(last, reason), out);
        // The workout clock ran out; `completed` also needs every step
        // played, which the totals check.
        let reached_end = reason == EndReason::Completed;
        self.totals.finish(&mut self.session, reason, reached_end);
        // The summary is what the rows add up to: kept beside them so that
        // nothing has to read the stream again.
        if let Err(err) = self.sink.summary(self.totals.summary()) {
            self.sink_failed(&err, out);
        }
        if let Err(err) = self.sink.finish(&self.session) {
            self.sink_failed(&err, out);
        }
        let summary = RideSummary {
            session: self.session.clone(),
            metrics: Metrics::of(self.totals.summary()),
            session_summary: self.totals.summary().clone(),
        };
        self.emit(
            out,
            EventKind::Finished {
                summary: Some(Box::new(summary)),
            },
        );
    }

    // ---- what the rider does -----------------------------------------

    fn pause(&mut self, cause: PauseCause, out: &mut Vec<Output>) {
        self.state = RideState::Paused(cause);
        // The second in progress began riding; the next is paused.
        self.pause_since = self.second + 1;
        self.still_since = None;
        self.playing = None;
        self.factor = PAUSE_SHARE;
        self.ease_left = 0;
        // Less load must not have to wait.
        self.ask_at_once();
        self.record(Event::pause(self.second, cause), out);
        self.emit(out, EventKind::Paused { cause });
        self.apply(out);
    }

    fn resume(&mut self, now: Duration, out: &mut Vec<Output>) {
        let RideState::Paused(cause) = self.state else {
            return;
        };
        // The second in progress began paused.
        let paused_s = (self.second + 1).saturating_sub(self.pause_since);
        self.state = RideState::Riding;
        self.ease_left = EASE_S;
        self.stall_grace = STALL_GRACE_S;
        self.ask_at_once();
        // A rider who resumes by hand gets the same grace as at the start.
        self.legs.count_from(now);
        self.record(Event::resume(self.second, cause, paused_s), out);
        self.emit(out, EventKind::Resumed { cause, paused_s });
    }

    fn skip(&mut self, out: &mut Vec<Output>) {
        let Some(pos) = self.locate(self.live_position()) else {
            return;
        };
        let from = pos.step_index;
        let next = from + 1;
        let to = (next < self.workout.steps.len()).then_some(next);
        self.workout_s = pos.step_start_s + self.workout.steps[from].duration_s;
        self.cursor.seek(&self.workout, self.workout_s);
        self.playing = None;
        self.record(
            Event::step_skip(self.second, from as u32, to.map(|i| i as u32)),
            out,
        );
        self.emit(out, EventKind::StepSkipped { from, to });
        self.apply(out);
    }

    fn change_intensity(&mut self, delta: i32, out: &mut Vec<Output>) {
        if self.is_finished() {
            return;
        }
        let old = self.intensity_pct;
        let new = old
            .saturating_add_signed(delta)
            .clamp(MIN_INTENSITY_PCT, MAX_INTENSITY_PCT);
        if new == old {
            return;
        }
        self.intensity_pct = new;
        self.ask_at_once();
        if self.state.is_active() {
            self.record(Event::intensity_change(self.second, old, new), out);
        } else {
            // Chosen before the start: the session's own scaling.
            self.session.intensity_scale_pct = Some(new);
        }
        self.emit(
            out,
            EventKind::IntensityChanged {
                from_pct: old,
                to_pct: new,
            },
        );
        self.apply(out);
    }

    // ---- ERG ----------------------------------------------------------

    /// The workout second the trainer's target comes from now.
    fn live_position(&self) -> u32 {
        self.playing.unwrap_or(self.workout_s)
    }

    /// Where workout second `t_s` falls, found from the step the workout is
    /// in.
    fn locate(&self, t_s: u32) -> Option<Position> {
        self.cursor.locate(&self.workout, t_s)
    }

    /// The step at the live position; the last step past the end.
    fn step_index(&self) -> Option<usize> {
        let last = self.duration_s.checked_sub(1)?;
        self.locate(self.live_position().min(last))
            .map(|p| p.step_index)
    }

    fn scaling(&self) -> Scaling {
        Scaling::new(self.ftp_w).with_intensity_scale(self.intensity_pct)
    }

    /// Brings the trainer in line with the live position: sends a target
    /// or turns ERG off, when that changes. Returns the power target now.
    fn apply(&mut self, out: &mut Vec<Output>) -> Option<u16> {
        let current = self.target_w;
        if !matches!(
            self.state,
            RideState::Starting | RideState::Riding | RideState::Paused(_)
        ) {
            return current;
        }
        let position = self.live_position();
        if position >= self.duration_s {
            // At the end: nothing new to ask.
            return current;
        }
        let target_w = self.locate(position).and_then(|pos| {
            self.workout.steps[pos.step_index].target_w_at(pos.step_elapsed_s, self.scaling())
        });
        match target_w {
            None => {
                if self.erg_on && self.state.is_active() {
                    self.record(Event::erg_off(self.second, current), out);
                    self.emit(out, EventKind::ErgOff);
                }
                self.erg_on = false;
                self.clamping = false;
                if let Some(command) = self.least_load() {
                    self.send(command, out);
                }
                self.target_w = None;
            }
            Some(watts) => {
                let waiting = self.state == RideState::Starting;
                let requested = if waiting {
                    WAITING_W
                } else {
                    (watts * self.factor)
                        .round()
                        .clamp(0.0, f64::from(u16::MAX)) as u16
                };
                let applied = self.limited(requested);
                if applied == requested || waiting {
                    self.clamping = false;
                } else {
                    self.clamp_event(requested, applied, out);
                }
                if !self.erg_on {
                    if self.state.is_active() {
                        self.record(Event::erg_on(self.second, applied), out);
                        self.emit(out, EventKind::ErgOn { target_w: applied });
                    }
                    self.erg_on = true;
                }
                let soon = self.harder_soon(position).map(|own| self.limited(own));
                let watts = soon.map_or(applied, |own| own.max(applied));
                self.send(Command::SetTargetPower { watts }, out);
                self.target_w = Some(applied);
            }
        }
        self.target_w
    }

    /// What the next step asks for, if it begins within [`LEAD_S`].
    /// While the target comes back after a pause that goes first.
    fn harder_soon(&self, position: u32) -> Option<u16> {
        if self.state != RideState::Riding || self.factor < 1.0 {
            return None;
        }
        let own = self.locate(position)?;
        let left = own.step_remaining_s;
        let next = self.workout.steps.get(own.step_index + 1)?;
        let watts = next.target_w_at(0, self.scaling())?;
        (left <= LEAD_S).then(|| watts.round().clamp(0.0, f64::from(u16::MAX)) as u16)
    }

    /// The power target the trainer gets for `watts`: within its range and
    /// under the safety cap.
    fn limited(&self, watts: u16) -> u16 {
        let range = self.capabilities.and_then(|c| c.power_range);
        let watts = range.map_or(watts, |r| r.clamp(watts));
        watts.min(self.max_target_w.unwrap_or(u16::MAX))
    }

    /// What leaves the rider to himself, as far as the trainer takes it;
    /// `None` until it is known.
    fn least_load(&self) -> Option<Command> {
        let own = self.capabilities?;
        let resistance = own
            .resistance_range
            .filter(|_| own.target_resistance && !self.refuses_resistance);
        match resistance {
            Some(range) => Some(Command::SetResistance { level: range.min }),
            None => own.target_power.then(|| Command::SetTargetPower {
                watts: self.limited(0),
            }),
        }
    }

    /// The trainer has confirmed a power target.
    fn holds(&self) -> bool {
        self.holding.watts().is_some()
    }

    /// Nobody knows what the trainer holds, because it has not answered.
    fn is_silent(&self) -> bool {
        !self.holds()
            && match self.refusal {
                Some(reason) => reason == Refusal::NoResponse,
                None => matches!(self.holding, Hold::Coming | Hold::Unsure),
            }
    }

    /// The trainer has refused: it is asked again with the next second, and
    /// from then on less and less often. It may be another app that has it, or
    /// a target that it does not take.
    fn keep_quiet(&mut self, now: Duration) {
        let pause = match self.refused {
            0 => Duration::ZERO,
            again => Duration::from_secs(1 << again.min(6)).min(MAX_QUIET),
        };
        self.quiet_until = now + pause;
        self.refused = self.refused.saturating_add(1);
    }

    /// There is a reason to think that the trainer takes the next target.
    fn ask_at_once(&mut self) {
        (self.refused, self.quiet_until) = (0, Duration::ZERO);
    }

    /// Tells the trainer, unless it was the last thing it was told or it has
    /// just refused. That holds for every command: one that gives no control
    /// refuses them all alike.
    fn send(&mut self, command: Command, out: &mut Vec<Output>) {
        if self.now < self.quiet_until {
            return;
        }
        if self.sent != Some(command) {
            out.push(Output::Trainer(command));
            self.sent = Some(command);
        }
    }

    /// The first of a run of clamped targets is an event.
    fn clamp_event(&mut self, requested_w: u16, applied_w: u16, out: &mut Vec<Output>) {
        if self.clamping {
            return;
        }
        self.clamping = true;
        if self.state.is_active() {
            self.record(
                Event::target_clamp(self.second, requested_w, applied_w),
                out,
            );
        }
        self.emit(
            out,
            EventKind::TargetClamped {
                requested_w,
                applied_w,
            },
        );
    }

    /// Low cadence under a power target for [`STALL_S`] riding seconds in
    /// a row is a stall, outside the grace after a start, a resume or the
    /// start of a step.
    fn check_stall(&mut self, sample: &Sample, out: &mut Vec<Output>) {
        // The grace runs over riding seconds only.
        let in_grace = !sample.paused && self.stall_grace > 0;
        if in_grace {
            self.stall_grace -= 1;
        }
        let cadence = sample
            .cadence_rpm
            .filter(|_| !sample.paused && sample.erg_on);
        let (Some(cadence), Some(target_w)) = (cadence, sample.target_power_w) else {
            self.stall_run = 0;
            return;
        };
        if cadence > 0.0 && cadence < STALL_RPM && !in_grace {
            self.stall_run += 1;
            if self.stall_run >= STALL_S && self.stall_armed {
                self.stall_armed = false;
                self.record(Event::erg_stall(sample.t_s, target_w, cadence), out);
                self.emit(
                    out,
                    EventKind::ErgStall {
                        target_w,
                        cadence_rpm: cadence,
                    },
                );
            }
        } else {
            self.stall_run = 0;
            if cadence >= STALL_REARM_RPM {
                self.stall_armed = true;
            }
        }
    }

    // ---- sensors and recording ---------------------------------------

    /// The trainer's link is down: lost, or being set up again.
    fn trainer_lost(&self) -> bool {
        matches!(
            self.trainer.status,
            Some(Status::Lost | Status::Reconnecting)
        )
    }

    fn track(&self, sensor: Sensor) -> Option<&Track> {
        match sensor {
            Sensor::Trainer => Some(&self.trainer),
            Sensor::HeartRate => self.heart_rate.as_ref(),
        }
    }

    fn track_mut(&mut self, sensor: Sensor) -> Option<&mut Track> {
        match sensor {
            Sensor::Trainer => Some(&mut self.trainer),
            Sensor::HeartRate => self.heart_rate.as_mut(),
        }
    }

    fn drop_sensor(&mut self, sensor: Sensor, out: &mut Vec<Output>) {
        let second = self.second;
        let Some(track) = self.track_mut(sensor) else {
            return;
        };
        if track.dropped_at.is_some() || !track.joined() {
            return;
        }
        track.dropped_at = Some(second);
        self.record(Event::sensor_drop(second, sensor), out);
        self.emit(out, EventKind::SensorDropped { sensor });
    }

    fn reconnect_sensor(&mut self, sensor: Sensor, out: &mut Vec<Output>) {
        let second = self.second;
        let active = self.state.is_active();
        let Some(track) = self.track_mut(sensor) else {
            return;
        };
        let Some(since) = track.dropped_at.take() else {
            return;
        };
        if active {
            let dropped_s = second.saturating_sub(since);
            self.record(Event::sensor_reconnect(second, sensor, dropped_s), out);
            self.emit(out, EventKind::SensorReconnected { sensor, dropped_s });
        }
    }

    /// The session second an event is stamped with: the one in progress
    /// while a session is recorded, the last one once it is over, none
    /// before the first.
    fn event_second(&self) -> Option<u32> {
        match self.state {
            RideState::Riding | RideState::Paused(_) => Some(self.second),
            RideState::Finished(_) => self.totals.elapsed_s().checked_sub(1),
            RideState::Ready | RideState::Starting => None,
        }
    }

    /// Tells the clients, with the session second it happened in.
    fn emit(&self, out: &mut Vec<Output>, kind: EventKind) {
        out.push(Output::Event(EngineEvent {
            t_s: self.event_second(),
            kind,
        }));
    }

    fn record(&mut self, event: Event, out: &mut Vec<Output>) {
        self.totals.push_event(&event);
        if let Err(err) = self.sink.event(&event) {
            self.sink_failed(&err, out);
        }
    }

    /// Only written down: the ride goes on as if nothing had been.
    fn clock_gap(&mut self, length: Duration, counted: Duration, out: &mut Vec<Output>) {
        if self.state.is_active() {
            let [length_s, rows_s] = [length, counted].map(|own| own.as_secs_f64().round() as u32);
            self.record(Event::clock_gap(self.second, length_s, rows_s), out);
        }
    }

    fn sink_failed(&mut self, err: &std::io::Error, out: &mut Vec<Output>) {
        if !self.sink_failed {
            self.sink_failed = true;
            self.emit(
                out,
                EventKind::RecorderFailed {
                    error: err.to_string(),
                },
            );
        }
    }

    // ---- the snapshot ------------------------------------------------

    /// The state of the ride at `now`, for clients.
    pub fn snapshot(&self, now: Duration) -> Snapshot {
        let scaling = self.scaling();
        let last = self.duration_s.saturating_sub(1);
        let position = match self.state {
            RideState::Ready | RideState::Starting => 0,
            _ => self.live_position().min(self.duration_s),
        };
        let step = self.locate(position.min(last)).map(|p| {
            let elapsed = if position >= self.duration_s {
                self.workout.steps[p.step_index].duration_s
            } else {
                p.step_elapsed_s
            };
            StepView::of(&self.workout, p.step_index, elapsed, scaling)
        });
        let next_step = step
            .map(|s| s.index + 1)
            .filter(|&i| i < self.workout.steps.len())
            .map(|i| StepView::of(&self.workout, i, 0, scaling));
        let target_w = self.target_w.filter(|_| !self.is_finished());
        let resume_by = match self.state {
            RideState::Paused(_) if self.trainer_lost() => None,
            RideState::Paused(_) if self.pedalling_resumes(now) => Some(ResumeBy::Pedalling),
            RideState::Paused(_) => Some(ResumeBy::Command),
            _ => None,
        };
        // A lost device shows nothing, even a reading that would still
        // stand in for a second.
        let trainer_up = !self.trainer_lost();
        let hr_up = self.heart_rate.as_ref().map_or(trainer_up, |t| {
            !matches!(t.status, Some(Status::Lost | Status::Reconnecting))
        });
        Snapshot {
            state: self.state,
            resume_by,
            elapsed_s: if self.start_at.is_some() {
                self.second
            } else {
                0
            },
            position_s: position,
            workout_duration_s: self.duration_s,
            step,
            next_step,
            step_count: self.workout.steps.len(),
            target_w,
            power_w: self
                .power
                .fresh(now)
                .filter(|_| trainer_up)
                .map(|p| p.round() as i32),
            power_3s_w: self
                .power_3s
                .value()
                .filter(|_| self.state.is_active() && trainer_up),
            cadence_rpm: self.cadence.fresh(now).filter(|_| trainer_up),
            hr_bpm: self
                .hr
                .fresh(now)
                .filter(|_| hr_up)
                .map(|h| h.round() as u16),
            speed_kph: self.speed.fresh(now).filter(|_| trainer_up),
            trainer: self.trainer.view(),
            heart_rate: self.heart_rate.as_ref().map(Track::view),
            metrics: Metrics::of(self.totals.summary()),
            erg: ErgView {
                on: self.erg_on && self.holds() && !self.is_finished(),
                silent: trainer_up && self.is_silent(),
                unsure: self.holding == Hold::Unsure && !self.is_finished(),
                target_w,
                easing: self.factor < 1.0 && self.erg_on,
                clamped: self.clamping,
            },
            intensity_pct: self.intensity_pct,
        }
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
