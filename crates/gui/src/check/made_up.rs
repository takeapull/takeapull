//! States of the check that nobody has ridden, for pictures of its screens: `--check hold`. Their rhythm goes on as long as
//! somebody looks, and nothing else happens.
use super::{
    Before, Check, Goes, Page, flow,
    outcome::Outcome,
    plan,
    says::{Question, Window},
};
use crate::{
    feed::{
        GoesOn, REMEMBERS, Reading, Tick,
        came::Came,
        event::Sensor,
        legs::{noise, smooth_noise},
    },
    places::{Fit, Places},
    ui,
};
use std::time::Duration;
use takeapull_figure::change::Position;
use takeapull_ride::{
    check::{
        AfterStop, Brake, CheckPlan, FREE, Faster, Findings, Halt, LetGo, Now, PARTS, Pace,
        Relinked, Rhythm, Ridden, Target, View, form, words,
    },
    steps::Held,
};

/// What the command line calls them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum State {
    Intro,
    Link,
    Start,
    Easy,
    Hold,
    Harder,
    Less,
    Faster,
    EvenFaster,
    Again,
    OneMoment,
    Stop,
    GoOn,
    Dropped,
    Back,
    Lost,
    LostFree,
    /// The pedals stand before a later part
    StartAgain,
    LettingGo,
    Asks,
    AsksDoubt,
    AsksGear,
    AsksPedalled,
    /// After the answer that the pedals do not turn freely
    AsksNo,
    Works,
    /// The same after the form on GitHub was opened
    WorksSent,
    /// It works, but after the stop its load did not return
    WorksStop,
    InPart,
    DoesNotWork,
    Unclear,
    NotFinished,
    /// The trainer may still brake
    NotFinishedDoubt,
    /// The app got no link to the trainer
    NotConnected,
    Report,
    ReportWindows,
    ReportSimulated,
    /// The trainer does not say what it is
    ReportModel,
    /// The first page of two, and the second
    ReportLong,
    #[value(name = "report-long-2")]
    ReportLong2,
    /// The form could not be opened
    ReportNoBrowser,
    /// A key has woken the computer
    HoldWoken,
    /// The window is not in front
    HoldBehind,
}

/// Places of a line that is straight between them: seconds, and what is there.
type Points = &'static [(f64, f64)];

/// Somebody who turns the pedals.
#[derive(Clone, Copy)]
struct Legs {
    /// Turns a minute, by the seconds from now.
    turns: Points,
    /// By how many they miss that.
    misses: f64,
}

/// By how many turns the pedals of somebody miss who holds a rhythm, and of somebody who does not.
const EVEN: f64 = 1.5;
const UNEVEN: f64 = 14.;
/// The seconds that the trace of the rhythm shows.
const TRACE: u32 = 60;
/// So many seconds readings have come at least, so that none in a picture is the first one.
const BEFORE: u32 = 8;

/// The check on the screen, and somebody who pedals for it.
pub struct Pretended {
    check: Check,
    /// None: nothing comes from the trainer.
    legs: Option<Legs>,
    /// For so many seconds readings had come when it began, and for so many it has gone on since.
    before: u32,
    gone: f64,
    /// For so many seconds nothing had come when it began. Without an end if nothing ever came.
    silent: f64,
}

impl Pretended {
    pub fn new(ui: &ui::App, state: State) -> Self {
        let (page, legs) = made(state);
        let ridden = match page {
            Page::Ride { view, .. } => view.second,
            _ => TRACE,
        };
        Self {
            check: Check::new(ui, page),
            legs,
            before: ridden.clamp(BEFORE, TRACE),
            gone: 0.,
            silent: silent(state),
        }
    }

    pub fn has_rider(&self) -> bool {
        self.check.has_rider()
    }

    pub fn is_ride(&self) -> bool {
        self.check.is_ride()
    }

    /// Whether the pedals turn. Without a reading nobody knows, and they stand.
    pub fn pedals(&self) -> bool {
        self.rhythm(0.).is_some_and(|own| own > 0.)
    }

    pub fn go_on(&mut self, seconds: f64) {
        self.gone += seconds;
    }

