//! FTMS trainer control as a state machine with no I/O.
//!
//! [`FtmsController::handle`] takes one [`Input`] (a command, a connection
//! change, a control point indication, a machine status notification, a
//! failed write, a clock tick or a shutdown request) and returns what to do:
//! control point writes to perform and events to emit. Time is passed in as
//! a [`Duration`] since any fixed origin, so tests drive it by hand.
//!
//! The controller keeps what the user wants (running or stopped, and a
//! target) apart from what the trainer has confirmed, and after every input
//! sends the next write that closes the gap:
//!
//! 1. take control, before the first command, on every reconnect after it and
//!    before a command when control was lost; a trainer that was asked for
//!    nothing is only listened to;
//! 2. start or stop the trainer;
//! 3. send the target, clamped to the supported range.
//!
//! One write is in flight at a time. It is done when its response indication
//! arrives; a response with another op code is ignored. Without a response
//! within [`RESPONSE_TIMEOUT`], or when the write itself fails, the write is
//! sent again, up to [`MAX_ATTEMPTS`] times in all. Targets that change while
//! a write is in flight are coalesced: only the latest is sent.
//!
//! [`Command::Release`] stops the trainer and then resets it, which gives
//! control back, and [`DeviceEvent::Released`] says that it is done. A trainer
//! that does not confirm the reset may still hold a load, and only the end of
//! the link makes it let go: [`Output::Disconnect`]. One that may hold a load
//! and has refused control is asked for control once more, because nothing
//! else can take the load away. If it refuses again, or its link stands still,
//! it cannot be asked: the release is over all the same, and
//! [`DeviceEvent::Holding`] has said what is left.
//!
//! On shutdown the trainer is released in the same way, and
//! [`Output::Finished`] tells the caller to disconnect.
//!
//! What the trainer holds is what it has confirmed: every change of it is a
//! [`DeviceEvent::Holding`]. One that tells of a target may have rounded ours, or
//! be late with the one before: less than [`ROUNDS_W`] away it is ours.

use std::time::Duration;

use takeapull_core::device::{
    Capabilities, Command, DeviceEvent, Hold, Notice, Refusal, Request, Status,
};

use crate::control_point::{ControlRequest, ControlResponse, ResultCode};
use crate::decode::FitnessMachineStatus;

/// How long to wait for the response to a control point write.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(3);
/// So long after that it is said that nobody knows what the trainer holds, unless the
/// answer comes after all. A warning that is over in a moment helps nobody.
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);
/// A trainer that owes an answer is a doubt by then.
pub const DOUBT_WITHIN: Duration =
    Duration::from_secs(RESPONSE_TIMEOUT.as_secs() + ANSWERS_WITHIN.as_secs());

/// How many times a write is sent before it is given up.
pub const MAX_ATTEMPTS: u8 = 3;

/// How many "control not permitted" answers in a row are taken as a sign
/// that control cannot be kept, before the request is given up.
const MAX_NOT_PERMITTED: u8 = 2;

/// A target that the trainer tells of and that is so many watts away from ours, or
/// more, is not ours.
const ROUNDS_W: u32 = 10;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input<'a> {
    /// From the user or the engine.
    Command(Command),
    /// The link is up and subscribed. `control_point` is whether the trainer
    /// has a Fitness Machine Control Point that indicates.
    Connected {
        capabilities: Capabilities,
        control_point: bool,
    },
    Disconnected,
    /// An indication from the Fitness Machine Control Point.
    ControlPointIndication(&'a [u8]),
    /// A notification from Fitness Machine Status.
    MachineStatus(&'a [u8]),
    /// The last write could not be sent.
    WriteFailed,
    /// The device owes an answer, and until that has come nothing more goes
    /// out. The link stays, and the end of this is [`Input::Disconnected`] or
    /// a new [`Input::Connected`].
    Blocked,
    /// Time passed; see [`FtmsController::next_deadline`].
    Tick,
    /// The same while the last write is still on its way out, so that nothing can be
    /// missing from the trainer; see [`FtmsController::doubts_by`].
    Doubt,
    /// Stop the trainer, give control back, and finish.
    Shutdown,
}

/// What to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// Write this request to the Fitness Machine Control Point, with
    /// response.
    Write(ControlRequest),
    Event(DeviceEvent),
    /// The trainer did not confirm that it lets go: drop the link, and link
    /// again.
    Disconnect,
    /// Shutdown is complete: disconnect.
    Finished,
}

/// A target as sent to the trainer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Power(u16),
    /// Resistance level in tenths.
    Resistance(u8),
}

/// One write and the state it moves the trainer towards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    TakeControl,
    Run(bool),
    Target(Target),
    Release,
}

impl Step {
    fn request(self) -> ControlRequest {
        match self {
            Self::TakeControl => ControlRequest::RequestControl,
            Self::Run(true) => ControlRequest::StartOrResume,
            Self::Run(false) => ControlRequest::Stop,
            Self::Target(Target::Power(watts)) => ControlRequest::SetTargetPower {
                watts: i16::try_from(watts).unwrap_or(i16::MAX),
            },
            Self::Target(Target::Resistance(tenths)) => {
                ControlRequest::SetTargetResistanceLevel { tenths }
            }
            Self::Release => ControlRequest::Reset,
        }
    }

    /// It is the same request, though maybe for other watts: on a ramp each try has
    /// its own, and a trainer that answers none of them is as silent as any other. A
    /// resistance is another request, and gets all of its own tries.
    fn asks_like(self, other: Self) -> bool {
        match (self, other) {
            (Self::Target(Target::Power(_)), Self::Target(Target::Power(_))) => true,
            _ => self == other,
        }
    }

