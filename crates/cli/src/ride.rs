//! `takeapull ride`: rides a workout file on a trainer or on the simulator
//! and records it as a session. One line a second; commands on stdin.
//!
//! This is a thin client of the ride runner, `takeapull-ride`: it turns
//! the arguments into a plan and a choice of devices, prints what the
//! engine says and passes the rider's commands on. It holds no workout
//! logic and no device handling, and reaches the devices as the window does,
//! through [`Connections`].

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use clap::{ArgGroup, Args};
use serde_json::{Value, json};
use takeapull_core::device::{Command, Details, Refusal, Request, Status};
use takeapull_core::session::{Choice, FtpSource, Sensor, StepResult};
use takeapull_core::workout::Workout;
use takeapull_engine::{
    CommandRefusal, EngineEvent, EventKind, MAX_INTENSITY_PCT, MIN_INTENSITY_PCT, RideState,
    RideSummary, UserCommand,
};
use takeapull_ride::awake::{self, Stays};
use takeapull_ride::check::words::{DOUBT, plain};
use takeapull_ride::signals::{Asked, Signals};
use takeapull_ride::{
    Closing, Connections, DEFAULT_MAX_TARGET_W, DeviceChoice, Ended, Kept, Known, LinkState,
    PlanError, RidePlan, ShutdownError, State, Wanted, Written, in_doubt,
};
use takeapull_sim::{Fault, Scripted, SimConfig, SimDevice};
use takeapull_store::recorder::{Dir, Recorder};
use takeapull_store::{KnownDevice, Settings, Store, read_session, write_details};
use tokio::sync::{mpsc, watch};
use tokio::task::block_in_place;
use tokio::time::{Instant, sleep_until};

use crate::config;
use crate::data::{self, DataDirArgs};
use crate::devices::{self, sensor_text};
use crate::export;
use crate::output::{Output, OutputArgs, RideOutput, note};
use crate::workout::{self, clock};

const COMMANDS_HELP: &str =
    "Commands, each followed by Enter: p pause or resume, s skip step, + or - intensity, q end.";

#[derive(Args)]
#[command(group(ArgGroup::new("devices").args(["sim", "trainer"])))]
pub struct RideArgs {
    /// Workout: a name from `takeapull workout list`, or a .zwo, .erg or
    /// .mrc file.
    workout: String,
    /// Functional threshold power in watts, for targets in % of FTP.
    /// Default: the FTP in the settings (`takeapull config set ftp`).
    #[arg(long, value_name = "W")]
    ftp: Option<u32>,
    /// Ride the simulated trainer and heart-rate sensor instead of real
    /// devices.
    #[arg(long)]
    sim: bool,
    /// With --sim: run up to this many times faster than real time. The
    /// engine and the simulator share one clock, so a busy machine slows
    /// the ride down and does not change it.
    #[arg(long, value_name = "FACTOR", default_value_t = 1.0, requires = "sim")]
    speed: f64,
    /// With --sim: seed of the simulator's noise.
    #[arg(long, value_name = "N", default_value_t = 1, requires = "sim")]
    seed: u64,
    /// With --sim: the simulated trainer, or heart-rate sensor, loses its
    /// link AT seconds after the start and comes back SECONDS later, then
    /// takes a second to connect. DEVICE is `trainer` or `hr`. Repeat for
    /// more drops.
    #[arg(
        long,
        value_name = "DEVICE:AT:SECONDS",
        requires = "sim",
        value_parser = parse_sim_drop
    )]
    sim_drop: Vec<Scripted>,
    /// Trainer: device id as shown by `scan`, or part of the name of a
    /// fitness device. Default: the remembered trainer, the last one that
    /// connected or the one set with `takeapull config set trainer`.
    #[arg(long, value_name = "DEVICE")]
    trainer: Option<String>,
    /// Also read this heart-rate sensor: device id or part of its name.
    /// Losing it never stops the ride, and one not around at the start
    /// joins when it appears. Default: the remembered sensor, if any.
    #[arg(long, value_name = "DEVICE", conflicts_with = "sim")]
    hr: Option<String>,
    /// Ride without a heart-rate sensor, even if one is remembered.
    #[arg(long, conflicts_with_all = ["hr", "sim"])]
    no_hr: bool,
    /// Intensity scaling at the start, in percent of the workout's targets.
    #[arg(long, value_name = "PCT", default_value_t = 100)]
    intensity: u32,
    /// Never ask the trainer for more than this many watts. A workout whose
    /// targets go higher is refused; targets raised above it during the
    /// ride are held at it.
    #[arg(long, value_name = "W", default_value_t = DEFAULT_MAX_TARGET_W)]
    max_watts: u16,
    /// At the end, also write the session as a FIT file, `activity.fit`
    /// in the session's directory, `activity-simulated.fit` with `--sim`.
    #[arg(long)]
    fit: bool,
    #[command(flatten)]
    data: DataDirArgs,
    /// How long to look for each device, in seconds.
    #[arg(long, default_value_t = 10, value_name = "N")]
    scan_seconds: u64,
    /// Write what the device tasks do with their links to FILE, one
    /// timestamped line each: the searches at launch, statuses, connect
    /// attempts with how each looked for the device and why it failed,
    /// every scan (how long, devices seen, how many matched, whether the
    /// wanted one was advertising and its signal), a device found under a
    /// new id, the adapter switched off or on; and the ride's pauses and
    /// drops with their session second. For hardware tests. Names no
    /// device, only its role; not part of the session.
    #[arg(long, value_name = "FILE")]
    trace: Option<PathBuf>,
    #[command(flatten)]
    output: OutputArgs,
}

impl RideArgs {
    /// Whether the ride is on the simulator.
    pub fn sim(&self) -> bool {
        self.sim
    }

    /// How many times faster than real time a ride on the simulator runs.
    pub fn speed(&self) -> f64 {
        self.speed
    }
}