    /// The turns of the pedals so many seconds from now, or before it.
    fn rhythm(&self, at: f64) -> Option<f64> {
        let Legs { turns, misses } = self.legs?;
        let own = between(turns, at);
        let second = at.floor();
        let wander = 0.7 * smooth_noise(1, at / 5.) + 0.3 * noise(2, second as i64);
        // now it is what the screen says
        let still = own < 30. || at >= 0.;
        Some(if still { own } else { own + misses * wander })
    }

    /// What the ride screen has in common with the check. `base`: what is the same on any ride.
    pub fn tick(&self, base: Tick) -> Tick {
        let seconds = f64::from(self.before) + self.gone;
        let count = seconds as usize;
        let first = count.saturating_sub(REMEMBERS);
        let ago = |second: usize| second as f64 + 1. - f64::from(self.before);
        let before = (first..count).map(|second| self.rhythm(ago(second)).map(|own| own as f32));
        let sends = |sensor, _| sensor == Sensor::Cadence && self.legs.is_some();
        Tick {
            seconds,
            waits: false,
            paused: false,
            goes_on: GoesOn::ByKey,
            may_brake: false,
            let_go: None,
            unsaved: false,
            over: false,
            target_w: None,
            average_w: None,
            power: Reading::NEVER,
            cadence: match self.rhythm(0.) {
                None => Reading {
                    lost: Some(self.silent + self.gone),
                    ..Reading::NEVER
                },
                own => Reading {
                    value: own,
                    lost: None,
                },
            },
            heart: Reading::NEVER,
            came: Came::made_up(seconds, sends),
            cadence_before: before.collect(),
            pose: Position::Hoods,
            ..base
        }
    }

    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit) {
        self.check.show(ui, p, fit);
    }
}

/// Straight from point to point, and level before the first and after the last.
fn between(points: Points, at: f64) -> f64 {
    let after = points.iter().position(|own| own.0 > at);
    match after {
        Some(0) => points[0].1,
        Some(i) => {
            let [from, to] = [points[i - 1], points[i]];
            from.1 + (to.1 - from.1) * (at - from.0) / (to.0 - from.0)
        }
        None => points.last().map_or(0., |own| own.1),
    }
}

/// For how many seconds nothing has come from a trainer whose link is gone.
fn silent(state: State) -> f64 {
    match state {
        State::Dropped => 3.,
        State::Lost => 12.,
        State::LostFree => 7.,
        _ => f64::INFINITY,
    }
}

