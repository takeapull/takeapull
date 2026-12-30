//! The engine driven by hand: every reading and every tick is fed in
//! explicitly.

use std::time::Duration;

use takeapull_core::device::{
    Capabilities, Command, Details, DeviceEvent, HeartRate, Hold, Notice, PowerRange, Reading,
    Refusal, Request, ResistanceRange, Status,
};
use takeapull_core::session::{
    CLOCK_GAPS, CadenceSource, ControlProtocol, EndReason, Event, EventType, MemorySink,
    PauseCause, PowerSource, Recorded, Sample, Sensor, Session, SessionSink, SessionSummary, Setup,
    Source, StartTime,
};
use takeapull_core::workout::{Origin, Scaling, Step, StepRole, TargetKind, Workout};

use super::*;
use crate::event::{CommandRefusal, EngineEvent, EventKind, RideState, UserCommand};

const W: TargetKind = TargetKind::Watts;

fn t(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

fn fixed_clock() -> WallClock {
    Box::new(|| StartTime {
        started_at: "2026-12-10T17:00:00Z".into(),
        date: "2026-12-10".into(),
        weekday: 4,
        local_hour: 18,
    })
}

fn workout(steps: &[Step]) -> Workout {
    let mut w = Workout::new(Origin::UserCreated);
    for step in steps {
        w.push(step.clone());
    }
    w
}

fn steady(seconds: u32, watts: f64) -> Step {
    Step::steady(StepRole::Work, seconds, W, watts)
}

fn config(workout: Workout) -> RideConfig {
    RideConfig {
        workout,
        scaling: Scaling::new(200),
        max_target_w: None,
        session_id: "test".into(),
        source: Source::Simulator,
        setup: Setup::default(),
        background: Background::default(),
        heart_rate: true,
    }
}

fn t2() -> Capabilities {
    Capabilities {
        target_power: true,
        target_resistance: true,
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
        control_protocol: Some(ControlProtocol::Ftms),
        power_source: Some(PowerSource::Trainer),
    }
}

/// An engine and what it said, on a clock moved by hand.
struct Rig<S = MemorySink> {
    engine: Engine<S>,
    /// What reached the recorder.
    sink: MemorySink,
    now: Duration,
    out: Vec<Output>,
    /// Whether the trainer confirms every target it is sent.
    confirms: bool,
}

impl Rig {
    fn new(config: RideConfig) -> Self {
        let sink = MemorySink::new();
        Self::recording_to(config, sink.clone(), sink)
    }

    /// Connected, in control, started; riding from the first reading at
    /// 0.5 s, so session second `n` is `[n + 0.5, n + 1.5)`.
    fn started(config: RideConfig) -> Self {
        Self::new(config).start()
    }
}

/// A recorder whose disk fills up: it takes `rows_left` stream rows, and
/// from then on every write fails.
struct FullDisk {
    inner: MemorySink,
    rows_left: u32,
}

impl FullDisk {
    fn full(&self) -> std::io::Result<()> {
        if self.rows_left == 0 {
            Err(std::io::Error::other("no space left on device"))
        } else {
            Ok(())
        }
    }
}

impl SessionSink for FullDisk {
    fn start(&mut self, session: &Session) -> std::io::Result<()> {
        self.full()?;
        self.inner.start(session)
    }

    fn sample(&mut self, sample: &Sample) -> std::io::Result<()> {
        self.full()?;
        self.rows_left -= 1;
        self.inner.sample(sample)
    }

    fn event(&mut self, event: &Event) -> std::io::Result<()> {
        self.full()?;
        self.inner.event(event)
    }

    fn finish(&mut self, session: &Session) -> std::io::Result<()> {
        self.full()?;
        self.inner.finish(session)
    }
}

impl<S: SessionSink> Rig<S> {
    /// An engine that records to `sink`, which passes what it takes on to
    /// `memory`.
    fn recording_to(config: RideConfig, sink: S, memory: MemorySink) -> Self {
        Self {
            engine: Engine::new(config, sink, fixed_clock()).unwrap(),
            sink: memory,
            now: Duration::ZERO,
            out: Vec::new(),
            confirms: true,
        }
    }

    fn start(mut self) -> Self {
        self.connect(t2());
        self.user(UserCommand::Start);
        self.ride(0.5, 200, 85.0);
        assert_eq!(self.engine.state(), RideState::Riding);
        self
    }

    fn input(&mut self, input: Input) {
        let out = self.engine.handle(self.now, input);
        let asked = out.iter().rev().find_map(|o| match o {
            Output::Trainer(Command::SetTargetPower { watts }) => Some(Some(*watts)),
            Output::Trainer(Command::SetResistance { .. }) => Some(None),
            _ => None,
        });
        self.out.extend(out);
        if let Some(target) = asked.filter(|_| self.confirms) {
            self.trainer(DeviceEvent::Holding(
                target.map_or(Hold::Nothing, Hold::Power),
            ));
        }
    }

    fn user(&mut self, command: UserCommand) {
        self.input(Input::User(command));
    }

    fn trainer(&mut self, event: DeviceEvent) {
        self.input(Input::Trainer(event));
    }

    fn connect(&mut self, capabilities: Capabilities) {
        self.trainer(DeviceEvent::Status(Status::Connecting));
        self.trainer(DeviceEvent::Capabilities(capabilities));
        self.trainer(DeviceEvent::Status(Status::Connected));
        self.trainer(DeviceEvent::Status(Status::InControl));
        self.input(Input::HeartRate(DeviceEvent::Status(Status::Connected)));
    }

    fn reading(&mut self, power: i32, cadence: f64) {
        self.trainer(DeviceEvent::Reading(Reading {
            power_w: Some(power),
            cadence_rpm: Some(cadence),
            speed_kph: Some(30.0),
            heart_rate: None,
        }));
    }

    fn heart_rate(&mut self, bpm: u16) {
        self.input(Input::HeartRate(DeviceEvent::Reading(Reading {
            heart_rate: Some(HeartRate {
                bpm,
                rr_1024: Vec::new(),
            }),
            ..Reading::default()
        })));
    }

    /// Up to `until`: a trainer reading every half second, heart rate
    /// every whole second.
    fn ride(&mut self, until: f64, power: i32, cadence: f64) {
        self.ride_with(until, power, cadence, true);
    }

    fn ride_with(&mut self, until: f64, power: i32, cadence: f64, heart_rate: bool) {
        while self.now + t(0.5) <= t(until) + t(1e-6) {
            self.now += t(0.5);
            self.input(Input::Tick);
            self.reading(power, cadence);
            if heart_rate && self.now.subsec_millis() == 0 {
                self.heart_rate(140);
            }
        }
    }

    /// Up to `until` without any reading.
    fn idle(&mut self, until: f64) {
        while self.now + t(0.5) <= t(until) + t(1e-6) {
            self.now += t(0.5);
            self.input(Input::Tick);
        }
    }

    fn take(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.out)
    }

    fn commands(&self) -> Vec<Command> {
        self.out
            .iter()
            .filter_map(|o| match o {
                Output::Trainer(c) => Some(*c),
                Output::Event(_) => None,
            })
            .collect()
    }

    /// What happened, the seconds left out.
    fn events(&self) -> Vec<EventKind> {
        self.stamped().into_iter().map(|e| e.kind).collect()
    }

    /// The same with the session second of each.
    fn stamped(&self) -> Vec<EngineEvent> {
        self.out
            .iter()
            .filter_map(|o| match o {
                Output::Event(EngineEvent {
                    kind: EventKind::Second { .. },
                    ..
                }) => None,
                Output::Event(e) => Some(e.clone()),
                Output::Trainer(_) => None,
            })
            .collect()
    }

    /// The `power_3s_w` of every second so far.
    fn power_3s(&self) -> Vec<Option<f64>> {
        self.out
            .iter()
            .filter_map(|o| match o {
                Output::Event(EngineEvent {
                    kind: EventKind::Second { power_3s_w, .. },
                    ..
                }) => Some(*power_3s_w),
                _ => None,
            })
            .collect()
    }

    fn recorded(&self) -> Recorded {
        self.sink.recorded().clone()
    }

    fn targets(&self) -> Vec<Option<u16>> {
        self.recorded()
            .samples
            .iter()
            .map(|s| s.target_power_w)
            .collect()
    }

    fn event_types(&self) -> Vec<EventType> {
        self.recorded().events.iter().map(|e| e.kind).collect()
    }
}

#[test]
fn starts_on_the_first_pedal_stroke() {
    let mut rig = Rig::new(config(workout(&[steady(60, 200.0)])));
    rig.connect(t2());
    rig.user(UserCommand::Start);
    // Next to no load until then, and nothing of the workout.
    assert_eq!(rig.commands(), [Command::SetTargetPower { watts: 0 }]);
    assert_eq!(rig.engine.state(), RideState::Starting);
    assert_eq!(rig.engine.next_deadline(), None);
    rig.now = t(0.5);
    rig.reading(0, 0.0);
    assert_eq!(rig.engine.state(), RideState::Starting);
    assert!(rig.recorded().session.is_none());
    rig.now = t(1.0);
    rig.reading(40, 30.0);
    assert_eq!(rig.engine.state(), RideState::Riding);
    assert!(rig.events().contains(&EventKind::Started));
    assert!(rig.events().contains(&EventKind::StepStarted { index: 0 }));
    assert_eq!(rig.engine.next_deadline(), Some(t(2.0)));
    let session = rig.recorded().session.unwrap();
    assert_eq!(session.started_at.as_deref(), Some("2026-12-10T17:00:00Z"));
    assert_eq!(session.weekday, Some(4));
    assert_eq!(session.end_reason, None);
    assert_eq!(
        session.setup.cadence_source,
        Some(CadenceSource::TrainerEstimate)
    );
    // The target comes as after a pause.
    rig.ride(8.0, 200, 85.0);
    let watts = [0, 120, 140, 160, 180, 200];
    assert_eq!(
        rig.commands(),
        watts.map(|watts| Command::SetTargetPower { watts })
    );
    assert_eq!(rig.targets(), [120, 140, 160, 180, 200, 200, 200].map(Some));
    // The trainer held a target of ours from before the first stroke on.
    assert!(rig.recorded().samples.iter().all(|s| s.erg_on));
    assert_eq!(rig.event_types(), []);
}

#[test]
fn the_wait_asks_for_the_least_the_trainer_takes() {
    let waiting = |capabilities: Capabilities, max_target_w, first: Step| {
        let mut cfg = config(workout(&[first]));
        cfg.max_target_w = max_target_w;
        let mut rig = Rig::new(cfg);
        rig.connect(capabilities);
        rig.user(UserCommand::Start);
        // Other scaling moves the workout, not the load of the wait.
        rig.user(UserCommand::IntensityUp);
        rig
    };
    let from_40 = Capabilities {
        power_range: Some(PowerRange {
            min_w: 40,
            max_w: 800,
            step_w: 1,
        }),
        ..t2()
    };
    let unknown = Capabilities {
        power_range: None,
        ..t2()
    };
    for (capabilities, cap, least) in [
        (t2(), None, 0),
        (from_40, None, 40),
        (from_40, Some(100), 40),
        (unknown, None, 0),
    ] {
        let mut rig = waiting(capabilities, cap, steady(60, 90.0));
        assert_eq!(rig.commands(), [Command::SetTargetPower { watts: least }]);
        // The device sets it to a range it learns of only now: no target of
        // the workout is limited by that.
        rig.trainer(DeviceEvent::TargetClamped {
            requested_w: least,
            applied_w: 40,
        });
        assert!(!rig.engine.snapshot(rig.now).erg.clamped);
        rig.ride(3.0, 90, 85.0);
        assert_eq!(rig.event_types(), []);
    }

    // A step without a target is waited for as it is ridden.
    let rig = waiting(t2(), None, Step::free(StepRole::Warmup, 60));
    assert_eq!(rig.commands(), [Command::SetResistance { level: 0.1 }]);
}