pub async fn run(args: RideArgs) -> anyhow::Result<ExitCode> {
    let (store, rides) = if args.sim {
        args.data.open_simulator()?
    } else {
        let store = args.data.open()?;
        (store.clone(), store)
    };
    let settings = config::read(&store)?;
    let ftp = ftp(&args, &settings)?;
    let workout = workout::resolve(&store, &args.workout)?.workout;
    let mut background = settings.background();
    if args.ftp.is_some() {
        background.ftp_source = Some(FtpSource::Manual);
    }
    background.choice = Some(Choice::named(workout.origin));
    let plan = plan(&args, ftp, workout)?.knowing(background);
    let choice = choose_devices(&args, &settings)?;
    let out = RideOutput::new(Output::new(args.output.out.as_deref())?);
    let (trace, links) = devices::trace(args.trace.as_deref())?;
    data::recover(&rides)?;

    let mut kept: Kept = Some(Box::new(rides.doubts(args.sim)));
    let is_in_doubt = !in_doubt(&mut kept).is_empty();
    if is_in_doubt {
        // Before the search: the rider may be sitting on it.
        note(plain(DOUBT));
    }
    let connections = match choice {
        Some(choice) => Connections::find(choice, kept, links, devices::show)
            .await
            .map_err(|own| devices::last_words(devices::explain(own), is_in_doubt))?,
        None => {
            // Nothing to trace: it has no links.
            drop(links);
            simulator(&args, ftp, kept)
        }
    };
    if !args.sim {
        tokio::spawn(keep(store.clone(), connections.state()));
    }
    if args.sim && args.speed != 1.0 {
        out.note(format!(
            "Running {} times faster than real time.",
            args.speed
        ));
    }
    out.note(format!(
        "Riding \"{}\": {}, FTP {} W, intensity {} %. Start pedalling.",
        plan.workout().name.as_deref().unwrap_or("workout"),
        clock(plan.workout().duration_s()),
        ftp,
        args.intensity
    ));
    out.note(format!("{COMMANDS_HELP} Ctrl-C ends the ride too."));

    // Until the trainer has let go. Nobody touches the keys on a trainer.
    let mut stays = (!args.sim).then(|| Stays::new(Arc::new(awake::hold), Instant::now()));
    let mut printer = Printer::new(plan.workout(), args.output.json);
    let dir = Dir::default();
    let tells = Box::new(|is_saved| {
        if is_saved {
            note("The ride is recorded again, and all of it so far is saved.");
        }
    });
    let recorder = Recorder::new(Some(rides), dir.clone(), tells);
    let started = Signals::new()
        .context("cannot watch for signals")
        .and_then(|signals| Ok((signals, connections.ride(plan, recorder)?)));
    let (mut signals, mut ride) = match started {
        Ok(own) => own,
        Err(error) => {
            let _ = connections.close().await;
            return Err(error);
        }
    };
    // From here to the release nothing may leave this function.
    let _ = ride.commands.send(UserCommand::Start);
    printer.header(&out);
    let mut stdin = stdin_lines();
    let mut stdin_open = true;
    let mut asked = None;
    let mut told = false;
    loop {
        let dims = stays.as_ref().and_then(Stays::dims);
        tokio::select! {
            event = ride.events.recv() => match event {
                Some(event) => {
                    if let Some(stays) = &mut stays {
                        match event.kind {
                            EventKind::Started | EventKind::Resumed { .. } => stays.go_on(),
                            EventKind::Paused { .. } => stays.pause(Instant::now()),
                            _ => {}
                        }
                    }
                    let done = matches!(event.kind, EventKind::Finished { .. });
                    if let Some(trace) = &trace {
                        trace.ride_event(&event);
                    }
                    told |= matches!(event.kind, EventKind::RecorderFailed { .. });
                    printer.event(&out, &event);
                    if done {
                        break;
                    }
                }
                None => break,
            },
            line = stdin.recv(), if stdin_open => match line {
                Some(line) => {
                    for command in parse_commands(&line) {
                        match command {
                            Ok(command) => {
                                let _ = ride.commands.send(command);
                            }
                            Err(c) => out.note(format!("Unknown command {c:?}. {COMMANDS_HELP}")),
                        }
                    }
                }
                // No more input: the ride goes on.
                None => stdin_open = false,
            },
            () = sleep_until(dims.unwrap_or_else(Instant::now)), if dims.is_some() => {
                stays.iter_mut().for_each(Stays::dim);
            }
            by = signals.next(), if asked != Some(Asked::FromOutside) => {
                asked = Some(by);
                let _ = ride.commands.send(UserCommand::End);
                out.note("Ending the ride...");
            }
        }
    }
    let Ended {
        summary,
        devices,
        recording,
        ..
    } = match ride.end().await {
        Ok(ended) => ended,
        Err(err) => {
            let released = connections.close().await;
            let error = anyhow!(err).context(cut_off(released));
            return out.exit(Err(error), signals.from_outside(), []).await;
        }
    };
    // Whoever asked for the end does not wait for more than the release.
    let devices = asked.is_none().then_some(devices);
    let (said, stopped) = shut_down(devices, connections, !args.sim, &out).await;
    drop(stays);
    if let Some(trace) = trace {
        match trace.finish().await {
            Ok(path) => out.note(format!("Trace written to {}", path.display())),
            Err(err) => out.note(format!("warning: {err:#}")),
        }
    }
    // Last of all: the trainer does not wait for the disk.
    let Written { sink, error } = recording.wait().await;
    if let Some(error) = error.filter(|_| !told) {
        let elapsed_s = summary.as_ref().and_then(|own| own.session.elapsed_s);
        let failed = EngineEvent {
            t_s: elapsed_s.and_then(|own| own.checked_sub(1)),
            kind: EventKind::RecorderFailed {
                error: error.to_string(),
            },
        };
        printer.event(&out, &failed);
    }
    let stored = Stored::of(sink, dir.get());
    let dir = stored.whole();
    if let Some(dir) = dir.filter(|_| !said.is_empty())
        && let Err(err) = write_details(dir, &said)
    {
        out.note(format!(
            "warning: the make of the devices is not saved: {err}"
        ));
    }
    let fit = match dir {
        Some(dir) if args.fit && summary.is_some() => match export::write_fit(dir, None) {
            Ok(written) => Some(written.path),
            // The session is saved: `takeapull export` can try again.
            Err(err) => {
                out.note(format!("warning: no FIT file: {err:#}"));
                None
            }
        },
        _ => None,
    };
    print_summary(
        &out,
        args.output.json,
        summary.as_ref(),
        &stored,
        fit.as_deref(),
    );
    let is_lost = summary.is_some() && dir.is_none();
    let lost = is_lost.then(|| Err(anyhow!("not all of the ride is saved")));
    out.exit(stopped, signals.from_outside(), lost).await
}

/// What there is on the disk of a ride that is over.
struct Stored {
    dir: Option<PathBuf>,
    /// All of it, with its end.
    is_whole: bool,
    /// So many seconds of a part. `None`: nobody can tell.
    part_s: Option<u32>,
}

impl Stored {
    /// `sink`: the recorder. `None` if the disk did not answer: then it is not
    /// asked again.
    fn of(sink: Option<Recorder>, dir: Option<PathBuf>) -> Self {
        let has_answered = sink.is_some();
        let is_whole = sink.is_some_and(|own| !own.into_parts().1);
        let part = dir.as_ref().filter(|_| has_answered && !is_whole);
        let part = part.and_then(|own| read_session(own).ok());
        Self {
            dir,
            is_whole,
            part_s: part.map(|own| own.samples.len() as u32),
        }
    }

    /// Where it is, if all of it is there.
    fn whole(&self) -> Option<&Path> {
        self.dir.as_deref().filter(|_| self.is_whole)
    }

    fn seconds(&self, elapsed_s: Option<u32>) -> Option<u32> {
        match &self.dir {
            None => Some(0),
            Some(_) if self.is_whole => elapsed_s,
            Some(_) => self.part_s,
        }
    }

    fn text(&self, elapsed_s: Option<u32>) -> String {
        let Some(dir) = self.dir.as_ref().map(|own| own.display()) else {
            return "This ride is not saved.".into();
        };
        let all = elapsed_s.unwrap_or(0);
        match self.part_s {
            _ if self.is_whole => format!("Session saved in {dir}"),
            Some(part) if part < all => format!(
                "Only the first {} of {} are saved in {dir}; the rest is missing.",
                clock(part),
                clock(all)
            ),
            Some(_) => format!("Every second is saved in {dir}, but not how the ride ended."),
            None => format!("Nobody can tell how much of this ride is saved in {dir}"),
        }
    }
}

/// What is known of the trainer after a ride whose engine failed.
fn cut_off(released: Result<(), ShutdownError>) -> String {
    let trainer = released.map_or_else(|own| own.to_string(), |()| "the trainer has let go".into());
    format!("the ride was cut off; {trainer}")
}

