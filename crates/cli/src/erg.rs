//! `takeapull erg`: the ERG bench. Takes control of a trainer, holds one
//! target power or runs a step test, and reports how closely and how fast
//! the trainer follows. Optionally reads a heart-rate sensor in the same
//! run: a chest strap, an armband or a watch that broadcasts heart rate.
//!
//! On a normal end, Ctrl-C, a closed terminal or an error the trainer is
//! stopped, reset (which gives control back) and disconnected, so it is not
//! left holding a load. If it does not confirm that, or if the bench is
//! killed, the next program knows, as after a ride.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use clap::{ArgGroup, Args};
use serde_json::{Value, json};
use takeapull_ble::device::{Taps, Traffic, TrafficKind};
use takeapull_core::device::{
    Capabilities, Command, DeviceEvent, Notice, Refusal, Request, Status, rr_ms,
};
use takeapull_core::session::Sensor;
use takeapull_engine::DeviceLink;
use takeapull_ride::check::words::{DOUBT, plain};
use takeapull_ride::signals::Signals;
use takeapull_ride::steps::{self, StepAnalysis, StepResult};
use takeapull_ride::{
    Closing, DEFAULT_MAX_TARGET_W, DeviceChoice, Devices as Opened, Wanted, Watched, in_doubt,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until};

use crate::data::DataDirArgs;
use crate::devices as search;
use crate::output::{Output, OutputArgs, RideOutput, hex, note};

/// How long to wait for control of the trainer before giving up.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(60);
/// A reading older than this is shown as missing.
const STALE: Duration = Duration::from_secs(3);
/// Warn when the rider has not pedalled for this long.
const NOT_PEDALLING: Duration = Duration::from_secs(5);

#[derive(Args)]
#[command(group(ArgGroup::new("target").required(true).args(["watts", "steps"])))]
pub struct ErgArgs {
    /// Trainer: device id as shown by `scan`, or part of the name of a
    /// fitness device.
    device: String,
    /// Hold this target power, in watts.
    #[arg(long, value_name = "N")]
    watts: Option<u16>,
    /// With --watts: stop after this many seconds. Without it, hold until
    /// Ctrl-C.
    #[arg(long, value_name = "S", conflicts_with = "steps")]
    seconds: Option<u64>,
    /// Step test: these target powers in turn, in watts, e.g.
    /// 100,150,200,150.
    #[arg(long, value_name = "W,W,...", value_delimiter = ',')]
    steps: Option<Vec<u16>>,
    /// With --steps: how long to hold each step, in seconds.
    #[arg(long, value_name = "S", default_value_t = 30, conflicts_with = "watts")]
    hold: u64,
    /// Refuse targets above this many watts.
    #[arg(long, value_name = "W", default_value_t = DEFAULT_MAX_TARGET_W)]
    max_watts: u16,
    /// Also read this heart-rate sensor (strap, armband or watch broadcast):
    /// device id or part of its name.
    /// Read-only; losing it never stops the bench.
    #[arg(long, value_name = "DEVICE")]
    hr: Option<String>,
    /// How long to look for each device, in seconds.
    #[arg(long, default_value_t = 10, value_name = "N")]
    scan_seconds: u64,
    /// Write every notification, control point write and response to FILE,
    /// and what the trainer offers, one JSON line {t_ms, device, op, uuid,
    /// hex} each.
    #[arg(long, value_name = "FILE")]
    capture: Option<PathBuf>,
    /// Write what the device tasks do with their links to FILE, one
    /// timestamped line each: statuses, connect attempts and why they
    /// failed, the adapter switched off or on, finding a device again.
    /// Names no device, only its role.
    #[arg(long, value_name = "FILE")]
    trace: Option<PathBuf>,
    #[command(flatten)]
    data: DataDirArgs,
    #[command(flatten)]
    output: OutputArgs,
}

/// What to ride: targets in turn, each held for `hold`, or until Ctrl-C.
#[derive(Debug, Clone, PartialEq)]
struct Plan {
    targets: Vec<u16>,
    hold: Option<Duration>,
}

impl Plan {
    fn from_args(args: &ErgArgs) -> anyhow::Result<Self> {
        let plan = match (args.watts, &args.steps) {
            (Some(watts), None) => Self {
                targets: vec![watts],
                hold: args.seconds.map(Duration::from_secs),
            },
            (None, Some(steps)) => Self {
                targets: steps.clone(),
                hold: Some(Duration::from_secs(args.hold)),
            },
            _ => bail!("give either --watts or --steps"),
        };
        if plan.targets.is_empty() {
            bail!("--steps needs at least one target");
        }
        if plan.hold == Some(Duration::ZERO) {
            bail!("a step must last at least 1 s");
        }
        if let Some(&too_high) = plan.targets.iter().find(|&&w| w > args.max_watts) {
            bail!(
                "target {too_high} W is above the {} W safety cap; pass --max-watts to raise it",
                args.max_watts
            );
        }
        Ok(plan)
    }

    fn describe(&self) -> String {
        let targets: Vec<String> = self.targets.iter().map(u16::to_string).collect();
        match (self.targets.len(), self.hold) {
            (1, Some(hold)) => format!("hold {} W for {} s", targets[0], hold.as_secs()),
            (1, None) => format!("hold {} W until Ctrl-C", targets[0]),
            (_, Some(hold)) => format!(
                "step test {} W, {} s each",
                targets.join(", "),
                hold.as_secs()
            ),
            (_, None) => format!("step test {} W", targets.join(", ")),
        }
    }
}

pub async fn run(args: ErgArgs) -> anyhow::Result<ExitCode> {
    let plan = Plan::from_args(&args)?;
    let out = RideOutput::new(Output::new(args.output.out.as_deref())?);
    let mut capture = args.capture.as_deref().map(Capture::create).transpose()?;
    let (trace, links) = search::trace(args.trace.as_deref())?;
    let (traffic_tx, traffic) = mpsc::unbounded_channel();

    // The ride runner's way in: both are looked for at once, and a sensor
    // not around yet joins when it appears.
    let choice = DeviceChoice {
        trainer: Wanted::named(&args.device),
        heart_rate: args.hr.as_ref().map(Wanted::named),
        scan: Duration::from_secs(args.scan_seconds),
    };
    let taps = Taps {
        traffic: capture.is_some().then_some(traffic_tx),
        trace: links,
        ..Taps::default()
    };
    let mut kept = args.data.doubts();
    let is_in_doubt = !in_doubt(&mut kept).is_empty();
    if is_in_doubt {
        // Before the search: the rider may be sitting on it.
        note(plain(DOUBT));
    }
    let Opened {
        trainer,
        heart_rate,
        watched,
    } = Opened::open(choice, kept, taps, search::show)
        .await
        .map_err(|own| search::last_words(search::explain(own), is_in_doubt))?;
    out.note(format!(
        "Plan: {}. Keep pedalling at about 85 rpm. Ctrl-C stops the bench and releases the trainer.",
        plan.describe()
    ));

    let start = Instant::now();
    if let Some(capture) = &mut capture {
        capture.start = start;
    }
    let has_strap = heart_rate.is_some();
    let mut devices = Devices {
        trainer: Some(trainer),
        strap: heart_rate,
        traffic: capture.is_some().then_some(traffic),
    };

    let mut bench = Bench::new(plan, start, args.output.json, has_strap);
    bench.watched = watched;
    let mut signals = match Signals::new().context("cannot watch for signals") {
        Ok(own) => own,
        Err(error) => {
            let _ = shut_down(&mut bench, &mut devices, &mut capture, &out).await;
            return Err(error);
        }
    };
    let asked = signals.next();
    let ended = ride(&mut bench, &mut devices, &mut capture, &out, asked).await;
    let stopped = shut_down(&mut bench, &mut devices, &mut capture, &out).await;
    let ended_label = match &ended {
        Ok(Ended::Completed) => "completed",
        Ok(Ended::Stopped) => "stopped",
        Err(_) => "error",
    };
    bench.print_summary(&out, ended_label);
    let captured = capture.map_or(Ok(()), |capture| {
        let (count, path) = (capture.count, capture.path.clone());
        capture.finish()?;
        out.note(format!("{count} records captured to {}", path.display()));
        Ok(())
    });
    if let Some(trace) = trace {
        match trace.finish().await {
            Ok(path) => out.note(format!("Trace written to {}", path.display())),
            Err(err) => out.note(format!("warning: {err:#}")),
        }
    }
    let others = [ended.map(|_| ()), captured];
    out.exit(stopped, signals.from_outside(), others).await
}