fn made(state: State) -> (Page, Option<Legs>) {
    use Brake::{Free, Loaded, Unknown};
    let steady = |turns| {
        Some(Legs {
            turns,
            misses: EVEN,
        })
    };
    let ride = |second, view: View, legs: Option<Legs>| {
        let rhythm = legs.map(|own| Rhythm::Cadence(between(own.turns, 0.)));
        (
            Page::Ride {
                view: View {
                    rhythm,
                    second,
                    ..view
                },
                window: match state {
                    State::HoldWoken => Window::Woken,
                    State::HoldBehind => Window::Behind,
                    _ => Window::Listens,
                },
            },
            legs,
        )
    };
    let (easy_w, up_w) = (CheckPlan::default().easy_w(), CheckPlan::default().up_w());
    let holds = |part, left, asked_w| View {
        asked_w: Some(asked_w),
        ..view(Now::Hold, Loaded, part, Some(left))
    };
    let faster = |again, left| View {
        asked_w: Some(easy_w),
        aim: Some(Rhythm::Cadence(103.)),
        ..view(Now::Faster { again }, Loaded, 4, Some(left))
    };
    let asks = |what, doubts| {
        let turns: Points = &[(-14., 80.), (-11., 0.), (-4., 0.), (-2., 34.)];
        (
            Page::Question(Question::Asks { what, doubts }),
            steady(turns),
        )
    };
    match state {
        State::Intro => {
            let page = Page::Before(Before {
                trainer: TRAINER.into(),
                plan: CheckPlan::default(),
                in_doubt: false,
            });
            (page, steady(&[(0., 0.)]))
        }
        State::Link => ride(0, view(Now::Linking, Free, 1, Some(36)), None),
        State::Start => ride(
            0,
            view(Now::StartPedalling, Free, 1, Some(52)),
            steady(&[(0., 0.)]),
        ),
        State::Easy => ride(
            12,
            view(Now::PedalEasily, Free, 1, Some(18)),
            steady(&[(-12., 66.), (-7., 82.), (0., 84.)]),
        ),
        State::Hold | State::HoldWoken | State::HoldBehind => {
            ride(38, holds(2, 27, easy_w), steady(&[(0., 86.)]))
        }
        State::Harder => ride(72, holds(3, 23, up_w), steady(&[(0., 85.)])),
        State::Less => ride(106, holds(4, 19, easy_w), steady(&[(0., 86.)])),
        State::Faster => ride(129, faster(false, 11), steady(&[(-5., 85.), (0., 97.)])),
        State::EvenFaster => ride(
            131,
            faster(true, 9),
            steady(&[(-16., 85.), (-12., 95.), (-4., 95.), (0., 99.)]),
        ),
        State::Again => ride(
            65,
            view(Now::Again(Ridden::Unevenly), Free, 3, Some(4)),
            Some(Legs {
                turns: &[(0., 71.)],
                misses: UNEVEN,
            }),
        ),
        State::OneMoment => ride(
            80,
            view(Now::Unloading, Loaded, 3, None),
            steady(&[(0., 80.)]),
        ),
        State::Stop => ride(
            142,
            view(Now::StopPedalling, Loaded, 5, Some(6)),
            steady(&[(-2., 86.), (0., 0.)]),
        ),
        State::GoOn => ride(
            151,
            view(Now::GoOn, Loaded, 5, Some(9)),
            steady(&[(-11., 86.), (-9., 0.), (-5., 0.), (-2., 74.), (0., 78.)]),
        ),
        State::Dropped => ride(160, view(Now::LinkDropped, Free, 6, None), None),
        State::Back => ride(171, holds(6, 14, easy_w), steady(&[(0., 85.)])),
        State::Lost => ride(78, view(Now::LinkLost, Unknown, 3, Some(28)), None),
        State::LostFree => ride(14, view(Now::LinkLost, Free, 1, Some(33)), None),
        State::StartAgain => ride(
            65,
            view(Now::StartPedalling, Free, 3, Some(47)),
            steady(&[(-9., 84.), (-6., 0.)]),
        ),
        State::LettingGo => ride(
            plan::LENGTH,
            view(Now::LettingGo, Loaded, 6, None),
            steady(&[(0., 80.)]),
        ),
        State::Asks => asks(words::Question::TurnsEasily, false),
        State::AsksDoubt => asks(words::Question::TurnsEasily, true),
        State::AsksGear => asks(words::Question::ChangedGear, false),
        State::AsksPedalled => (
            Page::Question(Question::Asks {
                what: words::Question::Pedalled,
                doubts: false,
            }),
            None,
        ),
        State::AsksNo => {
            let turns: Points = &[(-9., 34.), (-5., 0.)];
            (Page::Question(Question::StopPedalling), steady(turns))
        }
        State::Works
        | State::WorksSent
        | State::WorksStop
        | State::InPart
        | State::DoesNotWork
        | State::Unclear
        | State::NotFinished
        | State::NotFinishedDoubt
        | State::NotConnected => (Page::Result(outcome(state)), None),
        State::Report
        | State::ReportWindows
        | State::ReportSimulated
        | State::ReportModel
        | State::ReportLong
        | State::ReportLong2
        | State::ReportNoBrowser => (report(state), None),
    }
}

/// `left`: seconds.
fn view(now: Now, brake: Brake, part: usize, left: Option<u64>) -> View {
    View {
        now,
        brake,
        part,
        left: left.map(Duration::from_secs),
        second: 0,
        asked_w: None,
        power_w: None,
        rhythm: None,
        aim: None,
        simulated: false,
    }
}

const TRAINER: &str = "Direct 0417";

/// What has come out of such a check: the app decides it by its own rules, as for one that was ridden.
pub(super) fn outcome(state: State) -> Outcome {
    Outcome {
        sent: state == State::WorksSent,
        ..flow::outcome(&found(state), TRAINER)
    }
}