/// The FTP to ride at: from the command line, else from the settings.
fn ftp(args: &RideArgs, settings: &Settings) -> anyhow::Result<u32> {
    match args.ftp.or(settings.ftp_w) {
        Some(0) => bail!("FTP must be above 0"),
        Some(ftp) => Ok(ftp),
        None => bail!("no FTP: pass --ftp, or set it once with `takeapull config set ftp <watts>`"),
    }
}

/// The plan to ride, once the arguments and the workout agree. The checks
/// are the ride runner's; here they are worded as the flags to change.
fn plan(args: &RideArgs, ftp: u32, workout: Workout) -> anyhow::Result<RidePlan> {
    if !(args.speed.is_finite() && args.speed > 0.0) {
        bail!("--speed must be above 0");
    }
    RidePlan::new(workout, ftp, args.intensity, args.max_watts).map_err(|err| match err {
        PlanError::Intensity => {
            anyhow!("--intensity must be from {MIN_INTENSITY_PCT} to {MAX_INTENSITY_PCT} %")
        }
        PlanError::Workout(e) => anyhow!("{} is not a workout to ride: {e}", args.workout),
        PlanError::AboveCap { .. } => anyhow!("{err}; pass --max-watts to raise it"),
        PlanError::Ftp => anyhow!("{err}"),
    })
}

// ---- devices ------------------------------------------------------------

/// The simulated trainer and heart-rate sensor. No real device is touched.
fn simulator(args: &RideArgs, ftp: u32, kept: Kept) -> Connections {
    note(format!(
        "Simulated trainer and heart-rate sensor, seed {}.",
        args.seed
    ));
    let config = SimConfig {
        seed: args.seed,
        ftp_w: ftp,
        script: args.sim_drop.clone(),
        rr_intervals: true,
        ..SimConfig::default()
    };
    let known = Known {
        trainer: Some(config.trainer_identity.clone()),
        heart_rate: Some(config.heart_rate_identity.clone()),
    };
    Connections::simulator_after(vec![config], known, kept).0
}

/// The devices named on the command line, else the remembered ones; `None`
/// for the simulator.
fn choose_devices(args: &RideArgs, settings: &Settings) -> anyhow::Result<Option<DeviceChoice>> {
    if args.sim {
        return Ok(None);
    }
    let pick = |named: &Option<String>, known: &Option<KnownDevice>| {
        named.as_ref().map(Wanted::named).or_else(|| {
            known
                .as_ref()
                .map(|device| Wanted::remembered(&device.id, device.name.clone()))
        })
    };
    let Some(trainer) = pick(&args.trainer, &settings.trainer) else {
        bail!(
            "no trainer: pass --trainer, or --sim for the simulator; a trainer that connects \
             once is remembered"
        );
    };
    let heart_rate = if args.no_hr {
        None
    } else {
        pick(&args.hr, &settings.heart_rate)
    };
    Ok(Some(DeviceChoice {
        trainer,
        heart_rate,
        scan: Duration::from_secs(args.scan_seconds),
    }))
}

/// `DEVICE:AT:SECONDS`, as a disconnect of the simulated device.
fn parse_sim_drop(text: &str) -> Result<Scripted, String> {
    let usage = || format!("{text:?} is not DEVICE:AT:SECONDS, as in trainer:60:10");
    let mut parts = text.split(':');
    let (Some(device), Some(at), Some(seconds), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(usage());
    };
    let device = match device.trim() {
        "trainer" => SimDevice::Trainer,
        "hr" => SimDevice::HeartRate,
        _ => return Err(format!("{device:?} is not a device: trainer or hr")),
    };
    let secs = |s: &str| {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(Duration::from_secs_f64)
            .ok_or_else(usage)
    };
    Ok(Scripted {
        at: secs(at)?,
        fault: Fault::Disconnect {
            device,
            duration: secs(seconds)?,
        },
    })
}

/// Remembers the real devices as long as there are connections, beside the
/// ride: nobody who ends it waits until the settings are written.
async fn keep(store: Store, mut state: watch::Receiver<State>) {
    let mut kept = Known::default();
    while state.changed().await.is_ok() {
        let state = state.borrow_and_update().clone();
        block_in_place(|| remember(&store, &state, &mut kept));
    }
}

/// Keeps every real device that has connected in the settings, so that the
/// next ride finds it without being told: once, and again when it comes back
/// under a new id. `kept` is what is there already.
fn remember(store: &Store, state: &State, kept: &mut Known) {
    for (sensor, kept) in [
        (Sensor::Trainer, &mut kept.trainer),
        (Sensor::HeartRate, &mut kept.heart_rate),
    ] {
        let now = state.sensor(sensor);
        let Some(device) = now.device.as_ref().filter(|own| {
            // Until then it can be one that was only named.
            now.link == LinkState::Connected && kept.as_ref() != Some(own)
        }) else {
            continue;
        };
        *kept = Some(device.clone());
        let device = KnownDevice::new(device.id.clone(), device.name.clone());
        if let Err(err) = store.remember_device(sensor, device) {
            note(format!(
                "warning: cannot remember the {}: {err}",
                sensor_text(sensor)
            ));
        }
    }
}

/// Waits until the trainer has given control back and every device is
/// disconnected. Only Ctrl-C gives up waiting: a system that ends the program
/// asks more than once. `devices`: those of a ride that is over, which say
/// their make before that.
async fn shut_down(
    devices: Option<Closing>,
    connections: Connections,
    real: bool,
    out: &RideOutput,
) -> (Vec<(Sensor, Details)>, anyhow::Result<()>) {
    if real {
        out.note("Stopping and releasing the trainer...");
    }
    let mut said = Vec::new();
    let closing = async {
        let mut released = Ok(());
        if let Some(devices) = devices {
            (said, released) = devices.told().await;
        }
        connections.close().await.and(released)
    };
    let closed = tokio::select! {
        closed = closing => closed.map_err(Into::into),
        _ = tokio::signal::ctrl_c() => Err(anyhow!(
            "interrupted while releasing the trainer; stop pedalling, it lets go once the link \
             closes"
        )),
    };
    if real && closed.is_ok() {
        out.note("Disconnected.");
    }
    (said, closed)
}

// ---- commands -----------------------------------------------------------

/// Lines typed on stdin. A plain thread, so that a read still waiting when
/// the ride is over does not hold the program open.
fn stdin_lines() -> mpsc::UnboundedReceiver<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

/// The commands in one line: one a character, blanks ignored; `+++`
/// raises the intensity by 3 %.
fn parse_commands(line: &str) -> Vec<Result<UserCommand, char>> {
    line.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c.to_ascii_lowercase() {
            'p' => Ok(UserCommand::TogglePause),
            's' => Ok(UserCommand::SkipStep),
            '+' | '=' => Ok(UserCommand::IntensityUp),
            '-' | '_' => Ok(UserCommand::IntensityDown),
            'q' => Ok(UserCommand::End),
            other => Err(other),
        })
        .collect()
}

// ---- output ---------------------------------------------------------------

/// One line of the report.
#[derive(Debug, PartialEq)]
enum Rendered {
    Text(String),
    Json(Value),
}

/// Prints the engine's events: a line a second, and a line for anything
/// else that happens.
struct Printer {
    json: bool,
    /// Role of each step.
    roles: Vec<&'static str>,
    durations: Vec<u32>,
    /// Cadence each step asks for, in rpm: low and high.
    cadences: Vec<Option<(u32, u32)>>,
    /// The last status of the trainer and of the heart-rate sensor.
    statuses: [Option<Status>; 2],
}