#[test]
fn a_load_of_the_wait_that_is_refused_does_not_stop_the_ride() {
    let mut rig = Rig::new(config(workout(&[steady(60, 200.0)])));
    rig.confirms = false;
    rig.connect(t2());
    rig.user(UserCommand::Start);
    rig.trainer(DeviceEvent::Refused {
        request: Request::Command(Command::SetTargetPower { watts: 0 }),
        reason: Refusal::InvalidParameter,
    });
    assert_eq!(rig.engine.state(), RideState::Starting);
    rig.confirms = true;
    rig.ride(4.0, 200, 85.0);
    assert_eq!(rig.targets(), [120, 140, 160].map(Some));
    // Nothing was held before the first stroke.
    let held = rig.recorded().samples;
    assert_eq!(
        held.iter().map(|s| s.erg_on).collect::<Vec<_>>(),
        [false, true, true]
    );
}

#[test]
fn one_row_a_second_with_mean_readings() {
    let mut rig = Rig::started(config(workout(&[steady(60, 200.0)])));
    // Second 0 holds the reading at 0.5 s; then two readings a second.
    for k in 0..10 {
        let base = 1.0 + f64::from(k);
        rig.now = t(base);
        rig.input(Input::Tick);
        rig.reading(190, 84.0);
        rig.now = t(base + 0.5);
        rig.input(Input::Tick);
        rig.reading(211, 85.0);
        rig.heart_rate(150 + k as u16);
    }
    rig.now = t(11.5);
    rig.input(Input::Tick);
    let rec = rig.recorded();
    assert_eq!(rec.samples.len(), 11);
    let s = &rec.samples[3];
    assert_eq!(s.t_s, 3);
    assert_eq!(s.step_index, Some(0));
    assert_eq!(s.target_power_w, Some(180));
    // (190 + 211) / 2 = 200.5: a half goes to the even neighbour.
    assert_eq!(s.power_w, Some(200));
    assert_eq!(s.cadence_rpm, Some(84.5));
    assert_eq!(s.hr_bpm, Some(152));
    assert!(!s.paused && s.erg_on);
    // Rows are numbered without gaps.
    assert!(
        rec.samples
            .iter()
            .enumerate()
            .all(|(i, s)| s.t_s == i as u32)
    );
    // The last three seconds, for the line a client prints each second:
    // 200, 200 and, alone in the last second, 211.
    let power_3s_w = rig.power_3s().last().copied().flatten();
    assert_eq!(power_3s_w, Some(611.0 / 3.0));
    // The snapshot shows the same number, whenever it is taken.
    assert_eq!(rig.engine.snapshot(rig.now).power_3s_w, power_3s_w);
    assert_eq!(rig.engine.snapshot(t(12.4)).power_3s_w, power_3s_w);
}

#[test]
fn halves_round_to_even_so_means_are_not_lifted() {
    let mut rig = Rig::started(config(workout(&[steady(60, 200.0)])));
    // Two readings in each of the seconds 1 to 4, [k + 0.5, k + 1.5), whose
    // mean ends in a half of the unit recorded: 200.5, 201.5, 202.5 and
    // 203.5 W; 84.25 and 85.25 rpm; 30.125 and 30.375 km/h; 150.5 and
    // 151.5 bpm.
    for k in 0..4 {
        let odd = f64::from(k % 2);
        for (at, half) in [(1.7, 0), (2.2, 1)] {
            rig.now = t(at + f64::from(k));
            rig.input(Input::Tick);
            rig.trainer(DeviceEvent::Reading(Reading {
                power_w: Some(200 + k + half),
                cadence_rpm: Some(84.0 + odd + 0.5 * f64::from(half)),
                speed_kph: Some(30.0 + 0.25 * odd + 0.25 * f64::from(half)),
                heart_rate: None,
            }));
            rig.heart_rate(150 + (k % 2 + half) as u16);
        }
    }
    rig.now = t(5.5);
    rig.input(Input::Tick);
    let rec = rig.recorded();
    let rows = &rec.samples[1..5];
    let power: Vec<i32> = rows.iter().map(|s| s.power_w.unwrap()).collect();
    // Down and up in turn: the four rows keep the mean of the readings,
    // 202 W. Rounding every half up would make it 202.5 W.
    assert_eq!(power, [200, 202, 202, 204]);
    let cadence: Vec<f64> = rows.iter().map(|s| s.cadence_rpm.unwrap()).collect();
    assert_eq!(cadence, [84.2, 85.2, 84.2, 85.2]);
    let speed: Vec<f64> = rows.iter().map(|s| s.speed_kph.unwrap()).collect();
    assert_eq!(speed, [30.12, 30.38, 30.12, 30.38]);
    let hr: Vec<u16> = rows.iter().map(|s| s.hr_bpm.unwrap()).collect();
    assert_eq!(hr, [150, 152, 150, 152]);
}

#[test]
fn three_second_power_leaves_out_pauses_and_gaps() {
    let mut cfg = config(workout(&[steady(600, 200.0)]));
    cfg.heart_rate = false;
    let mut rig = Rig::started(cfg);
    rig.ride(5.2, 200, 85.0);
    rig.now = t(5.2);
    rig.user(UserCommand::Pause);
    // Paused from row 5 on, still pedalling at 100 W.
    rig.ride(10.2, 100, 85.0);
    rig.now = t(10.2);
    rig.user(UserCommand::Resume);
    rig.ride(13.0, 300, 85.0);
    let values = rig.power_3s();
    // Rows 0 to 4 at 200 W; row 4 holds the last reading before the pause
    // took the target down.
    assert_eq!(&values[..5], [Some(200.0); 5]);
    // Paused rows add nothing: the riding rows leave the window one by
    // one, and then there is no 3-second power.
    assert_eq!(&values[5..10], [Some(200.0), Some(200.0), None, None, None]);
    // After the pause it starts again from the first riding row: nothing
    // from before the pause, and nothing from inside it.
    assert_eq!(values[10], Some(300.0));
    assert_eq!(values[11], Some(300.0));
    assert_eq!(
        rig.engine.snapshot(rig.now).power_3s_w,
        values.last().copied().flatten()
    );
    // No session recorded any more: no 3-second power.
    rig.user(UserCommand::End);
    assert_eq!(rig.engine.snapshot(rig.now).power_3s_w, None);
}

#[test]
fn a_missing_reading_is_held_two_seconds_then_empty() {
    let mut rig = Rig::started(config(workout(&[steady(60, 200.0)])));
    rig.ride_with(5.0, 200, 85.0, false);
    // Readings stop at 5.0 s; second 4 is [4.5, 5.5).
    rig.idle(9.5);
    let rec = rig.recorded();
    let power: Vec<Option<i32>> = rec.samples.iter().map(|s| s.power_w).collect();
    // Second 5 holds the reading from 5.0 s; later ones are empty.
    assert_eq!(&power[4..], [Some(200), Some(200), None, None, None]);
    // What stands there is not what arrived: a reading that is held, or none
    // at all, is not one of that second.
    let arrived: Vec<_> = rec.samples.iter().map(|s| s.power_readings).collect();
    assert_eq!(arrived, [2, 2, 2, 2, 2, 0, 0, 0, 0].map(Some));
}

#[test]
fn every_power_reading_of_a_second_counts_and_no_other_reading_does() {
    let mut rig = Rig::started(config(workout(&[steady(60, 200.0)])));
    // Four in second 1, one of them without power; heart rates are none.
    for (at, power_w) in [
        (1.6, Some(200)),
        (1.8, None),
        (2.0, Some(210)),
        (2.4, Some(0)),
    ] {
        rig.now = t(at);
        rig.trainer(DeviceEvent::Reading(Reading {
            power_w,
            cadence_rpm: Some(85.0),
            ..Reading::default()
        }));
        rig.heart_rate(140);
    }
    rig.now = t(3.5);
    rig.input(Input::Tick);
    let rows = rig.recorded().samples;
    let arrived: Vec<_> = rows.iter().map(|s| s.power_readings).collect();
    assert_eq!(arrived, [Some(1), Some(3), Some(0)]);
}

#[test]
fn ramps_play_one_second_steps() {
    let ramp = Step::ramp(StepRole::Warmup, 11, W, 100.0, 200.0);
    let mut rig = Rig::new(config(workout(&[ramp, steady(10, 150.0)])));
    rig.connect(t2());
    rig.user(UserCommand::Start);
    rig.ride(13.0, 150, 85.0);
    let sent: Vec<u16> = rig
        .commands()
        .iter()
        .map(|c| match c {
            Command::SetTargetPower { watts } => *watts,
            other => panic!("{other:?}"),
        })
        .collect();
    // The first five seconds ease in along the ramp.
    assert_eq!(
        sent,
        [0, 60, 77, 96, 117, 140, 150, 160, 170, 180, 190, 200, 150]
    );
    let targets = rig.targets();
    assert_eq!(targets[0], Some(60));
    assert_eq!(targets[10], Some(200));
    assert_eq!(targets[11], Some(150));
    assert!(rig.events().contains(&EventKind::StepStarted { index: 1 }));
}

/// The targets sent since the last look.
fn asked(rig: &mut Rig) -> Vec<u16> {
    let watts = |own: &Command| match own {
        Command::SetTargetPower { watts } => Some(*watts),
        _ => None,
    };
    let own = rig.commands().iter().filter_map(watts).collect();
    rig.take();
    own
}

#[test]
fn a_harder_step_is_asked_for_a_little_early() {
    let steps = [steady(20, 100.0), steady(10, 200.0), steady(10, 120.0)];
    let mut rig = Rig::started(config(workout(&steps)));
    let before = f64::from(20 - LEAD_S);
    rig.ride(before + 0.4, 100, 85.0);
    assert_eq!(asked(&mut rig).last(), Some(&100));
    rig.ride(before + 0.7, 100, 85.0);
    assert_eq!(asked(&mut rig), [200]);
    // The step itself says nothing new, and an easier one comes with its step.
    rig.ride(30.4, 200, 85.0);
    assert_eq!(asked(&mut rig), []);
    rig.ride(30.7, 200, 85.0);
    assert_eq!(asked(&mut rig), [120]);
    // For everybody else each second has the target of its own step.
    let targets = rig.targets();
    assert_eq!(targets[5..20], [Some(100); 15]);
    assert_eq!(targets[20..30], [Some(200); 10]);
    assert_eq!(rig.engine.session().target_lead_s, LEAD_S);
}