// ---- devices and capture ----------------------------------------------

struct Devices {
    /// `None` once shut down.
    trainer: Option<DeviceLink>,
    strap: Option<DeviceLink>,
    traffic: Option<mpsc::UnboundedReceiver<Traffic>>,
}

/// The next event of a device; pending forever if there is none.
async fn next_event(device: Option<&mut DeviceLink>) -> Option<DeviceEvent> {
    match device {
        Some(device) => device.events.recv().await,
        None => std::future::pending().await,
    }
}

async fn next_traffic(traffic: Option<&mut mpsc::UnboundedReceiver<Traffic>>) -> Option<Traffic> {
    match traffic {
        Some(traffic) => traffic.recv().await,
        None => std::future::pending().await,
    }
}

/// The capture file: one JSON line per value on the air.
struct Capture {
    path: PathBuf,
    file: BufWriter<File>,
    /// The first thing that went wrong; nothing is written after it.
    written: io::Result<()>,
    start: Instant,
    count: u64,
}

impl Capture {
    fn create(path: &Path) -> anyhow::Result<Self> {
        let file =
            File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
        Ok(Self {
            path: path.to_path_buf(),
            file: BufWriter::new(file),
            written: Ok(()),
            start: Instant::now(),
            count: 0,
        })
    }

    fn write(&mut self, traffic: &Traffic) {
        if self.written.is_ok() {
            self.written = writeln!(self.file, "{}", capture_line(self.start, traffic));
            self.count += 1;
        }
    }

    fn finish(mut self) -> anyhow::Result<()> {
        self.written
            .and_then(|()| self.file.flush())
            .with_context(|| format!("not all was captured to {}", self.path.display()))
    }
}

/// `{"t_ms":…,"device":…,"op":…,"uuid":…,"hex":…}`, plus `error` for a
/// failed write. No device names or ids.
fn capture_line(start: Instant, traffic: &Traffic) -> Value {
    let op = match traffic.kind {
        TrafficKind::Notification => "notify",
        TrafficKind::Write => "write",
        TrafficKind::WriteFailed(_) => "write_failed",
        TrafficKind::Read => "read",
        TrafficKind::Service => "service",
    };
    let mut line = json!({
        "t_ms": millis(traffic.at.saturating_duration_since(start)),
        "device": traffic.device.label(),
        "op": op,
        "uuid": traffic.characteristic.to_string(),
        "hex": hex(&traffic.value),
    });
    if let TrafficKind::WriteFailed(err) = &traffic.kind {
        line["error"] = json!(err);
    }
    line
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

// ---- the ride ---------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    Completed,
    Stopped,
}

/// `asked`: when somebody wants it to end.
async fn ride(
    bench: &mut Bench,
    devices: &mut Devices,
    capture: &mut Option<Capture>,
    out: &RideOutput,
    asked: impl Future,
) -> anyhow::Result<Ended> {
    let Some(trainer) = devices.trainer.as_mut() else {
        bail!("no trainer");
    };
    let first = bench.plan.targets[0];
    trainer
        .commands
        .send(Command::SetTargetPower { watts: first })
        .map_err(|_| anyhow!("the trainer task stopped"))?;
    let control_deadline = bench.start + CONTROL_TIMEOUT;
    let mut second = interval(Duration::from_secs(1));
    second.set_missed_tick_behavior(MissedTickBehavior::Skip);
    tokio::pin!(asked);

    loop {
        let step_end = bench.step_deadline();
        tokio::select! {
            event = trainer.events.recv() => match event {
                Some(event) => {
                    bench.on_trainer(Instant::now(), event, out)?;
                    if let Some(watts) = bench.pending_command.take() {
                        let _ = trainer.commands.send(Command::SetTargetPower { watts });
                    }
                }
                None => bail!("the trainer task stopped unexpectedly"),
            },
            event = next_event(devices.strap.as_mut()) => match event {
                Some(event) => bench.on_strap(Instant::now(), event, out),
                None => {
                    // Never stops the bench.
                    devices.strap = None;
                    bench.event_line(
                        out,
                        Instant::now(),
                        "heart_rate",
                        "warning: the heart-rate task stopped",
                        json!({"event": "stopped"}),
                    );
                }
            },
            record = next_traffic(devices.traffic.as_mut()) => match (record, capture.as_mut()) {
                (Some(record), Some(capture)) => capture.write(&record),
                _ => devices.traffic = None,
            },
            _ = second.tick() => {
                let now = Instant::now();
                bench.on_second(now, out);
                if bench.waiting_for_control() && now >= control_deadline {
                    bail!(
                        "no control of the trainer after {} s; is another app connected to it?",
                        CONTROL_TIMEOUT.as_secs()
                    );
                }
            }
            _ = sleep_until(step_end.unwrap_or_else(far_future)), if step_end.is_some() => {
                bench.end_step(Instant::now(), out);
                if let Some(watts) = bench.pending_command.take() {
                    let _ = trainer.commands.send(Command::SetTargetPower { watts });
                }
            }
            _ = &mut asked => {
                out.note("Stopping...");
                bench.end_early(Instant::now());
                return Ok(Ended::Stopped);
            }
        }
        if bench.done() {
            return Ok(Ended::Completed);
        }
        // Nobody would learn anything from the rest.
        if out.is_gone() && capture.as_ref().is_none_or(|own| own.written.is_err()) {
            bench.end_early(Instant::now());
            return Ok(Ended::Stopped);
        }
    }
}

fn far_future() -> Instant {
    Instant::now() + Duration::from_secs(86_400)
}