impl Printer {
    fn new(workout: &Workout, json: bool) -> Self {
        Self {
            json,
            roles: workout.steps.iter().map(|s| s.role.as_str()).collect(),
            durations: workout.steps.iter().map(|s| s.duration_s).collect(),
            cadences: workout
                .steps
                .iter()
                .map(|s| s.cadence_low.zip(s.cadence_high))
                .collect(),
            statuses: [None; 2],
        }
    }

    fn status(&mut self, sensor: Sensor) -> &mut Option<Status> {
        match sensor {
            Sensor::Trainer => &mut self.statuses[0],
            Sensor::HeartRate => &mut self.statuses[1],
        }
    }

    fn header(&self, out: &RideOutput) {
        if !self.json {
            out.line(format!(
                "{:>7}  {:<14}  {:>14}  {:>6}  {:>7}  {:>7}  state",
                "time", "step", "target", "3 s", "cadence", "hr"
            ));
        }
    }

    /// The cadence the step asks for, if any.
    fn cadence(&self, index: Option<u32>) -> Option<(u32, u32)> {
        self.cadences.get(index? as usize).copied().flatten()
    }

    fn step_label(&self, index: Option<u32>) -> String {
        match index {
            Some(i) => format!(
                "{}/{} {}",
                i + 1,
                self.roles.len(),
                self.roles.get(i as usize).copied().unwrap_or("")
            ),
            None => "-".into(),
        }
    }

    fn event(&mut self, out: &RideOutput, event: &EngineEvent) {
        match self.render(event) {
            Some(Rendered::Text(text)) => out.line(text),
            Some(Rendered::Json(value)) => out.json(&value),
            None => {}
        }
    }

    /// The line for an event, if it has one. The engine says when it
    /// happened: nothing here keeps time.
    fn render(&mut self, event: &EngineEvent) -> Option<Rendered> {
        match event.kind {
            EventKind::DeviceStatus { sensor, status } => *self.status(sensor) = Some(status),
            // A lost link was said once already, as the device's status.
            EventKind::SensorDropped { sensor }
                if !self.json
                    && matches!(
                        *self.status(sensor),
                        Some(Status::Lost | Status::Reconnecting)
                    ) =>
            {
                return None;
            }
            _ => {}
        }
        if let EventKind::Second {
            sample,
            power_3s_w,
            state,
        } = &event.kind
        {
            let cadence = self.cadence(sample.step_index);
            if self.json {
                return Some(Rendered::Json(json!({
                    "type": "second",
                    "t_s": sample.t_s,
                    "step": sample.step_index,
                    "target_w": sample.target_power_w,
                    "target_cadence_low_rpm": cadence.map(|c| c.0),
                    "target_cadence_high_rpm": cadence.map(|c| c.1),
                    "power_w": sample.power_w,
                    "power_3s_w": power_3s_w.map(|w| (w * 10.0).round() / 10.0),
                    "cadence_rpm": sample.cadence_rpm,
                    "hr_bpm": sample.hr_bpm,
                    "speed_kph": sample.speed_kph,
                    "paused": sample.paused,
                    "erg_on": sample.erg_on,
                    "state": state_text(*state),
                })));
            }
            let watts = |w: Option<f64>| w.map_or("-".into(), |w| format!("{w:.0} W"));
            // What is asked: power, and cadence when the step asks for one.
            let mut target = watts(sample.target_power_w.map(f64::from));
            match cadence {
                Some((low, high)) if low == high => target.push_str(&format!(" @ {low}")),
                Some((low, high)) => target.push_str(&format!(" @ {low}–{high}")),
                None => {}
            }
            return Some(Rendered::Text(format!(
                "{:>7}  {:<14}  {:>14}  {:>6}  {:>7}  {:>7}  {}",
                clock(sample.t_s),
                self.step_label(sample.step_index),
                target,
                watts(*power_3s_w),
                sample
                    .cadence_rpm
                    .map_or("-".into(), |c| format!("{c:.0} rpm")),
                sample.hr_bpm.map_or("-".into(), |h| format!("{h} bpm")),
                state_text(*state),
            )));
        }
        let (key, text, fields) = self.describe(&event.kind)?;
        if self.json {
            let mut value = json!({"type": "event", "t_s": event.t_s, "event": key});
            if let (Value::Object(map), Value::Object(fields)) = (&mut value, fields) {
                map.extend(fields);
            }
            Some(Rendered::Json(value))
        } else {
            let time = event.t_s.map_or("-".into(), clock);
            Some(Rendered::Text(format!("{time:>7}  {text}")))
        }
    }

    /// A key, a line of text and JSON fields for an event other than a
    /// second; `None` for the end, which the summary reports.
    fn describe(&self, event: &EventKind) -> Option<(&'static str, String, Value)> {
        Some(match event {
            EventKind::Started => ("started", "started".into(), json!({})),
            EventKind::StepStarted { index } => (
                "step",
                format!(
                    "step {}, {}",
                    self.step_label(Some(*index as u32)),
                    clock(self.durations.get(*index).copied().unwrap_or(0))
                ),
                json!({"step": index}),
            ),
            EventKind::Paused { cause } => (
                "pause",
                format!("paused: {}", cause_text(cause.as_str())),
                json!({"cause": cause.as_str()}),
            ),
            EventKind::Resumed { cause, paused_s } => (
                "resume",
                format!("resumed after {}", clock(*paused_s)),
                json!({"cause": cause.as_str(), "paused_s": paused_s}),
            ),
            EventKind::CommandRefused { command, reason } => (
                "command_refused",
                match reason {
                    CommandRefusal::TrainerLost => {
                        "trainer lost: waiting for it to come back; s skips a step, q ends the \
                         ride"
                            .into()
                    }
                },
                json!({
                    "command": format!("{command:?}"),
                    "reason": match reason {
                        CommandRefusal::TrainerLost => "trainer_lost",
                    },
                }),
            ),
            EventKind::StepSkipped { from, to } => (
                "step_skip",
                format!("skipped step {}", from + 1),
                json!({"from": from, "to": to}),
            ),
            EventKind::IntensityChanged { from_pct, to_pct } => (
                "intensity_change",
                format!("intensity {to_pct} %"),
                json!({"from_pct": from_pct, "to_pct": to_pct}),
            ),
            EventKind::TargetClamped {
                requested_w,
                applied_w,
            } => (
                "target_clamp",
                format!("target {requested_w} W held at {applied_w} W"),
                json!({"requested_w": requested_w, "applied_w": applied_w}),
            ),
            EventKind::ErgOff => ("erg_off", "ERG off".into(), json!({})),
            EventKind::ErgOn { target_w } => (
                "erg_on",
                format!("ERG on at {target_w} W"),
                json!({"target_w": target_w}),
            ),
            EventKind::ErgStall {
                target_w,
                cadence_rpm,
            } => (
                "erg_stall",
                format!("stall: {cadence_rpm:.0} rpm under {target_w} W; pedal faster"),
                json!({"target_w": target_w, "cadence_rpm": cadence_rpm}),
            ),
            EventKind::SensorDropped { sensor } => (
                "sensor_drop",
                format!("{} lost", sensor_text(*sensor)),
                json!({"sensor": sensor.as_str()}),
            ),
            EventKind::SensorReconnected { sensor, dropped_s } => (
                "sensor_reconnect",
                format!("{} back after {}", sensor_text(*sensor), clock(*dropped_s)),
                json!({"sensor": sensor.as_str(), "dropped_s": dropped_s}),
            ),
            EventKind::DeviceStatus { sensor, status } => (
                "device_status",
                format!("{}: {}", sensor_text(*sensor), status_text(*status)),
                json!({"sensor": sensor.as_str(), "status": status_key(*status)}),
            ),
            EventKind::DeviceRefused {
                sensor,
                request,
                reason,
            } => (
                "device_refused",
                refusal_text(*sensor, *request, *reason),
                json!({
                    "sensor": sensor.as_str(),
                    "request": format!("{request:?}"),
                    "reason": format!("{reason:?}"),
                }),
            ),
            EventKind::DeviceNotice { notice } => (
                "device_notice",
                format!("trainer: {notice:?}"),
                json!({"notice": format!("{notice:?}")}),
            ),
            EventKind::RecorderFailed { error } => (
                "recorder_failed",
                format!("warning: cannot record: {error}"),
                json!({"error": error}),
            ),
            EventKind::Second { .. } | EventKind::Finished { .. } => return None,
        })
    }
}