/// What the app would have found out. Everything that is not said of a state is that of a trainer that works.
fn found(state: State) -> Findings {
    let plan = CheckPlan::default();
    let begun = Findings::new(plan, false);
    // with the speed of a wheel
    let pace = |power_w: f64, rpm: f64| Pace {
        power_w,
        cadence_rpm: Some(rpm),
        speed_kph: Some(0.36 * rpm),
    };
    let target = |asked_w: u16, mean_w: f64| Target {
        asked_w,
        held: Some(Held {
            mean_w,
            scatter_w: 9.,
        }),
        reached: None,
        pace: Some(pace(mean_w, 85.)),
        ridden: Ridden::Well,
    };
    let targets = [plan.easy_w(), plan.up_w(), plan.easy_w()];
    let faster = |rpm: f64| Faster {
        usual: pace(100., 85.),
        faster: pace(100., rpm),
    };
    let millis = Duration::from_millis;
    let works = Findings {
        targets: targets.map(|own| target(own, own.into())).into(),
        faster: Some(faster(103.)),
        after_stop: Some(AfterStop::TookUp(millis(500))),
        relinked: Some(Relinked::Found {
            linked: millis(1500),
            in_control: millis(1600),
        }),
        let_go: LetGo::Confirmed(millis(100)),
        ended_in: PARTS,
        ..begun.clone()
    };
    let stopped = Findings {
        targets: works.targets[..1].into(),
        let_go: works.let_go,
        halt: Some(Halt::Stopped),
        ended_in: 3,
        ..begun.clone()
    };
    match state {
        State::WorksStop => Findings {
            after_stop: Some(AfterStop::LetItBe),
            // no more than before anything was asked
            after_stop_target: Some(target(plan.easy_w(), 60.)),
            per_second: vec![Some(60.); FREE.as_secs() as usize],
            ..works
        },
        State::InPart => Findings {
            relinked: Some(Relinked::NotFound),
            ..works
        },
        State::DoesNotWork => Findings {
            halt: Some(Halt::NoPower),
            ..begun
        },
        State::NotConnected => Findings {
            halt: Some(Halt::NoLink),
            ..begun
        },
        State::Unclear => Findings {
            faster: Some(faster(88.)),
            ..works
        },
        State::NotFinished => stopped,
        // from before this check
        State::NotFinishedDoubt => Findings {
            earlier_load: true,
            ..stopped
        },
        _ => works,
    }
}

/// The report of `docs/how-the-check-decides.md`.
const EXAMPLE: &str = "\
Take a Pull trainer report, format 1
It shows whether the trainer works with Take a Pull,
not how exact the trainer is.

verdict: works
why: the load changed at every target, it let go, and it came back after the link broke
found again: 1.6 s

make: Take a Pull
model: Simulator
model from: the trainer
firmware: 1.0
hardware: 1

date: 2026-12-24
app: 0.1.0+0123456789
system: macos 26.6, aarch64
ridden on: a simulated trainer

services: Fitness Machine, Device Information, Cycling Power
says it measures: cadence, resistance level, power measurement
says it takes: resistance target setting, power target setting, indoor bike simulation parameters, wheel circumference configuration
power range: 0 to 2000 W, step 1 W
resistance range: 0.1 to 1, step 0.1
readings: Indoor Bike Data, 2.0 per second: power, cadence, speed
cadence: never 0 with power

target 1: asked 100 W, average 102.5 W, spread 9.0 W, ridden well at 86 rpm, 0.360 km/h per rpm
target 2: asked 150 W, average 152.4 W, spread 15.2 W, ridden well at 86 rpm, 0.360 km/h per rpm
target 3: asked 100 W, average 99.4 W, spread 9.8 W, ridden well at 85 rpm, 0.360 km/h per rpm
faster rhythm: from 85 to 103 rpm, from 31 to 37 km/h, from 99 to 99 W, from 0.360 to 0.360 km/h per rpm
speed: goes with the pedals, as that of a wheel
gear: the rider was not asked
pedals stopped: its load was back after 0.5 s
link dropped: linked again after 1.5 s, under control after 1.6 s
let go: confirmed after 0.1 s
link lost by itself: never
changed by itself: never

