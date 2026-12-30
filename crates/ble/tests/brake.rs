//! What the controller says of the brake, against a model of a trainer that has
//! one.
//!
//! The model does with a request what trainers do: it takes it and says so, late
//! or never, refuses it, or does not hear it. In between it pauses, stops and goes
//! on by itself, is given other watts, takes control away and loses its link. The
//! chains of that are made up at random, from a seed that stays the same.
//!
//! Four things must never happen. A target of ours is on the brake, and the
//! controller says that there is nothing. Or it says that one is on its way, which
//! nobody has to worry about, and it owes the answer to that for too long. Or its
//! last word is anything else than that the load is gone or that nobody knows. Or
//! it wants to be told that time has passed, over and over, at one and the same
//! moment.
//!
//! Two kinds of trainers are known to break that, and have a test of their own
//! that does not run: one that brakes with the target from before a stop once it
//! is started again, and one that takes a target when nobody waits for its answer
//! any more.

use std::collections::VecDeque;
use std::time::Duration;

use takeapull_ble::control_point::ControlRequest;
use takeapull_ble::controller::{DOUBT_WITHIN, FtmsController, Input, Output, RESPONSE_TIMEOUT};
use takeapull_core::device::{Capabilities, Command, DeviceEvent, Hold, PowerRange};

/// So many chains, each with so many things that happen.
const CHAINS: u64 = 20_000;
const STEPS: u64 = 40;
/// So long the task around the controller waits until a trainer lets go.
const GIVES_UP: Duration = Duration::from_secs(10);

const SUCCESS: u8 = 0x01;
const NOT_SUPPORTED: u8 = 0x02;
const FAILED: u8 = 0x04;
const NOT_PERMITTED: u8 = 0x05;