/// Stops and releases the trainer the ride runner's way, and waits until
/// both devices are gone. Events still print meanwhile, and the capture
/// gets what is on the air to the last value. Only Ctrl-C gives up waiting: a
/// system that ends the program asks more than once.
async fn shut_down(
    bench: &mut Bench,
    devices: &mut Devices,
    capture: &mut Option<Capture>,
    out: &RideOutput,
) -> anyhow::Result<()> {
    bench.shutting_down = true;
    let closing = Closing::new(devices.trainer.take(), devices.strap.take());
    let mut closing = closing.after(std::mem::take(&mut bench.watched));
    out.note("Stopping and releasing the trainer...");
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    let closed = loop {
        tokio::select! {
            event = closing.next() => match event {
                Ok(Some((Sensor::Trainer, event))) => {
                    // Only a ride can fail on it.
                    let _ = bench.on_trainer(Instant::now(), event, out);
                }
                Ok(Some((Sensor::HeartRate, event))) => bench.on_strap(Instant::now(), event, out),
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            },
            record = next_traffic(devices.traffic.as_mut()) => match (record, capture.as_mut()) {
                (Some(record), Some(capture)) => capture.write(&record),
                _ => devices.traffic = None,
            },
            _ = &mut ctrl_c => {
                bail!(
                    "interrupted while releasing the trainer; stop pedalling, it lets go once \
                     the link closes"
                );
            }
        }
    };
    // The devices are gone: what they sent before is already waiting.
    if let (Some(mut traffic), Some(capture)) = (devices.traffic.take(), capture.as_mut()) {
        while let Ok(record) = traffic.try_recv() {
            capture.write(&record);
        }
    }
    // The disk comes last.
    closing.finish().await;
    closed?;
    out.note("Disconnected.");
    Ok(())
}

// ---- bench state and output -------------------------------------------

#[derive(Debug)]
enum Phase {
    WaitingForControl,
    Step {
        index: usize,
        started: Instant,
        analysis: StepAnalysis,
    },
    Done,
}

/// One finished step.
#[derive(Debug, Clone, PartialEq)]
struct StepReport {
    /// From 1.
    number: usize,
    from_w: Option<u16>,
    result: StepResult,
}

struct Bench {
    plan: Plan,
    start: Instant,
    json: bool,
    has_strap: bool,
    trainer: Status,
    /// Whether it may still brake for a target of ours, until it shuts down.
    watched: Watched,
    strap: Status,
    power: Option<(Instant, i32)>,
    cadence: Option<(Instant, f64)>,
    heart_rate: Option<(Instant, u16)>,
    /// RR intervals received since the last per-second line, in ms.
    rr_intervals_ms: Vec<f64>,
    /// When the rider last pedalled, once the first step has started.
    pedalled: Option<Instant>,
    pedalling_warned: bool,
    phase: Phase,
    reports: Vec<StepReport>,
    /// A target to send to the trainer.
    pending_command: Option<u16>,
    shutting_down: bool,
}

impl Bench {
    fn new(plan: Plan, start: Instant, json: bool, has_strap: bool) -> Self {
        Self {
            plan,
            start,
            json,
            has_strap,
            trainer: Status::Connecting,
            watched: Watched::default(),
            strap: Status::Connecting,
            power: None,
            cadence: None,
            heart_rate: None,
            rr_intervals_ms: Vec::new(),
            pedalled: None,
            pedalling_warned: false,
            phase: Phase::WaitingForControl,
            reports: Vec::new(),
            pending_command: None,
            shutting_down: false,
        }
    }

    fn waiting_for_control(&self) -> bool {
        matches!(self.phase, Phase::WaitingForControl)
    }

    fn done(&self) -> bool {
        matches!(self.phase, Phase::Done)
    }

    fn step_deadline(&self) -> Option<Instant> {
        match (&self.phase, self.plan.hold) {
            (Phase::Step { started, .. }, Some(hold)) => Some(*started + hold),
            _ => None,
        }
    }

    fn current_target(&self) -> Option<u16> {
        match &self.phase {
            Phase::WaitingForControl => self.plan.targets.first().copied(),
            Phase::Step { analysis, .. } => Some(analysis.target_w()),
            Phase::Done => None,
        }
    }

    fn start_step(&mut self, index: usize, now: Instant) {
        let target = self.plan.targets[index];
        if index > 0 {
            self.pending_command = Some(target);
        }
        self.pedalled.get_or_insert(now);
        self.phase = Phase::Step {
            index,
            started: now,
            analysis: StepAnalysis::new(target),
        };
    }

    /// Ends the current step and starts the next, if any.
    fn end_step(&mut self, now: Instant, out: &RideOutput) {
        let Some(index) = self.finish_step(now) else {
            return;
        };
        let report = self.reports.last().cloned().expect("a report");
        self.print_step(out, now, &report);
        if index + 1 < self.plan.targets.len() {
            self.start_step(index + 1, now);
        } else {
            self.phase = Phase::Done;
        }
    }

    /// Keeps what the current step has so far.
    fn end_early(&mut self, now: Instant) {
        self.finish_step(now);
        self.phase = Phase::Done;
    }

    /// Records the result of the step in progress; its index.
    fn finish_step(&mut self, now: Instant) -> Option<usize> {
        let Phase::Step {
            index,
            started,
            analysis,
        } = &self.phase
        else {
            return None;
        };
        let index = *index;
        let from_w = index
            .checked_sub(1)
            .and_then(|i| self.plan.targets.get(i))
            .copied();
        self.reports.push(StepReport {
            number: index + 1,
            from_w,
            result: analysis.result(millis(now.saturating_duration_since(*started))),
        });
        Some(index)
    }

    fn on_trainer(
        &mut self,
        now: Instant,
        event: DeviceEvent,
        out: &RideOutput,
    ) -> anyhow::Result<()> {
        self.watched.hear(&event);
        match event {
            DeviceEvent::Reading(reading) => {
                if let Some(power) = reading.power_w {
                    self.power = Some((now, power));
                    if let Phase::Step {
                        started, analysis, ..
                    } = &mut self.phase
                    {
                        analysis.add(millis(now.saturating_duration_since(*started)), power);
                    }
                }
                if let Some(cadence) = reading.cadence_rpm {
                    self.cadence = Some((now, cadence));
                    if cadence > 0.0 && self.pedalled.is_some() {
                        self.pedalled = Some(now);
                        if self.pedalling_warned {
                            self.pedalling_warned = false;
                            self.event_line(
                                out,
                                now,
                                "trainer",
                                "pedalling again",
                                json!({"event": "pedalling"}),
                            );
                        }
                    }
                }
            }
            DeviceEvent::Status(status) => {
                self.trainer = status;
                self.event_line(
                    out,
                    now,
                    "trainer",
                    status_text(status),
                    json!({"event": "status", "status": status_key(status)}),
                );
                if status == Status::InControl && self.waiting_for_control() && !self.shutting_down
                {
                    self.start_step(0, now);
                }
            }
            DeviceEvent::Capabilities(c) => {
                self.event_line(
                    out,
                    now,
                    "trainer",
                    &capabilities_text(&c),
                    capabilities_json(&c),
                );
            }
            DeviceEvent::TargetClamped {
                requested_w,
                applied_w,
            } => {
                self.event_line(
                    out,
                    now,
                    "trainer",
                    &format!(
                        "target {requested_w} W is outside the trainer's range; using {applied_w} W"
                    ),
                    json!({"event": "target_clamped", "requested_w": requested_w, "applied_w": applied_w}),
                );
            }
            DeviceEvent::Refused { request, reason } => {
                self.event_line(
                    out,
                    now,
                    "trainer",
                    &format!(
                        "warning: {} refused: {}",
                        request_text(request),
                        refusal_text(reason)
                    ),
                    json!({
                        "event": "refused",
                        "request": request_key(request),
                        "reason": refusal_key(reason),
                    }),
                );
                if request == Request::TakeControl
                    && self.waiting_for_control()
                    && !self.shutting_down
                {
                    bail!(
                        "the trainer refused control ({}). Close other apps connected to it \
                         and try again.",
                        refusal_text(reason)
                    );
                }
            }
            DeviceEvent::Notice(notice) => {
                self.event_line(
                    out,
                    now,
                    "trainer",
                    &notice_text(notice),
                    json!({"event": "notice", "notice": notice_key(notice)}),
                );
            }
            // What was asked is refused as well, and that has a line.
            DeviceEvent::Blocked
            | DeviceEvent::Holding(_)
            | DeviceEvent::Released
            | DeviceEvent::Absent(_)
            | DeviceEvent::Details(_) => {}
        }
        Ok(())
    }