fn state_text(state: RideState) -> String {
    match state {
        RideState::Paused(cause) => format!("paused ({})", cause_text(cause.as_str())),
        RideState::Finished(reason) => format!("finished ({reason})"),
        other => other.key().into(),
    }
}

fn cause_text(cause: &str) -> &str {
    match cause {
        "no_pedaling" => "not pedalling",
        "trainer_lost" => "trainer lost",
        other => other,
    }
}

/// A device that did not answer may have done what it was asked, or go on with
/// what it did before.
fn refusal_text(sensor: Sensor, request: Request, reason: Refusal) -> String {
    let is_target = matches!(request, Request::Command(Command::SetTargetPower { .. }));
    let silent = reason == Refusal::NoResponse;
    let holds = match silent {
        true => "; it may still hold the last target, and is asked again now and then",
        false => "; it does not hold the target, and is asked again now and then",
    };
    let device = sensor_text(sensor);
    let said = match silent {
        true => format!("{device} does not answer {request:?}"),
        false => format!("{device} refused {request:?}: {reason:?}"),
    };
    said + if is_target { holds } else { "" }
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
        Status::InControl => "in_control",
        other => status_text(other),
    }
}

fn print_summary(
    out: &RideOutput,
    json: bool,
    summary: Option<&RideSummary>,
    stored: &Stored,
    fit: Option<&Path>,
) {
    let Some(RideSummary {
        session,
        metrics,
        session_summary,
    }) = summary
    else {
        if json {
            return out.json(&json!({"type": "summary", "recorded": false}));
        }
        out.line("");
        return out.line("The ride ended before the first pedal stroke: nothing was recorded.");
    };
    let round = |v: Option<f64>, places: i32| {
        let f = 10f64.powi(places);
        v.map(|v| (v * f).round() / f)
    };
    if json {
        return out.json(&json!({
            "type": "summary",
            "recorded": true,
            "end_reason": session.end_reason.map(|r| r.as_str()),
            "completed": session.completed,
            "completion_fraction": round(session.completion_fraction, 3),
            "elapsed_s": session.elapsed_s,
            "riding_s": metrics.riding_s,
            "pedaling_s": session.pedaling_s,
            "pause_count": session.pause_count,
            "pause_total_s": session.pause_total_s,
            "skipped_step_count": session.skipped_step_count,
            "intensity_change_count": session.intensity_change_count,
            "erg_stall_count": session.erg_stall_count,
            "sensor_drop_count": session.sensor_drop_count,
            "average_power_w": round(metrics.average_power_w, 1),
            "max_power_w": metrics.max_power_w,
            "weighted_power_w": round(metrics.weighted_power_w, 1),
            "intensity": round(metrics.intensity, 3),
            "load": round(metrics.load, 1),
            "work_kj": round(Some(metrics.work_kj), 1),
            "average_hr_bpm": round(metrics.average_hr_bpm, 1),
            "max_hr_bpm": metrics.max_hr_bpm,
            "average_cadence_rpm": round(metrics.average_cadence_rpm, 1),
            "steps": session_summary.steps.iter().map(step_json).collect::<Vec<_>>(),
            "session_dir": stored.dir.as_ref().map(|own| own.display().to_string()),
            "saved_s": stored.seconds(session.elapsed_s),
            "fit_file": fit,
        }));
    }
    let watts = |w: Option<f64>| w.map_or("-".into(), |w| format!("{w:.0} W"));
    let reason = session.end_reason.map_or("-", |r| r.as_str());
    out.line("");
    out.line(format!("Summary ({reason}):"));
    out.line(format!(
        "  time        {} ({} riding, {} paused in {} pauses)",
        clock(session.elapsed_s.unwrap_or(0)),
        clock(metrics.riding_s),
        clock(session.pause_total_s.unwrap_or(0)),
        session.pause_count.unwrap_or(0)
    ));
    if let Some(fraction) = session.completion_fraction {
        out.line(format!(
            "  completed   {:.0} % of the planned work, {} steps skipped",
            fraction * 100.0,
            session.skipped_step_count.unwrap_or(0)
        ));
    }
    out.line(format!(
        "  power       average {}, max {}, weighted {}",
        watts(metrics.average_power_w),
        watts(metrics.max_power_w),
        watts(metrics.weighted_power_w)
    ));
    out.line(format!(
        "  intensity   {}, load {}, work {:.0} kJ",
        metrics.intensity.map_or("-".into(), |i| format!("{i:.2}")),
        metrics.load.map_or("-".into(), |l| format!("{l:.0}")),
        metrics.work_kj
    ));
    out.line(format!(
        "  heart rate  average {}, max {}",
        metrics
            .average_hr_bpm
            .map_or("-".into(), |h| format!("{h:.0} bpm")),
        metrics
            .max_hr_bpm
            .map_or("-".into(), |h| format!("{h:.0} bpm"))
    ));
    out.line(format!(
        "  cadence     average {}",
        metrics
            .average_cadence_rpm
            .map_or("-".into(), |c| format!("{c:.0} rpm"))
    ));
    for line in step_lines(&session_summary.steps) {
        out.line(line);
    }
    out.line(stored.text(session.elapsed_s));
    if let Some(fit) = fit {
        out.line(format!("FIT file saved as {}", fit.display()));
    }
}

/// How each step went, as a table: one line a step played. The figures are
/// the per-step results of the session's summary; nothing is computed here.
fn step_lines(steps: &[StepResult]) -> Vec<String> {
    if steps.is_empty() {
        return Vec::new();
    }
    let watts = |w: Option<f64>| w.map_or("-".into(), |w| format!("{w:.0} W"));
    let whole = |v: Option<f64>| v.map_or("-".into(), |v| format!("{v:.0}"));
    let mut lines = vec![
        "Steps:".to_owned(),
        format!(
            "  {:>4}  {:>7}  {:>6}  {:>6}  {:>6}  {:>7}  {:>6}  {:>7}",
            "step", "time", "target", "power", "error", "in band", "hr end", "cadence"
        ),
    ];
    for step in steps {
        lines.push(format!(
            "  {:>4}  {:>7}  {:>6}  {:>6}  {:>6}  {:>7}  {:>6}  {:>7}",
            step.step_index.map_or("-".into(), |i| (i + 1).to_string()),
            clock(step.riding_s),
            watts(step.target_w.average()),
            watts(step.power_w.average()),
            watts(step.mean_abs_error_w()),
            step.in_band_share()
                .map_or("-".into(), |s| format!("{:.0} %", s * 100.0)),
            step.end_hr_bpm.map_or("-".into(), |h| h.to_string()),
            whole(step.cadence_rpm.average()),
        ));
    }
    lines
}