#[test]
fn nothing_is_asked_for_early_in_a_pause_after_it_or_without_a_target() {
    let steps = [
        steady(20, 100.0),
        steady(20, 200.0),
        Step::free(StepRole::Recovery, 10),
        steady(20, 300.0),
    ];
    let mut rig = Rig::started(config(workout(&steps)));
    // Paused just before the last second of the first step, and on again in it.
    rig.ride(18.8, 100, 85.0);
    rig.take();
    rig.user(UserCommand::Pause);
    assert_eq!(asked(&mut rig), [50]);
    rig.ride(25.0, 100, 85.0);
    rig.user(UserCommand::Resume);
    rig.ride(35.0, 200, 85.0);
    // The target comes back in five seconds, the first of them in the old step.
    assert_eq!(asked(&mut rig), [60, 140, 160, 180, 200]);
    // Then a step without a target, with the brake off to its end.
    let begins = rig.targets().len() as f64;
    rig.ride(begins + 40.0, 200, 85.0);
    let targets = rig.targets();
    let free = targets.iter().position(Option::is_none).unwrap();
    assert_eq!(targets[free..free + 11], {
        let mut own = [None; 11];
        own[10] = Some(300);
        own
    });
    assert_eq!(asked(&mut rig), [300]);
}

#[test]
fn the_shown_mean_has_nothing_of_the_target_before() {
    let steps = [steady(10, 100.0), steady(10, 200.0)];
    let mut rig = Rig::started(config(workout(&steps)));
    rig.ride(10.45, 100, 85.0);
    rig.ride(14.0, 200, 85.0);
    let shown = rig.power_3s();
    assert_eq!(shown[9..12], [Some(100.0), Some(200.0), Some(200.0)]);
}

#[test]
fn manual_pause_holds_half_and_eases_back() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.2, 200, 85.0);
    rig.take();
    // Paused in the middle of second 9.
    rig.now = t(10.2);
    rig.user(UserCommand::Pause);
    assert_eq!(rig.commands(), [Command::SetTargetPower { watts: 100 }]);
    let position = rig.engine.snapshot(rig.now).position_s;
    // The rider keeps pedalling: a manual pause holds.
    rig.ride(20.0, 100, 85.0);
    assert_eq!(rig.engine.state(), RideState::Paused(PauseCause::Manual));
    assert_eq!(rig.engine.snapshot(rig.now).position_s, position);
    rig.now = t(20.2);
    rig.user(UserCommand::TogglePause);
    assert_eq!(rig.engine.state(), RideState::Riding);
    rig.ride(22.0, 200, 85.0);
    assert!(rig.engine.snapshot(rig.now).erg.easing);
    rig.ride(30.0, 200, 85.0);
    assert!(!rig.engine.snapshot(rig.now).erg.easing);
    let targets = rig.targets();
    // Seconds 10 to 19 paused at half, then 60 % to 100 % over 5 s.
    assert_eq!(targets[9], Some(200));
    assert!(targets[10..=19].iter().all(|t| *t == Some(100)));
    assert_eq!(
        &targets[20..26],
        [
            Some(120),
            Some(140),
            Some(160),
            Some(180),
            Some(200),
            Some(200)
        ]
    );
    let rec = rig.recorded();
    let paused: Vec<u32> = rec
        .samples
        .iter()
        .filter(|s| s.paused)
        .map(|s| s.t_s)
        .collect();
    assert_eq!(paused, (10..=19).collect::<Vec<_>>());
    // The paused rows stay in the step they stopped in.
    assert!(rec.samples[15].step_index == Some(0));
    let resume = rec
        .events
        .iter()
        .find(|e| e.kind == EventType::Resume)
        .unwrap();
    assert_eq!(resume.value_from, Some(10.0));
    assert_eq!(resume.pause_cause(), Some(PauseCause::Manual));
    // Workout seconds: one per riding row.
    assert_eq!(
        rig.engine.snapshot(rig.now).position_s,
        rec.samples.iter().filter(|s| !s.paused).count() as u32
    );
}

#[test]
fn a_hand_pause_ends_by_pedalling_after_a_standstill() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    let by = |rig: &Rig| rig.engine.snapshot(rig.now).resume_by;
    rig.ride(10.0, 200, 85.0);
    assert_eq!(by(&rig), None);
    rig.user(UserCommand::Pause);
    // Still pedalling, then a stop too short to count, from 15.5 on.
    rig.ride(15.0, 100, 85.0);
    rig.ride(17.5, 0, 0.0);
    assert_eq!(by(&rig), Some(ResumeBy::Command));
    rig.ride(20.0, 100, 85.0);
    assert_eq!(rig.engine.state(), RideState::Paused(PauseCause::Manual));
    // Still since 20.5.
    rig.ride(23.0, 0, 0.0);
    assert_eq!(by(&rig), Some(ResumeBy::Command));
    rig.ride(23.5, 0, 0.0);
    assert_eq!(by(&rig), Some(ResumeBy::Pedalling));
    // Silence, as of a trainer that fell asleep, does not undo it, and
    // nothing ends the pause while it is lost.
    rig.trainer(DeviceEvent::Status(Status::Lost));
    assert_eq!(by(&rig), None);
    rig.idle(40.0);
    rig.trainer(DeviceEvent::Status(Status::Connected));
    assert_eq!(by(&rig), Some(ResumeBy::Pedalling));
    rig.ride(40.5, 100, 60.0);
    assert_eq!(rig.engine.state(), RideState::Riding);
    let rec = rig.recorded();
    let resume = rec.events.iter().find(|e| e.kind == EventType::Resume);
    let resume = resume.unwrap();
    // Named after the pause it ends, as every resume.
    assert_eq!(resume.pause_cause(), Some(PauseCause::Manual));
    assert_eq!(resume.t_s, 40);
}

#[test]
fn erg_is_on_only_while_the_trainer_holds_the_target() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.confirms = false;
    let mut rig = rig.start();
    let on = |rig: &Rig| rig.engine.snapshot(rig.now).erg.on;
    // Control was refused: the ride goes on, and the row says what the
    // workout asks for and that nobody holds it.
    rig.trainer(DeviceEvent::Refused {
        request: Request::TakeControl,
        reason: Refusal::NotPermitted,
    });
    rig.ride(5.2, 90, 85.0);
    let snap = rig.engine.snapshot(rig.now);
    assert_eq!((snap.target_w, snap.erg.target_w), (Some(200), Some(200)));
    assert!(!snap.erg.on);
    // Granted in the middle of second 4: held from second 5 on.
    rig.trainer(DeviceEvent::Holding(Hold::Power(200)));
    assert!(on(&rig));
    rig.ride(9.2, 200, 85.0);
    // Refused in the middle of second 8. The target asked for stays.
    rig.trainer(DeviceEvent::Holding(Hold::Unsure));
    rig.trainer(DeviceEvent::Refused {
        request: Request::Command(Command::SetTargetPower { watts: 200 }),
        reason: Refusal::Failed,
    });
    let snap = rig.engine.snapshot(rig.now);
    assert_eq!((snap.target_w, snap.erg.on), (Some(200), false));
    rig.ride(12.0, 90, 85.0);
    let rows = rig.recorded().samples;
    let held: Vec<u32> = rows.iter().filter(|s| s.erg_on).map(|s| s.t_s).collect();
    assert_eq!(held, [5, 6, 7]);
    assert!(rows[4..].iter().all(|s| s.target_power_w == Some(200)));
}

#[test]
fn a_trainer_that_does_not_answer_is_not_one_that_refuses() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.confirms = false;
    let mut rig = rig.start();
    let silent = |rig: &Rig| rig.engine.snapshot(rig.now).erg.silent;
    let refused = |request, reason| DeviceEvent::Refused { request, reason };
    let target = Request::Command(Command::SetTargetPower { watts: 200 });
    assert!(!silent(&rig));
    // The target is under way.
    rig.trainer(DeviceEvent::Holding(Hold::Unsure));
    assert!(silent(&rig));
    // A no is an answer.
    for (request, reason, is_silent) in [
        (Request::TakeControl, Refusal::NotPermitted, false),
        (Request::TakeControl, Refusal::NoResponse, true),
        (target, Refusal::Failed, false),
        (target, Refusal::NoResponse, true),
        (target, Refusal::InvalidParameter, false),
    ] {
        rig.trainer(refused(request, reason));
        assert_eq!(silent(&rig), is_silent, "{request:?} {reason:?}");
    }
    // That it knows no resistance says nothing of the target.
    let level = Command::SetResistance { level: 1.0 };
    rig.trainer(refused(target, Refusal::NoResponse));
    rig.trainer(refused(Request::Command(level), Refusal::NotSupported));
    assert!(silent(&rig));
    rig.trainer(DeviceEvent::Holding(Hold::Power(200)));
    assert!(!silent(&rig));
    // One that is gone does not keep silent, and one that is back may.
    rig.trainer(DeviceEvent::Status(Status::Lost));
    rig.trainer(DeviceEvent::Holding(Hold::Unsure));
    assert!(!silent(&rig));
    rig.trainer(DeviceEvent::Status(Status::Connected));
    assert!(silent(&rig));
}

/// Some trainers send the cadence in messages of their own. The others say that
/// the wheel runs on, and not that somebody pedals.
#[test]
fn a_wheel_that_runs_on_does_not_ride() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.0, 200, 85.0);
    let mut speed = 30.0;
    while rig.now < t(14.0) {
        rig.now += t(0.5);
        rig.input(Input::Tick);
        for reading in [
            Reading {
                cadence_rpm: Some(0.0),
                ..Reading::default()
            },
            Reading {
                power_w: Some(40),
                speed_kph: Some(speed),
                ..Reading::default()
            },
        ] {
            rig.trainer(DeviceEvent::Reading(reading));
        }
        speed -= 0.4;
    }
    let paused = RideState::Paused(PauseCause::NoPedaling);
    assert_eq!(rig.engine.state(), paused);
    // One that has sent none for some seconds has none.
    rig.idle(17.0);
    rig.trainer(DeviceEvent::Reading(Reading {
        speed_kph: Some(20.0),
        ..Reading::default()
    }));
    assert_eq!(rig.engine.state(), RideState::Riding);
}

#[test]
fn no_pedalling_pauses_and_pedalling_resumes() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(20.0, 200, 85.0);
    // Last pedal stroke at 20.0 s; the 3 s are up at the boundary at 23.5.
    rig.ride(30.0, 0, 0.0);
    assert_eq!(
        rig.engine.state(),
        RideState::Paused(PauseCause::NoPedaling)
    );
    let rec = rig.recorded();
    let pause = rec
        .events
        .iter()
        .find(|e| e.kind == EventType::Pause)
        .unwrap();
    assert_eq!(pause.t_s, 23);
    assert_eq!(pause.pause_cause(), Some(PauseCause::NoPedaling));
    assert!(!rec.samples[22].paused);
    assert!(rec.samples[23].paused);
    rig.ride(40.0, 120, 70.0);
    assert_eq!(rig.engine.state(), RideState::Riding);
    let rec = rig.recorded();
    let resume = rec
        .events
        .iter()
        .find(|e| e.kind == EventType::Resume)
        .unwrap();
    // Pedalling again at 30.5 s, in second 30.
    assert_eq!(resume.t_s, 30);
    assert_eq!(resume.value_from, Some(8.0));
    let paused = rec.samples.iter().filter(|s| s.paused).count();
    assert_eq!(paused, 8);
}