    fn on_strap(&mut self, now: Instant, event: DeviceEvent, out: &RideOutput) {
        match event {
            DeviceEvent::Reading(reading) => {
                if let Some(hr) = reading.heart_rate {
                    self.heart_rate = Some((now, hr.bpm));
                    self.rr_intervals_ms
                        .extend(hr.rr_1024.iter().map(|own| rr_ms(*own)));
                }
            }
            DeviceEvent::Status(status) => {
                self.strap = status;
                self.event_line(
                    out,
                    now,
                    "heart_rate",
                    status_text(status),
                    json!({"event": "status", "status": status_key(status)}),
                );
            }
            DeviceEvent::Details(_) => {}
            other => {
                self.event_line(
                    out,
                    now,
                    "heart_rate",
                    &format!("{other:?}"),
                    json!({"event": "other", "detail": format!("{other:?}")}),
                );
            }
        }
    }

    fn on_second(&mut self, now: Instant, out: &RideOutput) {
        if let Some(pedalled) = self.pedalled
            && !self.pedalling_warned
            && now.saturating_duration_since(pedalled) >= NOT_PEDALLING
        {
            self.pedalling_warned = true;
            self.event_line(
                out,
                now,
                "trainer",
                &format!(
                    "warning: no pedalling for {} s. Keep pedalling at about 85 rpm: the \
                     trainer can only hold power while the flywheel turns",
                    NOT_PEDALLING.as_secs()
                ),
                json!({"event": "not_pedalling", "seconds": NOT_PEDALLING.as_secs()}),
            );
        }
        let line = self.second_line(now);
        self.rr_intervals_ms.clear();
        if self.json {
            out.json(&line.json);
        } else {
            out.line(line.text);
        }
    }

    fn fresh<T: Copy>(now: Instant, value: Option<(Instant, T)>) -> Option<T> {
        value
            .filter(|(at, _)| now.saturating_duration_since(*at) <= STALE)
            .map(|(_, v)| v)
    }

    fn step_label(&self) -> String {
        let steps = self.plan.targets.len();
        match &self.phase {
            Phase::Step { index, .. } => format!("{}/{steps}", index + 1),
            Phase::WaitingForControl => format!("-/{steps}"),
            Phase::Done => format!("{steps}/{steps}"),
        }
    }

    fn second_line(&self, now: Instant) -> Line {
        let power = Self::fresh(now, self.power);
        let cadence = Self::fresh(now, self.cadence);
        let heart_rate = Self::fresh(now, self.heart_rate);
        let target = self.current_target();
        let dash = || "-".to_string();
        let mut text = format!(
            "{:>6}  step {:>5}  target {:>4} W  power {:>4} W  cadence {:>3} rpm",
            clock(now.saturating_duration_since(self.start)),
            self.step_label(),
            target.map_or_else(dash, |w| w.to_string()),
            power.map_or_else(dash, |w| w.to_string()),
            cadence.map_or_else(dash, |c| format!("{c:.0}")),
        );
        if self.has_strap {
            text.push_str(&format!(
                "  hr {:>3} bpm",
                heart_rate.map_or_else(dash, |b| b.to_string())
            ));
        }
        text.push_str(&format!("  {}", status_text(self.trainer)));
        if self.has_strap && self.strap != Status::Connected {
            text.push_str(&format!(" (strap {})", status_text(self.strap)));
        }
        let step = match &self.phase {
            Phase::Step { index, .. } => Some(index + 1),
            _ => None,
        };
        let mut json = json!({
            "type": "second",
            "t_s": now.saturating_duration_since(self.start).as_secs(),
            "step": step,
            "steps": self.plan.targets.len(),
            "target_w": target,
            "power_w": power,
            "cadence_rpm": cadence,
            "trainer": status_key(self.trainer),
        });
        if self.has_strap {
            json["hr_bpm"] = json!(heart_rate);
            json["rr_ms"] = json!(self.rr_intervals_ms);
            json["heart_rate"] = json!(status_key(self.strap));
        }
        Line { text, json }
    }

    fn event_line(
        &self,
        out: &RideOutput,
        now: Instant,
        device: &str,
        text: &str,
        mut fields: Value,
    ) {
        let elapsed = now.saturating_duration_since(self.start);
        if self.json {
            let mut line = json!({
                "type": "event",
                "t_ms": millis(elapsed),
                "device": device,
            });
            if let (Some(line), Some(fields)) = (line.as_object_mut(), fields.as_object_mut()) {
                line.append(fields);
            }
            out.json(&line);
        } else {
            let device = if device == "heart_rate" {
                "heart rate"
            } else {
                device
            };
            out.line(format!("{:>6}  {device}: {text}", clock(elapsed)));
        }
    }

    fn print_step(&self, out: &RideOutput, now: Instant, report: &StepReport) {
        if self.json {
            return out.json(&step_json(report));
        }
        let elapsed = clock(now.saturating_duration_since(self.start));
        out.line(format!("{elapsed:>6}  {}", step_text(report)));
    }

    fn print_summary(&self, out: &RideOutput, ended: &str) {
        if self.json {
            return out.json(&json!({
                "type": "summary",
                "ended": ended,
                "steps": self.reports.iter().map(step_json).collect::<Vec<_>>(),
            }));
        }
        out.line("");
        if self.reports.is_empty() {
            return out.line(format!("Summary ({ended}): no step was ridden."));
        }
        out.line(format!(
            "Summary ({ended}). Response: time until {} s power stays within the band for \
             {} s. Error: mean absolute error of {} s power after that. Mean: power after \
             that; for a step that did not settle, over its second half.",
            steps::AVERAGE_MS / 1000,
            steps::SETTLE_WINDOW_MS / 1000,
            steps::AVERAGE_MS / 1000
        ));
        for line in summary_table(&self.reports) {
            out.line(line);
        }
    }
}