/// A per-step result as JSON, with the names of `docs/dataset.md`.
fn step_json(step: &StepResult) -> Value {
    let round = |v: Option<f64>| v.map(|v| (v * 10.0).round() / 10.0);
    json!({
        "step": step.step_index,
        "start_s": step.start_s,
        "elapsed_s": step.elapsed_s,
        "riding_s": step.riding_s,
        "target_w": round(step.target_w.average()),
        "average_power_w": round(step.power_w.average()),
        "mean_abs_error_w": round(step.mean_abs_error_w()),
        "in_band_share": step.in_band_share().map(|s| (s * 1000.0).round() / 1000.0),
        "end_hr_bpm": step.end_hr_bpm,
        "average_cadence_rpm": round(step.cadence_rpm.average()),
    })
}

#[cfg(test)]
mod tests {
    use takeapull_core::session::MemorySink;
    use takeapull_core::workout::{Origin, Step, StepRole, TargetKind};
    use takeapull_ride::Ride;
    use takeapull_ride::in_memory::{InMemory, by_the_clock};

    use super::*;

    #[test]
    fn step_results_are_printed_as_they_are() {
        use takeapull_core::session::{Sample, step_results};
        let row = |t_s, step, target: Option<u16>, power| Sample {
            t_s,
            step_index: Some(step),
            target_power_w: target,
            power_w: Some(power),
            hr_bpm: Some(120 + t_s as u16),
            cadence_rpm: Some(88.4),
            ..Sample::default()
        };
        let rows = [
            row(0, 0, Some(200), 200),
            row(1, 0, Some(200), 220),
            row(2, 1, None, 150),
        ];
        let steps = step_results(&rows);
        let lines = step_lines(&steps);
        assert_eq!(lines.len(), 4);
        // 3-second power 200 and 210 W against 200 W: 5 W out on average,
        // and both inside the 10 W band.
        let cells: Vec<&str> = lines[2].split_whitespace().collect();
        assert_eq!(
            cells,
            [
                "1", "0:02", "200", "W", "210", "W", "5", "W", "100", "%", "121", "88"
            ]
        );
        // A step without a target has nothing to be judged against.
        let cells: Vec<&str> = lines[3].split_whitespace().collect();
        assert_eq!(cells, ["2", "0:01", "-", "150", "W", "-", "-", "122", "88"]);
        let json = step_json(&steps[0]);
        assert_eq!(json["step"], 0);
        assert_eq!(json["target_w"], 200.0);
        assert_eq!(json["average_power_w"], 210.0);
        assert_eq!(json["mean_abs_error_w"], 5.0);
        assert_eq!(json["in_band_share"], 1.0);
        assert_eq!(json["end_hr_bpm"], 121);
        assert_eq!(step_json(&steps[1])["target_w"], Value::Null);
        assert!(step_lines(&[]).is_empty());
    }

    #[test]
    fn commands_are_one_a_character() {
        assert_eq!(
            parse_commands(" p+ +-s q"),
            [
                Ok(UserCommand::TogglePause),
                Ok(UserCommand::IntensityUp),
                Ok(UserCommand::IntensityUp),
                Ok(UserCommand::IntensityDown),
                Ok(UserCommand::SkipStep),
                Ok(UserCommand::End),
            ]
        );
        assert_eq!(parse_commands("P"), [Ok(UserCommand::TogglePause)]);
        assert_eq!(parse_commands("x"), [Err('x')]);
        assert!(parse_commands("").is_empty());
    }

    #[derive(clap::Parser)]
    struct Line {
        #[command(flatten)]
        ride: RideArgs,
    }

    fn args(line: &[&str]) -> RideArgs {
        use clap::Parser;
        Line::try_parse_from(std::iter::once("ride").chain(line.iter().copied()))
            .unwrap_or_else(|e| panic!("{e}"))
            .ride
    }

    fn known_device(id: &str) -> KnownDevice {
        KnownDevice::new(id.into(), Some(format!("name of {id}")))
    }

    fn bluetooth(trainer: Wanted, heart_rate: Option<Wanted>) -> Option<DeviceChoice> {
        Some(DeviceChoice {
            trainer,
            heart_rate,
            scan: Duration::from_secs(10),
        })
    }

    #[test]
    fn ftp_comes_from_the_line_then_the_settings() {
        let mut settings = Settings::default();
        let err = ftp(&args(&["w.zwo", "--sim"]), &settings).unwrap_err();
        assert!(err.to_string().contains("config set ftp"), "{err}");
        assert_eq!(
            ftp(&args(&["w.zwo", "--ftp", "240"]), &settings).unwrap(),
            240
        );
        settings.ftp_w = Some(250);
        assert_eq!(ftp(&args(&["w.zwo", "--sim"]), &settings).unwrap(), 250);
        assert_eq!(
            ftp(&args(&["w.zwo", "--ftp", "240"]), &settings).unwrap(),
            240
        );
        assert!(ftp(&args(&["w.zwo", "--ftp", "0"]), &settings).is_err());
    }