/// A trainer that smooths its cadence: after the legs have stopped it stays for five
/// seconds, and after they have begun again it is 0 for three more. And one with which
/// it stays for all of the pause.
#[test]
fn a_late_cadence_makes_no_late_pause() {
    // With the first 0, and without one after eight seconds.
    for (stays_until, begins_with, pause) in [(25.0, 0.0, 26), (34.0, 90.0, 29)] {
        let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
        rig.ride(20.0, 200, 90.0);
        let mut speed = 30.0;
        let mut goes = |until: f64, power: i32, cadence: f64, slower: f64| {
            while rig.now < t(until) {
                rig.now += t(0.5);
                rig.input(Input::Tick);
                speed = f64::max(speed - slower, 0.0);
                rig.trainer(DeviceEvent::Reading(Reading {
                    power_w: Some(power),
                    cadence_rpm: Some(cadence),
                    speed_kph: Some(speed),
                    ..Reading::default()
                }));
            }
        };
        // No power from 20.5 on.
        goes(stays_until, 0, 90.0, 3.0);
        goes(34.0, 0, 0.0, 3.0);
        // They push from 34.5 on.
        goes(37.0, 60, begins_with, -3.0);
        goes(40.0, 100, 40.0, -3.0);
        let rec = rig.recorded();
        let pauses = |e: &&Event| matches!(e.kind, EventType::Pause | EventType::Resume);
        let pauses = rec.events.iter().filter(pauses).map(|e| (e.kind, e.t_s));
        let pauses: Vec<_> = pauses.collect();
        // Not again with the cadence that stays.
        let expected = [(EventType::Pause, pause), (EventType::Resume, 34)];
        assert_eq!(pauses, expected);
        // What the trainer said is written down as it was.
        assert_eq!(rec.samples[22].cadence_rpm, Some(90.0));
    }
}

#[test]
fn trainer_loss_pauses_and_the_recording_goes_on() {
    // Without a heart-rate sensor, whose silence would be a drop too.
    let mut cfg = config(workout(&[steady(600, 200.0)]));
    cfg.heart_rate = false;
    let mut rig = Rig::started(cfg);
    rig.ride(10.2, 200, 85.0);
    rig.now = t(10.2);
    rig.trainer(DeviceEvent::Status(Status::Lost));
    assert_eq!(
        rig.engine.state(),
        RideState::Paused(PauseCause::TrainerLost)
    );
    rig.idle(20.0);
    rig.trainer(DeviceEvent::Status(Status::Reconnecting));
    rig.trainer(DeviceEvent::Status(Status::Connected));
    rig.trainer(DeviceEvent::Status(Status::InControl));
    rig.take();
    rig.ride(30.0, 200, 85.0);
    assert_eq!(rig.engine.state(), RideState::Riding);
    // Targets go out again once the trainer is back, easing in.
    assert_eq!(
        rig.commands().first(),
        Some(&Command::SetTargetPower { watts: 120 })
    );
    let rec = rig.recorded();
    assert!(
        rec.samples
            .iter()
            .enumerate()
            .all(|(i, s)| s.t_s == i as u32)
    );
    assert_eq!(
        rig.event_types(),
        [
            EventType::SensorDrop,
            EventType::Pause,
            EventType::SensorReconnect,
            EventType::Resume
        ]
    );
    let drop = &rec.events[0];
    assert_eq!(drop.sensor(), Some(Sensor::Trainer));
    // The rows while it was lost have no power.
    assert_eq!(rec.samples[15].power_w, None);
    assert!(rec.samples[15].paused);

    rig.now = t(30.4);
    rig.user(UserCommand::End);
    let session = rig.recorded().session.unwrap();
    assert_eq!(session.end_reason, Some(EndReason::StoppedEarly));
    assert_eq!(session.sensor_drop_count, Some(1));
    assert_eq!(session.pause_count, Some(1));
    assert_eq!(session.elapsed_s, Some(30));
}

#[test]
fn ending_while_the_trainer_is_lost() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.0, 200, 85.0);
    rig.trainer(DeviceEvent::Status(Status::Lost));
    rig.idle(15.0);
    rig.user(UserCommand::End);
    let rec = rig.recorded();
    let session = rec.session.unwrap();
    assert_eq!(session.end_reason, Some(EndReason::DeviceLost));
    assert_eq!(session.completed, Some(false));
    assert!(rec.finished);
    assert_eq!(rec.events.last().unwrap().kind, EventType::Stop);
}

/// How it stands after the link has gone and every time something comes back.
#[test]
fn a_trainer_that_is_gone_may_hold_what_the_app_asked_for_last() {
    let free = |seconds| Step::free(StepRole::Recovery, seconds);
    let how = |rig: &Rig| {
        let own = rig.engine.snapshot(rig.now);
        (own.resume_by, own.erg.unsure)
    };
    let pedal = Some(ResumeBy::Pedalling);
    for (step, may_hold) in [(steady(600, 200.0), true), (free(600), false)] {
        let mut rig = Rig::started(config(workout(&[step])));
        rig.ride(10.0, 200, 85.0);
        assert_eq!(how(&rig), (None, false), "{may_hold}");
        rig.confirms = false;
        rig.trainer(DeviceEvent::Status(Status::Lost));
        assert_eq!(how(&rig), (None, may_hold));
        rig.idle(300.0);
        assert_eq!(how(&rig), (None, may_hold));
        rig.trainer(DeviceEvent::Status(Status::Reconnecting));
        assert_eq!(how(&rig), (None, may_hold));
        // Linked is not yet under control, and nothing has come from it.
        rig.trainer(DeviceEvent::Status(Status::Connected));
        rig.idle(310.0);
        assert_eq!(how(&rig), (pedal, may_hold));
        rig.trainer(DeviceEvent::Status(Status::InControl));
        rig.ride(312.0, 0, 0.0);
        assert_eq!(how(&rig), (pedal, may_hold));
        // Only what it confirms takes the doubt away.
        rig.trainer(DeviceEvent::Holding(match may_hold {
            true => Hold::Power(100),
            false => Hold::Nothing,
        }));
        assert_eq!(how(&rig), (pedal, false));
        rig.ride(313.0, 100, 80.0);
        assert_eq!(rig.engine.state(), RideState::Riding);
        assert_eq!(how(&rig), (None, false));
    }
}

/// It never took a target, or was not asked for one yet.
#[test]
fn a_trainer_that_never_had_a_target_leaves_no_doubt() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.confirms = false;
    rig.connect(t2());
    let unsure = |rig: &Rig| rig.engine.snapshot(rig.now).erg.unsure;
    rig.trainer(DeviceEvent::Status(Status::Lost));
    assert!(!unsure(&rig));
    rig.connect(t2());
    let mut rig = rig.start();
    rig.ride(10.0, 200, 85.0);
    rig.trainer(DeviceEvent::Status(Status::Lost));
    assert!(matches!(rig.engine.state(), RideState::Paused(_)));
    assert!(!unsure(&rig));
    // The first one is under way, and the link goes before the answer comes.
    rig.trainer(DeviceEvent::Status(Status::Connected));
    rig.trainer(DeviceEvent::Holding(Hold::Coming));
    assert!(!unsure(&rig));
    rig.trainer(DeviceEvent::Status(Status::Lost));
    assert!(unsure(&rig));
    rig.trainer(DeviceEvent::Holding(Hold::Nothing));
    // Or no answer comes.
    rig.trainer(DeviceEvent::Status(Status::Connected));
    rig.trainer(DeviceEvent::Holding(Hold::Coming));
    assert!(!unsure(&rig));
    rig.trainer(DeviceEvent::Holding(Hold::Unsure));
    assert!(unsure(&rig));
    // It says itself that it has let go, as after a reset.
    rig.trainer(DeviceEvent::Holding(Hold::Nothing));
    assert!(!unsure(&rig));
    rig.user(UserCommand::End);
    assert!(!unsure(&rig));
}

/// The rider paused, and then the link went.
#[test]
fn nothing_ends_a_pause_by_hand_while_the_trainer_is_gone() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    let how = |rig: &Rig| {
        let own = rig.engine.snapshot(rig.now);
        (own.resume_by, own.erg.unsure)
    };
    rig.ride(10.0, 200, 85.0);
    rig.user(UserCommand::TogglePause);
    assert_eq!(how(&rig), (Some(ResumeBy::Command), false));
    rig.confirms = false;
    rig.trainer(DeviceEvent::Status(Status::Lost));
    // The half of the target that it holds in a pause is one too.
    assert_eq!(how(&rig), (None, true));
    rig.user(UserCommand::TogglePause);
    rig.idle(20.0);
    assert_eq!(how(&rig), (None, true));
    rig.trainer(DeviceEvent::Status(Status::Connected));
    rig.trainer(DeviceEvent::Status(Status::InControl));
    rig.trainer(DeviceEvent::Holding(Hold::Power(100)));
    assert_eq!(how(&rig), (Some(ResumeBy::Command), false));
}

/// Many a trainer sends nothing while the pedals stand still, and the last
/// thing it has said is that they turn.
#[test]
fn a_linked_trainer_that_says_nothing_waits_for_the_pedals() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    let how = |rig: &Rig| {
        let own = rig.engine.snapshot(rig.now);
        (own.state, own.resume_by, own.erg.unsure)
    };
    rig.ride(10.0, 200, 80.0);
    let stands = RideState::Paused(PauseCause::NoPedaling);
    let waits = (stands, Some(ResumeBy::Pedalling), false);
    rig.idle(14.0);
    assert_eq!(how(&rig), waits);
    rig.idle(20.0);
    assert_eq!(how(&rig), waits);
    rig.ride(21.0, 100, 80.0);
    assert_eq!(how(&rig), (RideState::Riding, None, false));
    // It does not answer either: what it holds nobody knows then.
    rig.confirms = false;
    rig.idle(26.0);
    rig.trainer(DeviceEvent::Holding(Hold::Unsure));
    assert_eq!(how(&rig), (stands, Some(ResumeBy::Pedalling), true));
    rig.trainer(DeviceEvent::Holding(Hold::Power(100)));
    assert_eq!(how(&rig), waits);
}