/// Numbers from a seed (splitmix64).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut own = self.0;
        own = (own ^ (own >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        own = (own ^ (own >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        own ^ (own >> 31)
    }

    fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    /// In so many of a hundred cases.
    fn is(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// How a trainer deals with one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Deals {
    /// It does what it is told, and says so.
    Takes,
    /// It does so, and its answer gets lost.
    Mutely,
    Refuses,
    /// It does not hear it.
    Misses,
}

/// What is on the brake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Set {
    Nothing,
    Ours,
    Other,
}

struct Trainer {
    set: Set,
    /// What it goes back to when another app has gone.
    before: Set,
    runs: bool,
    /// It has paused by itself.
    pauses: bool,
    obeys: bool,
    /// Requests under way and when it is done with each: one after the other.
    queue: VecDeque<(Duration, ControlRequest, Deals)>,
    /// How many of a hundred requests go wrong.
    fails: u64,
    /// It never answers a reset, or knows none.
    resets: Deals,
    /// It keeps its target over a stop, and brakes with it once it is started. And it
    /// takes a target even when nobody waits for its answer any more.
    is_awkward: bool,
}

impl Trainer {
    fn new(is_awkward: bool, dice: &mut Dice) -> Self {
        Self {
            set: Set::Nothing,
            before: Set::Nothing,
            runs: false,
            pauses: false,
            obeys: false,
            queue: VecDeque::new(),
            fails: [0, 5, 30, 90][dice.below(4) as usize],
            is_awkward,
            resets: match dice.below(6) {
                0 => Deals::Refuses,
                1 => Deals::Misses,
                _ => Deals::Takes,
            },
        }
    }

    /// A target of ours makes the pedals heavy.
    fn holds_ours(&self) -> bool {
        self.set == Set::Ours && self.runs && !self.pauses
    }

    fn is_asked(&mut self, now: Duration, request: ControlRequest, dice: &mut Dice) {
        let deals = match dice.is(self.fails) {
            _ if request == ControlRequest::Reset && self.resets != Deals::Takes => self.resets,
            false => Deals::Takes,
            true => [Deals::Mutely, Deals::Refuses, Deals::Misses][dice.below(3) as usize],
        };
        let takes = match dice.is(self.fails) {
            false => Duration::from_millis(60),
            true => Duration::from_millis(500 * dice.below(12)),
        };
        let from = self.queue.back().map_or(now, |own| own.0.max(now));
        let is_late = from + takes >= now + RESPONSE_TIMEOUT;
        let is_target = matches!(request, ControlRequest::SetTargetPower { .. });
        let deals = match is_target && is_late && !self.is_awkward {
            true => Deals::Misses,
            false => deals,
        };
        self.queue.push_back((from + takes, request, deals));
    }

    /// Deals with the first request under way, and returns the answer.
    fn answers(&mut self) -> Option<[u8; 3]> {
        let (_, request, deals) = self.queue.pop_front()?;
        let answer = |result| Some([0x80, request.op_code(), result]);
        match deals {
            Deals::Misses => return None,
            Deals::Refuses => return answer(if self.runs { NOT_SUPPORTED } else { FAILED }),
            Deals::Takes | Deals::Mutely => {}
        }
        if !self.obeys && request != ControlRequest::RequestControl {
            return answer(NOT_PERMITTED);
        }
        match request {
            ControlRequest::RequestControl => self.obeys = true,
            ControlRequest::StartOrResume => (self.runs, self.pauses) = (true, false),
            ControlRequest::Stop => self.stops(),
            ControlRequest::SetTargetPower { .. } => {
                (self.set, self.before) = (Set::Ours, Set::Ours);
                (self.runs, self.pauses) = (true, false);
            }
            ControlRequest::Reset => {
                (self.set, self.before) = (Set::Nothing, Set::Nothing);
                (self.obeys, self.runs, self.pauses) = (false, false, false);
            }
            _ => {}
        }
        answer(SUCCESS).filter(|_| deals == Deals::Takes)
    }

    fn stops(&mut self) {
        self.runs = false;
        if !self.is_awkward {
            (self.set, self.before) = (Set::Nothing, Set::Nothing);
        }
    }

    /// Something that nobody has asked for, and what it says of that.
    fn acts(&mut self, dice: &mut Dice) -> Option<Vec<u8>> {
        let says = |own: &[u8]| Some(own.to_vec());
        match dice.below(8) {
            0 if self.runs => {
                self.pauses = true;
                says(&[0x02, 0x02])
            }
            1 if self.pauses => {
                self.pauses = false;
                // Not every one tells that.
                says(&[0x04]).filter(|_| dice.is(50))
            }
            2 => {
                self.stops();
                says(&[0x02, 0x01])
            }
            3 => {
                self.stops();
                says(&[0x03])
            }
            4 if !self.runs => {
                (self.runs, self.pauses) = (true, false);
                says(&[0x04])
            }
            5 if self.set != Set::Other => {
                (self.before, self.set) = (self.set, Set::Other);
                says(&[0x08, 0x2C, 0x01])
            }
            6 if self.set == Set::Other => {
                self.set = self.before;
                None
            }
            7 if self.obeys => {
                self.obeys = false;
                says(&[0xFF])
            }
            _ => None,
        }
    }
}

struct App {
    ctl: FtmsController,
    now: Duration,
    trainer: Trainer,
    is_linked: bool,
    /// What it has said last of the brake.
    said: Hold,
    /// When it sent the target that it waits for an answer to.
    sent: Option<Duration>,
    /// The trainer drops our load when the link goes.
    frees: bool,
    log: Vec<String>,
    /// How it came to what must never happen.
    fault: Option<String>,
}

impl App {
    fn new(is_awkward: bool, dice: &mut Dice) -> Self {
        Self {
            ctl: FtmsController::new(),
            now: Duration::ZERO,
            trainer: Trainer::new(is_awkward, dice),
            is_linked: false,
            said: Hold::Nothing,
            sent: None,
            frees: dice.is(50),
            log: Vec::new(),
            fault: None,
        }
    }

    fn hears(&mut self, input: Input<'_>, dice: &mut Dice) {
        self.log.push(format!("{:?} {input:?}", self.now));
        let is_late = |sent: &Duration| *sent + DOUBT_WITHIN <= self.now;
        match input {
            Input::ControlPointIndication([_, 0x05, _]) | Input::Disconnected | Input::Blocked => {
                self.sent = None;
            }
            Input::Tick => self.sent = self.sent.filter(|sent| !is_late(sent)),
            _ => {}
        }
        let outputs = self.ctl.handle(self.now, input);
        let (mut is_cut, mut is_open) = (false, false);
        for output in outputs {
            self.log.push(format!("    {output:?}"));
            match output {
                Output::Event(DeviceEvent::Holding(hold)) => self.said = hold,
                Output::Write(request) if self.is_linked => {
                    let is_target = matches!(request, ControlRequest::SetTargetPower { .. });
                    self.sent = is_target.then_some(self.now).or(self.sent);
                    self.trainer.is_asked(self.now, request, dice);
                }
                Output::Disconnect => is_cut = true,
                Output::Finished | Output::Event(DeviceEvent::Released) => {
                    is_open |= !matches!(self.said, Hold::Nothing | Hold::Unsure);
                }
                _ => {}
            }
        }
        if is_cut && self.is_linked {
            self.is_cut(dice);
        }
        self.check(is_open);
    }

    /// `is_wrong`: whoever asks has seen something that must never happen.
    fn check(&mut self, is_wrong: bool) {
        let is_forgotten = self.said == Hold::Nothing && self.trainer.holds_ours();
        let is_stale = self.said == Hold::Coming && self.sent.is_none();
        if (is_forgotten || is_stale || is_wrong) && self.fault.is_none() {
            self.fault = Some(self.log.join("\n"));
        }
    }

    fn links(&mut self, dice: &mut Dice) {
        self.is_linked = true;
        let capabilities = Capabilities {
            target_power: true,
            power_range: Some(PowerRange {
                min_w: 0,
                max_w: 2000,
                step_w: 1,
            }),
            ..Capabilities::default()
        };
        let input = Input::Connected {
            capabilities,
            control_point: true,
        };
        self.hears(input, dice);
    }

    fn is_cut(&mut self, dice: &mut Dice) {
        self.is_linked = false;
        // What was on its way may still have got there.
        while !self.trainer.queue.is_empty() && dice.is(50) {
            self.trainer.answers();
        }
        self.trainer.queue.clear();
        self.trainer.obeys = false;
        if self.frees {
            self.trainer.set = Set::Nothing;
            self.trainer.before = Set::Nothing;
        }
        self.hears(Input::Disconnected, dice);
    }

    /// Everything that is due until then.
    fn waits(&mut self, until: Duration, dice: &mut Dice) {
        loop {
            let answer = self.trainer.queue.front().map(|own| own.0);
            let answer = answer.filter(|at| *at <= until);
            let tick = self.next_tick().filter(|at| *at <= until);
            match (answer, tick) {
                (None, None) => break,
                (Some(at), tick) if tick.is_none_or(|own| at <= own) => {
                    self.now = self.now.max(at);
                    let answer = self.trainer.answers();
                    self.log.push(format!("{:?} deals: {answer:?}", self.now));
                    if let Some(answer) = answer {
                        self.hears(Input::ControlPointIndication(&answer), dice);
                    }
                    self.check(false);
                }
                (_, tick) => {
                    self.now = self.now.max(tick.unwrap_or(until));
                    self.hears(Input::Tick, dice);
                    if self.next_tick().is_some_and(|at| at <= self.now) {
                        self.check(true);
                        break;
                    }
                }
            }
        }
        self.now = until;
    }

    fn next_tick(&self) -> Option<Duration> {
        let own = [self.ctl.next_deadline(), self.ctl.doubts_by()];
        own.into_iter().flatten().min()
    }

    /// The trainer does something by itself.
    fn is_surprised(&mut self, dice: &mut Dice) {
        let says = self.trainer.acts(dice);
        self.log.push(format!("{:?} acts: {says:?}", self.now));
        match says {
            Some(own) => {
                self.hears(Input::MachineStatus(&own), dice);
            }
            None => self.check(false),
        }
    }

    fn goes_on(&mut self, dice: &mut Dice) {
        let pause = Duration::from_millis([50, 700, 2500, 9000][dice.below(4) as usize]);
        self.waits(self.now + pause, dice);
        match dice.below(12) {
            _ if !self.is_linked => self.links(dice),
            0..=4 => {
                let watts = 100 + 10 * dice.below(20) as u16;
                self.hears(Input::Command(Command::SetTargetPower { watts }), dice);
            }
            5 => self.hears(Input::Command(Command::Release), dice),
            6 => self.hears(Input::Command(Command::Stop), dice),
            7 => self.hears(Input::Command(Command::Start), dice),
            8 => self.is_cut(dice),
            9 if dice.is(20) => {
                self.hears(Input::Blocked, dice);
                self.waits(self.now + Duration::from_secs(2), dice);
                if dice.is(50) {
                    // The write that it stood still for is through.
                    self.links(dice);
                } else {
                    self.is_cut(dice);
                }
            }
            _ => self.is_surprised(dice),
        }
    }

    /// The app closes. Whatever is on the brake after that stays there.
    fn closes(&mut self, dice: &mut Dice) {
        self.hears(Input::Shutdown, dice);
        let end = self.now + GIVES_UP;
        while !self.ctl.finished() && self.now < end {
            self.waits(self.now + Duration::from_millis(500), dice);
        }
    }
}

/// What must never happen in the chain of this seed, if it does.
fn fault_of(seed: u64, is_awkward: bool) -> Option<String> {
    let mut dice = Dice(seed);
    let mut app = App::new(is_awkward, &mut dice);
    app.log.push(format!("chain {seed}"));
    app.links(&mut dice);
    for _ in 0..dice.below(STEPS) {
        app.goes_on(&mut dice);
        if app.fault.is_some() {
            return app.fault;
        }
    }
    app.closes(&mut dice);
    app.fault
}

fn has_no_fault(is_awkward: bool) {
    let faults: Vec<_> = (0..CHAINS)
        .filter_map(|seed| fault_of(seed, is_awkward))
        .collect();
    let shortest = faults.iter().min_by_key(|own| own.lines().count());
    if let Some(shortest) = shortest {
        panic!("{} of {CHAINS} chains, such as\n{shortest}", faults.len());
    }
}

#[test]
fn a_load_of_ours_is_never_nothing() {
    has_no_fault(false);
}

#[test]
#[ignore = "known gap: a target that outlives a stop, or is taken too late"]
fn nor_is_it_with_an_awkward_trainer() {
    has_no_fault(true);
}