    /// The step as the device boundary names it, for refusals.
    fn as_request(self) -> Request {
        match self {
            Self::TakeControl => Request::TakeControl,
            Self::Run(true) => Request::Command(Command::Start),
            Self::Run(false) => Request::Command(Command::Stop),
            Self::Target(Target::Power(watts)) => {
                Request::Command(Command::SetTargetPower { watts })
            }
            Self::Target(Target::Resistance(tenths)) => Request::Command(Command::SetResistance {
                level: f64::from(tenths) / 10.0,
            }),
            Self::Release => Request::Release,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct InFlight {
    step: Step,
    attempt: u8,
    deadline: Duration,
    /// What it holds if it refuses this target.
    before: Hold,
}

impl InFlight {
    /// It is one that makes the pedals heavy.
    fn is_target(&self) -> bool {
        matches!(self.step, Step::Target(Target::Power(_)))
    }
}

/// What is known about the trainer while linked. Dropped on disconnect.
#[derive(Debug, Default)]
struct Link {
    control_point: bool,
    /// Nothing can be sent: see [`Input::Blocked`].
    blocked: bool,
    /// Control should be taken: true after any command, and on a connect
    /// after one; false after the trainer took control away.
    want_control: bool,
    in_control: bool,
    /// Confirmed by the trainer; `None` when unknown.
    running: Option<bool>,
    /// It did not confirm that it starts or stops. That is not sent again, and
    /// says nothing of what it does.
    refused_run: Option<bool>,
    /// Confirmed by the trainer, and none was sent since.
    target: Option<Target>,
    /// It has taken a power target of ours, or may have, and was not reset since. If
    /// none is confirmed, nobody knows with which one it goes on when it is started.
    had_target: bool,
    /// Given up after a refusal; not sent again until something changes.
    control_refused: bool,
    refused_target: Option<Target>,
    not_permitted: u8,
    holds: Hold,
    released: bool,
    /// The reset was refused or not answered.
    release_failed: bool,
    in_flight: Option<InFlight>,
    /// It owes an answer and nobody knows what it holds. Until then nobody has to
    /// hear of that, as the answer may still come.
    keeps_quiet_until: Option<Duration>,
    /// A write that got no answer, and how many times it was sent.
    unanswered: Option<(Step, u8)>,
}

impl Link {
    /// Whether it was told to run, or to stop, and nothing more is to be done for
    /// that.
    fn was_told_to(&self, run: bool) -> bool {
        self.running == Some(run) || self.refused_run == Some(run)
    }

    /// A target goes out: from here on it may be on the brake, whether an
    /// answer comes or not. Returns what it holds if it refuses that one.
    fn sends(&mut self, step: Step) -> Hold {
        if matches!(step, Step::Run(_)) {
            // What it did not answer before that counts no more.
            self.refused_run = None;
        }
        let before = match self.holds {
            // Until then it is as it was.
            Hold::Nothing | Hold::Aside => self.holds,
            // It may have taken an earlier one, or hold the one before still.
            Hold::Coming | Hold::Power(_) | Hold::Unsure => Hold::Unsure,
        };
        if matches!(step, Step::Target(Target::Power(_))) && self.holds == Hold::Nothing {
            self.holds = Hold::Coming;
        }
        before
    }

    /// The target that is under way, if it is one of power.
    fn target_under_way(&mut self) -> Option<&mut InFlight> {
        self.in_flight.as_mut().filter(|own| own.is_target())
    }

    /// Nothing has changed with a target that it refuses.
    fn refuses(&mut self, flight: InFlight) {
        if matches!(flight.step, Step::Target(_)) {
            self.holds = flight.before;
        }
    }

    /// It says itself that it holds nothing of ours. A target that is under
    /// way may still come after that.
    fn let_go(&mut self) {
        self.holds = match self.target_under_way() {
            Some(flight) => {
                flight.before = Hold::Nothing;
                Hold::Coming
            }
            None => Hold::Nothing,
        };
    }

    /// It has paused by itself or set other watts, and may say so more than
    /// once. If it cannot be asked any more, nobody takes that load away
    /// meanwhile, so what was in doubt stays so.
    fn puts_aside(&mut self) {
        if self.holds == Hold::Nothing || !self.in_control {
            return;
        }
        self.holds = Hold::Aside;
        if let Some(flight) = self.target_under_way() {
            flight.before = Hold::Aside;
        }
    }

    /// It has started or stopped, by itself or because we told it to. One that
    /// starts takes up again what it has put aside.
    fn goes_on(&mut self) {
        let runs = self.in_control && self.running != Some(false);
        let has_an_old_one = runs && self.target.is_none() && self.had_target;
        self.takes_up(match held(self) {
            // With what, it does not say.
            Hold::Aside => Hold::Unsure,
            // The same, though the target that is wanted now follows at once.
            Hold::Nothing if has_an_old_one => Hold::Coming,
            holds => holds,
        });
        if has_an_old_one && let Some(flight) = self.target_under_way() {
            // That is what it holds if it refuses this one.
            flight.before = Hold::Unsure;
        }
    }

    /// It holds this now, by its own word. If that is a load of ours, one that it
    /// refuses after that may be on the brake in its place, or this one still.
    fn takes_up(&mut self, holds: Hold) {
        self.holds = holds;
        if matches!(holds, Hold::Power(_) | Hold::Unsure)
            && let Some(flight) = self.target_under_way()
        {
            flight.before = Hold::Unsure;
        }
    }

    /// An answer is missing. Nobody hears before `then` that this is a doubt.
    fn owes_an_answer(&mut self, then: Duration) {
        if !matches!(self.holds, Hold::Nothing | Hold::Unsure) {
            self.keeps_quiet_until = Some(then);
        }
        self.is_in_doubt();
    }

    /// It did not answer, or nobody asks it any more: it may still hold what it
    /// has confirmed, or have let go without a word.
    fn is_in_doubt(&mut self) {
        let before = self.in_flight.as_mut().map(|own| &mut own.before);
        for own in [Some(&mut self.holds), before].into_iter().flatten() {
            if *own != Hold::Nothing {
                *own = Hold::Unsure;
            }
        }
    }
}

/// The FTMS control state machine. See the module documentation.
#[derive(Debug)]
pub struct FtmsController {
    capabilities: Option<Capabilities>,
    /// What the user wants.
    running: bool,
    target: Option<Target>,
    /// Something was asked of the trainer since it was last released.
    asked: bool,
    link: Option<Link>,
    /// [`Link::had_target`] of the link before.
    had_target: bool,
    /// What the last [`DeviceEvent::Holding`] said.
    holding: Hold,
    releasing: bool,
    shutting_down: bool,
    /// Since when it is to let go, and when it has to have done so.
    lets_go_since: Option<Duration>,
    lets_go_by: Option<Duration>,
    /// Of the input that it is dealing with.
    now: Duration,
    finished: bool,
}

impl Default for FtmsController {
    fn default() -> Self {
        Self::new()
    }
}

impl FtmsController {
    pub fn new() -> Self {
        Self {
            capabilities: None,
            running: true,
            target: None,
            asked: false,
            link: None,
            had_target: false,
            holding: Hold::Nothing,
            releasing: false,
            shutting_down: false,
            lets_go_since: None,
            lets_go_by: None,
            now: Duration::ZERO,
            finished: false,
        }
    }

    /// The trainer may still brake for a target of an earlier task: that
    /// counts until it confirms that it has stopped.
    pub fn left_with_a_load(self) -> Self {
        Self {
            holding: Hold::Unsure,
            had_target: true,
            ..self
        }
    }

    /// When to send [`Input::Tick`] next: the deadline of the write in flight.
    pub fn next_deadline(&self) -> Option<Duration> {
        Some(self.link.as_ref()?.in_flight?.deadline)
    }

    /// When to send [`Input::Doubt`] next: what the trainer holds is not known any
    /// more then, if it says nothing before.
    pub fn doubts_by(&self) -> Option<Duration> {
        let link = self.link.as_ref()?;
        // Once that is said the tries go on without it.
        let is_known = !matches!(self.holding, Hold::Nothing | Hold::Unsure);
        let own = [self.lets_go_by, link.keeps_quiet_until];
        own.into_iter().flatten().min().filter(|_| is_known)
    }

    /// A trainer that is to let go has as long for that as for any answer, whatever it
    /// was asked for before, and a moment after it was told so. Nobody waits longer when
    /// a write before that does not get out.
    fn times_the_release(&mut self) {
        if !(self.shutting_down || self.releasing) {
            (self.lets_go_since, self.lets_go_by) = (None, None);
            return;
        }
        let since = *self.lets_go_since.get_or_insert(self.now);
        let in_flight = self.link.as_ref().and_then(|link| link.in_flight);
        let told = in_flight.filter(|own| matches!(own.step, Step::Run(false) | Step::Release));
        let at_last = self.lets_go_by.unwrap_or(since + DOUBT_WITHIN);
        let by = told.map_or(at_last, |own| {
            let told_at = own.deadline - RESPONSE_TIMEOUT;
            (since + RESPONSE_TIMEOUT).max(told_at + ANSWERS_WITHIN)
        });
        self.lets_go_by = Some(by.min(at_last));
    }

    /// The how manieth try the write in flight is, from 1 to [`MAX_ATTEMPTS`].
    pub fn attempt(&self) -> Option<u8> {
        let in_flight = self.link.as_ref().and_then(|l| l.in_flight);
        in_flight.map(|f| f.attempt)
    }

    /// The trainer has granted control.
    pub fn in_control(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.in_control)
    }

    /// Only the end of the link is sure to make the trainer let go: it may hold
    /// a load, or has not confirmed that it gave control back.
    pub fn holds_on(&self) -> bool {
        let is_ours = |l: &Link| l.in_control || l.in_flight.is_some() || l.blocked;
        self.holding != Hold::Nothing || self.link.as_ref().is_some_and(is_ours)
    }

    /// Shutdown is complete.
    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn handle(&mut self, now: Duration, input: Input<'_>) -> Vec<Output> {
        self.now = now;
        let mut out = Vec::new();
        if self.finished {
            return out;
        }
        match input {
            Input::Command(command) => self.command(command, &mut out),
            Input::Connected {
                capabilities,
                control_point,
            } => self.connected(capabilities, control_point, &mut out),
            Input::Disconnected => self.unlink(),
            Input::ControlPointIndication(bytes) => self.response(bytes, &mut out),
            Input::MachineStatus(bytes) => self.machine_status(bytes, &mut out),
            Input::WriteFailed => self.unanswered(&mut out),
            Input::Blocked => self.blocked(&mut out),
            Input::Tick => {
                if self.next_deadline().is_some_and(|deadline| deadline <= now) {
                    self.unanswered(&mut out);
                }
            }
            Input::Doubt => {}
            Input::Shutdown => {
                self.shutting_down = true;
                self.ask_once_more();
            }
        }
        if self.lets_go_by.is_some_and(|by| by <= now)
            && let Some(link) = &mut self.link
        {
            link.is_in_doubt();
            link.keeps_quiet_until = None;
        }
        self.say_what_it_holds(&mut out);
        self.advance(now, &mut out);
        self.times_the_release();
        if let Some(link) = &mut self.link
            && link.holds == Hold::Coming
            && link.target_under_way().is_none()
        {
            // None has followed, so there is no answer that says what it holds.
            link.is_in_doubt();
            self.say_what_it_holds(&mut out);
        }
        out
    }

    fn say_what_it_holds(&mut self, out: &mut Vec<Output>) {
        if let Some(link) = &mut self.link {
            let is_doubt = link.holds == Hold::Unsure;
            link.keeps_quiet_until = link.keeps_quiet_until.filter(|_| is_doubt);
            let is_quiet = link.keeps_quiet_until.is_some_and(|until| self.now < until);
            if is_quiet && self.holding != Hold::Nothing {
                return;
            }
        }
        let holds = match (&self.link, self.holding) {
            (Some(link), _) => link.holds,
            // Lost, and with it the way to know.
            (None, Hold::Nothing) => Hold::Nothing,
            (None, _) => Hold::Unsure,
        };
        if self.holding != holds {
            self.holding = holds;
            out.push(Output::Event(DeviceEvent::Holding(holds)));
        }
    }

    fn command(&mut self, command: Command, out: &mut Vec<Output>) {
        if self.shutting_down || self.releasing {
            return;
        }
        if command == Command::Release {
            self.releasing = true;
            self.ask_once_more();
            return;
        }
        let first = !std::mem::replace(&mut self.asked, true);
        if first && self.link.as_ref().is_some_and(|l| !l.control_point) {
            refuse(out, Request::TakeControl, Refusal::NotSupported);
        }
        let capabilities = self.capabilities;
        match command {
            Command::SetTargetPower { watts } => {
                if capabilities.is_some_and(|c| !c.target_power) {
                    refuse(out, Request::Command(command), Refusal::NotSupported);
                    return;
                }
                let applied = clamp_power(capabilities, watts, out);
                self.target = Some(Target::Power(applied));
            }
            Command::SetResistance { level } => {
                if capabilities.is_some_and(|c| !c.target_resistance) {
                    refuse(out, Request::Command(command), Refusal::NotSupported);
                    return;
                }
                let level = match capabilities.and_then(|c| c.resistance_range) {
                    Some(range) => range.clamp(level),
                    None => level,
                };
                self.target = Some(Target::Resistance(resistance_tenths(level)));
            }
            Command::Start => self.running = true,
            Command::Stop => self.running = false,
            Command::Release | Command::Describe => {}
        }
        if let Some(link) = &mut self.link {
            if link.blocked {
                // It is kept for the next link.
                refuse(out, Request::Command(command), Refusal::NoResponse);
            }
            // A new command is a new attempt: take control again if it was
            // lost, and forget earlier refusals.
            link.want_control = true;
            link.control_refused = false;
            link.refused_target = None;
            link.not_permitted = 0;
        }
    }

    /// It is to let go. If it may hold a load of ours and has refused control,
    /// control is asked for once more: nothing else can take the load away. One
    /// that is just being asked for something gets all of the tries for that
    /// again, however many it has left without an answer before.
    fn ask_once_more(&mut self) {
        if let Some(link) = &mut self.link
            && link.holds != Hold::Nothing
        {
            link.control_refused = false;
            if let Some(flight) = &mut link.in_flight {
                flight.attempt = 1;
            }
        }
    }

    /// Of the link only this is left: what the trainer had it may still have.
    fn unlink(&mut self) {
        self.had_target |= self.link.take().is_some_and(|link| link.had_target);
    }

    fn connected(
        &mut self,
        capabilities: Capabilities,
        control_point: bool,
        out: &mut Vec<Output>,
    ) {
        self.capabilities = Some(capabilities);
        // One that stood still and is good again was never gone.
        self.unlink();
        self.link = Some(Link {
            control_point,
            want_control: self.asked,
            // What it was left with on the link before.
            holds: self.holding,
            had_target: std::mem::take(&mut self.had_target),
            ..Link::default()
        });
        if !control_point && self.asked {
            refuse(out, Request::TakeControl, Refusal::NotSupported);
        }
        // A target set before the trainer was known is checked now.
        match self.target {
            Some(Target::Power(watts)) if !capabilities.target_power => {
                refuse(
                    out,
                    Request::Command(Command::SetTargetPower { watts }),
                    Refusal::NotSupported,
                );
                self.target = None;
            }
            Some(Target::Power(watts)) => {
                self.target = Some(Target::Power(clamp_power(Some(capabilities), watts, out)));
            }
            Some(Target::Resistance(tenths)) if !capabilities.target_resistance => {
                refuse(
                    out,
                    Request::Command(Command::SetResistance {
                        level: f64::from(tenths) / 10.0,
                    }),
                    Refusal::NotSupported,
                );
                self.target = None;
            }
            Some(Target::Resistance(tenths)) => {
                if let Some(range) = capabilities.resistance_range {
                    let level = range.clamp(f64::from(tenths) / 10.0);
                    self.target = Some(Target::Resistance(resistance_tenths(level)));
                }
            }
            None => {}
        }
    }

    fn response(&mut self, bytes: &[u8], out: &mut Vec<Output>) {
        let Some(response) = ControlResponse::decode(bytes) else {
            return;
        };
        let Some(link) = &mut self.link else {
            return;
        };
        let Some(flight) = link.in_flight else {
            return;
        };
        if response.request_op_code != flight.step.request().op_code() {
            // A late answer to an earlier write.
            return;
        }
        link.in_flight = None;
        link.unanswered = None;
        match response.result {
            ResultCode::Success => succeeded(link, flight.step, out),
            ResultCode::ControlNotPermitted if flight.step != Step::TakeControl => {
                // Control lapsed without a status notification. What the
                // trainer was told is unknown now.
                link.not_permitted += 1;
                if link.in_control {
                    link.in_control = false;
                    out.push(Output::Event(DeviceEvent::Status(Status::Connected)));
                }
                (link.running, link.refused_run) = (None, None);
                link.target = None;
                link.refuses(flight);
                link.is_in_doubt();
                if link.not_permitted > MAX_NOT_PERMITTED {
                    self.give_up(flight, Refusal::NotPermitted, out);
                } else {
                    // Take control again, then send the same step.
                    link.want_control = true;
                }
            }
            other => self.give_up(flight, refusal(other), out),
        }
    }

    fn machine_status(&mut self, bytes: &[u8], out: &mut Vec<Output>) {
        let Ok(status) = FitnessMachineStatus::decode(bytes) else {
            return;
        };
        let desired = self.target;
        let expects_reset = self.shutting_down || self.releasing || !self.asked;
        let Some(link) = &mut self.link else {
            return;
        };
        let in_flight = link.in_flight.map(|f| f.step);
        match status {
            FitnessMachineStatus::ControlPermissionLost => {
                if link.in_control {
                    link.is_in_doubt();
                    lose_control(link, out);
                    out.push(Output::Event(DeviceEvent::Notice(Notice::ControlLost)));
                }
            }
            FitnessMachineStatus::Reset => {
                // The reset that releases the trainer echoes here, maybe
                // after its response.
                if !expects_reset {
                    lose_control(link, out);
                    // It forgets what it was told.
                    link.had_target = false;
                    link.let_go();
                    out.push(Output::Event(DeviceEvent::Notice(Notice::Reset)));
                }
            }
            FitnessMachineStatus::TargetPowerChanged { watts } => {
                let away = |target: Option<Target>| match target {
                    Some(Target::Power(own)) => i32::from(own).abs_diff(i32::from(watts)),
                    _ => u32::MAX,
                };
                let sent = match in_flight {
                    Some(Step::Target(target)) => Some(target),
                    _ => None,
                };
                // It speaks of the one that is nearest.
                let nearest = away(sent).min(away(desired));
                if away(link.target) < ROUNDS_W && away(link.target) <= nearest {
                    link.takes_up(held(link));
                } else if nearest >= ROUNDS_W {
                    link.puts_aside();
                    out.push(Output::Event(DeviceEvent::Notice(
                        Notice::TargetPowerChanged {
                            watts: i32::from(watts),
                        },
                    )));
                }
            }
            FitnessMachineStatus::StoppedOrPausedByUser { paused } => {
                if in_flight != Some(Step::Run(false)) && !link.was_told_to(false) {
                    match paused {
                        true => link.puts_aside(),
                        false => link.let_go(),
                    }
                    let notice = if paused {
                        Notice::PausedOnDevice
                    } else {
                        Notice::StoppedOnDevice
                    };
                    out.push(Output::Event(DeviceEvent::Notice(notice)));
                }
            }
            FitnessMachineStatus::StoppedBySafetyKey => {
                link.let_go();
                out.push(Output::Event(DeviceEvent::Notice(Notice::StoppedOnDevice)));
            }
            FitnessMachineStatus::StartedOrResumedByUser => {
                link.goes_on();
                if in_flight != Some(Step::Run(true)) && !link.was_told_to(true) {
                    out.push(Output::Event(DeviceEvent::Notice(Notice::StartedOnDevice)));
                }
            }
            FitnessMachineStatus::IndoorBikeSimulationParametersChanged { .. }
            | FitnessMachineStatus::Other { .. } => {}
        }
    }

    /// The write in flight got no answer, or could not be sent.
    fn unanswered(&mut self, out: &mut Vec<Output>) {
        let Some(link) = &mut self.link else {
            return;
        };
        let Some(flight) = link.in_flight.take() else {
            return;
        };
        link.owes_an_answer(self.now + ANSWERS_WITHIN);
        if flight.is_target() {
            // It may have taken this one and not said so. The one before is sent again
            // when it is wanted again.
            link.target = None;
            link.had_target = true;
        }
        if flight.attempt >= MAX_ATTEMPTS {
            link.unanswered = None;
            self.give_up(flight, Refusal::NoResponse, out);
        } else {
            link.unanswered = Some((flight.step, flight.attempt));
        }
    }

    fn blocked(&mut self, out: &mut Vec<Output>) {
        let lets_go = self.shutting_down || self.releasing;
        let Some(link) = &mut self.link else {
            return;
        };
        link.blocked = true;
        if link.in_control {
            link.in_control = false;
            out.push(Output::Event(DeviceEvent::Status(Status::Connected)));
        }
        link.is_in_doubt();
        link.keeps_quiet_until = None;
        let flight = link.in_flight.take().filter(|_| !lets_go);
        self.say_what_it_holds(out);
        out.push(Output::Event(DeviceEvent::Blocked));
        if let Some(flight) = flight {
            refuse(out, flight.step.as_request(), Refusal::NoResponse);
        }
    }

    /// Reports a refusal and moves past the step. What is on the brake after it
    /// comes first: whoever hears of the refusal does not have to guess.
    fn give_up(&mut self, flight: InFlight, reason: Refusal, out: &mut Vec<Output>) {
        if let Some(link) = &mut self.link {
            move_past(link, flight, reason);
            link.keeps_quiet_until = None;
        }
        self.say_what_it_holds(out);
        refuse(out, flight.step.as_request(), reason);
    }

    /// Sends the next write, or finishes a shutdown.
    fn advance(&mut self, now: Duration, out: &mut Vec<Output>) {
        if self.finished {
            return;
        }
        let Some(link) = &mut self.link else {
            if self.shutting_down {
                self.finish(out);
            } else if self.releasing {
                self.released(out);
            }
            return;
        };
        if link.in_flight.is_some() {
            return;
        }
        let lets_go = self.shutting_down || self.releasing;
        if lets_go && link.blocked && link.holds != Hold::Nothing {
            // It cannot be asked, and nobody waits until it can.
            refuse(out, Request::Release, Refusal::NoResponse);
        }
        let next = if lets_go {
            next_release_step(link)
        } else {
            next_step(link, self.running, self.target)
        };
        match next {
            Some(step) => {
                let attempt = match link.unanswered.take() {
                    Some((unanswered, attempt)) if unanswered.asks_like(step) => attempt + 1,
                    _ => 1,
                };
                link.in_flight = Some(InFlight {
                    step,
                    attempt,
                    deadline: now + RESPONSE_TIMEOUT,
                    before: link.sends(step),
                });
                // Said before it is sent: the link may go in between.
                self.say_what_it_holds(out);
                out.push(Output::Write(step.request()));
            }
            None if self.shutting_down => self.finish(out),
            None if self.releasing && link.release_failed => out.push(Output::Disconnect),
            None if self.releasing => self.released(out),
            None => {}
        }
    }

    /// Nobody asks it for anything after that, so what it has not confirmed by
    /// now stays in doubt.
    fn asks_no_more(&mut self, out: &mut Vec<Output>) {
        if let Some(link) = &mut self.link {
            link.is_in_doubt();
            link.keeps_quiet_until = None;
        }
        self.say_what_it_holds(out);
    }

    /// From here on it is only listened to.
    fn released(&mut self, out: &mut Vec<Output>) {
        self.asks_no_more(out);
        self.releasing = false;
        self.asked = false;
        self.running = true;
        self.target = None;
        if let Some(link) = &mut self.link {
            *link = Link {
                control_point: link.control_point,
                blocked: link.blocked,
                holds: link.holds,
                had_target: link.had_target,
                ..Link::default()
            };
        }
        out.push(Output::Event(DeviceEvent::Released));
    }

    fn finish(&mut self, out: &mut Vec<Output>) {
        self.asks_no_more(out);
        self.finished = true;
        out.push(Output::Finished);
    }
}

fn next_step(link: &Link, running: bool, target: Option<Target>) -> Option<Step> {
    if !link.control_point || link.blocked {
        return None;
    }
    if !link.in_control {
        return (link.want_control && !link.control_refused).then_some(Step::TakeControl);
    }
    if !link.was_told_to(running) {
        return Some(Step::Run(running));
    }
    match target {
        Some(target)
            if running && link.target != Some(target) && link.refused_target != Some(target) =>
        {
            Some(Step::Target(target))
        }
        _ => None,
    }
}

/// Stop, then reset. Control is taken first only if it is still ours to
/// take: a trainer that was asked for nothing, or that another app took over,
/// is left alone. One that refused control is asked once more when it may hold
/// a load: see [`FtmsController::ask_once_more`].
fn next_release_step(link: &Link) -> Option<Step> {
    if !link.control_point || link.blocked || link.released {
        return None;
    }
    if !link.in_control {
        return (link.want_control && !link.control_refused).then_some(Step::TakeControl);
    }
    if !link.was_told_to(false) {
        return Some(Step::Run(false));
    }
    Some(Step::Release)
}

fn succeeded(link: &mut Link, step: Step, out: &mut Vec<Output>) {
    match step {
        Step::TakeControl => {
            link.in_control = true;
            out.push(Output::Event(DeviceEvent::Status(Status::InControl)));
        }
        Step::Run(running) => {
            link.running = Some(running);
            link.refused_run = None;
            link.goes_on();
        }
        Step::Target(target) => {
            link.target = Some(target);
            link.had_target |= matches!(target, Target::Power(_));
            link.holds = held(link);
            link.not_permitted = 0;
        }
        Step::Release => {
            link.released = true;
            link.in_control = false;
            link.had_target = false;
            link.holds = Hold::Nothing;
            out.push(Output::Event(DeviceEvent::Status(Status::Connected)));
        }
    }
}

/// The power target the trainer has confirmed and is running with.
fn held(link: &Link) -> Hold {
    // It was told to stop and never answered: only an answer ends that.
    let is_silent = link.holds == Hold::Unsure && link.refused_run == Some(false);
    match link.target {
        _ if link.running == Some(false) => Hold::Nothing,
        // It owes an answer: nobody knows more than before.
        _ if !link.in_control || is_silent => link.holds,
        Some(Target::Power(watts)) => Hold::Power(watts),
        Some(_) => Hold::Nothing,
        // It has confirmed none since.
        None => link.holds,
    }
}

/// Moves past a step that was refused, so that it does not block the ones after
/// it.
fn move_past(link: &mut Link, flight: InFlight, reason: Refusal) {
    match flight.step {
        Step::TakeControl => {
            link.control_refused = true;
            link.is_in_doubt();
        }
        // A trainer that does not take start or stop is used as it is.
        Step::Run(running) => {
            (link.running, link.refused_run) = (None, Some(running));
            if reason == Refusal::NoResponse {
                link.is_in_doubt();
            }
        }
        Step::Target(target) => {
            // Whether it still holds the one before is not known: that one is
            // sent again when it is wanted again.
            link.refused_target = Some(target);
            link.target = None;
            link.refuses(flight);
            if reason == Refusal::NoResponse && flight.is_target() {
                // It may have taken it and not said so.
                link.holds = Hold::Unsure;
            }
        }
        Step::Release => {
            link.released = true;
            link.release_failed = true;
            link.is_in_doubt();
        }
    }
}

/// Control is gone, and it is not taken back until the next command. What the
/// trainer holds after that is for the caller to say: [`Link::let_go`] or
/// [`Link::is_in_doubt`].
fn lose_control(link: &mut Link, out: &mut Vec<Output>) {
    if link.in_control {
        out.push(Output::Event(DeviceEvent::Status(Status::Connected)));
    }
    link.in_control = false;
    link.want_control = false;
    (link.running, link.refused_run) = (None, None);
    link.target = None;
    // That is no answer that may still come.
    link.keeps_quiet_until = None;
}

fn refuse(out: &mut Vec<Output>, request: Request, reason: Refusal) {
    out.push(Output::Event(DeviceEvent::Refused { request, reason }));
}

fn refusal(result: ResultCode) -> Refusal {
    match result {
        ResultCode::OpCodeNotSupported => Refusal::NotSupported,
        ResultCode::InvalidParameter => Refusal::InvalidParameter,
        ResultCode::ControlNotPermitted => Refusal::NotPermitted,
        ResultCode::Success | ResultCode::OperationFailed | ResultCode::Reserved(_) => {
            Refusal::Failed
        }
    }
}

/// Clamps a target power to the supported range, if known, and reports a
/// change.
fn clamp_power(capabilities: Option<Capabilities>, watts: u16, out: &mut Vec<Output>) -> u16 {
    let Some(range) = capabilities.and_then(|c| c.power_range) else {
        return watts;
    };
    let applied = range.clamp(watts);
    if applied != watts {
        out.push(Output::Event(DeviceEvent::TargetClamped {
            requested_w: watts,
            applied_w: applied,
        }));
    }
    applied
}

/// A resistance level in tenths, as FTMS 1.0 sends it.
fn resistance_tenths(level: f64) -> u8 {
    (level * 10.0).round().clamp(0.0, f64::from(u8::MAX)) as u8
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::PowerRange;

    use super::*;

    const SUCCESS: u8 = 0x01;
    const NOT_SUPPORTED: u8 = 0x02;
    const INVALID_PARAMETER: u8 = 0x03;
    const NOT_PERMITTED: u8 = 0x05;

    fn t2() -> Capabilities {
        Capabilities {
            target_power: true,
            target_resistance: true,
            power_range: Some(PowerRange {
                min_w: 0,
                max_w: 2000,
                step_w: 1,
            }),
            resistance_range: None,
            ..Capabilities::default()
        }
    }

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    fn write(request: ControlRequest) -> Output {
        Output::Write(request)
    }

    fn event(event: DeviceEvent) -> Output {
        Output::Event(event)
    }

    fn holding(watts: impl Into<Option<u16>>) -> Output {
        let hold = watts.into().map_or(Hold::Nothing, Hold::Power);
        event(DeviceEvent::Holding(hold))
    }

    fn coming() -> Output {
        event(DeviceEvent::Holding(Hold::Coming))
    }

    fn unsure() -> Output {
        event(DeviceEvent::Holding(Hold::Unsure))
    }

    fn power(watts: u16) -> ControlRequest {
        ControlRequest::SetTargetPower {
            watts: watts as i16,
        }
    }

    /// A controller driven by hand, with its own clock.
    struct Bench {
        ctl: FtmsController,
        now: Duration,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                ctl: FtmsController::new(),
                now: Duration::ZERO,
            }
        }

        fn input(&mut self, input: Input<'_>) -> Vec<Output> {
            self.ctl.handle(self.now, input)
        }

        fn connect(&mut self, capabilities: Capabilities) -> Vec<Output> {
            self.input(Input::Connected {
                capabilities,
                control_point: true,
            })
        }

        fn respond(&mut self, op_code: u8, result: u8) -> Vec<Output> {
            self.input(Input::ControlPointIndication(&[0x80, op_code, result]))
        }

        fn command(&mut self, command: Command) -> Vec<Output> {
            self.input(Input::Command(command))
        }

        fn at(&mut self, seconds: f64) -> Vec<Output> {
            self.now = secs(seconds);
            self.input(Input::Tick)
        }

        /// Asks for control, connects and answers every write with success
        /// until the trainer is idle, returning everything written.
        fn connect_and_settle(&mut self, capabilities: Capabilities) -> Vec<ControlRequest> {
            self.command(Command::Start);
            let out = self.connect(capabilities);
            self.settle(out)
        }

        fn settle(&mut self, mut out: Vec<Output>) -> Vec<ControlRequest> {
            let mut written = Vec::new();
            while let Some(request) = out.iter().find_map(|o| match o {
                Output::Write(r) => Some(*r),
                _ => None,
            }) {
                written.push(request);
                out = self.respond(request.op_code(), SUCCESS);
            }
            written
        }
    }