#[test]
fn no_resume_while_the_trainer_is_lost() {
    // Without a heart-rate sensor, whose silence would be a drop too.
    let mut cfg = config(workout(&[steady(300, 200.0), steady(300, 100.0)]));
    cfg.heart_rate = false;
    let mut rig = Rig::started(cfg);
    rig.ride(10.2, 200, 85.0);
    rig.trainer(DeviceEvent::Status(Status::Lost));
    rig.idle(15.0);
    rig.take();
    let refused = |command| EventKind::CommandRefused {
        command,
        reason: CommandRefusal::TrainerLost,
    };
    let lost = RideState::Paused(PauseCause::TrainerLost);

    // The rider presses p, then resume, while the trainer is lost and
    // while it is being set up again: the clock stays stopped.
    rig.user(UserCommand::TogglePause);
    assert_eq!(rig.engine.state(), lost);
    rig.trainer(DeviceEvent::Status(Status::Reconnecting));
    rig.idle(20.0);
    rig.user(UserCommand::Resume);
    assert_eq!(rig.engine.state(), lost);
    let events = rig.events();
    assert!(events.contains(&refused(UserCommand::TogglePause)));
    assert!(events.contains(&refused(UserCommand::Resume)));
    // Nothing paused by hand, nothing pedalling-paused: still the loss.
    assert!(!events.iter().any(|e| matches!(e, EventKind::Paused { .. })));

    // A skip still moves the workout on, and the ride stays paused.
    rig.user(UserCommand::SkipStep);
    assert!(rig.events().contains(&EventKind::StepSkipped {
        from: 0,
        to: Some(1)
    }));
    assert_eq!(rig.engine.state(), lost);

    // Back: a resume by hand works before the first pedal stroke.
    rig.trainer(DeviceEvent::Status(Status::Connected));
    rig.trainer(DeviceEvent::Status(Status::InControl));
    rig.user(UserCommand::TogglePause);
    assert_eq!(rig.engine.state(), RideState::Riding);
    rig.ride(30.0, 100, 85.0);

    let rec = rig.recorded();
    assert_eq!(
        rig.event_types(),
        [
            EventType::SensorDrop,
            EventType::Pause,
            EventType::StepSkip,
            EventType::Resume,
            EventType::SensorReconnect
        ]
    );
    // The resume names the pause it ends.
    let resume = &rec.events[3];
    assert_eq!(resume.pause_cause(), Some(PauseCause::TrainerLost));
    // Every row from the loss to the resume is paused.
    let paused: Vec<u32> = rec
        .samples
        .iter()
        .filter(|s| s.paused)
        .map(|s| s.t_s)
        .collect();
    assert_eq!(paused.first(), Some(&10));
    assert_eq!(paused.len() as u32, resume.t_s + 1 - 10);
}

#[test]
fn a_hand_pause_cannot_be_ended_while_the_trainer_is_lost() {
    let mut cfg = config(workout(&[steady(600, 200.0)]));
    cfg.heart_rate = false;
    let mut rig = Rig::started(cfg);
    rig.ride(10.2, 200, 85.0);
    rig.user(UserCommand::Pause);
    rig.trainer(DeviceEvent::Status(Status::Lost));
    // Paused by hand already: the loss does not change the cause.
    assert_eq!(rig.engine.state(), RideState::Paused(PauseCause::Manual));
    rig.idle(15.0);
    rig.user(UserCommand::TogglePause);
    assert_eq!(rig.engine.state(), RideState::Paused(PauseCause::Manual));
    assert!(rig.events().contains(&EventKind::CommandRefused {
        command: UserCommand::TogglePause,
        reason: CommandRefusal::TrainerLost,
    }));
    // Ending still works, and says why.
    rig.user(UserCommand::End);
    let session = rig.recorded().session.unwrap();
    assert_eq!(session.end_reason, Some(EndReason::DeviceLost));
}

#[test]
fn a_lost_trainer_shows_no_readings_at_once() {
    let mut cfg = config(workout(&[steady(600, 200.0)]));
    cfg.heart_rate = false;
    let mut rig = Rig::started(cfg);
    rig.ride(10.0, 200, 85.0);
    let before = rig.engine.snapshot(t(10.2));
    assert_eq!(before.power_w, Some(200));
    assert!(before.power_3s_w.is_some() && before.cadence_rpm.is_some());

    rig.now = t(10.2);
    rig.trainer(DeviceEvent::Status(Status::Lost));
    // A reading 0.2 s old would still show; not from a lost trainer.
    let after = rig.engine.snapshot(t(10.4));
    assert_eq!(after.power_w, None);
    assert_eq!(after.power_3s_w, None);
    assert_eq!(after.cadence_rpm, None);
    assert_eq!(after.speed_kph, None);

    // The line a second: no 3-second power from the row of the loss on,
    // though the rows before had power.
    rig.take();
    rig.idle(13.0);
    assert_eq!(rig.power_3s(), [None, None, None]);
    // The recording keeps its own rule: the row of the loss holds the
    // last reading.
    let rec = rig.recorded();
    assert_eq!(rec.samples[9].power_w, Some(200));
    assert_eq!(rec.samples[11].power_w, None);
}

#[test]
fn skip_goes_to_the_next_step_and_past_the_last() {
    let mut rig = Rig::started(config(workout(&[
        steady(60, 200.0),
        steady(30, 120.0),
        steady(30, 250.0),
    ])));
    rig.ride(10.2, 200, 85.0);
    rig.now = t(10.2);
    rig.user(UserCommand::SkipStep);
    assert_eq!(
        rig.events().last(),
        Some(&EventKind::StepSkipped {
            from: 0,
            to: Some(1)
        })
    );
    assert!(
        rig.commands()
            .contains(&Command::SetTargetPower { watts: 120 })
    );
    rig.ride(20.0, 120, 85.0);
    let rec = rig.recorded();
    assert_eq!(rec.samples[9].step_index, Some(0));
    assert_eq!(rec.samples[10].step_index, Some(1));
    assert_eq!(rec.samples[10].target_power_w, Some(120));
    // Skip twice: step 1, then step 2, the last.
    rig.user(UserCommand::SkipStep);
    rig.user(UserCommand::SkipStep);
    rig.ride(21.0, 120, 85.0);
    assert!(
        rig.events()
            .contains(&EventKind::StepSkipped { from: 2, to: None })
    );
    let session = rig.recorded().session.unwrap();
    // The workout clock reached the end, but not by riding it.
    assert_eq!(session.end_reason, Some(EndReason::Completed));
    assert_eq!(session.completed, Some(false));
    assert_eq!(session.skipped_step_count, Some(3));
    // 10 s of 60 at 200 W and 10 s of 30 at 120 W, of 60 * 200 + 30 * 120
    // + 30 * 250.
    let fraction = session.completion_fraction.unwrap();
    let expected = (10.0 * 200.0 + 10.0 * 120.0) / (60.0 * 200.0 + 30.0 * 120.0 + 30.0 * 250.0);
    assert!((fraction - expected).abs() < 1e-9, "{fraction}");
    assert!(rig.engine.is_finished());
}

#[test]
fn intensity_moves_every_target_by_one_percent() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.connect(t2());
    // Before the start: the session's own scaling, not an event.
    rig.user(UserCommand::IntensityDown);
    rig.user(UserCommand::Start);
    rig.ride(10.2, 200, 85.0);
    assert_eq!(
        rig.commands().last(),
        Some(&Command::SetTargetPower { watts: 198 })
    );
    rig.now = t(10.2);
    rig.user(UserCommand::IntensityUp);
    rig.user(UserCommand::IntensityUp);
    rig.user(UserCommand::IntensityUp);
    assert_eq!(
        rig.commands().last(),
        Some(&Command::SetTargetPower { watts: 204 })
    );
    rig.ride(12.0, 200, 85.0);
    assert_eq!(rig.targets()[10], Some(204));
    let rec = rig.recorded();
    let changes: Vec<(Option<f64>, Option<f64>)> = rec
        .events
        .iter()
        .filter(|e| e.kind == EventType::IntensityChange)
        .map(|e| (e.value_from, e.value_to))
        .collect();
    assert_eq!(
        changes,
        [
            (Some(99.0), Some(100.0)),
            (Some(100.0), Some(101.0)),
            (Some(101.0), Some(102.0))
        ]
    );
    assert_eq!(rec.session.unwrap().intensity_scale_pct, Some(99));
    assert_eq!(rig.engine.snapshot(rig.now).intensity_pct, 102);
}

#[test]
fn targets_are_clamped_once_per_run() {
    let mut cfg = config(workout(&[steady(20, 300.0), steady(20, 100.0)]));
    cfg.max_target_w = Some(250);
    let mut rig = Rig::new(cfg);
    rig.connect(t2());
    rig.user(UserCommand::Start);
    rig.ride(25.0, 250, 85.0);
    let rec = rig.recorded();
    let clamps: Vec<_> = rec
        .events
        .iter()
        .filter(|e| e.kind == EventType::TargetClamp)
        .collect();
    assert_eq!(clamps.len(), 1);
    // With the first target above the cap while easing in: 90 % of 300 W.
    assert_eq!(clamps[0].t_s, 3);
    assert_eq!(clamps[0].value_from, Some(270.0));
    assert_eq!(clamps[0].value_to, Some(250.0));
    assert!(rig.targets()[3..20].iter().all(|t| *t == Some(250)));
    assert_eq!(rig.targets()[20], Some(100));

    // The trainer's own range clamps the same way.
    let mut rig = Rig::new(config(workout(&[steady(20, 300.0)])));
    rig.connect(Capabilities {
        power_range: Some(PowerRange {
            min_w: 0,
            max_w: 280,
            step_w: 1,
        }),
        ..t2()
    });
    rig.user(UserCommand::Start);
    rig.ride(6.0, 280, 85.0);
    assert_eq!(rig.targets()[4], Some(280));
    assert_eq!(rig.event_types(), [EventType::TargetClamp]);
}

#[test]
fn a_cadence_collapse_is_a_stall() {
    let mut rig = Rig::started(config(workout(&[steady(600, 300.0)])));
    rig.ride(10.0, 300, 85.0);
    rig.ride(20.0, 280, 32.0);
    rig.ride(30.0, 300, 85.0);
    rig.ride(40.0, 280, 35.0);
    let rec = rig.recorded();
    let stalls: Vec<_> = rec
        .events
        .iter()
        .filter(|e| e.kind == EventType::ErgStall)
        .collect();
    assert_eq!(stalls.len(), 2);
    assert_eq!(stalls[0].value_from, Some(300.0));
    assert_eq!(stalls[0].value_to, Some(32.0));
    // Low cadence from 10.5 s: seconds 10, 11 and 12, noticed in the third.
    assert_eq!(stalls[0].t_s, 12);
}

#[test]
fn low_cadence_without_erg_is_no_stall() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.confirms = false;
    let mut rig = rig.start();
    rig.ride(30.0, 90, 30.0);
    assert_eq!(rig.recorded().samples[20].target_power_w, Some(200));
    assert_eq!(stalls(&rig), []);
}

/// The session seconds of the stalls recorded.
fn stalls(rig: &Rig) -> Vec<u32> {
    rig.recorded()
        .events
        .iter()
        .filter(|e| e.kind == EventType::ErgStall)
        .map(|e| e.t_s)
        .collect()
}

#[test]
fn a_slow_start_is_no_stall() {
    // Low cadence from the start, for the 10 s of grace.
    let mut rig = Rig::started(config(workout(&[steady(600, 46.0)])));
    rig.ride(10.0, 27, 30.0);
    rig.ride(30.0, 46, 85.0);
    assert_eq!(stalls(&rig), []);

    // Still low after it: a stall, 3 s after the grace.
    let mut rig = Rig::started(config(workout(&[steady(600, 46.0)])));
    rig.ride(20.0, 27, 30.0);
    // Seconds 10, 11 and 12.
    assert_eq!(stalls(&rig), [12]);
}