answer: 0x00 control, success, 2 times, 60 ms
answer: 0x07 start, success, 2 times, 60 ms
answer: 0x05 target 100 W, success, 3 times, 60 ms
answer: 0x05 target 150 W, success, once, 60 ms
answer: 0x08 stop, success, 2 times, 60 ms
answer: 0x01 reset, success, 2 times, 60 ms
";

/// The lines of the trainer in it, as this one says what it is and as one that does not, and what makes a report long: a
/// trainer that says it can do everything, and one that did not always answer.
const OWN: [(&str, &str); 3] = [
    ("make: Take a Pull\n", "make: Direct\n"),
    ("model: Simulator\n", "model: D100\n"),
    ("ridden on: a simulated trainer\n", ""),
];
const UNSAID: [(&str, &str); 3] = [
    ("make: Direct\n", "make: -\n"),
    ("model: D100\n", "model: -\n"),
    ("model from: the trainer\n", "model from: nobody\n"),
];
const MORE: [(&str, &str); 5] = [
    (
        "says it measures: cadence, resistance level, power measurement\n",
        "says it measures: average speed, cadence, total distance, inclination, elevation gain, pace, step count, \
         resistance level, stride count, expended energy, heart rate measurement, metabolic equivalent, elapsed time, \
         remaining time, power measurement, force on belt and power output, user data retention\n",
    ),
    (
        "says it takes: resistance target setting, power target setting, indoor bike simulation parameters, wheel \
         circumference configuration\n",
        "says it takes: speed target setting, inclination target setting, resistance target setting, power target \
         setting, heart rate target setting, targeted expended energy configuration, targeted step number \
         configuration, targeted stride number configuration, targeted distance configuration, targeted training time \
         configuration, targeted time in two heart rate zones configuration, targeted time in three heart rate zones \
         configuration, targeted time in five heart rate zones configuration, indoor bike simulation parameters, \
         wheel circumference configuration, spin down control, targeted cadence configuration\n",
    ),
    (
        "answer: 0x07",
        "answer: 0x00 control, no answer, once, 3000 ms\n\
         answer: 0x00 control, operation failed, 3 times, 60 to 180 ms\n\
         answer: 0x07",
    ),
    (
        "answer: 0x08",
        "answer: 0x05 target 100 W, no answer, 2 times, 3000 ms\n\
         answer: 0x05 target 100 W, control not permitted, 4 times, 60 to 240 ms\n\
         answer: 0x05 target 150 W, no answer, once, 3000 ms\n\
         answer: 0x05 target 150 W, control not permitted, 2 times, 60 to 120 ms\n\
         answer: 0x08",
    ),
    (
        "answer: 0x01",
        "answer: 0x08 stop, no answer, once, 3000 ms\n\
         answer: 0x01 reset, no answer, once, 3000 ms\n\
         answer: 0x01",
    ),
];

/// That of the simulator is as it stands in the docs. The others are of a trainer that nobody has.
fn report(state: State) -> Page {
    let replace = |text: String, own: &(&str, &str)| text.replace(own.0, own.1);
    let mut text = String::from(EXAMPLE);
    if state != State::ReportSimulated {
        text = OWN.iter().fold(text, replace);
    }
    if state == State::ReportModel {
        text = UNSAID.iter().fold(text, replace);
    }
    if matches!(state, State::ReportLong | State::ReportLong2) {
        text = MORE.iter().fold(text, replace);
    }
    Page::Report {
        text,
        goes: match state {
            State::ReportSimulated => Goes::To(form::Goes::Nowhere),
            State::ReportWindows => Goes::To(form::Goes::ByTheClipboard),
            State::ReportNoBrowser => Goes::ByHand,
            _ => Goes::To(form::Goes::InTheAddress),
        },
        page: usize::from(state == State::ReportLong2),
        sent: false,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn the_example_is_that_of_the_docs() {
        let page = include_str!("../../../../docs/how-the-check-decides.md");
        let report = page.split("```text\n").nth(1).unwrap();
        assert_eq!(report.split("```").next().unwrap(), EXAMPLE);
        let Page::Report { text, .. } = report_of(State::Report) else {
            panic!("no report")
        };
        assert!(text.contains("\nmake: Direct\nmodel: D100\n") && !text.contains("simulated"));
    }

    pub fn report_of(state: State) -> Page {
        made(state).0
    }
}