struct Line {
    text: String,
    json: Value,
}

fn summary_table(reports: &[StepReport]) -> Vec<String> {
    let mut lines = vec![format!(
        "  {:>4}  {:>6}  {:>6}  {:>6}  {:>8}  {:>8}  {:>8}  {:>7}",
        "step", "from", "target", "band", "response", "error", "mean", "samples"
    )];
    for r in reports {
        let s = &r.result;
        lines.push(format!(
            "  {:>4}  {:>6}  {:>6}  {:>6}  {:>8}  {:>8}  {:>8}  {:>7}",
            r.number,
            r.from_w.map_or("-".to_string(), |w| format!("{w} W")),
            format!("{} W", s.target_w),
            format!("±{:.0} W", s.band_w),
            s.settle_ms.map_or("none".to_string(), |ms| format!(
                "{:.1} s",
                ms as f64 / 1000.0
            )),
            s.mean_abs_error_w
                .map_or("-".to_string(), |w| format!("{w:.1} W")),
            match (s.mean_power_w, s.late_mean_power_w) {
                (Some(w), _) => format!("{w:.0} W"),
                (None, Some(w)) => format!("({w:.0} W)"),
                (None, None) => "-".to_string(),
            },
            s.samples,
        ));
    }
    lines
}

fn step_text(report: &StepReport) -> String {
    let r = &report.result;
    let from = report.from_w.map_or(String::new(), |w| format!("{w} -> "));
    let outcome = match (r.settle_ms, r.mean_abs_error_w) {
        (Some(ms), Some(error)) => format!(
            "settled in {:.1} s, then mean error {error:.1} W",
            ms as f64 / 1000.0
        ),
        _ => format!(
            "did not settle within ±{:.0} W in {:.0} s{}",
            r.band_w,
            r.duration_ms as f64 / 1000.0,
            r.late_mean_power_w
                .map_or(String::new(), |w| format!(", second half {w:.0} W"))
        ),
    };
    format!("step {}: {from}{} W, {outcome}", report.number, r.target_w)
}

fn step_json(report: &StepReport) -> Value {
    let r = &report.result;
    json!({
        "type": "step",
        "step": report.number,
        "from_w": report.from_w,
        "target_w": r.target_w,
        "band_w": r.band_w,
        "duration_s": r.duration_ms as f64 / 1000.0,
        "samples": r.samples,
        "response_s": r.settle_ms.map(|ms| ms as f64 / 1000.0),
        "mean_abs_error_w": r.mean_abs_error_w,
        "mean_power_w": r.mean_power_w,
        "late_mean_power_w": r.late_mean_power_w,
    })
}

/// `m:ss`.
fn clock(elapsed: Duration) -> String {
    let s = elapsed.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

fn status_text(status: Status) -> &'static str {
    match status {
        Status::Connecting => "connecting",
        Status::Connected => "connected",
        Status::InControl => "in control",
        Status::Lost => "lost",
        Status::Reconnecting => "reconnecting",
    }
}

fn status_key(status: Status) -> &'static str {
    match status {
        Status::Connecting => "connecting",
        Status::Connected => "connected",
        Status::InControl => "in_control",
        Status::Lost => "lost",
        Status::Reconnecting => "reconnecting",
    }
}

fn capabilities_text(c: &Capabilities) -> String {
    let range = c.power_range.map_or("range unknown".to_string(), |r| {
        format!("{} to {} W in steps of {} W", r.min_w, r.max_w, r.step_w)
    });
    format!(
        "target power {}, {range}",
        if c.target_power {
            "supported"
        } else {
            "not supported"
        }
    )
}

fn capabilities_json(c: &Capabilities) -> Value {
    json!({
        "event": "capabilities",
        "target_power": c.target_power,
        "target_resistance": c.target_resistance,
        "power_range": c.power_range.map(|r| json!({
            "min_w": r.min_w, "max_w": r.max_w, "step_w": r.step_w,
        })),
        "resistance_range": c.resistance_range.map(|r| json!({
            "min": r.min, "max": r.max, "step": r.step,
        })),
    })
}

fn request_text(request: Request) -> String {
    match request {
        Request::TakeControl => "taking control".to_string(),
        Request::Release | Request::Command(Command::Release) => "releasing control".to_string(),
        Request::Command(Command::SetTargetPower { watts }) => format!("target {watts} W"),
        Request::Command(Command::SetResistance { level }) => format!("resistance {level}"),
        Request::Command(Command::Start) => "start".to_string(),
        Request::Command(Command::Stop) => "stop".to_string(),
        Request::Command(Command::Describe) => "its make".to_string(),
    }
}

fn request_key(request: Request) -> Value {
    match request {
        Request::TakeControl => json!("take_control"),
        Request::Release | Request::Command(Command::Release) => json!("release"),
        Request::Command(Command::SetTargetPower { watts }) => {
            json!({"set_target_power": {"watts": watts}})
        }
        Request::Command(Command::SetResistance { level }) => {
            json!({"set_resistance": {"level": level}})
        }
        Request::Command(Command::Start) => json!("start"),
        Request::Command(Command::Stop) => json!("stop"),
        Request::Command(Command::Describe) => json!("describe"),
    }
}

fn refusal_text(reason: Refusal) -> &'static str {
    match reason {
        Refusal::NotSupported => "not supported",
        Refusal::InvalidParameter => "invalid value",
        Refusal::Failed => "failed",
        Refusal::NotPermitted => "control not permitted",
        Refusal::NoResponse => "no response",
    }
}

fn refusal_key(reason: Refusal) -> &'static str {
    match reason {
        Refusal::NotSupported => "not_supported",
        Refusal::InvalidParameter => "invalid_parameter",
        Refusal::Failed => "failed",
        Refusal::NotPermitted => "not_permitted",
        Refusal::NoResponse => "no_response",
    }
}

fn notice_text(notice: Notice) -> String {
    match notice {
        Notice::ControlLost => {
            "warning: the trainer took control away (another app?); asked again with the next \
             target"
                .to_string()
        }
        Notice::TargetPowerChanged { watts } => {
            format!("the trainer reports a target of {watts} W, not ours")
        }
        Notice::Reset => "the trainer was reset".to_string(),
        Notice::StoppedOnDevice => "stopped on the trainer".to_string(),
        Notice::PausedOnDevice => "paused on the trainer".to_string(),
        Notice::StartedOnDevice => "started on the trainer".to_string(),
    }
}