#[test]
fn a_slow_restart_after_a_pause_is_no_stall() {
    let resumed = || {
        let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
        rig.ride(20.0, 200, 85.0);
        rig.ride(30.0, 0, 0.0);
        assert_eq!(
            rig.engine.state(),
            RideState::Paused(PauseCause::NoPedaling)
        );
        rig
    };
    // Pedalling again at 30.5 s, in second 30, which is still paused; the
    // grace is the 10 riding seconds after it.
    let mut rig = resumed();
    rig.ride(41.0, 100, 30.0);
    rig.ride(60.0, 200, 85.0);
    assert_eq!(rig.engine.state(), RideState::Riding);
    assert_eq!(stalls(&rig), []);

    let mut rig = resumed();
    rig.ride(50.0, 100, 30.0);
    // Seconds 41, 42 and 43.
    assert_eq!(stalls(&rig), [43]);
}

#[test]
fn a_step_gets_its_own_grace() {
    let two = || workout(&[steady(20, 100.0), steady(60, 300.0)]);
    // The harder step starts at second 20; cadence sags for its first
    // 9 s and recovers.
    let mut rig = Rig::started(config(two()));
    rig.ride(20.0, 100, 85.0);
    rig.ride(29.0, 250, 30.0);
    rig.ride(50.0, 300, 85.0);
    assert_eq!(stalls(&rig), []);

    // It does not recover: a stall once the grace is over.
    let mut rig = Rig::started(config(two()));
    rig.ride(20.0, 100, 85.0);
    rig.ride(40.0, 250, 30.0);
    // Seconds 30, 31 and 32.
    assert_eq!(stalls(&rig), [32]);
    let stall = rig
        .recorded()
        .events
        .into_iter()
        .find(|e| e.kind == EventType::ErgStall)
        .unwrap();
    assert_eq!(stall.value_from, Some(300.0));

    // Within a step, low cadence counts from its first second.
    let mut rig = Rig::started(config(two()));
    rig.ride(40.0, 100, 85.0);
    rig.ride(45.0, 250, 30.0);
    // Low from 40.5 s: seconds 40, 41 and 42.
    assert_eq!(stalls(&rig), [42]);
}

#[test]
fn free_steps_turn_erg_off() {
    let mut rig = Rig::started(config(workout(&[
        steady(10, 200.0),
        Step::free(StepRole::Work, 10),
        steady(10, 150.0),
    ])));
    rig.ride(25.0, 150, 85.0);
    assert!(
        rig.commands()
            .contains(&Command::SetResistance { level: 0.1 })
    );
    let rec = rig.recorded();
    assert_eq!(rec.samples[12].target_power_w, None);
    assert!(!rec.samples[12].erg_on);
    // Not in the second in which the trainer takes the target.
    assert!(!rec.samples[20].erg_on && rec.samples[21].erg_on);
    assert_eq!(rig.event_types(), [EventType::ErgOff, EventType::ErgOn]);
    assert_eq!(rec.events[0].t_s, 10);
    assert_eq!(rec.events[0].value_from, Some(200.0));
    assert_eq!(rec.events[1].value_to, Some(150.0));
}

#[test]
fn a_silent_heart_rate_sensor_drops_and_comes_back() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.0, 200, 85.0);
    rig.ride_with(30.0, 200, 85.0, false);
    rig.ride(40.0, 200, 85.0);
    let rec = rig.recorded();
    assert_eq!(
        rig.event_types(),
        [EventType::SensorDrop, EventType::SensorReconnect]
    );
    assert_eq!(rec.events[0].sensor(), Some(Sensor::HeartRate));
    // Last heart rate at 10.0 s; more than 5 s later at the boundary at
    // 15.5 s, which begins second 15.
    assert_eq!(rec.events[0].t_s, 15);
    // Back at 31.0 s, in second 30.
    assert_eq!(rec.events[1].t_s, 30);
    assert_eq!(rec.events[1].value_from, Some(15.0));
    assert_eq!(rec.samples[20].hr_bpm, None);
    // The ride itself did not pause.
    assert!(rec.samples.iter().all(|s| !s.paused));
}

#[test]
fn a_heart_rate_sensor_missing_at_the_start_joins_without_a_drop() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.trainer(DeviceEvent::Status(Status::Connecting));
    rig.trainer(DeviceEvent::Capabilities(t2()));
    rig.trainer(DeviceEvent::Status(Status::Connected));
    rig.trainer(DeviceEvent::Status(Status::InControl));
    // Its task keeps looking: connecting, from before the start.
    rig.input(Input::HeartRate(DeviceEvent::Status(Status::Connecting)));
    rig.user(UserCommand::Start);
    rig.ride_with(40.0, 200, 85.0, false);
    // It appears.
    rig.input(Input::HeartRate(DeviceEvent::Status(Status::Connected)));
    rig.ride(60.0, 200, 85.0);
    let rec = rig.recorded();
    // Never there is not dropped, and joining is not a reconnect.
    assert_eq!(rig.event_types(), []);
    assert_eq!(rec.samples[30].hr_bpm, None);
    assert_eq!(rec.samples[50].hr_bpm, Some(140));
}

#[test]
fn a_heart_rate_sensor_that_was_never_in_the_ride_has_not_dropped() {
    let reconnecting = || Input::HeartRate(DeviceEvent::Status(Status::Reconnecting));
    // Seen before the ride and first linked in it, or linked before it and
    // gone by the first stroke.
    for was_linked in [false, true] {
        let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
        rig.trainer(DeviceEvent::Capabilities(t2()));
        rig.trainer(DeviceEvent::Status(Status::InControl));
        if was_linked {
            rig.input(Input::HeartRate(DeviceEvent::Status(Status::Connected)));
            rig.heart_rate(120);
            rig.input(reconnecting());
        }
        rig.user(UserCommand::Start);
        rig.ride_with(20.0, 200, 85.0, false);
        rig.input(reconnecting());
        rig.input(Input::HeartRate(DeviceEvent::Status(Status::Lost)));
        assert_eq!(rig.event_types(), [], "linked before: {was_linked}");
        // The clients still hear how its link is doing.
        assert!(rig.events().contains(&EventKind::DeviceStatus {
            sensor: Sensor::HeartRate,
            status: Status::Lost,
        }));
        let heart_rate = rig.engine.snapshot(rig.now).heart_rate.unwrap();
        assert!(!heart_rate.dropped);

        // It joins, and from then on a lost link is a drop.
        rig.input(Input::HeartRate(DeviceEvent::Status(Status::Connected)));
        rig.ride(40.0, 200, 85.0);
        assert_eq!(rig.event_types(), [], "linked before: {was_linked}");
        rig.input(reconnecting());
        rig.input(Input::HeartRate(DeviceEvent::Status(Status::Connected)));
        rig.ride(50.0, 200, 85.0);
        assert_eq!(
            rig.event_types(),
            [EventType::SensorDrop, EventType::SensorReconnect]
        );
    }
}

#[test]
fn refused_targets_and_lost_control_are_sent_again() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(5.0, 200, 85.0);
    rig.take();
    rig.trainer(DeviceEvent::Refused {
        request: Request::Command(Command::SetTargetPower { watts: 200 }),
        reason: Refusal::NoResponse,
    });
    rig.ride(6.0, 200, 85.0);
    assert_eq!(rig.commands(), [Command::SetTargetPower { watts: 200 }]);
    rig.take();
    rig.trainer(DeviceEvent::Notice(Notice::ControlLost));
    rig.ride(7.0, 200, 85.0);
    assert_eq!(rig.commands(), [Command::SetTargetPower { watts: 200 }]);
}

/// One that takes no target is asked less and less often, and that it does not
/// is said once.
#[test]
fn a_trainer_that_refuses_every_target_is_not_asked_every_second() {
    let mut rig = Rig::new(config(workout(&[steady(60, 200.0), steady(60, 150.0)])));
    rig.confirms = false;
    rig = rig.start();
    // When it was asked for which target, and how often it is said to refuse.
    let mut asked = Vec::new();
    let mut said = 0;
    let mut ride = |rig: &mut Rig, until: f64, refuses: bool| {
        while rig.now < t(until) {
            rig.ride(rig.now.as_secs_f64() + 0.5, 90, 85.0);
            for command in rig.commands() {
                let Command::SetTargetPower { watts } = command else {
                    continue;
                };
                asked.push((rig.now.as_secs_f64(), watts));
                let request = Request::Command(Command::SetTargetPower { watts });
                rig.trainer(match refuses {
                    true => DeviceEvent::Refused {
                        request,
                        reason: Refusal::Failed,
                    },
                    false => DeviceEvent::Holding(Hold::Power(watts)),
                });
            }
            let refused = |own: &&Output| match own {
                Output::Event(own) => matches!(own.kind, EventKind::DeviceRefused { .. }),
                Output::Trainer(_) => false,
            };
            said += rig.take().iter().filter(refused).count();
        }
        (std::mem::take(&mut asked), said)
    };
    let (first, said) = ride(&mut rig, 60.0, true);
    assert_eq!(said, 1);
    assert!((5..=12).contains(&first.len()), "{first:?}");
    // Not for longer than ten seconds, and the next step has its own chance.
    let gaps: Vec<_> = first.windows(2).map(|own| own[1].0 - own[0].0).collect();
    assert!(gaps.iter().all(|gap| *gap <= 11.0), "{gaps:?}");
    let (second, said) = ride(&mut rig, 63.0, true);
    assert_eq!((second[0], said), ((60.5, 150), 1));
    // So has the lower load of a pause.
    rig.user(UserCommand::Pause);
    assert_eq!(rig.commands(), [Command::SetTargetPower { watts: 75 }]);
    rig.user(UserCommand::Resume);
    // Once it has held one, the next refusal is news.
    ride(&mut rig, 75.0, false);
    rig.user(UserCommand::IntensityUp);
    assert_eq!(ride(&mut rig, 80.0, true).1, 2);
}

/// One that gives no control is asked again too, less and less often, though
/// the target stays the same: nothing else would ever ask it again.
#[test]
fn a_trainer_that_gives_no_control_is_asked_again_within_a_step() {
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.confirms = false;
    rig = rig.start();
    let no_control = DeviceEvent::Refused {
        request: Request::TakeControl,
        reason: Refusal::NotPermitted,
    };
    // When it was asked, and how often it is said to refuse.
    let (mut asked, mut said) = (Vec::new(), 0);
    while rig.now < t(60.0) {
        rig.ride(rig.now.as_secs_f64() + 0.5, 90, 85.0);
        for _ in rig.commands() {
            asked.push(rig.now.as_secs_f64());
            rig.trainer(no_control.clone());
        }
        let refused = |own: &&Output| match own {
            Output::Event(own) => matches!(own.kind, EventKind::DeviceRefused { .. }),
            Output::Trainer(_) => false,
        };
        said += rig.take().iter().filter(refused).count();
    }
    assert_eq!(said, 1);
    // Long after the target has reached its 200 W.
    assert!(asked.iter().any(|at| *at > 40.0), "{asked:?}");
    let gaps: Vec<_> = asked.windows(2).map(|own| own[1] - own[0]).collect();
    assert!(gaps.iter().all(|gap| *gap <= 11.0), "{gaps:?}");
    // Nor every second.
    assert!(asked.len() <= 14, "{asked:?}");
    // Once it holds the target, nothing more goes out.
    rig.ride(rig.now.as_secs_f64() + 0.5, 90, 85.0);
    rig.trainer(DeviceEvent::Status(Status::InControl));
    rig.trainer(DeviceEvent::Holding(Hold::Power(200)));
    rig.ride(rig.now.as_secs_f64() + 2.0, 200, 85.0);
    rig.take();
    rig.ride(rig.now.as_secs_f64() + 30.0, 200, 85.0);
    assert_eq!(rig.commands(), []);
}