    #[test]
    fn devices_default_to_the_remembered_ones() {
        let remembered = |id: &str| Wanted::remembered(id, Some(format!("name of {id}")));
        let none = Settings::default();
        let err = choose_devices(&args(&["w.zwo"]), &none).unwrap_err();
        assert!(err.to_string().contains("--trainer"), "{err}");

        let settings = Settings {
            trainer: Some(known_device("t-id")),
            heart_rate: Some(known_device("hr-id")),
            ..Settings::default()
        };
        assert_eq!(
            choose_devices(&args(&["w.zwo"]), &settings).unwrap(),
            bluetooth(remembered("t-id"), Some(remembered("hr-id")))
        );
        assert_eq!(
            choose_devices(
                &args(&["w.zwo", "--trainer", "T2", "--hr", "H1"]),
                &settings
            )
            .unwrap(),
            bluetooth(Wanted::named("T2"), Some(Wanted::named("H1")))
        );
        assert_eq!(
            choose_devices(&args(&["w.zwo", "--no-hr"]), &settings).unwrap(),
            bluetooth(remembered("t-id"), None)
        );
        assert_eq!(
            choose_devices(&args(&["w.zwo", "--scan-seconds", "3"]), &settings).unwrap(),
            Some(DeviceChoice {
                trainer: remembered("t-id"),
                heart_rate: Some(remembered("hr-id")),
                scan: Duration::from_secs(3),
            })
        );
        // A sensor alone is not enough.
        let err = choose_devices(&args(&["w.zwo", "--hr", "H1"]), &none).unwrap_err();
        assert!(err.to_string().contains("no trainer"), "{err}");
        // The simulator never looks for real devices.
        assert_eq!(
            choose_devices(&args(&["w.zwo", "--sim"]), &settings).unwrap(),
            None
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_is_kept_once_it_has_connected_and_again_under_a_new_id() {
        let dir = std::env::temp_dir().join(format!("takeapull-known-{}", std::process::id()));
        let store = Store::open(&dir).unwrap();
        let rider = SimConfig::default();
        let trainer = Some(rider.trainer_identity.clone());
        let heart_rate = Some(rider.heart_rate_identity.clone());
        let known = Known {
            trainer: trainer.clone(),
            heart_rate,
        };
        let (connections, _) = Connections::simulator(vec![rider], known);
        let mut state = connections.state();
        let connected = |s: &State| {
            s.trainer.link == LinkState::Connected && s.heart_rate.link == LinkState::Connected
        };
        let before = state.borrow().clone();
        let after = state.wait_for(connected).await.unwrap().clone();

        let mut kept = Known::default();
        remember(&store, &before, &mut kept);
        assert_eq!(store.settings().unwrap().trainer, None);
        remember(&store, &after, &mut kept);
        assert_eq!(kept.trainer, trainer);
        let id = |settings: Settings| settings.trainer.map(|own| own.id);
        assert_eq!(id(store.settings().unwrap()), trainer.map(|own| own.id));
        assert!(store.settings().unwrap().heart_rate.is_some());

        let mut back = after.clone();
        back.trainer.device.as_mut().unwrap().id = "new".into();
        remember(&store, &back, &mut kept);
        assert_eq!(id(store.settings().unwrap()), Some("new".into()));
        // Not written over and over: what another program sets meanwhile stays.
        let other = known_device("other");
        store.remember_device(Sensor::Trainer, other).unwrap();
        remember(&store, &back, &mut kept);
        assert_eq!(id(store.settings().unwrap()), Some("other".into()));
        connections.close().await.unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// How long the end of a link blocks its thread on Windows.
    const BLOCKS: Duration = Duration::from_secs(30);

    /// A ride as the program runs one on real devices, and the trainer holds
    /// its target. Call it inside the runtime.
    fn ride_on(devices: &InMemory) -> (Connections, Ride<MemorySink>) {
        let connections = devices.connections();
        devices.wait_for_both();
        let mut workout = Workout::new(Origin::UserCreated);
        workout.push(Step::steady(StepRole::Work, 600, TargetKind::PctFtp, 80.0));
        let plan = RidePlan::new(workout, 250, 100, DEFAULT_MAX_TARGET_W).unwrap();
        let ride = connections.ride(plan, MemorySink::default()).unwrap();
        ride.commands.send(UserCommand::Start).unwrap();
        let begun = Instant::now();
        while !devices.holds() {
            assert!(begun.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(10));
        }
        // It has answered.
        std::thread::sleep(Duration::from_millis(200));
        (connections, ride)
    }

    /// The link to `lost` drops, and then blocks its thread.
    fn ride_beside_a_link_that_blocks(lost: Sensor, other: Sensor) {
        let devices = InMemory::start(BLOCKS);
        let runtime = crate::runtime().unwrap();
        let here = runtime.enter();
        let (connections, ride) = ride_on(&devices);
        let state = connections.state();
        devices.lose(lost, &state);
        // Nobody knows from here on.
        assert_eq!(state.borrow().trainer.unsure, lost == Sensor::Trainer);
        devices.loses_nothing(other, Duration::from_secs(3));

        // The end waits for the trainer, and for no link.
        let begun = Instant::now();
        ride.commands.send(UserCommand::End).unwrap();
        let ended = runtime.block_on(ride.end()).unwrap();
        let out = RideOutput::silent();
        let closing = shut_down(Some(ended.devices), connections, false, &out);
        let (said, closed) = runtime.block_on(closing);
        // Its make is asked for once it has let go.
        assert_eq!(said.is_empty(), lost == Sensor::Trainer);
        assert_eq!(closed.is_ok(), lost == Sensor::HeartRate, "{closed:?}");
        assert_eq!(devices.holds(), lost == Sensor::Trainer);
        drop(here);
        drop(runtime);
        assert!(begun.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_trainer_that_answers_no_more_is_ridden_on_and_the_end_says_so() {
        by_the_clock(ride_on_without_an_answer);
    }

    fn ride_on_without_an_answer() {
        let devices = InMemory::start(BLOCKS);
        let runtime = crate::runtime().unwrap();
        let _here = runtime.enter();
        let (connections, mut ride) = ride_on(&devices);
        devices.fall_silent();
        ride.commands.send(UserCommand::IntensityUp).unwrap();
        // Longer than it may take to answer.
        for sensor in [Sensor::Trainer, Sensor::HeartRate] {
            devices.loses_nothing(sensor, Duration::from_secs(3));
        }
        let state = connections.state().borrow().clone();
        assert_eq!(state.trainer.link, LinkState::Connected);

        let begun = Instant::now();
        ride.commands.send(UserCommand::End).unwrap();
        let mut told = Vec::new();
        while let Some(event) = runtime.block_on(ride.events.recv()) {
            told.push(event.kind);
        }
        let paused = |own: &EventKind| matches!(own, EventKind::Paused { .. });
        let lost = |own: &EventKind| matches!(own, EventKind::SensorDropped { .. });
        let refused = |own: &EventKind| matches!(own, EventKind::DeviceRefused { .. });
        assert!(!told.iter().any(|own| paused(own) || lost(own)), "{told:?}");
        assert_eq!(told.iter().filter(|own| refused(own)).count(), 1);
        let ended = runtime.block_on(ride.end()).unwrap();
        let out = RideOutput::silent();
        let closing = shut_down(Some(ended.devices), connections, false, &out);
        let (said, closed) = runtime.block_on(closing);
        assert!(closed.is_err() && said.is_empty());
        assert!(begun.elapsed() < Duration::from_secs(5));
        let sink = runtime.block_on(ended.recording.wait()).sink.unwrap();
        let rows = sink.recorded().samples.clone();
        assert!(rows.len() >= 6 && rows.iter().all(|own| own.power_w.is_some()));
    }

    #[test]
    fn a_strap_whose_link_blocks_takes_nothing_from_the_trainer() {
        by_the_clock(|| ride_beside_a_link_that_blocks(Sensor::HeartRate, Sensor::Trainer));
    }

    #[test]
    fn a_trainer_whose_link_blocks_takes_nothing_from_the_strap() {
        by_the_clock(|| ride_beside_a_link_that_blocks(Sensor::Trainer, Sensor::HeartRate));
    }

    /// The engine is not there any more, and the trainer is all the same.
    #[test]
    fn a_ride_that_is_cut_off_says_what_is_known_of_the_trainer() {
        for (closed, text) in [
            (Ok(()), "the trainer has let go"),
            (
                Err(ShutdownError::NotReleased),
                "stop pedalling and unplug it",
            ),
        ] {
            let said = cut_off(closed);
            assert!(said.starts_with("the ride was cut off; "), "{said}");
            assert!(said.ends_with(text), "{said}");
        }
    }

    #[test]
    fn device_flags_that_do_not_go_together() {
        use clap::Parser;
        for line in [
            &["ride", "w.zwo", "--sim", "--trainer", "T2"][..],
            &["ride", "w.zwo", "--sim", "--hr", "H1"],
            &["ride", "w.zwo", "--sim", "--no-hr"],
            &["ride", "w.zwo", "--hr", "H1", "--no-hr"],
        ] {
            assert!(Line::try_parse_from(line).is_err(), "{line:?}");
        }
    }

    #[test]
    fn a_plan_is_refused_in_terms_of_the_flags() {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.push(Step::steady(StepRole::Work, 60, TargetKind::PctFtp, 105.0));
        let line = |extra: &[&str]| {
            let mut line = vec!["w.zwo", "--sim"];
            line.extend_from_slice(extra);
            args(&line)
        };
        let plan = |extra: &[&str]| plan(&line(extra), 250, workout.clone());
        assert_eq!(plan(&[]).unwrap().max_target_w(), 400);
        let err = plan(&["--max-watts", "200"]).unwrap_err().to_string();
        assert!(
            err.contains("263 W") && err.contains("pass --max-watts"),
            "{err}"
        );
        let err = plan(&["--intensity", "200"]).unwrap_err().to_string();
        assert!(
            err.contains("--intensity must be from 50 to 150 %"),
            "{err}"
        );
        let err = plan(&["--speed", "0"]).unwrap_err().to_string();
        assert!(err.contains("--speed"), "{err}");
        let empty = Workout::new(Origin::UserCreated);
        let err = super::plan(&line(&[]), 250, empty).unwrap_err().to_string();
        assert!(err.contains("w.zwo is not a workout to ride"), "{err}");
    }

    #[test]
    fn a_lost_link_is_said_once_and_a_refused_resume_says_why() {
        let workout = Workout::new(takeapull_core::workout::Origin::UserCreated);
        let at = |kind| EngineEvent {
            t_s: Some(101),
            kind,
        };
        let mut printer = Printer::new(&workout, false);
        let text = |printer: &mut Printer, kind| match printer.render(&at(kind)) {
            Some(Rendered::Text(text)) => Some(text),
            Some(Rendered::Json(_)) => panic!("json"),
            None => None,
        };
        let lost = EventKind::DeviceStatus {
            sensor: Sensor::Trainer,
            status: Status::Lost,
        };
        let dropped = EventKind::SensorDropped {
            sensor: Sensor::Trainer,
        };
        assert_eq!(
            text(&mut printer, lost),
            Some("   1:41  trainer: lost".into())
        );
        assert_eq!(text(&mut printer, dropped.clone()), None);
        // A sensor that goes silent with its link up is a drop of its own.
        let connected = EventKind::DeviceStatus {
            sensor: Sensor::HeartRate,
            status: Status::Connected,
        };
        text(&mut printer, connected);
        assert_eq!(
            text(
                &mut printer,
                EventKind::SensorDropped {
                    sensor: Sensor::HeartRate
                }
            ),
            Some("   1:41  heart-rate sensor lost".into())
        );
        let refused = EventKind::CommandRefused {
            command: UserCommand::TogglePause,
            reason: CommandRefusal::TrainerLost,
        };
        let line = text(&mut printer, refused.clone()).unwrap();
        assert!(
            line.contains("trainer lost: waiting for it to come back"),
            "{line}"
        );
        // Scripts still get both events.
        let mut json = Printer::new(&workout, true);
        assert!(json.render(&at(dropped)).is_some());
        assert_eq!(
            json.render(&at(refused)),
            Some(Rendered::Json(json!({
                "type": "event",
                "t_s": 101,
                "event": "command_refused",
                "command": "TogglePause",
                "reason": "trainer_lost"
            })))
        );
    }

    #[test]
    fn a_trainer_that_does_not_answer_has_not_refused() {
        let text = |request, reason| refusal_text(Sensor::Trainer, request, reason);
        let target = Request::Command(Command::SetTargetPower { watts: 120 });
        assert_eq!(
            text(target, Refusal::NoResponse),
            "trainer does not answer Command(SetTargetPower { watts: 120 }); it may still hold \
             the last target, and is asked again now and then"
        );
        assert_eq!(
            text(target, Refusal::InvalidParameter),
            "trainer refused Command(SetTargetPower { watts: 120 }): InvalidParameter; it does \
             not hold the target, and is asked again now and then"
        );
        assert_eq!(
            text(Request::TakeControl, Refusal::NoResponse),
            "trainer does not answer TakeControl"
        );
        assert_eq!(
            text(Request::TakeControl, Refusal::NotPermitted),
            "trainer refused TakeControl: NotPermitted"
        );
    }

    #[test]
    fn a_simulated_drop_is_parsed() {
        assert_eq!(
            parse_sim_drop("trainer:60:10.5"),
            Ok(Scripted {
                at: Duration::from_secs(60),
                fault: Fault::Disconnect {
                    device: SimDevice::Trainer,
                    duration: Duration::from_secs_f64(10.5),
                },
            })
        );
        assert!(parse_sim_drop("hr:0:5").is_ok());
        for bad in [
            "trainer:60",
            "bike:60:10",
            "trainer:-1:10",
            "trainer:60:10:1",
        ] {
            assert!(parse_sim_drop(bad).is_err(), "{bad}");
        }
        let line = args(&["w.zwo", "--sim", "--sim-drop", "trainer:60:10"]);
        assert_eq!(line.sim_drop.len(), 1);
    }

    #[test]
    fn the_status_line_shows_the_cadence_a_step_asks_for() {
        use takeapull_core::session::Sample;
        use takeapull_core::workout::{Origin, Step, StepRole, TargetKind};
        let mut workout = Workout::new(Origin::UserCreated);
        workout
            .push(Step::steady(StepRole::Work, 60, TargetKind::PctFtp, 70.0))
            .push(Step::steady(StepRole::Work, 30, TargetKind::PctFtp, 70.0).with_cadence(95, 95))
            .push(Step::steady(StepRole::Work, 30, TargetKind::PctFtp, 70.0).with_cadence(90, 100));
        let second = |step| EngineEvent {
            t_s: Some(0),
            kind: EventKind::Second {
                sample: Sample {
                    step_index: Some(step),
                    target_power_w: Some(175),
                    cadence_rpm: Some(88.0),
                    ..Sample::default()
                },
                power_3s_w: Some(174.0),
                state: RideState::Riding,
            },
        };
        let text = |step| match Printer::new(&workout, false).render(&second(step)) {
            Some(Rendered::Text(text)) => text,
            other => panic!("{other:?}"),
        };
        assert!(text(0).contains("         175 W  "), "{}", text(0));
        assert!(text(1).contains("    175 W @ 95  "), "{}", text(1));
        assert!(text(2).contains("175 W @ 90–100"), "{}", text(2));
        assert!(text(2).contains("88 rpm"), "{}", text(2));
        let Some(Rendered::Json(json)) = Printer::new(&workout, true).render(&second(2)) else {
            panic!("no line");
        };
        assert_eq!(json["target_cadence_low_rpm"], 90);
        assert_eq!(json["target_cadence_high_rpm"], 100);
    }

    #[test]
    fn events_are_printed_with_the_second_the_engine_gives() {
        let workout = Workout::new(takeapull_core::workout::Origin::UserCreated);
        let event = |t_s| EngineEvent {
            t_s,
            kind: EventKind::StepSkipped {
                from: 0,
                to: Some(1),
            },
        };
        let line = |json: bool, t_s| Printer::new(&workout, json).render(&event(t_s));
        assert_eq!(
            line(false, Some(75)),
            Some(Rendered::Text("   1:15  skipped step 1".into()))
        );
        assert_eq!(
            line(false, None),
            Some(Rendered::Text("      -  skipped step 1".into()))
        );
        assert_eq!(
            line(true, Some(75)),
            Some(Rendered::Json(
                json!({"type": "event", "t_s": 75, "event": "step_skip", "from": 0, "to": 1})
            ))
        );
        let Some(Rendered::Json(line)) = line(true, None) else {
            panic!("no line");
        };
        assert_eq!(line["t_s"], Value::Null);
    }
}