fn notice_key(notice: Notice) -> Value {
    match notice {
        Notice::ControlLost => json!("control_lost"),
        Notice::TargetPowerChanged { watts } => json!({"target_power_changed": {"watts": watts}}),
        Notice::Reset => json!("reset"),
        Notice::StoppedOnDevice => json!("stopped_on_device"),
        Notice::PausedOnDevice => json!("paused_on_device"),
        Notice::StartedOnDevice => json!("started_on_device"),
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use clap::Parser;
    use takeapull_core::device::{PowerRange, Reading};
    use takeapull_ride::check::{Emulated, Habit, Texts};
    use uuid::Uuid;

    use super::*;
    use crate::Cli;

    fn erg_args(args: &[&str]) -> Result<ErgArgs, clap::Error> {
        let mut argv = vec!["takeapull", "erg", "T2"];
        argv.extend_from_slice(args);
        match Cli::try_parse_from(argv)?.command {
            crate::Command::Erg(args) => Ok(args),
            _ => unreachable!(),
        }
    }

    fn plan(args: &[&str]) -> anyhow::Result<Plan> {
        Plan::from_args(&erg_args(args)?)
    }

    #[test]
    fn hold_and_step_plans() {
        assert_eq!(
            plan(&["--watts", "150", "--seconds", "60"]).unwrap(),
            Plan {
                targets: vec![150],
                hold: Some(Duration::from_secs(60))
            }
        );
        assert_eq!(
            plan(&["--watts", "150"]).unwrap(),
            Plan {
                targets: vec![150],
                hold: None
            }
        );
        assert_eq!(
            plan(&["--steps", "100,150,200,150", "--hold", "20"]).unwrap(),
            Plan {
                targets: vec![100, 150, 200, 150],
                hold: Some(Duration::from_secs(20))
            }
        );
        assert_eq!(
            plan(&["--steps", "100,150"]).unwrap().hold,
            Some(Duration::from_secs(30))
        );
    }

    #[test]
    fn needs_exactly_one_kind_of_target() {
        assert!(erg_args(&[]).is_err());
        assert!(erg_args(&["--watts", "100", "--steps", "100,150"]).is_err());
        assert!(erg_args(&["--steps", "100", "--seconds", "10"]).is_err());
        assert!(erg_args(&["--watts", "100", "--hold", "10"]).is_err());
        assert!(erg_args(&["--watts", "-5"]).is_err());
    }

    #[test]
    fn safety_cap() {
        let err = plan(&["--watts", "450"]).unwrap_err().to_string();
        assert!(err.contains("above the 400 W safety cap"), "{err}");
        let err = plan(&["--steps", "100,401"]).unwrap_err().to_string();
        assert!(err.contains("401 W"), "{err}");
        assert!(plan(&["--watts", "400"]).is_ok());
        assert!(plan(&["--watts", "450", "--max-watts", "500"]).is_ok());
        assert!(plan(&["--steps", "100,150", "--max-watts", "120"]).is_err());
    }

    #[test]
    fn zero_length_steps_are_refused() {
        assert!(plan(&["--watts", "100", "--seconds", "0"]).is_err());
        assert!(plan(&["--steps", "100", "--hold", "0"]).is_err());
    }

    #[test]
    fn hr_and_capture_options() {
        let args = erg_args(&[
            "--watts",
            "100",
            "--hr",
            "HRM",
            "--capture",
            "bench.jsonl",
            "--json",
        ])
        .unwrap();
        assert_eq!(args.hr.as_deref(), Some("HRM"));
        assert_eq!(args.capture, Some(PathBuf::from("bench.jsonl")));
        assert!(args.output.json);
    }

    #[test]
    fn describe_plans() {
        assert_eq!(
            plan(&["--steps", "100,150", "--hold", "20"])
                .unwrap()
                .describe(),
            "step test 100, 150 W, 20 s each"
        );
        assert_eq!(
            plan(&["--watts", "120"]).unwrap().describe(),
            "hold 120 W until Ctrl-C"
        );
    }

    #[test]
    fn capture_line_has_no_names() {
        let start = Instant::now();
        let traffic = Traffic {
            at: start + Duration::from_millis(1250),
            device: takeapull_ble::device::DeviceKind::Trainer,
            kind: TrafficKind::Write,
            characteristic: Uuid::parse_str("00002ad9-0000-1000-8000-00805f9b34fb").unwrap(),
            value: vec![0x05, 0x96, 0x00],
        };
        assert_eq!(
            capture_line(start, &traffic).to_string(),
            r#"{"t_ms":1250,"device":"trainer","op":"write","uuid":"00002ad9-0000-1000-8000-00805f9b34fb","hex":"059600"}"#
        );
        let failed = Traffic {
            kind: TrafficKind::WriteFailed("timed out".into()),
            ..traffic
        };
        let line = capture_line(start, &failed);
        assert_eq!(line["op"], "write_failed");
        assert_eq!(line["error"], "timed out");
    }

    fn reading(power: i32, cadence: f64) -> DeviceEvent {
        DeviceEvent::Reading(Reading {
            power_w: Some(power),
            cadence_rpm: Some(cadence),
            ..Reading::default()
        })
    }

    /// Drives a bench through a step test by hand, with readings every
    /// half second.
    #[tokio::test(start_paused = true)]
    async fn step_test_by_hand() {
        let plan = Plan {
            targets: vec![100, 200],
            hold: Some(Duration::from_secs(10)),
        };
        let start = Instant::now();
        let mut bench = Bench::new(plan, start, true, false);
        let out = RideOutput::silent();
        bench
            .on_trainer(
                start,
                DeviceEvent::Capabilities(Capabilities {
                    target_power: true,
                    target_resistance: true,
                    power_range: Some(PowerRange {
                        min_w: 0,
                        max_w: 2000,
                        step_w: 1,
                    }),
                    resistance_range: None,
                    ..Capabilities::default()
                }),
                &out,
            )
            .unwrap();
        assert!(bench.waiting_for_control());
        let t0 = start + Duration::from_secs(2);
        bench
            .on_trainer(t0, DeviceEvent::Status(Status::InControl), &out)
            .unwrap();
        assert_eq!(bench.step_deadline(), Some(t0 + Duration::from_secs(10)));
        assert_eq!(
            bench.pending_command, None,
            "the first target is already sent"
        );

        // Step 1: on target from the start.
        for i in 0..20 {
            let at = t0 + Duration::from_millis(500 * i);
            bench.on_trainer(at, reading(101, 85.0), &out).unwrap();
        }
        let t1 = t0 + Duration::from_secs(10);
        bench.end_step(t1, &out);
        assert_eq!(bench.pending_command, Some(200));
        assert_eq!(bench.current_target(), Some(200));

        // Step 2: ramps over 2 s, then holds.
        for i in 0..20 {
            let at = t1 + Duration::from_millis(500 * i);
            let power = if i < 4 { 100 + 25 * i as i32 } else { 198 };
            bench.on_trainer(at, reading(power, 85.0), &out).unwrap();
        }
        bench.end_step(t1 + Duration::from_secs(10), &out);
        assert!(bench.done());

        assert_eq!(bench.reports.len(), 2);
        let first = &bench.reports[0];
        assert_eq!(first.from_w, None);
        assert_eq!(first.result.settle_ms, Some(0));
        assert_eq!(first.result.mean_abs_error_w, Some(1.0));
        let second = &bench.reports[1];
        assert_eq!(second.from_w, Some(100));
        // Judged on 3 s power: the ramp leaves the average at 4 s, when it
        // is (175 + 5 * 198) / 6 W, then 198 W.
        assert_eq!(second.result.settle_ms, Some(4000));
        let error = second.result.mean_abs_error_w.unwrap();
        assert!(
            (error - (35.0 / 6.0 + 11.0 * 2.0) / 12.0).abs() < 1e-9,
            "{error}"
        );
        let table = summary_table(&bench.reports).join("\n");
        assert!(table.contains("4.0 s"), "{table}");
        assert!(table.contains("100 W"), "{table}");
    }

    #[tokio::test(start_paused = true)]
    async fn warns_once_when_not_pedalling() {
        let plan = Plan {
            targets: vec![100],
            hold: None,
        };
        let start = Instant::now();
        let mut bench = Bench::new(plan, start, true, false);
        let out = RideOutput::silent();
        bench
            .on_trainer(start, DeviceEvent::Status(Status::InControl), &out)
            .unwrap();
        bench.on_trainer(start, reading(100, 0.0), &out).unwrap();
        bench.on_second(start + Duration::from_secs(4), &out);
        assert!(!bench.pedalling_warned);
        bench.on_second(start + Duration::from_secs(5), &out);
        assert!(bench.pedalling_warned);
        // Pedalling again clears the warning.
        bench
            .on_trainer(start + Duration::from_secs(6), reading(100, 80.0), &out)
            .unwrap();
        assert!(!bench.pedalling_warned);
        // The bench keeps going.
        assert!(!bench.done());
    }

    #[tokio::test(start_paused = true)]
    async fn refused_control_stops_the_bench() {
        let plan = Plan {
            targets: vec![100],
            hold: None,
        };
        let start = Instant::now();
        let mut bench = Bench::new(plan, start, true, false);
        let out = RideOutput::silent();
        let err = bench
            .on_trainer(
                start,
                DeviceEvent::Refused {
                    request: Request::TakeControl,
                    reason: Refusal::NotPermitted,
                },
                &out,
            )
            .unwrap_err();
        assert!(err.to_string().contains("refused control"), "{err}");
    }

    #[tokio::test(start_paused = true)]
    async fn second_line_shows_heart_rate_and_stale_values() {
        let plan = Plan {
            targets: vec![150],
            hold: None,
        };
        let start = Instant::now();
        let mut bench = Bench::new(plan, start, false, true);
        let out = RideOutput::silent();
        bench
            .on_trainer(start, DeviceEvent::Status(Status::InControl), &out)
            .unwrap();
        bench.on_trainer(start, reading(148, 86.0), &out).unwrap();
        bench.on_strap(
            start,
            DeviceEvent::Reading(Reading {
                heart_rate: Some(takeapull_core::device::HeartRate {
                    bpm: 128,
                    rr_1024: vec![480],
                }),
                ..Reading::default()
            }),
            &out,
        );
        bench.on_strap(start, DeviceEvent::Status(Status::Connected), &out);
        let line = bench.second_line(start + Duration::from_secs(1));
        assert!(line.text.contains("target  150 W"), "{}", line.text);
        assert!(line.text.contains("power  148 W"), "{}", line.text);
        assert!(line.text.contains("cadence  86 rpm"), "{}", line.text);
        assert!(line.text.contains("hr 128 bpm"), "{}", line.text);
        assert!(line.text.ends_with("in control"), "{}", line.text);
        assert_eq!(line.json["hr_bpm"], 128);
        assert_eq!(line.json["rr_ms"], json!([468.75]));
        assert_eq!(line.json["trainer"], "in_control");
        // Ten seconds later without readings, values show as missing.
        let line = bench.second_line(start + Duration::from_secs(10));
        assert!(line.text.contains("power    - W"), "{}", line.text);
        assert!(line.text.contains("hr   - bpm"), "{}", line.text);
        assert_eq!(line.json["power_w"], Value::Null);
    }

    /// A trainer at the device boundary: in control after 1 s, power
    /// closes half the gap to the target every half second. Records the
    /// commands it gets; on shutdown reports "connected" and ends.
    fn fake_trainer() -> (DeviceLink, std::sync::Arc<std::sync::Mutex<Vec<Command>>>) {
        let (commands, mut command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = received.clone();
        tokio::spawn(async move {
            let send = |e| {
                let _ = event_tx.send(e);
            };
            send(DeviceEvent::Status(Status::Connecting));
            send(DeviceEvent::Status(Status::Connected));
            tokio::time::sleep(Duration::from_secs(1)).await;
            send(DeviceEvent::Status(Status::InControl));
            let (mut target, mut power) = (0.0, 0.0);
            let mut tick = interval(Duration::from_millis(500));
            loop {
                tokio::select! {
                    command = command_rx.recv() => match command {
                        Some(command) => {
                            if let Command::SetTargetPower { watts } = command {
                                target = f64::from(watts);
                            }
                            log.lock().unwrap().push(command);
                        }
                        None => {
                            send(DeviceEvent::Status(Status::Connected));
                            break;
                        }
                    },
                    _ = tick.tick() => {
                        power += (target - power) * 0.5;
                        send(reading(power.round() as i32, 85.0));
                    }
                }
            }
        });
        (DeviceLink { commands, events }, received)
    }

    /// A strap that sends a few readings, then its task ends.
    fn short_lived_strap() -> DeviceLink {
        let (commands, _command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let _ = event_tx.send(DeviceEvent::Status(Status::Connected));
            for _ in 0..3 {
                let _ = event_tx.send(DeviceEvent::Reading(Reading {
                    heart_rate: Some(takeapull_core::device::HeartRate {
                        bpm: 120,
                        rr_1024: vec![512],
                    }),
                    ..Reading::default()
                }));
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            let _ = event_tx.send(DeviceEvent::Status(Status::Lost));
        });
        DeviceLink { commands, events }
    }

    #[tokio::test(start_paused = true)]
    async fn bench_runs_a_step_test_end_to_end() {
        let (trainer, received) = fake_trainer();
        let mut devices = Devices {
            trainer: Some(trainer),
            strap: Some(short_lived_strap()),
            traffic: None,
        };
        let plan = Plan {
            targets: vec![100, 200, 150],
            hold: Some(Duration::from_secs(10)),
        };
        let start = Instant::now();
        let mut bench = Bench::new(plan, start, true, true);
        let out = RideOutput::silent();
        let ended = ride(&mut bench, &mut devices, &mut None, &out, pending::<()>())
            .await
            .unwrap();
        assert_eq!(ended, Ended::Completed);
        // In control after 1 s, then three steps of 10 s.
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_secs(31) && elapsed < Duration::from_secs(32),
            "{elapsed:?}"
        );
        // The strap ended early; the bench went on.
        assert!(devices.strap.is_none());

        shut_down(&mut bench, &mut devices, &mut None, &out)
            .await
            .unwrap();
        assert!(devices.trainer.is_none());
        assert_eq!(bench.trainer, Status::Connected);
        assert_eq!(
            *received.lock().unwrap(),
            [
                Command::SetTargetPower { watts: 100 },
                Command::SetTargetPower { watts: 200 },
                Command::SetTargetPower { watts: 150 },
            ]
        );

        let settle: Vec<Option<u64>> = bench.reports.iter().map(|r| r.result.settle_ms).collect();
        assert_eq!(bench.reports.len(), 3);
        // The fake halves its error every half second; its 3 s power is
        // in the band once the first readings of the step have left it.
        assert!(
            settle
                .iter()
                .all(|s| s.is_some_and(|ms| (3_000..=4_500).contains(&ms))),
            "{settle:?}"
        );
        let from: Vec<Option<u16>> = bench.reports.iter().map(|r| r.from_w).collect();
        assert_eq!(from, [None, Some(100), Some(200)]);
    }

    #[tokio::test(start_paused = true)]
    async fn bench_gives_up_without_control() {
        // A trainer that connects but never grants control.
        let (commands, _command_rx) = mpsc::unbounded_channel();
        let (event_tx, events) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let _ = event_tx.send(DeviceEvent::Status(Status::Connected));
            std::future::pending::<()>().await;
        });
        let mut devices = Devices {
            trainer: Some(DeviceLink { commands, events }),
            strap: None,
            traffic: None,
        };
        let plan = Plan {
            targets: vec![100],
            hold: None,
        };
        let mut bench = Bench::new(plan, Instant::now(), true, false);
        let err = ride(
            &mut bench,
            &mut devices,
            &mut None,
            &RideOutput::silent(),
            pending::<()>(),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("no control"), "{err}");
    }

    /// A good trainer in memory, on a bench of 200 W for a minute.
    fn on_a_good_trainer() -> (Emulated, Devices, Bench) {
        let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
        trainer.pedal(85.0);
        let link = trainer.memory().trainer(Taps::default());
        let devices = Devices {
            trainer: Some(DeviceLink {
                commands: link.commands,
                events: link.events,
            }),
            strap: None,
            traffic: None,
        };
        let plan = Plan {
            targets: vec![200],
            hold: Some(Duration::from_secs(60)),
        };
        (
            trainer,
            devices,
            Bench::new(plan, Instant::now(), false, false),
        )
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_ends_the_bench_the_trainer_lets_go() {
        let (trainer, mut devices, mut bench) = on_a_good_trainer();
        // The terminal is gone before the signal comes, but not much.
        let out = RideOutput::broken();
        let mut capture = Some(capture_to("whoever-ends", true));
        let asked = tokio::time::sleep(Duration::from_secs(20));
        let ended = ride(&mut bench, &mut devices, &mut capture, &out, asked).await;
        assert_eq!(ended.unwrap(), Ended::Stopped);
        assert_eq!(trainer.log_handle().read().load_w, Some(200));
        let stopped = shut_down(&mut bench, &mut devices, &mut capture, &out).await;
        stopped.unwrap();
        assert_eq!(trainer.log_handle().read().load_w, None);
        assert_eq!(bench.reports.len(), 1);
    }

    /// The bench is killed in the middle of a step: until then nobody had a doubt,
    /// so the load itself has to be on the disk, as in a ride.
    #[tokio::test(start_paused = true)]
    async fn a_bench_that_is_killed_leaves_its_load_to_the_next_program() {
        let dir = |name| {
            let name = format!("takeapull-erg-{name}-{}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&dir);
            takeapull_store::Store::at(dir)
        };
        let (store, left) = (dir("load"), dir("left"));
        let kept = || -> takeapull_ride::Kept { Some(Box::new(store.doubts(false))) };
        let out = RideOutput::silent();
        for lets_go in [true, false] {
            let (trainer, mut devices, mut bench) = on_a_good_trainer();
            bench.watched = Watched::new("one", kept());
            let log = trainer.log_handle();
            let looks = async {
                assert!(!store.doubt_path().exists(), "nothing was asked of it yet");
                tokio::time::sleep(Duration::from_secs(20)).await;
                assert_eq!(log.read().load_w, Some(200));
                let written = std::fs::read(store.doubt_path()).expect("the load");
                assert!(in_doubt(&mut kept()).is_empty(), "the bench lives");
                std::fs::create_dir_all(left.root()).unwrap();
                std::fs::write(left.doubt_path(), written).unwrap();
            };
            let ended = ride(&mut bench, &mut devices, &mut None, &out, looks).await;
            assert_eq!(ended.unwrap(), Ended::Stopped);
            // As it was then, and nobody is there any more.
            let mut found: takeapull_ride::Kept = Some(Box::new(left.doubts(false)));
            assert_eq!(in_doubt(&mut found), ["one"]);

            log.deafen(!lets_go);
            let stopped = shut_down(&mut bench, &mut devices, &mut None, &out).await;
            assert_eq!(stopped.is_ok(), lets_go);
            assert_eq!(in_doubt(&mut kept()).is_empty(), lets_go);
            assert_eq!(store.doubt_path().exists(), !lets_go);
        }
        // Whoever comes next hears of it until the trainer has its next target.
        let (_trainer, mut devices, mut bench) = on_a_good_trainer();
        bench.watched = Watched::new("one", kept());
        let asked = tokio::time::sleep(Duration::from_secs(20));
        let ended = ride(&mut bench, &mut devices, &mut None, &out, asked).await;
        assert_eq!(ended.unwrap(), Ended::Stopped);
        assert!(in_doubt(&mut kept()).is_empty() && store.doubt_path().exists());
        let stopped = shut_down(&mut bench, &mut devices, &mut None, &out).await;
        stopped.unwrap();
        assert!(!store.doubt_path().exists());
        for store in [store, left] {
            std::fs::remove_dir_all(store.root()).unwrap();
        }
    }

    /// A capture to a file of the test, which can be written or not.
    fn capture_to(name: &str, works: bool) -> Capture {
        let name = format!("takeapull-capture-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut capture = Capture::create(&path).unwrap();
        if !works {
            capture.file = BufWriter::with_capacity(0, File::open(&path).unwrap());
        }
        std::fs::remove_file(&path).unwrap();
        capture
    }

    #[tokio::test(start_paused = true)]
    async fn a_bench_that_nobody_can_read_ends_and_lets_go() {
        for (captures, wanted) in [
            (None, Ended::Stopped),
            (Some(false), Ended::Stopped),
            // Somebody will read that.
            (Some(true), Ended::Completed),
        ] {
            let (trainer, mut devices, mut bench) = on_a_good_trainer();
            let mut capture = captures.map(|works| capture_to("nobody-reads", works));
            if let Some(capture) = &mut capture {
                capture.write(&Traffic {
                    at: Instant::now(),
                    device: takeapull_ble::device::DeviceKind::Trainer,
                    kind: TrafficKind::Read,
                    characteristic: Uuid::nil(),
                    value: Vec::new(),
                });
            }
            let out = RideOutput::broken();
            let ended = ride(
                &mut bench,
                &mut devices,
                &mut capture,
                &out,
                pending::<()>(),
            )
            .await;
            assert_eq!(ended.unwrap(), wanted, "{captures:?}");
            let stopped = shut_down(&mut bench, &mut devices, &mut capture, &out).await;
            stopped.unwrap();
            assert_eq!(trainer.log_handle().read().load_w, None);
            let captured = capture.map(|own| own.finish().is_ok());
            assert_eq!(captured, captures);
        }
    }
}