/// The same in a step without a target, where what is asked for is the least
/// resistance and no power.
#[test]
fn a_trainer_that_gives_no_control_is_not_asked_every_second_for_less_resistance() {
    let mut rig = Rig::new(config(workout(&[Step::free(StepRole::Work, 600)])));
    rig.confirms = false;
    rig = rig.start();
    let no_control = DeviceEvent::Refused {
        request: Request::TakeControl,
        reason: Refusal::NotPermitted,
    };
    let mut asked = Vec::new();
    while rig.now < t(60.0) {
        rig.ride(rig.now.as_secs_f64() + 0.5, 90, 85.0);
        for command in rig.take() {
            if let Output::Trainer(command) = command {
                assert!(matches!(command, Command::SetResistance { .. }));
                asked.push(rig.now.as_secs_f64());
                rig.trainer(no_control.clone());
            }
        }
    }
    assert!(asked.iter().any(|at| *at > 40.0), "{asked:?}");
    assert!(asked.len() <= 14, "{asked:?}");
}

#[test]
fn a_workout_to_its_end() {
    let mut rig = Rig::started(config(workout(&[steady(20, 200.0), steady(10, 100.0)])));
    rig.ride(40.0, 200, 85.0);
    assert_eq!(
        rig.engine.state(),
        RideState::Finished(EndReason::Completed)
    );
    let rec = rig.recorded();
    assert_eq!(rec.samples.len(), 30);
    assert!(rec.finished);
    let session = rec.session.unwrap();
    assert_eq!(session.elapsed_s, Some(30));
    assert_eq!(session.pedaling_s, Some(30));
    assert_eq!(session.completed, Some(true));
    assert_eq!(session.completion_fraction, Some(1.0));
    assert_eq!(session.pause_count, Some(0));
    let stop = rec.events.last().unwrap();
    assert_eq!((stop.kind, stop.t_s), (EventType::Stop, 29));
    let Some(Output::Event(EngineEvent {
        t_s: Some(29),
        kind: EventKind::Finished { summary: Some(s) },
    })) = rig.out.last()
    else {
        panic!("{:?}", rig.out.last());
    };
    assert_eq!(s.metrics.riding_s, 30);
    assert_eq!(s.metrics.average_power_w, Some(200.0));
    assert_eq!(s.session, session);
    // The summary is that of the rows, for the FTP of the ride; the
    // recorder got it before the end, and the clients get the same.
    let from_rows = SessionSummary::from_rows(Some(200), &rec.samples);
    assert_eq!(rec.summary.as_ref(), Some(&from_rows));
    assert_eq!(s.session_summary, from_rows);
    assert_eq!(from_rows.steps.iter().map(|s| s.elapsed_s).sum::<u32>(), 30);
    assert_eq!(from_rows.ftp_w, Some(200));
    // Nothing more is recorded after the end.
    let before = rig.recorded().samples.len();
    rig.ride(45.0, 200, 85.0);
    assert_eq!(rig.recorded().samples.len(), before);
}

#[test]
fn completed_means_the_end_without_a_skip() {
    let three = || workout(&[steady(10, 200.0), steady(10, 150.0), steady(10, 100.0)]);
    let end = |rig: &Rig| {
        let session = rig.recorded().session.unwrap();
        (session.end_reason, session.completed)
    };

    // Every step skipped: nothing of the workout was ridden.
    let mut rig = Rig::started(config(three()));
    for _ in 0..3 {
        rig.user(UserCommand::SkipStep);
    }
    rig.ride(3.0, 200, 85.0);
    assert!(rig.engine.is_finished());
    assert_eq!(end(&rig), (Some(EndReason::Completed), Some(false)));
    assert_eq!(rig.recorded().session.unwrap().skipped_step_count, Some(3));

    // One step skipped in its last second, the rest ridden.
    let mut rig = Rig::started(config(three()));
    rig.ride(10.2, 200, 85.0);
    rig.now = t(10.2);
    rig.user(UserCommand::SkipStep);
    rig.ride(40.0, 150, 85.0);
    assert_eq!(end(&rig), (Some(EndReason::Completed), Some(false)));

    // To the end at a lower intensity and through a pause: completed. The
    // intensity changes and the pause are recorded as what they are.
    let mut rig = Rig::started(config(three()));
    rig.user(UserCommand::IntensityDown);
    rig.ride(12.2, 200, 85.0);
    rig.now = t(12.2);
    rig.user(UserCommand::Pause);
    rig.ride(16.2, 100, 85.0);
    rig.now = t(16.2);
    rig.user(UserCommand::Resume);
    rig.ride(50.0, 150, 85.0);
    assert_eq!(end(&rig), (Some(EndReason::Completed), Some(true)));
    let session = rig.recorded().session.unwrap();
    assert_eq!(session.intensity_change_count, Some(1));
    assert_eq!(session.pause_count, Some(1));
    assert_eq!(session.completion_fraction, Some(1.0));

    // Ended by the rider one second before the end.
    let mut rig = Rig::started(config(three()));
    rig.ride(30.2, 200, 85.0);
    rig.now = t(30.2);
    rig.user(UserCommand::End);
    assert_eq!(end(&rig), (Some(EndReason::StoppedEarly), Some(false)));
}

#[test]
fn ending_before_the_start_records_nothing() {
    let mut rig = Rig::new(config(workout(&[steady(60, 200.0)])));
    rig.connect(t2());
    rig.user(UserCommand::Start);
    rig.user(UserCommand::End);
    assert_eq!(
        rig.events().last(),
        Some(&EventKind::Finished { summary: None })
    );
    assert_eq!(rig.recorded(), Recorded::default());
}

#[test]
fn snapshot_shows_position_step_and_devices() {
    let mut rig = Rig::started(config(workout(&[steady(30, 200.0), steady(30, 100.0)])));
    rig.ride(12.2, 200, 85.0);
    let snap = rig.engine.snapshot(rig.now);
    assert_eq!(snap.state, RideState::Riding);
    assert_eq!(snap.elapsed_s, 11);
    assert_eq!(snap.position_s, 11);
    let step = snap.step.unwrap();
    assert_eq!((step.index, step.elapsed_s, step.remaining_s), (0, 11, 19));
    assert_eq!(step.start_w, Some(200.0));
    assert_eq!(snap.next_step.unwrap().index, 1);
    assert_eq!(snap.target_w, Some(200));
    assert_eq!(snap.power_w, Some(200));
    assert_eq!(snap.power_3s_w, Some(200.0));
    assert_eq!(snap.hr_bpm, Some(140));
    assert_eq!(snap.trainer.status, Some(Status::InControl));
    assert!(!snap.trainer.dropped);
    assert!(snap.erg.on && !snap.erg.easing && !snap.erg.clamped);
    assert_eq!(snap.metrics.riding_s, 11);
    assert_eq!(snap.intensity_pct, 100);
}

#[test]
fn a_failing_recorder_is_reported_once_and_the_ride_goes_on() {
    let memory = MemorySink::new();
    let disk = FullDisk {
        inner: memory.clone(),
        rows_left: 3,
    };
    let mut rig =
        Rig::recording_to(config(workout(&[steady(10, 200.0)])), disk, memory.clone()).start();
    rig.ride(12.0, 200, 85.0);
    assert_eq!(
        rig.engine.state(),
        RideState::Finished(EndReason::Completed)
    );

    // Rows 0 to 2 were written. Row 3 was the first write to fail: said
    // once, in that second, and not again for the six rows, the stop
    // event and the session file that failed after it.
    let failures: Vec<EngineEvent> = rig
        .stamped()
        .into_iter()
        .filter(|e| matches!(e.kind, EventKind::RecorderFailed { .. }))
        .collect();
    assert_eq!(
        failures,
        [EngineEvent {
            t_s: Some(3),
            kind: EventKind::RecorderFailed {
                error: "no space left on device".into()
            },
        }]
    );
    let recorded = memory.recorded().clone();
    assert_eq!(recorded.samples.len(), 3);
    assert!(!recorded.finished);

    // The ride itself is not disturbed: a line every second to the end,
    // the trainer still driven, and a summary of all ten seconds.
    assert_eq!(rig.power_3s().len(), 10);
    let Some(EventKind::Finished { summary: Some(s) }) = rig.events().pop() else {
        panic!("{:?}", rig.out.last());
    };
    assert_eq!(s.session.elapsed_s, Some(10));
    assert_eq!(s.session.completed, Some(true));
    assert_eq!(s.metrics.riding_s, 10);
    assert_eq!(s.metrics.average_power_w, Some(200.0));
}

#[test]
fn a_recorder_that_cannot_start_is_reported_in_second_zero() {
    let memory = MemorySink::new();
    let disk = FullDisk {
        inner: memory.clone(),
        rows_left: 0,
    };
    let mut rig =
        Rig::recording_to(config(workout(&[steady(10, 200.0)])), disk, memory.clone()).start();
    let stamped = rig.stamped();
    let failed = stamped
        .iter()
        .position(|e| matches!(e.kind, EventKind::RecorderFailed { .. }))
        .unwrap();
    assert_eq!(stamped[failed].t_s, Some(0));
    // Before "started": a client can warn before the first line.
    assert_eq!(stamped[failed + 1].kind, EventKind::Started);
    rig.ride(4.0, 200, 85.0);
    assert_eq!(rig.engine.state(), RideState::Riding);
    assert_eq!(memory.recorded().clone(), Recorded::default());
}

/// Rides to 3.2 s, does nothing for 600 s and rides on for 5 s. `counted`:
/// how much of it the clock of the engine went on. `told`: whether the engine
/// is told that the computer slept.
fn slept(counted: f64, told: bool) -> Rig {
    let mut rig = Rig::started(config(workout(&[steady(900, 200.0)])));
    rig.ride(3.2, 200, 85.0);
    rig.now += t(counted);
    if told {
        rig.input(Input::ClockGap {
            length: t(600.2),
            counted: t(counted),
        });
    }
    let on = rig.now.as_secs_f64() + 5.0;
    rig.ride(on, 200, 85.0);
    rig.user(UserCommand::End);
    rig
}

#[test]
fn a_computer_that_slept_is_noted_in_the_second_in_which_it_fell_asleep() {
    // A clock that stood still, and one that went on.
    for (counted, rows_s) in [(0.2, 0), (600.2, 600)] {
        let rec = slept(counted, true).recorded();
        let gaps: Vec<_> = rec
            .events
            .iter()
            .filter(|e| e.kind == EventType::ClockGap)
            .collect();
        assert_eq!(gaps, [&Event::clock_gap(2, 600, rows_s)]);
        // Everything in the log is in order.
        assert!(rec.events.is_sorted_by_key(|e| e.t_s), "{:?}", rec.events);
        assert_eq!(rec.samples.len() > 600, rows_s == 600);
        let flags = rec.session.unwrap().quality_flags.unwrap();
        assert_eq!(flags, [CLOCK_GAPS]);
    }
}