    #[test]
    fn takes_control_starts_then_sends_target() {
        let mut b = Bench::new();
        // A target set before the link is up is held until it is.
        assert_eq!(b.command(Command::SetTargetPower { watts: 150 }), vec![]);
        assert_eq!(b.connect(t2()), vec![write(ControlRequest::RequestControl)]);
        assert!(!b.ctl.in_control());
        assert_eq!(
            b.respond(0x00, SUCCESS),
            vec![
                event(DeviceEvent::Status(Status::InControl)),
                write(ControlRequest::StartOrResume)
            ]
        );
        assert!(b.ctl.in_control());
        assert_eq!(b.respond(0x07, SUCCESS), vec![coming(), write(power(150))]);
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(150)]);
        // A new target goes out at once.
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 200 }),
            vec![write(power(200))]
        );
        assert_eq!(power(200).encode(), [0x05, 0xC8, 0x00]);
    }

    /// Everything it has said of what the trainer holds, in order.
    fn holds(out: &[Output]) -> Vec<Hold> {
        let own = out.iter().filter_map(|o| match o {
            Output::Event(DeviceEvent::Holding(hold)) => Some(*hold),
            _ => None,
        });
        own.collect()
    }

    #[test]
    fn a_target_may_be_on_the_brake_from_the_moment_it_is_sent() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        let out = b.command(Command::SetTargetPower { watts: 150 });
        // Said before it is sent.
        assert_eq!(out, [coming(), write(power(150))]);
        // The link goes before there is an answer: nobody knows.
        assert_eq!(b.input(Input::Disconnected), [unsure()]);
        // Nor on a new link, until it confirms that it has stopped.
        b.command(Command::Stop);
        let mut out = b.connect(t2());
        out.extend(b.respond(0x00, SUCCESS));
        assert_eq!(holds(&out), []);
        assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
    }

    #[test]
    fn a_load_of_an_earlier_task_counts_until_it_has_stopped() {
        let mut b = Bench::new();
        b.ctl = FtmsController::new().left_with_a_load();
        b.command(Command::Stop);
        assert_eq!(b.connect(t2()), vec![write(ControlRequest::RequestControl)]);
        b.command(Command::Release);
        b.respond(0x00, SUCCESS);
        assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
        assert_eq!(
            b.respond(0x01, SUCCESS).last(),
            Some(&event(DeviceEvent::Released))
        );
    }

    #[test]
    fn a_target_that_is_refused_leaves_what_was_there_before() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(holds(&b.respond(0x05, INVALID_PARAMETER)), [Hold::Nothing]);
        // Sent twice, and only the second one is refused.
        b.command(Command::SetTargetPower { watts: 160 });
        let deadline = b.ctl.next_deadline().unwrap().as_secs_f64();
        assert_eq!(b.at(deadline), vec![write(power(160))]);
        assert_eq!(holds(&b.respond(0x05, INVALID_PARAMETER)), [Hold::Unsure]);
        // One that it holds stays there while the next one is under way.
        b.command(Command::SetTargetPower { watts: 170 });
        assert_eq!(holds(&b.respond(0x05, SUCCESS)), [Hold::Power(170)]);
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 180 }),
            vec![write(power(180))]
        );
        assert_eq!(b.input(Input::Disconnected).len(), 1);
    }

    #[test]
    fn a_trainer_asked_for_nothing_is_only_listened_to() {
        let mut b = Bench::new();
        assert_eq!(b.connect(t2()), vec![]);
        // What others do with it is no news.
        assert_eq!(b.input(Input::MachineStatus(&[0x01])), vec![]);
        // And leaving writes nothing.
        assert_eq!(b.input(Input::Shutdown), vec![Output::Finished]);

        // Nor when it was asked and released before.
        let mut b = Bench::new();
        b.connect(t2());
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 150 }),
            vec![write(ControlRequest::RequestControl)]
        );
    }

    #[test]
    fn release_stops_and_resets_and_keeps_listening() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        assert_eq!(
            b.command(Command::Release),
            vec![write(ControlRequest::Stop)]
        );
        // Nothing is taken before it is done.
        assert_eq!(b.command(Command::SetTargetPower { watts: 200 }), vec![]);
        assert_eq!(
            b.respond(0x08, SUCCESS),
            vec![holding(None), write(ControlRequest::Reset)]
        );
        assert_eq!(
            b.respond(0x01, SUCCESS),
            vec![
                event(DeviceEvent::Status(Status::Connected)),
                event(DeviceEvent::Released)
            ]
        );
        // The echo of the reset may come after its response.
        assert_eq!(b.input(Input::MachineStatus(&[0x01])), vec![]);
        // A reconnect between two rides asks for nothing.
        b.input(Input::Disconnected);
        assert_eq!(b.connect(t2()), vec![]);
        // The next ride asks anew.
        let out = b.command(Command::SetTargetPower { watts: 180 });
        assert_eq!(
            b.settle(out),
            vec![
                ControlRequest::RequestControl,
                ControlRequest::StartOrResume,
                power(180)
            ]
        );
    }

    #[test]
    fn release_answers_at_once_when_there_is_nothing_to_release() {
        let released = vec![event(DeviceEvent::Released)];
        let mut b = Bench::new();
        assert_eq!(b.command(Command::Release), released);
        // Without a link; the target does not come back with it.
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(b.command(Command::Release), released);
        assert_eq!(b.connect(t2()), vec![]);
        // Control was refused.
        b.command(Command::Start);
        b.respond(0x00, NOT_PERMITTED);
        assert_eq!(b.command(Command::Release), released);
        // Another app took it over.
        let out = b.command(Command::Start);
        b.settle(out);
        b.input(Input::MachineStatus(&[0xFF]));
        assert_eq!(b.command(Command::Release), released);
        // The link drops on the way: the trainer lets go by itself.
        let out = b.command(Command::Start);
        b.settle(out);
        assert_eq!(
            b.command(Command::Release),
            vec![write(ControlRequest::Stop)]
        );
        assert_eq!(b.input(Input::Disconnected), released);
    }

    #[test]
    fn a_reset_not_confirmed_drops_the_link() {
        for answer in [Some(NOT_SUPPORTED), None] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            b.command(Command::Release);
            b.respond(0x08, SUCCESS);
            let out = match answer {
                Some(result) => b.respond(0x01, result),
                None => {
                    b.at(3.0);
                    b.at(6.0);
                    b.at(9.0)
                }
            };
            assert_eq!(out.last(), Some(&Output::Disconnect), "{out:?}");
            assert_eq!(
                b.input(Input::Disconnected),
                vec![event(DeviceEvent::Released)]
            );
        }
    }

    #[test]
    fn holding_is_what_the_trainer_has_confirmed() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        // On the way to a new target it holds the one before.
        b.command(Command::SetTargetPower { watts: 200 });
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(200)]);
        // Set by somebody else, and back.
        let out = b.input(Input::MachineStatus(&[0x08, 0x2C, 0x01]));
        assert_eq!(holds(&out), [Hold::Aside]);
        let out = b.input(Input::MachineStatus(&[0x08, 0xC8, 0x00]));
        assert_eq!(out, vec![holding(200)]);
        // Stopped and started on the trainer.
        let out = b.input(Input::MachineStatus(&[0x02, 0x01]));
        assert_eq!(out.last(), Some(&holding(None)));
        assert_eq!(b.input(Input::MachineStatus(&[0x04])), vec![holding(200)]);
        // Refused: what it does now is not known, so the target before is
        // sent again when it is wanted again.
        b.command(Command::SetTargetPower { watts: 210 });
        let out = b.respond(0x05, INVALID_PARAMETER);
        assert_eq!(out.first(), Some(&unsure()));
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 200 }),
            vec![write(power(200))]
        );
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(200)]);
        // Resistance is no power target, and a lost link leaves a doubt.
        b.command(Command::SetResistance { level: 0.5 });
        assert_eq!(b.respond(0x04, SUCCESS), vec![holding(None)]);
        b.command(Command::SetTargetPower { watts: 200 });
        b.respond(0x05, SUCCESS);
        assert_eq!(b.input(Input::Disconnected), vec![unsure()]);
    }

    #[test]
    fn takes_control_on_connect_without_a_target() {
        let mut b = Bench::new();
        assert_eq!(
            b.connect_and_settle(t2()),
            vec![
                ControlRequest::RequestControl,
                ControlRequest::StartOrResume
            ]
        );
        assert_eq!(b.ctl.next_deadline(), None);
    }

    #[test]
    fn reconnect_takes_control_again_and_resends_target() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 200 });
        b.connect_and_settle(t2());
        assert_eq!(b.input(Input::Disconnected), vec![unsure()]);
        assert!(!b.ctl.in_control());
        // Commands while the link is down are kept, not written.
        assert_eq!(b.command(Command::SetTargetPower { watts: 220 }), vec![]);
        assert_eq!(
            b.connect_and_settle(t2()),
            vec![
                ControlRequest::RequestControl,
                ControlRequest::StartOrResume,
                power(220)
            ]
        );
        assert!(b.ctl.in_control());
    }

    #[test]
    fn one_write_in_flight_and_targets_coalesce() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 100 }),
            vec![coming(), write(power(100))]
        );
        assert_eq!(b.command(Command::SetTargetPower { watts: 150 }), vec![]);
        assert_eq!(b.command(Command::SetTargetPower { watts: 200 }), vec![]);
        // Only the latest target follows the response.
        assert_eq!(
            b.respond(0x05, SUCCESS),
            vec![holding(100), write(power(200))]
        );
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(200)]);
        // The same target again is not written again.
        assert_eq!(b.command(Command::SetTargetPower { watts: 200 }), vec![]);
    }

    #[test]
    fn timeout_retries_then_gives_up() {
        let mut b = Bench::new();
        b.command(Command::Start);
        assert_eq!(b.connect(t2()), vec![write(ControlRequest::RequestControl)]);
        assert_eq!(b.ctl.next_deadline(), Some(RESPONSE_TIMEOUT));
        assert_eq!(b.at(2.9), vec![]);
        assert_eq!(b.at(3.0), vec![write(ControlRequest::RequestControl)]);
        assert_eq!(b.ctl.next_deadline(), Some(secs(6.0)));
        assert_eq!(b.at(6.0), vec![write(ControlRequest::RequestControl)]);
        assert_eq!(
            b.at(9.0),
            vec![event(DeviceEvent::Refused {
                request: Request::TakeControl,
                reason: Refusal::NoResponse
            })]
        );
        assert_eq!(b.ctl.next_deadline(), None);
        assert_eq!(b.at(20.0), vec![]);
        // The next command tries again.
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 120 }),
            vec![write(ControlRequest::RequestControl)]
        );
    }

    #[test]
    fn late_response_after_retry_completes_the_write() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 180 });
        assert_eq!(b.at(3.0), vec![write(power(180))]);
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(180)]);
        assert_eq!(b.ctl.next_deadline(), None);
    }

    #[test]
    fn failed_write_is_retried_with_the_latest_target() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 180 });
        b.command(Command::SetTargetPower { watts: 190 });
        // The write of 180 failed; 190 is what is wanted now.
        assert_eq!(b.input(Input::WriteFailed), vec![write(power(190))]);
        assert_eq!(b.input(Input::WriteFailed), vec![write(power(190))]);
        // It may have taken one of them and not said so.
        assert_eq!(
            b.input(Input::WriteFailed),
            vec![
                unsure(),
                event(DeviceEvent::Refused {
                    request: Request::Command(Command::SetTargetPower { watts: 190 }),
                    reason: Refusal::NoResponse
                })
            ]
        );
    }

    #[test]
    fn target_clamped_to_supported_range() {
        let mut b = Bench::new();
        let capabilities = Capabilities {
            power_range: Some(PowerRange {
                min_w: 25,
                max_w: 1000,
                step_w: 1,
            }),
            ..t2()
        };
        b.connect_and_settle(capabilities);
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 1500 }),
            vec![
                event(DeviceEvent::TargetClamped {
                    requested_w: 1500,
                    applied_w: 1000
                }),
                coming(),
                write(power(1000))
            ]
        );
        b.respond(0x05, SUCCESS);
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 10 }),
            vec![
                event(DeviceEvent::TargetClamped {
                    requested_w: 10,
                    applied_w: 25
                }),
                write(power(25))
            ]
        );
    }

    #[test]
    fn target_set_before_connect_is_clamped_on_connect() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 2500 });
        let out = b.connect(t2());
        assert_eq!(
            out,
            vec![
                event(DeviceEvent::TargetClamped {
                    requested_w: 2500,
                    applied_w: 2000
                }),
                write(ControlRequest::RequestControl)
            ]
        );
        assert_eq!(
            b.settle(out),
            vec![
                ControlRequest::RequestControl,
                ControlRequest::StartOrResume,
                power(2000)
            ]
        );
    }

    #[test]
    fn rejected_command_is_reported_and_not_repeated() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 150 }),
            vec![coming(), write(power(150))]
        );
        assert_eq!(
            b.respond(0x05, INVALID_PARAMETER),
            vec![
                // First, so that nobody warns of a load that never was.
                holding(None),
                event(DeviceEvent::Refused {
                    request: Request::Command(Command::SetTargetPower { watts: 150 }),
                    reason: Refusal::InvalidParameter
                }),
            ]
        );
        assert_eq!(b.at(10.0), vec![]);
        // Another target is tried.
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 160 }),
            vec![coming(), write(power(160))]
        );
    }

    #[test]
    fn unsupported_start_does_not_block_the_target() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect(t2());
        b.respond(0x00, SUCCESS);
        assert_eq!(
            b.respond(0x07, NOT_SUPPORTED),
            vec![
                event(DeviceEvent::Refused {
                    request: Request::Command(Command::Start),
                    reason: Refusal::NotSupported
                }),
                coming(),
                write(power(150))
            ]
        );
    }

    #[test]
    fn refused_control_is_reported() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect(t2());
        assert_eq!(
            b.respond(0x00, NOT_PERMITTED),
            vec![event(DeviceEvent::Refused {
                request: Request::TakeControl,
                reason: Refusal::NotPermitted
            })]
        );
        assert!(!b.ctl.in_control());
        assert_eq!(b.at(10.0), vec![]);
    }

    /// Lost under a load, back, and control refused.
    fn back_without_control() -> (Bench, Output) {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        assert_eq!(b.input(Input::Disconnected), vec![unsure()]);
        assert_eq!(b.connect(t2()), vec![write(ControlRequest::RequestControl)]);
        let refused = event(DeviceEvent::Refused {
            request: Request::TakeControl,
            reason: Refusal::NotPermitted,
        });
        assert_eq!(b.respond(0x00, NOT_PERMITTED), vec![refused.clone()]);
        (b, refused)
    }

    /// Nothing else can take away what it may still hold, so whoever lets go
    /// of it asks for control once more.
    #[test]
    fn a_release_asks_once_more_for_control_that_was_refused_under_a_load() {
        for shuts_down in [false, true] {
            let (mut b, _) = back_without_control();
            let out = match shuts_down {
                false => b.command(Command::Release),
                true => b.input(Input::Shutdown),
            };
            assert_eq!(out, vec![write(ControlRequest::RequestControl)]);
            assert_eq!(
                b.respond(0x00, SUCCESS),
                vec![
                    event(DeviceEvent::Status(Status::InControl)),
                    write(ControlRequest::Stop)
                ]
            );
            assert_eq!(
                b.respond(0x08, SUCCESS),
                vec![holding(None), write(ControlRequest::Reset)]
            );
            let last = match shuts_down {
                false => event(DeviceEvent::Released),
                true => Output::Finished,
            };
            assert_eq!(
                b.respond(0x01, SUCCESS),
                vec![event(DeviceEvent::Status(Status::Connected)), last]
            );
            assert!(!b.ctl.holds_on());
        }
    }

    /// One that refuses once more cannot be asked. The release is over then,
    /// and what the trainer holds is as unknown as before.
    #[test]
    fn a_release_that_gets_no_control_leaves_the_doubt() {
        let (mut b, refused) = back_without_control();
        assert_eq!(
            b.command(Command::Release),
            vec![write(ControlRequest::RequestControl)]
        );
        assert_eq!(
            b.respond(0x00, NOT_PERMITTED),
            vec![refused, event(DeviceEvent::Released)]
        );
        assert!(b.ctl.holds_on());
        // Nor does the next link ask by itself.
        b.input(Input::Disconnected);
        assert_eq!(b.connect(t2()), vec![]);
        assert!(b.ctl.holds_on());
    }

    /// Another app has it: that one is left alone, and what it holds then is
    /// not known.
    #[test]
    fn a_release_does_not_take_back_what_another_app_took_over() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::MachineStatus(&[0xFF]));
        assert_eq!(
            b.command(Command::Release),
            vec![event(DeviceEvent::Released)]
        );
        assert!(b.ctl.holds_on());
    }

    /// It goes on with the load when the pedals turn again, and nobody could
    /// take it away then.
    #[test]
    fn a_pause_under_a_load_is_a_doubt_once_the_trainer_cannot_be_asked() {
        let (pause, stop) = (&[0x02, 0x02][..], &[0x02, 0x01][..]);
        let taken = Input::MachineStatus(&[0xFF]);
        for gone in [Input::Disconnected, Input::Blocked, taken] {
            for (said, under_a_load, left) in [
                (vec![pause], true, vec![Hold::Unsure]),
                // It may say so more than once.
                (vec![pause, pause], true, vec![Hold::Unsure]),
                // Nothing goes on after a stop, nor without a load.
                (vec![stop], true, vec![]),
                (vec![pause, stop], true, vec![]),
                (vec![pause], false, vec![]),
            ] {
                let mut b = Bench::new();
                if under_a_load {
                    b.command(Command::SetTargetPower { watts: 150 });
                }
                b.connect_and_settle(t2());
                let out: Vec<_> = said
                    .iter()
                    .flat_map(|own| b.input(Input::MachineStatus(own)))
                    .collect();
                let mut expected: Vec<_> = said
                    .iter()
                    .filter(|_| under_a_load)
                    .map(|own| {
                        if *own == pause {
                            Hold::Aside
                        } else {
                            Hold::Nothing
                        }
                    })
                    .collect();
                expected.dedup();
                assert_eq!(holds(&out), expected);
                assert_eq!(holds(&b.input(gone)), left, "{gone:?} after {said:?}");
            }
        }
    }

    /// The same when it has forgotten who controls it, and gives control to
    /// nobody then.
    #[test]
    fn a_pause_under_a_load_is_a_doubt_when_control_does_not_come_back() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::MachineStatus(&[0x02, 0x02]));
        assert_eq!(holds(&b.command(Command::Release)), []);
        assert_eq!(holds(&b.respond(0x08, NOT_PERMITTED)), [Hold::Unsure]);
        let out = b.respond(0x00, NOT_PERMITTED);
        assert_eq!(holds(&out), []);
        assert_eq!(out.last(), Some(&event(DeviceEvent::Released)));
        assert!(b.ctl.holds_on());
    }

    /// The pedals stand still, and the load is there again with the next stroke.
    #[test]
    fn a_pause_ends_no_doubt_about_a_trainer_that_cannot_be_asked() {
        let pause = Input::MachineStatus(&[0x02, 0x02]);
        let refused = || {
            let (mut b, _) = back_without_control();
            b.command(Command::Release);
            b.respond(0x00, NOT_PERMITTED);
            b
        };
        let asked = || {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            b.input(Input::Disconnected);
            b.connect(t2());
            b
        };
        let after = |input: Input<'static>| {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            assert_eq!(holds(&b.input(input)), [Hold::Unsure]);
            b
        };
        for (case, mut b) in [
            ("refused twice", refused()),
            ("asked, and has not answered yet", asked()),
            ("stands still", after(Input::Blocked)),
            ("taken over", after(Input::MachineStatus(&[0xFF]))),
        ] {
            for _ in 0..2 {
                assert_eq!(holds(&b.input(pause)), [], "{case}");
                assert!(b.ctl.holds_on(), "{case}");
            }
            // whoever sits on it stops it with a key: that is an end
            let out = b.input(Input::MachineStatus(&[0x02, 0x01]));
            assert_eq!(holds(&out), [Hold::Nothing], "{case}");
        }
    }

    /// Once it has confirmed a stop of ours, a pause of its own is over.
    #[test]
    fn a_pause_that_was_followed_by_our_stop_leaves_no_doubt() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::MachineStatus(&[0x02, 0x02]));
        let out = b.command(Command::Stop);
        assert_eq!(b.settle(out), [ControlRequest::Stop]);
        assert_eq!(b.input(Input::Disconnected), vec![]);
        assert!(!b.ctl.holds_on());
    }

    /// A pause of its own, or other watts, are no answer to us: it may brake
    /// again with the next stroke. Only a stop or a reset that it confirms is one.
    #[test]
    fn a_load_that_it_put_aside_is_a_doubt_until_it_confirms_that_it_let_go() {
        for says in [&[0x02, 0x02][..], &[0x08, 0x64, 0x00][..]] {
            for closes in [false, true] {
                let begins = || {
                    let mut b = Bench::new();
                    b.command(Command::SetTargetPower { watts: 150 });
                    b.connect_and_settle(t2());
                    let out = b.input(Input::MachineStatus(says));
                    assert_eq!(holds(&out), [Hold::Aside], "{says:?}");
                    let out = match closes {
                        true => b.input(Input::Shutdown),
                        false => b.command(Command::Release),
                    };
                    assert_eq!(out, [write(ControlRequest::Stop)]);
                    b
                };
                let mut b = begins();
                assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
                let mut b = begins();
                assert_eq!(holds(&b.respond(0x08, NOT_SUPPORTED)), []);
                assert_eq!(holds(&b.respond(0x01, SUCCESS)), [Hold::Nothing]);
                // it answers nothing
                let mut b = begins();
                let all = [3.0, 6.0, 9.0, 12.0, 15.0, 18.0].map(|at| b.at(at));
                assert_eq!(holds(&all.concat()), [Hold::Unsure]);
                assert!(b.ctl.holds_on(), "{says:?} {closes}");
            }
        }
    }

    /// The target before the pause was refused, so nobody knows with which it
    /// goes on.
    #[test]
    fn a_trainer_that_goes_on_after_a_pause_may_hold_what_was_in_doubt() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        assert_eq!(holds(&b.respond(0x05, NOT_SUPPORTED)), [Hold::Unsure]);
        let out = b.input(Input::MachineStatus(&[0x02, 0x02]));
        assert_eq!(holds(&out), [Hold::Aside]);
        assert_eq!(
            holds(&b.input(Input::MachineStatus(&[0x04]))),
            [Hold::Unsure]
        );
    }

    /// It has paused with a load of ours, which nobody has asked it to forget.
    #[test]
    fn a_load_that_it_put_aside_is_not_forgotten_with_what_comes_after_that() {
        let paused = || {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            let out = b.input(Input::MachineStatus(&[0x02, 0x02]));
            assert_eq!(holds(&out), [Hold::Aside]);
            b
        };
        // The next target never got there: control was gone.
        let mut b = paused();
        b.command(Command::SetTargetPower { watts: 200 });
        let out = b.input(Input::MachineStatus(&[0xFF]));
        assert_eq!(holds(&out), [Hold::Unsure]);
        assert_eq!(holds(&b.respond(0x05, NOT_PERMITTED)), []);
        // It was told to go on.
        let mut b = paused();
        b.input(Input::Disconnected);
        b.connect(t2());
        b.respond(0x00, SUCCESS);
        let out = b.input(Input::MachineStatus(&[0x02, 0x02]));
        assert_eq!(holds(&out), [Hold::Aside]);
        assert_eq!(holds(&b.respond(0x07, SUCCESS)), [Hold::Unsure]);
    }

    /// Whatever it sends after that is no word of the stop.
    #[test]
    fn a_stop_that_was_not_confirmed_is_no_end_of_the_load() {
        let (target, started) = (&[0x08, 0x96, 0x00][..], &[0x04][..]);
        for says in [target, started] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            assert_eq!(b.command(Command::Release), [write(ControlRequest::Stop)]);
            let again = write(ControlRequest::Stop);
            assert_eq!(b.at(3.0), [unsure(), again.clone()]);
            assert_eq!(b.at(6.0), [again]);
            // The reset is all that is left, and the stop is not sent again.
            let out = b.at(9.0);
            assert_eq!(out.last(), Some(&write(ControlRequest::Reset)));
            let out = b.input(Input::MachineStatus(says));
            assert_eq!(holds(&out), [], "{says:?}");
            assert_eq!(holds(&b.respond(0x01, SUCCESS)), [Hold::Nothing]);
        }
    }

    #[test]
    fn a_trainer_that_refused_to_stop_can_be_started_again() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        assert_eq!(b.command(Command::Stop), [write(ControlRequest::Stop)]);
        b.respond(0x08, NOT_SUPPORTED);
        assert_eq!(b.command(Command::Stop), []);
        let start = [write(ControlRequest::StartOrResume)];
        assert_eq!(b.command(Command::Start), start);
    }

    /// It left the stop without an answer, and was told to start after that. So it
    /// is told to stop once more.
    #[test]
    fn a_stop_is_sent_again_after_a_start() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::Stop);
        for at in [3.0, 6.0, 9.0] {
            b.at(at);
        }
        let start = [write(ControlRequest::StartOrResume)];
        assert_eq!(b.command(Command::Start), start);
        assert_eq!(b.command(Command::Release), []);
        assert_eq!(b.at(12.0), [write(ControlRequest::Stop)]);
    }

    /// A key that starts it is no word of a stop that it does not know.
    #[test]
    fn a_trainer_that_refused_to_stop_may_be_started_by_hand() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::Stop);
        assert_eq!(holds(&b.respond(0x08, NOT_SUPPORTED)), []);
        let out = b.input(Input::MachineStatus(&[0x03]));
        assert_eq!(holds(&out), [Hold::Nothing]);
        let out = b.input(Input::MachineStatus(&[0x04]));
        assert_eq!(holds(&out), [Hold::Power(150)]);
    }

    /// It may have taken the target and not said so.
    #[test]
    fn a_target_without_an_answer_ends_what_was_put_aside() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        let paused = Input::MachineStatus(&[0x02, 0x02]);
        assert_eq!(holds(&b.input(paused)), [Hold::Aside]);
        assert_eq!(
            holds(&b.command(Command::SetTargetPower { watts: 160 })),
            []
        );
        assert_eq!(holds(&b.at(3.0)), []);
        assert_eq!(holds(&b.at(4.0)), [Hold::Unsure]);
    }

    /// It may have taken it, and nobody is asked for it any more once it is to let
    /// go.
    #[test]
    fn a_first_target_is_on_its_way_no_longer_than_an_answer_takes() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        let out = b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(holds(&out), [Hold::Coming]);
        b.command(Command::Release);
        assert_eq!(b.at(3.0), [write(ControlRequest::Stop)]);
        // It knows no stop, and no reset. That is no slow answer.
        b.now = secs(3.1);
        assert_eq!(holds(&b.respond(0x08, NOT_SUPPORTED)), [Hold::Unsure]);
        assert_eq!(holds(&b.respond(0x01, NOT_SUPPORTED)), []);
    }

    /// It puts the load aside while the next one is on its way, goes on with it, and
    /// refuses the next one.
    #[test]
    fn a_load_that_it_has_taken_up_again_is_not_forgotten_with_the_next_one() {
        let paused: (&[u8], _) = (&[0x02, 0x02], Hold::Aside);
        let by_key: (&[u8], _) = (&[0x03], Hold::Nothing);
        let other: (&[u8], _) = (&[0x08, 0xC8, 0x00], Hold::Aside);
        let starts: &[u8] = &[0x04];
        let ours: &[u8] = &[0x08, 0x96, 0x00];
        for ((stops, held), goes_on) in [(paused, starts), (by_key, starts), (other, ours)] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            assert_eq!(holds(&b.input(Input::MachineStatus(stops))), [held]);
            b.command(Command::SetTargetPower { watts: 160 });
            let out = b.input(Input::MachineStatus(goes_on));
            assert_eq!(holds(&out), [Hold::Power(150)], "{stops:?}");
            let out = b.respond(0x05, NOT_SUPPORTED);
            assert_eq!(holds(&out), [Hold::Unsure], "{stops:?}");
        }
    }

    /// Whatever it was asked for before: nobody sits on a load for longer without a
    /// word.
    #[test]
    fn a_trainer_that_does_not_let_go_in_time_is_a_doubt() {
        // When it answers to the target before that, if there is one and if it does.
        for (answers, doubt) in [
            (None, 3.0),
            (Some(0.5), 3.0),
            (Some(2.9), 3.9),
            (Some(9.0), 4.0),
        ] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            if answers.is_some() {
                b.command(Command::SetTargetPower { watts: 200 });
            }
            b.command(Command::Release);
            if let Some(at) = answers.filter(|at| *at < 3.0) {
                b.now = secs(at);
                let out = b.respond(0x05, SUCCESS);
                assert_eq!(out, [holding(200), write(ControlRequest::Stop)]);
            }
            let mut said = Vec::new();
            for _ in 0..5 {
                if !said.is_empty() {
                    break;
                }
                let next = [b.ctl.next_deadline(), b.ctl.doubts_by()];
                b.now = next.into_iter().flatten().min().unwrap();
                said = holds(&b.input(Input::Tick));
            }
            let expected = (vec![Hold::Unsure], secs(doubt));
            assert_eq!((said, b.now), expected, "{answers:?}");
            // An answer still ends it.
            assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
        }
    }

    /// The target before the stop does not get out, so that no answer can be missing.
    #[test]
    fn a_write_that_hangs_puts_the_doubt_about_a_release_off_no_longer() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        assert_eq!(b.ctl.doubts_by(), None);
        b.now = secs(1.0);
        assert_eq!(b.command(Command::Release), []);
        assert_eq!(b.ctl.doubts_by(), Some(secs(1.0) + DOUBT_WITHIN));
        b.now = secs(5.0);
        assert_eq!(b.input(Input::Doubt), [unsure()]);
        assert_eq!(b.ctl.doubts_by(), None);
        // It got out at last. Only to let go ends the doubt now, whatever else it says.
        assert_eq!(b.respond(0x05, SUCCESS), [write(ControlRequest::Stop)]);
        assert_eq!(b.input(Input::MachineStatus(&[0x08, 0xC8, 0x00])), []);
        assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
    }

    /// It is slow, or one answer gets lost, and the next one comes at once.
    #[test]
    fn a_doubt_that_is_over_in_a_moment_is_not_said() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        // The target gets no answer, and the stop after it gets one.
        b.command(Command::Release);
        let out = b.at(3.0);
        assert_eq!(out, [write(ControlRequest::Stop)]);
        b.now = secs(3.1);
        assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
        assert_eq!(holds(&b.at(4.0)), []);

        // The same in a ride.
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        assert_eq!(b.at(3.0), [write(power(200))]);
        b.now = secs(3.1);
        assert_eq!(holds(&b.respond(0x05, SUCCESS)), [Hold::Power(200)]);
        assert_eq!(holds(&b.at(4.0)), []);
    }

    /// It may go on with the one or the other. Stopped it holds nothing.
    #[test]
    fn a_start_after_a_target_that_it_did_not_take_may_bring_one_of_them_back() {
        for answers in [false, true] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            b.command(Command::SetTargetPower { watts: 200 });
            b.command(Command::Stop);
            let out = match answers {
                false => b.at(3.0),
                true => b.respond(0x05, NOT_SUPPORTED),
            };
            assert_eq!(out.last(), Some(&write(ControlRequest::Stop)));
            assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
            // One of the two is sent again, or the next one.
            b.command(Command::SetTargetPower { watts: 170 });
            assert_eq!(
                b.command(Command::Start),
                [write(ControlRequest::StartOrResume)]
            );
            let out = b.respond(0x07, SUCCESS);
            assert_eq!(out, [coming(), write(power(170))], "{answers}");
            assert_eq!(holds(&b.respond(0x05, NOT_SUPPORTED)), [Hold::Unsure]);
        }
    }

    /// It is started by its own key while the next target is on its way.
    #[test]
    fn a_target_that_is_refused_after_a_start_leaves_the_one_before() {
        for starts in [false, true] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            b.command(Command::SetTargetPower { watts: 200 });
            b.respond(0x05, NOT_SUPPORTED);
            let out = b.input(Input::MachineStatus(&[0x03]));
            assert_eq!(holds(&out), [Hold::Nothing]);
            let out = b.command(Command::SetTargetPower { watts: 170 });
            assert_eq!(out, [coming(), write(power(170))]);
            if starts {
                assert_eq!(holds(&b.input(Input::MachineStatus(&[0x04]))), []);
            }
            let left = if starts { Hold::Unsure } else { Hold::Nothing };
            assert_eq!(holds(&b.respond(0x05, NOT_SUPPORTED)), [left]);
        }
    }

    /// What it had it does not forget with that. It does with a reset.
    #[test]
    fn a_start_after_the_control_was_gone_may_bring_the_target_back() {
        for (says, left) in [
            (None, Hold::Unsure),
            (Some([0xFF]), Hold::Unsure),
            (Some([0x01]), Hold::Nothing),
        ] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            b.command(Command::Stop);
            assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
            b.command(Command::SetTargetPower { watts: 170 });
            if let Some(status) = says {
                assert_eq!(holds(&b.input(Input::MachineStatus(&status))), []);
                let out = b.command(Command::Start);
                assert_eq!(out, [write(ControlRequest::RequestControl)]);
            } else {
                let out = b.command(Command::Start);
                assert_eq!(out, [write(ControlRequest::StartOrResume)]);
                let out = b.respond(0x07, NOT_PERMITTED);
                assert_eq!(out.last(), Some(&write(ControlRequest::RequestControl)));
            }
            let out = b.respond(0x00, SUCCESS);
            assert_eq!(out.last(), Some(&write(ControlRequest::StartOrResume)));
            let out = b.respond(0x07, SUCCESS);
            assert_eq!(out, [coming(), write(power(170))], "{says:?}");
            let out = b.respond(0x05, NOT_SUPPORTED);
            assert_eq!(holds(&out), [left], "{says:?}");
        }
    }

    /// It has stopped, and has not been reset: neither the end of the link makes it
    /// forget its target, nor the end of the program.
    #[test]
    fn a_start_over_a_new_link_may_bring_the_target_back() {
        let next = |b: &mut Bench| {
            b.command(Command::SetTargetPower { watts: 170 });
            b.connect(t2());
            b.respond(0x00, SUCCESS);
            b.respond(0x07, SUCCESS);
            holds(&b.respond(0x05, NOT_SUPPORTED))
        };
        for (reset, left) in [
            (None, vec![Hold::Unsure]),
            (Some(NOT_SUPPORTED), vec![Hold::Unsure]),
            (Some(SUCCESS), vec![Hold::Nothing]),
        ] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            if let Some(answer) = reset {
                b.command(Command::Release);
                assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
                b.respond(0x01, answer);
            } else {
                assert_eq!(
                    holds(&b.input(Input::MachineStatus(&[0x03]))),
                    [Hold::Nothing]
                );
            }
            b.input(Input::Disconnected);
            assert_eq!(next(&mut b), left, "{reset:?}");
        }
        // Nor by a link that has stood still.
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::MachineStatus(&[0x03]));
        b.input(Input::Blocked);
        assert_eq!(next(&mut b), [Hold::Unsure]);
        // Nor does it when it is let go without a word, because its control is gone.
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::MachineStatus(&[0xFF]));
        let out = b.command(Command::Release);
        assert_eq!(out, [event(DeviceEvent::Released)]);
        b.input(Input::MachineStatus(&[0x03]));
        b.command(Command::SetTargetPower { watts: 170 });
        b.respond(0x00, SUCCESS);
        b.respond(0x07, SUCCESS);
        let out = b.respond(0x05, NOT_SUPPORTED);
        assert_eq!(holds(&out), [Hold::Unsure]);
        // The one that another program has left there. It says that it was stopped.
        let mut b = Bench::new();
        b.ctl = FtmsController::new().left_with_a_load();
        b.connect(t2());
        b.input(Input::MachineStatus(&[0x03]));
        b.input(Input::Disconnected);
        assert_eq!(next(&mut b), [Hold::Unsure]);
    }

    /// A resistance never makes the pedals heavy by itself.
    #[test]
    fn a_start_after_a_resistance_brings_back_no_target() {
        let mut b = Bench::new();
        b.command(Command::SetResistance { level: 1.0 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 150 });
        b.respond(0x05, NOT_SUPPORTED);
        b.command(Command::Stop);
        b.respond(0x08, SUCCESS);
        b.command(Command::SetTargetPower { watts: 170 });
        b.command(Command::Start);
        assert_eq!(b.respond(0x07, SUCCESS), [coming(), write(power(170))]);
        assert_eq!(holds(&b.respond(0x05, NOT_SUPPORTED)), [Hold::Nothing]);
    }

    /// An engine that hears of a refused resistance asks for none any more.
    #[test]
    fn a_resistance_gets_all_of_its_own_tries_after_unanswered_watts() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(b.at(3.0), [write(power(150))]);
        b.command(Command::SetResistance { level: 1.0 });
        let level = write(ControlRequest::SetTargetResistanceLevel { tenths: 10 });
        for at in [6.0, 9.0, 12.0] {
            let out = b.at(at);
            assert_eq!(out.last(), Some(&level), "{at}");
        }
        let refused = event(DeviceEvent::Refused {
            request: Request::Command(Command::SetResistance { level: 1.0 }),
            reason: Refusal::NoResponse,
        });
        assert!(b.at(15.0).contains(&refused));
    }

    /// It was the first one, and it may have taken it all the same.
    #[test]
    fn a_start_after_a_first_target_without_an_answer_may_bring_it_back() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        b.command(Command::Stop);
        b.at(3.0);
        assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
        b.command(Command::SetTargetPower { watts: 170 });
        b.command(Command::Start);
        assert_eq!(b.respond(0x07, SUCCESS), [coming(), write(power(170))]);
        assert_eq!(holds(&b.respond(0x05, NOT_SUPPORTED)), [Hold::Unsure]);
    }

    /// The app closes in between, and no target follows that start.
    #[test]
    fn a_start_that_no_target_follows_is_a_doubt() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        b.command(Command::Stop);
        b.at(3.0);
        assert_eq!(holds(&b.respond(0x08, SUCCESS)), [Hold::Nothing]);
        b.command(Command::Start);
        b.input(Input::Shutdown);
        let out = b.respond(0x07, SUCCESS);
        assert_eq!(out, [coming(), write(ControlRequest::Stop), unsure()]);
        assert_eq!(holds(&b.respond(0x08, NOT_SUPPORTED)), []);
        assert_eq!(holds(&b.respond(0x01, SUCCESS)), [Hold::Nothing]);
    }

    /// The moment is for an answer that is slow, and for nothing else.
    #[test]
    fn what_is_no_slow_answer_is_a_doubt_at_once() {
        let refused = [0x80, 0x05, NOT_SUPPORTED];
        for input in [
            Input::Disconnected,
            Input::Blocked,
            Input::MachineStatus(&[0xFF]),
            Input::ControlPointIndication(&refused),
        ] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            b.command(Command::SetTargetPower { watts: 200 });
            assert_eq!(holds(&b.at(3.0)), []);
            b.now = secs(3.2);
            let what = format!("{input:?}");
            assert_eq!(holds(&b.input(input)), [Hold::Unsure], "{what}");
        }
    }

    /// Nobody knows which one it holds then, and only an answer to it says so.
    #[test]
    fn a_target_from_before_one_without_an_answer_is_sent_again() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(b.at(3.0), [write(power(150))]);
        assert_eq!(holds(&b.at(4.0)), [Hold::Unsure]);
        // It goes on, and does not say with what.
        assert_eq!(holds(&b.input(Input::MachineStatus(&[0x04]))), []);
        assert_eq!(holds(&b.respond(0x05, SUCCESS)), [Hold::Power(150)]);
    }

    /// Each try is for other watts there.
    #[test]
    fn a_trainer_that_goes_silent_on_a_ramp_is_noticed_on_it() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        let mut out = Vec::new();
        for second in 0..12 {
            out.extend(b.at(f64::from(second)));
            let watts = 151 + second as u16;
            out.extend(b.command(Command::SetTargetPower { watts }));
        }
        assert_eq!(holds(&out), [Hold::Unsure]);
        let refused = |own: &&Output| {
            matches!(
                own,
                Output::Event(DeviceEvent::Refused {
                    reason: Refusal::NoResponse,
                    ..
                })
            )
        };
        assert_eq!(out.iter().filter(refused).count(), 1);
    }

    /// The app closes while a trainer that has left everything without an answer
    /// is asked for the last time.
    #[test]
    fn shutdown_counts_the_tries_anew() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::Disconnected);
        let ask = [write(ControlRequest::RequestControl)];
        assert_eq!(b.connect(t2()), ask);
        assert_eq!((b.at(3.0), b.at(6.0)), (ask.to_vec(), ask.to_vec()));
        assert_eq!(b.input(Input::Shutdown), []);
        assert_eq!((b.at(9.0), b.at(12.0)), (ask.to_vec(), ask.to_vec()));
        // It answers again, and lets go.
        let out = b.respond(0x00, SUCCESS);
        let expected = [ControlRequest::Stop, ControlRequest::Reset];
        assert_eq!(b.settle(out), expected);
        assert!(b.ctl.finished() && !b.ctl.holds_on());
    }

    #[test]
    fn not_permitted_takes_control_again_and_resends() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(
            b.respond(0x05, NOT_PERMITTED),
            vec![
                event(DeviceEvent::Status(Status::Connected)),
                holding(None),
                write(ControlRequest::RequestControl)
            ]
        );
        assert_eq!(
            b.respond(0x00, SUCCESS),
            vec![
                event(DeviceEvent::Status(Status::InControl)),
                write(ControlRequest::StartOrResume)
            ]
        );
        assert_eq!(b.respond(0x07, SUCCESS), vec![coming(), write(power(150))]);
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(150)]);
    }

    #[test]
    fn repeated_not_permitted_gives_up() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        // The trainer grants control but refuses the target every time.
        let mut out = b.command(Command::SetTargetPower { watts: 150 });
        let mut all = out.clone();
        while let Some(request) = out.iter().find_map(|o| match o {
            Output::Write(r) => Some(*r),
            _ => None,
        }) {
            assert!(all.len() < 40, "does not give up: {all:?}");
            let result = if request == power(150) {
                NOT_PERMITTED
            } else {
                SUCCESS
            };
            out = b.respond(request.op_code(), result);
            all.extend(out.iter().cloned());
        }
        let refusal = event(DeviceEvent::Refused {
            request: Request::Command(Command::SetTargetPower { watts: 150 }),
            reason: Refusal::NotPermitted,
        });
        assert_eq!(all.iter().filter(|o| **o == refusal).count(), 1);
        let target_writes = all.iter().filter(|o| **o == write(power(150))).count();
        assert_eq!(target_writes, 3, "{all:?}");
        // Control is held again at the end, with the refused target left out.
        assert!(b.ctl.in_control());
        assert_eq!(b.at(30.0), vec![]);
    }

    #[test]
    fn response_to_another_op_code_is_ignored() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(b.respond(0x07, SUCCESS), vec![]);
        assert!(b.ctl.next_deadline().is_some());
        // Not a response at all.
        assert_eq!(
            b.input(Input::ControlPointIndication(&[0x05, 0x96, 0x00])),
            vec![]
        );
        assert_eq!(b.respond(0x05, SUCCESS), vec![holding(150)]);
        assert_eq!(b.ctl.next_deadline(), None);
    }

    #[test]
    fn control_lost_is_reported_and_retaken_on_next_command() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        assert_eq!(
            b.input(Input::MachineStatus(&[0xFF])),
            vec![
                event(DeviceEvent::Status(Status::Connected)),
                event(DeviceEvent::Notice(Notice::ControlLost)),
                // It may keep its load, or have got one from another app.
                unsure()
            ]
        );
        assert!(!b.ctl.in_control());
        // Control is not grabbed back on its own.
        assert_eq!(b.at(10.0), vec![]);
        let out = b.command(Command::SetTargetPower { watts: 160 });
        assert_eq!(
            b.settle(out),
            vec![
                ControlRequest::RequestControl,
                ControlRequest::StartOrResume,
                power(160)
            ]
        );
    }

    #[test]
    fn a_trainer_that_resets_or_stops_itself_has_let_go_and_takes_the_next_target() {
        // By itself, and with its safety key.
        for (status, notice, keeps_control) in [
            (0x01, Notice::Reset, false),
            (0x03, Notice::StoppedOnDevice, true),
        ] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            let out = b.input(Input::MachineStatus(&[status]));
            assert!(out.contains(&event(DeviceEvent::Notice(notice))), "{out:?}");
            assert!(out.contains(&holding(None)), "{out:?}");
            assert_eq!(b.ctl.in_control(), keeps_control);
            let out = b.command(Command::SetTargetPower { watts: 160 });
            assert_eq!(b.settle(out).last(), Some(&power(160)));
        }
    }

    #[test]
    fn target_changed_elsewhere_is_a_notice() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect(t2());
        b.respond(0x00, SUCCESS);
        b.respond(0x07, SUCCESS);
        // The trainer echoes our own target while the write is in flight.
        assert_eq!(b.input(Input::MachineStatus(&[0x08, 0x96, 0x00])), vec![]);
        b.respond(0x05, SUCCESS);
        assert_eq!(b.input(Input::MachineStatus(&[0x08, 0x96, 0x00])), vec![]);
        assert_eq!(
            b.input(Input::MachineStatus(&[0x08, 0x2C, 0x01])),
            vec![
                event(DeviceEvent::Notice(Notice::TargetPowerChanged {
                    watts: 300
                })),
                event(DeviceEvent::Holding(Hold::Aside))
            ]
        );
    }

    /// The trainer tells of a power target.
    fn tells(b: &mut Bench, watts: i16) -> Vec<Output> {
        let [low, high] = watts.to_le_bytes();
        b.input(Input::MachineStatus(&[0x08, low, high]))
    }

    fn is_foreign(out: &[Output], watts: i32) -> bool {
        let notice = Notice::TargetPowerChanged { watts };
        out == [
            event(DeviceEvent::Notice(notice)),
            event(DeviceEvent::Holding(Hold::Aside)),
        ]
    }

    #[test]
    fn a_target_that_the_trainer_has_rounded_is_ours() {
        for watts in [200, 205, 194, 212] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 203 });
            b.connect(t2());
            b.respond(0x00, SUCCESS);
            b.respond(0x07, SUCCESS);
            // before its answer and after that
            assert_eq!(tells(&mut b, watts), [], "{watts}");
            assert_eq!(holds(&b.respond(0x05, SUCCESS)), [Hold::Power(203)]);
            assert_eq!(tells(&mut b, watts), [], "{watts}");
            // and once it is back from that of another app
            assert!(is_foreign(&tells(&mut b, 300), 300));
            assert_eq!(holds(&tells(&mut b, watts)), [Hold::Power(203)]);
        }
        for watts in [193, 213, 0, 300] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 203 });
            b.connect_and_settle(t2());
            assert!(is_foreign(&tells(&mut b, watts), watts.into()), "{watts}");
        }
    }

    #[test]
    fn on_a_ramp_a_trainer_that_is_late_with_its_word_holds_ours() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        for watts in (153..=180).step_by(3) {
            let before = watts as i16 - 3;
            b.command(Command::SetTargetPower { watts });
            assert_eq!(tells(&mut b, before), [], "{watts}");
            let out = b.respond(0x05, SUCCESS);
            assert_eq!(holds(&out), [Hold::Power(watts)]);
            assert_eq!(tells(&mut b, before), [], "{watts}");
        }
        // One of a step before is not told apart from that of another app.
        assert!(is_foreign(&tells(&mut b, 150), 150));
    }

    /// The next one is on its way, near to the one before.
    #[test]
    fn a_trainer_speaks_of_the_target_that_is_nearest() {
        for (watts, held) in [
            (150, &[Hold::Power(150)][..]),
            (152, &[Hold::Power(150)]),
            (142, &[Hold::Power(150)]),
            (154, &[]),
            (156, &[]),
            (165, &[]),
        ] {
            let mut b = Bench::new();
            b.command(Command::SetTargetPower { watts: 150 });
            b.connect_and_settle(t2());
            assert!(is_foreign(&tells(&mut b, 300), 300));
            b.command(Command::SetTargetPower { watts: 156 });
            let out = tells(&mut b, watts);
            assert_eq!(holds(&out), held, "{watts}");
            assert_eq!(out.len(), held.len(), "{watts}");
            assert_eq!(holds(&b.respond(0x05, SUCCESS)), [Hold::Power(156)]);
        }
    }

    #[test]
    fn own_start_and_stop_echoes_are_not_notices() {
        let mut b = Bench::new();
        b.command(Command::Start);
        b.connect(t2());
        b.respond(0x00, SUCCESS);
        assert_eq!(b.input(Input::MachineStatus(&[0x04])), vec![]);
        b.respond(0x07, SUCCESS);
        assert_eq!(b.input(Input::MachineStatus(&[0x04])), vec![]);
        assert_eq!(
            b.input(Input::MachineStatus(&[0x02, 0x02])),
            vec![event(DeviceEvent::Notice(Notice::PausedOnDevice))]
        );
        assert_eq!(b.command(Command::Stop), vec![write(ControlRequest::Stop)]);
        assert_eq!(b.input(Input::MachineStatus(&[0x02, 0x01])), vec![]);
    }

    #[test]
    fn stopped_trainer_holds_target_until_started() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        let out = b.command(Command::Stop);
        assert_eq!(b.settle(out), vec![ControlRequest::Stop]);
        assert_eq!(b.command(Command::SetTargetPower { watts: 150 }), vec![]);
        let out = b.command(Command::Start);
        assert_eq!(
            b.settle(out),
            vec![ControlRequest::StartOrResume, power(150)]
        );
    }

    #[test]
    fn shutdown_stops_then_releases() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        assert_eq!(b.input(Input::Shutdown), vec![write(ControlRequest::Stop)]);
        assert_eq!(
            b.respond(0x08, SUCCESS),
            vec![holding(None), write(ControlRequest::Reset)]
        );
        // The reset echo is expected and not a notice.
        assert_eq!(b.input(Input::MachineStatus(&[0x01])), vec![]);
        assert_eq!(
            b.respond(0x01, SUCCESS),
            vec![
                event(DeviceEvent::Status(Status::Connected)),
                Output::Finished
            ]
        );
        assert!(b.ctl.finished());
        // Nothing more after finishing.
        assert_eq!(b.command(Command::SetTargetPower { watts: 200 }), vec![]);
    }

    #[test]
    fn it_holds_on_until_it_has_confirmed_that_it_lets_go() {
        let mut b = Bench::new();
        b.connect(t2());
        assert!(!b.ctl.holds_on(), "only listened to");
        for (reset, lets_go) in [(SUCCESS, true), (NOT_SUPPORTED, false)] {
            let mut b = Bench::new();
            b.connect(t2());
            let out = b.command(Command::Start);
            assert!(b.ctl.holds_on(), "it may take that, and not say so");
            b.settle(out);
            assert!(b.ctl.holds_on(), "it is ours, without a load too");
            b.input(Input::Shutdown);
            b.respond(0x08, SUCCESS);
            assert_eq!(b.respond(0x01, reset).last(), Some(&Output::Finished));
            assert_eq!(b.ctl.holds_on(), !lets_go);
        }
        b.command(Command::Start);
        b.input(Input::Blocked);
        assert!(b.ctl.holds_on(), "it owes an answer");
        // Lost under a load.
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.input(Input::Disconnected);
        assert!(b.ctl.holds_on());
    }

    #[test]
    fn shutdown_waits_for_the_write_in_flight() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(b.input(Input::Shutdown), vec![]);
        assert_eq!(b.command(Command::SetTargetPower { watts: 300 }), vec![]);
        assert_eq!(
            b.respond(0x05, SUCCESS),
            vec![holding(150), write(ControlRequest::Stop)]
        );
    }

    #[test]
    fn shutdown_continues_past_refusals() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.input(Input::Shutdown);
        b.respond(0x08, NOT_SUPPORTED);
        let out = b.respond(0x01, NOT_SUPPORTED);
        assert_eq!(out.last(), Some(&Output::Finished));
    }

    #[test]
    fn shutdown_without_a_link_finishes_at_once() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(b.input(Input::Shutdown), vec![Output::Finished]);
    }

    #[test]
    fn link_lost_during_shutdown_finishes() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        assert_eq!(b.input(Input::Shutdown), vec![write(ControlRequest::Stop)]);
        assert_eq!(b.input(Input::Disconnected), vec![Output::Finished]);
    }

    #[test]
    fn shutdown_leaves_a_trainer_taken_over_alone() {
        let mut b = Bench::new();
        b.connect_and_settle(t2());
        b.input(Input::MachineStatus(&[0xFF]));
        assert_eq!(b.input(Input::Shutdown), vec![Output::Finished]);
    }

    #[test]
    fn trainer_without_power_target() {
        let mut b = Bench::new();
        let capabilities = Capabilities {
            target_power: false,
            ..t2()
        };
        b.connect_and_settle(capabilities);
        assert_eq!(
            b.command(Command::SetTargetPower { watts: 150 }),
            vec![event(DeviceEvent::Refused {
                request: Request::Command(Command::SetTargetPower { watts: 150 }),
                reason: Refusal::NotSupported
            })]
        );
    }

    #[test]
    fn a_target_told_before_its_answer_is_ours_also_when_the_next_one_waits() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        b.command(Command::SetTargetPower { watts: 220 });
        assert_eq!(b.input(Input::MachineStatus(&[0x08, 0xC8, 0x00])), []);
    }

    #[test]
    fn a_link_that_owes_an_answer_is_given_back_with_its_load_in_doubt() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        assert_eq!(holds(&b.input(Input::Blocked)), [Hold::Unsure]);
        let out = b.command(Command::Release);
        assert_eq!(out.last(), Some(&event(DeviceEvent::Released)));
        // Nobody has confirmed anything, and it still takes no request.
        let out = b.command(Command::SetTargetPower { watts: 100 });
        let refused = event(DeviceEvent::Refused {
            request: Request::Command(Command::SetTargetPower { watts: 100 }),
            reason: Refusal::NoResponse,
        });
        assert_eq!(out, [refused]);
    }

    #[test]
    fn a_word_of_the_trainer_does_not_end_the_doubt_about_a_link_that_owes_an_answer() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        b.connect_and_settle(t2());
        b.command(Command::SetTargetPower { watts: 200 });
        assert_eq!(holds(&b.input(Input::Blocked)), [Hold::Unsure]);
        // Started, and the target before.
        for status in [&[0x04][..], &[0x08, 0x96, 0x00]] {
            assert_eq!(holds(&b.input(Input::MachineStatus(status))), []);
        }
    }

    #[test]
    fn what_was_asked_before_the_link_is_checked_on_it() {
        let range = takeapull_core::device::ResistanceRange {
            min: 0.1,
            max: 1.0,
            step: 0.1,
        };
        let all = Capabilities {
            resistance_range: Some(range),
            ..t2()
        };
        let none = Capabilities {
            target_power: false,
            target_resistance: false,
            ..all
        };
        let level = |tenths| ControlRequest::SetTargetResistanceLevel { tenths };
        for (command, sent) in [
            (Command::SetResistance { level: 0.5 }, level(5)),
            (Command::SetResistance { level: 3.0 }, level(10)),
            (Command::SetTargetPower { watts: 150 }, power(150)),
        ] {
            let begins = [
                ControlRequest::RequestControl,
                ControlRequest::StartOrResume,
            ];
            let mut b = Bench::new();
            b.command(command);
            let out = b.connect(all);
            assert_eq!(b.settle(out), [&begins[..], &[sent]].concat());
            // A trainer that knows neither says so and is sent neither.
            let mut b = Bench::new();
            b.command(command);
            let out = b.connect(none);
            let refused = event(DeviceEvent::Refused {
                request: Request::Command(command),
                reason: Refusal::NotSupported,
            });
            assert_eq!(out[0], refused);
            assert_eq!(b.settle(out), begins);
        }
    }

    #[test]
    fn trainer_without_control_point() {
        let mut b = Bench::new();
        b.command(Command::SetTargetPower { watts: 150 });
        assert_eq!(
            b.input(Input::Connected {
                capabilities: t2(),
                control_point: false
            }),
            vec![event(DeviceEvent::Refused {
                request: Request::TakeControl,
                reason: Refusal::NotSupported
            })]
        );
        assert_eq!(b.input(Input::Shutdown), vec![Output::Finished]);
    }

    #[test]
    fn resistance_in_tenths() {
        let mut b = Bench::new();
        let capabilities = Capabilities {
            resistance_range: Some(takeapull_core::device::ResistanceRange {
                min: 0.1,
                max: 1.0,
                step: 0.1,
            }),
            ..t2()
        };
        b.connect_and_settle(capabilities);
        assert_eq!(
            b.command(Command::SetResistance { level: 0.5 }),
            vec![write(ControlRequest::SetTargetResistanceLevel {
                tenths: 5
            })]
        );
        b.respond(0x04, SUCCESS);
        // Clamped to the range without an event: the event is for power.
        assert_eq!(
            b.command(Command::SetResistance { level: 3.0 }),
            vec![write(ControlRequest::SetTargetResistanceLevel {
                tenths: 10
            })]
        );
        let level = Command::SetResistance { level: 1.0 };
        assert_eq!(
            b.respond(0x04, INVALID_PARAMETER),
            vec![event(DeviceEvent::Refused {
                request: Request::Command(level),
                reason: Refusal::InvalidParameter,
            })]
        );
    }
}