#[test]
fn the_ride_goes_on_after_a_sleep_as_if_nobody_had_noticed() {
    for counted in [0.2, 600.2] {
        let (told, not) = (slept(counted, true), slept(counted, false));
        let (mut noted, plain) = (told.recorded(), not.recorded());
        assert_eq!(told.commands(), not.commands());
        assert_eq!(told.stamped().len(), not.stamped().len());
        assert_eq!(noted.samples, plain.samples);
        // Apart from the note itself.
        noted.events.retain(|e| e.kind != EventType::ClockGap);
        assert_eq!(noted.events, plain.events);
        noted.session.as_mut().unwrap().quality_flags = None;
        assert_eq!(noted.session, plain.session);
        assert_eq!(noted.summary, plain.summary);
    }
}

#[test]
fn a_sleep_before_the_first_second_or_after_the_last_is_nobodys_business() {
    let gap = || Input::ClockGap {
        length: t(600.0),
        counted: t(0.0),
    };
    let mut rig = Rig::new(config(workout(&[steady(60, 200.0)])));
    rig.connect(t2());
    rig.user(UserCommand::Start);
    rig.input(gap());
    rig.ride(3.0, 200, 85.0);
    rig.user(UserCommand::End);
    rig.input(gap());
    let rec = rig.recorded();
    assert_eq!(rig.event_types(), [EventType::Stop]);
    assert_eq!(rec.session.unwrap().quality_flags, None);
}

#[test]
fn a_late_tick_closes_every_second_it_missed() {
    let mut rig = Rig::started(config(workout(&[steady(60, 200.0)])));
    rig.ride(3.2, 200, 85.0);
    assert_eq!(rig.recorded().samples.len(), 2);
    rig.take();
    // The engine is not run for 5.7 s: a stalled process, a laptop lid.
    // Seconds 2 to 7 ended at 3.5, 4.5, ... 8.5 s. One call closes all six.
    rig.now = t(8.7);
    rig.input(Input::Tick);
    assert_eq!(rig.engine.next_deadline(), Some(t(9.5)));

    let rec = rig.recorded();
    assert_eq!(rec.samples.len(), 8);
    assert!(
        rec.samples
            .iter()
            .enumerate()
            .all(|(i, s)| s.t_s == i as u32)
    );
    // Each second is closed as of its own end, not as of the late call:
    // the last reading, at 3.0 s, stands in for second 3, which ended
    // 1.5 s after it, and for no later one.
    let power: Vec<Option<i32>> = rec.samples.iter().map(|s| s.power_w).collect();
    assert_eq!(
        power,
        [
            Some(200),
            Some(200),
            Some(200),
            Some(200),
            None,
            None,
            None,
            None
        ]
    );
    // What the missed seconds bring with them happens in their seconds:
    // no pedalling for 3 s pauses from second 6, and 5 s without a reading
    // drops both sensors in second 8.
    let paused: Vec<bool> = rec.samples.iter().map(|s| s.paused).collect();
    assert_eq!(
        paused,
        [false, false, false, false, false, false, true, true]
    );
    let stamped = rig.stamped();
    let at = |kind: &EventKind| stamped.iter().find(|e| &e.kind == kind).map(|e| e.t_s);
    assert_eq!(
        at(&EventKind::Paused {
            cause: PauseCause::NoPedaling
        }),
        Some(Some(6))
    );
    for sensor in [Sensor::Trainer, Sensor::HeartRate] {
        assert_eq!(at(&EventKind::SensorDropped { sensor }), Some(Some(8)));
    }
    // The clients get every second, in order, each with its own stamp.
    let seconds: Vec<(Option<u32>, u32)> = rig
        .out
        .iter()
        .filter_map(|o| match o {
            Output::Event(EngineEvent {
                t_s,
                kind: EventKind::Second { sample, .. },
            }) => Some((*t_s, sample.t_s)),
            _ => None,
        })
        .collect();
    assert_eq!(seconds, (2..8).map(|n| (Some(n), n)).collect::<Vec<_>>());
    // And the event log agrees with the stamps.
    let logged: Vec<(EventType, u32)> = rec.events.iter().map(|e| (e.kind, e.t_s)).collect();
    assert!(logged.contains(&(EventType::Pause, 6)), "{logged:?}");
    assert!(logged.contains(&(EventType::SensorDrop, 8)), "{logged:?}");
}

#[test]
fn an_event_carries_the_second_of_its_entry_in_the_log() {
    let mut cfg = config(workout(&[
        steady(10, 200.0),
        steady(10, 100.0),
        steady(10, 150.0),
    ]));
    // The rig's heart rate comes on whole seconds only, which the
    // commands below move away from.
    cfg.heart_rate = false;
    let mut rig = Rig::started(cfg);
    rig.ride(3.2, 200, 85.0);
    rig.now = t(3.2);
    rig.user(UserCommand::Pause);
    rig.ride(5.2, 100, 85.0);
    rig.now = t(5.2);
    rig.user(UserCommand::Resume);
    rig.user(UserCommand::IntensityUp);
    rig.ride(7.2, 200, 85.0);
    rig.now = t(7.2);
    rig.user(UserCommand::SkipStep);
    rig.ride(40.0, 150, 85.0);
    assert!(rig.engine.is_finished());

    let key = |kind: &EventKind| match kind {
        EventKind::Paused { .. } => Some(EventType::Pause),
        EventKind::Resumed { .. } => Some(EventType::Resume),
        EventKind::StepSkipped { .. } => Some(EventType::StepSkip),
        EventKind::IntensityChanged { .. } => Some(EventType::IntensityChange),
        EventKind::TargetClamped { .. } => Some(EventType::TargetClamp),
        EventKind::ErgOff => Some(EventType::ErgOff),
        EventKind::ErgOn { .. } => Some(EventType::ErgOn),
        EventKind::ErgStall { .. } => Some(EventType::ErgStall),
        EventKind::SensorDropped { .. } => Some(EventType::SensorDrop),
        EventKind::SensorReconnected { .. } => Some(EventType::SensorReconnect),
        EventKind::Finished { .. } => Some(EventType::Stop),
        _ => None,
    };
    let said: Vec<(EventType, u32)> = rig
        .stamped()
        .iter()
        .filter_map(|e| Some((key(&e.kind)?, e.t_s?)))
        .collect();
    let logged: Vec<(EventType, u32)> = rig
        .recorded()
        .events
        .iter()
        .map(|e| (e.kind, e.t_s))
        .collect();
    assert_eq!(said, logged);
    assert_eq!(
        said,
        [
            (EventType::Pause, 2),
            (EventType::Resume, 4),
            (EventType::IntensityChange, 4),
            (EventType::StepSkip, 6),
            (EventType::Stop, 26),
        ]
    );
}

#[test]
fn a_pause_by_hand_in_an_automatic_one_waits_for_the_rider() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.0, 200, 85.0);
    rig.ride(15.0, 0, 0.0);
    assert_eq!(
        rig.engine.state(),
        RideState::Paused(PauseCause::NoPedaling)
    );
    rig.user(UserCommand::Pause);
    rig.take();
    // The rider turns the pedals and does not want the load back yet.
    rig.ride(20.0, 60, 70.0);
    assert_eq!(rig.engine.state(), RideState::Paused(PauseCause::Manual));
    assert_eq!(rig.commands(), []);
}

#[test]
fn ending_after_a_trainer_that_fell_silent() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.0, 200, 85.0);
    // Its link is up, and nothing comes over it.
    rig.idle(20.0);
    rig.user(UserCommand::End);
    let session = rig.recorded().session.unwrap();
    assert_eq!(session.end_reason, Some(EndReason::DeviceLost));
}

#[test]
fn a_lost_trainer_holds_nothing() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride(10.0, 200, 85.0);
    rig.confirms = false;
    // In second 9. It cannot say itself that it let go.
    rig.trainer(DeviceEvent::Status(Status::Lost));
    rig.idle(15.0);
    let rows = rig.recorded().samples;
    let held: Vec<bool> = rows[7..].iter().map(|s| s.erg_on).collect();
    assert_eq!(held, [true, true, false, false, false, false, false]);
}

#[test]
fn readings_from_before_the_start_are_not_in_the_first_second() {
    let mut rig = Rig::new(config(workout(&[steady(60, 200.0)])));
    rig.connect(t2());
    rig.user(UserCommand::Start);
    rig.now = t(0.4);
    rig.reading(20, 0.0);
    rig.ride(3.0, 200, 85.0);
    assert_eq!(rig.recorded().samples[0].power_w, Some(200));
    assert_eq!(rig.recorded().samples[0].cadence_rpm, Some(85.0));
}

#[test]
fn an_end_between_two_seconds_adds_no_row_and_one_within_does() {
    for (end, seconds) in [(10.5, 10), (10.7, 11)] {
        let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
        rig.ride(10.5, 200, 85.0);
        rig.now = t(end);
        rig.user(UserCommand::End);
        let rec = rig.recorded();
        assert_eq!(rec.samples.len(), seconds, "{end}");
        assert_eq!(rec.session.unwrap().elapsed_s, Some(seconds as u32));
        let snapshot = rig.engine.snapshot(rig.now);
        assert_eq!(snapshot.elapsed_s, seconds as u32);
    }
}

#[test]
fn heartbeats_are_recorded_from_the_start_to_the_end() {
    let beats = |rr_1024: &[u16]| {
        Input::HeartRate(DeviceEvent::Reading(Reading {
            heart_rate: Some(HeartRate {
                bpm: 140,
                rr_1024: rr_1024.to_vec(),
            }),
            ..Reading::default()
        }))
    };
    let mut rig = Rig::new(config(workout(&[steady(600, 200.0)])));
    rig.connect(t2());
    rig.input(beats(&[400]));
    rig.user(UserCommand::Start);
    rig.ride(3.0, 200, 85.0);
    rig.input(beats(&[430, 440]));
    rig.input(beats(&[]));
    rig.user(UserCommand::End);
    rig.input(beats(&[450]));
    let rows = rig.recorded().rr;
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].t_s, &rows[0].rr_1024[..]), (2, &[430, 440][..]));
}

#[test]
fn what_the_heart_rate_sensor_says_of_its_make_is_kept() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.input(Input::HeartRate(DeviceEvent::Details(Details {
        model: Some("strap".into()),
        ..Details::default()
    })));
    rig.ride(3.0, 200, 85.0);
    rig.user(UserCommand::End);
    let setup = rig.recorded().session.unwrap().setup;
    assert_eq!(setup.hr_model.as_deref(), Some("strap"));
    assert_eq!(setup.trainer_model, None);
}

#[test]
fn a_heart_rate_sensor_silent_from_the_start_drops() {
    let mut rig = Rig::started(config(workout(&[steady(600, 200.0)])));
    rig.ride_with(20.0, 200, 85.0, false);
    assert_eq!(rig.event_types(), [EventType::SensorDrop]);
    // Riding since 0.5 s: more than 5 s later at the boundary at 6.5 s.
    assert_eq!(rig.recorded().events[0].t_s, 6);
}
