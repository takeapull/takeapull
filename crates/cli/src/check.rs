//! `takeapull check`: three guided minutes that tell whether a trainer works
//! with the app, for a rider who may never have opened a terminal before.
//!
//! The course of the check, its rules and its report are those of
//! `takeapull_ride::check`. Here is what the rider reads and types, and the
//! way of the report to the project. This command sends nothing by itself.
//! After Enter it opens a form in the browser, and the address of the form
//! takes the report to GitHub.

mod screen;
mod send;
mod terminal;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf, absolute};
use std::time::Duration;

use anyhow::{Context, bail};
use chrono::{Datelike, Local};
use clap::Args;
use takeapull_ble::device::{DeviceKind, TraceSender};
use takeapull_ble::gatt::{self, service};
use takeapull_ble::probe::{Bluetooth, ProbeError, ScannedDevice};
use takeapull_core::device::Identity;
use takeapull_ride::awake::{self, Beat, Keeps};
use takeapull_ride::check::form::{Goes, Submission};
use takeapull_ride::check::words::{Outcome, Question, plain};
use takeapull_ride::check::{
    About, Brake, Check, CheckPlan, Emulated, Findings, HOLD_UP, Habit, Judged, LetGo, LogHandle,
    Now, Rhythm, Row, Texts, TypedModel, View, form, judge, words,
};
use takeapull_ride::{BLUETOOTH_READY_TIMEOUT, TraceWriter, VERSION, in_doubt, turns_easily};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::data::DataDirArgs;
use crate::devices;
use crate::output::print_line;
use screen::wrapped;
use terminal::{Canvas, Input, Raw, Signals, has_other_letters, say};

/// How long to listen for trainers.
const LISTEN_FOR: Duration = Duration::from_secs(10);
/// Trainers in a list at most: each has a digit for its key.
const LISTED: usize = 9;
/// Without a canvas: how often the numbers are printed.
const PRINT_EVERY: u64 = 10;
/// A key pressed twice at the question before is not to stop the check. For this
/// long after its start it cannot have asked for anything.
const TYPED_BEFORE: Duration = Duration::from_millis(500);
/// The key that wakes a computer comes this soon after it.
const WAKES_WITHIN: Duration = Duration::from_secs(2);
/// How often the command looks whether the computer slept, and how long it
/// says so.
const BEAT: Duration = Duration::from_millis(500);
const NOTED_FOR: Duration = Duration::from_secs(10);
/// Threads for the trainer and for what is shown.
const WORKERS: usize = 4;
/// How often a question is asked again.
const ASK_AGAIN: u32 = 3;
/// Before a question that was answered in other letters.
const LATIN: &str = "   Please set your keyboard to Latin letters.";
/// The file of the report.
const FILE: &str = "trainer-report";
/// Around it on the screen, where other things stand as well.
const REPORT_BEGINS: &str =
    "   ------------------------ the report begins here ------------------------";
const REPORT_ENDS: &str =
    "   ------------------------- the report ends here -------------------------";

#[derive(Args)]
pub struct CheckArgs {
    /// A power that is easy for you, in watts, from 50 to 110. Without it the
    /// command asks.
    #[arg(long, value_name = "W")]
    easy: Option<u16>,
    /// Write the report to FILE instead of trainer-report.txt in this folder.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
    /// Write what the link to the trainer does to FILE, for finding a fault.
    /// It is not part of the report.
    #[arg(long, value_name = "FILE")]
    trace: Option<PathBuf>,
    /// Check a simulated trainer instead of a real one. Needs no Bluetooth
    /// and no legs.
    #[arg(long)]
    sim: bool,
    /// What the simulated trainer is like: good, never-follows,
    /// not-supported, overshoots, and others.
    #[arg(long, value_name = "KIND", default_value = "good", requires = "sim")]
    like: Habit,
    /// How many times faster than real time the simulated check runs.
    #[arg(long, value_name = "X", default_value_t = 1.0, requires = "sim")]
    speed: f64,
    /// Check nothing: make the row of the table of trainers from a report.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["easy", "out", "trace", "sim"])]
    row: Option<PathBuf>,
    /// The name of the trainer in the row, where the report has another or none.
    #[arg(long, value_name = "NAME", requires = "row")]
    named: Option<String>,
    /// The issue the report came with, as a link in the row.
    #[arg(long, value_name = "URL", requires = "row")]
    link: Option<String>,
    /// The row is of a trainer of our own.
    #[arg(long, requires = "row", conflicts_with = "link")]
    by_us: bool,
    #[command(flatten)]
    data: DataDirArgs,
}

pub fn run(args: CheckArgs) -> anyhow::Result<()> {
    if let Some(file) = &args.row {
        let row = row(&args, file)?;
        print_line(row);
        return Ok(());
    }
    terminal::finish(ride(args))
}

fn ride(args: CheckArgs) -> anyhow::Result<()> {
    if !(args.speed.is_finite() && args.speed > 0.0) {
        bail!("--speed must be above 0");
    }
    let mut input = Input::new();
    if !args.sim && !input.is_terminal() {
        bail!(
            "run this in a terminal window: a key has to be able to stop it (--sim checks a \
             simulated trainer without one)"
        );
    }
    let signals = Signals::watch().context("cannot watch for signals")?;

    say(&[""]);
    if !args.sim && !in_doubt(&mut args.data.doubts()).is_empty() {
        // Before anything else: the rider may be sitting on it.
        say(&wrapped(words::DOUBT));
        say(&[""]);
    }
    say(&screen::welcome(args.sim));
    say(&[""]);
    // What the rider types is waited for on a runtime of its own. The
    // simulated check has a clock that would run on meanwhile.
    let talk = tokio::runtime::Builder::new_current_thread().build()?;
    let plan = talk.block_on(plan(&args, &mut input))?;
    // The gear was changed in the check before, and this one is to tell more.
    let mut in_one_gear = false;
    loop {
        let ridden = if args.sim {
            takeapull_sim::run_scaled(args.speed, simulated(&args, plan, &mut input, &signals))?
        } else {
            // More than one, on every computer: a terminal that holds up what
            // is printed, as Windows does while text is marked, must not hold
            // up the trainer.
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(WORKERS)
                .enable_all()
                .build()?;
            let ridden = runtime.block_on(real(&args, plan, &mut input, &signals));
            runtime.shutdown_background();
            ridden
        }?;
        let after = after(&args, ridden, in_one_gear, &mut input, &signals);
        match talk.block_on(after) {
            Next::End => return Ok(()),
            Next::Again => {}
            Next::InOneGear => in_one_gear = true,
        }
    }
}

// ---- before ------------------------------------------------------------

async fn plan(args: &CheckArgs, input: &mut Input) -> anyhow::Result<CheckPlan> {
    let (least, most) = CheckPlan::EASY_W.into_inner();
    let plan = match args.easy {
        Some(watts) => CheckPlan::new(watts)
            .with_context(|| format!("--easy must be from {least} to {most} W"))?,
        None => ask_easy(input).await?,
    };
    say(&[
        format!(
            "Easy is {} W. The highest will be {} W, for {} seconds.",
            plan.easy_w(),
            plan.up_w(),
            HOLD_UP.as_secs()
        ),
        String::new(),
    ]);
    Ok(plan)
}

async fn ask_easy(input: &mut Input) -> anyhow::Result<CheckPlan> {
    let (least, most) = CheckPlan::EASY_W.into_inner();
    let usual = CheckPlan::USUAL_EASY_W;
    let question = format!(
        "Which power is easy for you, in watts? From {least} to {most}, or Enter for {usual}:"
    );
    loop {
        let Some(line) = input.line(&question).await else {
            bail!("stopped before the check began");
        };
        if line.is_empty() {
            return Ok(CheckPlan::default());
        }
        let watts = line.trim_end_matches(['w', 'W', ' ']).parse().ok();
        match watts.and_then(CheckPlan::new) {
            Some(plan) => return Ok(plan),
            None => say(&[format!("Please type a number from {least} to {most}.")]),
        }
    }
}

/// Finds the trainers nearby and lets the rider pick one. `left`: those that may
/// still brake because of a program before this one.
async fn find(input: &mut Input, left: &[String]) -> anyhow::Result<(Bluetooth, Identity)> {
    if cfg!(target_os = "macos") {
        say(&["If your Mac asks whether this may use Bluetooth, choose Allow."]);
    }
    let bluetooth = match Bluetooth::open(BLUETOOTH_READY_TIMEOUT).await {
        Ok(own) => own,
        Err(error) => bail!(trouble(&error)),
    };
    left.iter().for_each(|id| bluetooth.rest(id));
    say(&["Close other apps that use your trainer, and take a few turns of the pedals."]);
    loop {
        say(&[format!("Listening for {} seconds...", LISTEN_FOR.as_secs())]);
        let listens = async {
            let mut heard = bluetooth.scan(LISTEN_FOR).await?;
            // One with an old link is not on the air.
            let linked = bluetooth.still_linked(left, DeviceKind::Trainer).await?;
            let is_new = |own: &ScannedDevice| heard.iter().all(|other| other.id != own.id);
            let linked: Vec<_> = linked.into_iter().filter(is_new).collect();
            heard.extend(linked);
            Ok(heard)
        };
        let heard = match listens.await {
            Ok(own) => own,
            Err(error) => bail!(trouble(&error)),
        };
        let (heard, trainers) = candidates(heard);
        let mut lines = vec![String::new()];
        lines.push(match (heard.len(), trainers) {
            (0, _) => "Nothing was heard.".into(),
            (1, true) => "This trainer was heard:".into(),
            (_, true) => "These trainers were heard:".into(),
            (_, false) => "Nothing nearby says that it is a trainer. Is it one of these?".into(),
        });
        for (i, own) in heard.iter().enumerate() {
            let name = own.name.as_deref().unwrap_or("(no name)");
            lines.push(format!("   {}  {name}", i + 1));
        }
        lines.push(String::new());
        say(&lines);
        let question = match heard.len() {
            0 => "Press Enter to listen again, or q and Enter to end:".to_string(),
            1 => "Enter to check it, a to listen again, q to end:".into(),
            own => format!("Type its number, 1 to {own}, a to listen again, q to end:"),
        };
        let again = loop {
            let Some(line) = input.line(&question).await else {
                bail!("stopped before the check began");
            };
            let picked = match (line.to_lowercase().as_str(), heard.len()) {
                ("q", 0) => {
                    say(&not_found());
                    bail!("no trainer was found");
                }
                ("q", _) => bail!("stopped before the check began"),
                ("a", _) | ("", 0) => break None,
                ("", 1) => Some(0),
                (number, _) => number.parse::<usize>().ok().and_then(|n| n.checked_sub(1)),
            };
            if let Some(own) = picked.and_then(|i| heard.get(i)) {
                break Some(own);
            }
        };
        if let Some(own) = again {
            let trainer = Identity {
                id: own.id.clone(),
                name: own.name.clone(),
            };
            return Ok((bluetooth, trainer));
        }
    }
}

/// What a rider can do whose trainer is not heard at all.
fn not_found() -> Vec<String> {
    vec![
        String::new(),
        "A trainer is heard when it has power, when its pedals turn, and when no other".into(),
        "app or bike computer is connected to it.".into(),
        "Still nothing? That is worth a report too, with \"none\" for the report:".into(),
        form::blank_form(),
        String::new(),
    ]
}

/// The devices to choose from, the nearest first, and whether they say that
/// they are trainers. Those that only measure power may be trainers as well,
/// and are named after the others.
fn candidates(heard: Vec<ScannedDevice>) -> (Vec<ScannedDevice>, bool) {
    let has = |own: &ScannedDevice, short| own.services.contains(&gatt::uuid16(short));
    let rank = |own: &ScannedDevice| match own {
        own if has(own, service::FITNESS_MACHINE) => 0,
        own if has(own, service::CYCLING_POWER) => 1,
        _ => 2,
    };
    let trainers = heard.iter().any(|own| rank(own) < 2);
    let mut kept: Vec<ScannedDevice> = heard
        .into_iter()
        .filter(|own| match trainers {
            true => rank(own) < 2,
            false => own.name.is_some(),
        })
        .collect();
    kept.sort_by_key(|own| (rank(own), -i32::from(own.rssi.unwrap_or(i16::MIN))));
    kept.truncate(LISTED);
    (kept, trainers)
}

/// What to do when Bluetooth cannot be used, for somebody who has never had
/// to.
fn trouble(error: &ProbeError) -> String {
    let is_mac = cfg!(target_os = "macos");
    match error {
        ProbeError::PermissionDenied | ProbeError::NotReady(_) if is_mac => {
            "your Mac does not let this window use Bluetooth yet. This is how to allow it:\n\
             1. Open System Settings, then Privacy & Security, then Bluetooth.\n\
             2. Switch on the app that this window belongs to, most likely Terminal. If it is not \
             in the list, add it with the + below: it is in Applications, Utilities.\n\
             3. Quit that app, open it again and type the command once more."
                .into()
        }
        ProbeError::PermissionDenied => {
            "your system does not let this program use Bluetooth. Allow it in the privacy \
             settings of the system, and type the command once more."
                .into()
        }
        ProbeError::PoweredOff => {
            "Bluetooth is off. Switch it on, and type the command once more.".into()
        }
        ProbeError::NoAdapter => {
            "this computer has no Bluetooth that the app can use. A small USB adapter for \
             Bluetooth 4 or later will do."
                .into()
        }
        other => format!("Bluetooth did not work: {other}"),
    }
}

// ---- during ------------------------------------------------------------

/// A check that is over.
struct Ridden {
    found: Findings,
    /// A real one, as it was picked.
    trainer: Option<Identity>,
    /// Of a simulated trainer.
    log: Option<LogHandle>,
    /// What went wrong beside it. It is said after the result, and never
    /// instead of it.
    trouble: Option<String>,
}

async fn real(
    args: &CheckArgs,
    plan: CheckPlan,
    input: &mut Input,
    signals: &Signals,
) -> anyhow::Result<Ridden> {
    let (trace, links) = devices::trace(args.trace.as_deref())?;
    let mut kept = args.data.doubts();
    let left = in_doubt(&mut kept);
    let found = find(input, &left).await;
    let (bluetooth, trainer) = found.map_err(|own| devices::last_words(own, !left.is_empty()))?;
    let check =
        |links: Option<TraceSender>| Check::bluetooth(&bluetooth, &trainer, plan, kept, links);
    // Nobody touches the keys on a trainer.
    let stays = [Keeps::App, Keeps::Display].map(awake::hold);
    let found = guided(check(links), input, signals, Beat::of_the_system()).await;
    drop(stays);
    let ridden = ridden(found, trace, None).await?;
    Ok(Ridden {
        trainer: Some(trainer),
        ..ridden
    })
}

async fn simulated(
    args: &CheckArgs,
    plan: CheckPlan,
    input: &mut Input,
    signals: &Signals,
) -> anyhow::Result<Ridden> {
    let (trace, links) = devices::trace(args.trace.as_deref())?;
    let trainer = Emulated::start(args.like, Texts::default(), 1);
    let log = trainer.log_handle();
    let check = Check::simulator(trainer, plan, links);
    let found = guided(check, input, signals, Beat::never()).await;
    ridden(found, trace, Some(log)).await
}

/// What a check has found, and its trace written to the end.
async fn ridden(
    found: anyhow::Result<Findings>,
    trace: Option<TraceWriter>,
    log: Option<LogHandle>,
) -> anyhow::Result<Ridden> {
    let trouble = match trace {
        Some(trace) => trace.finish().await.err(),
        None => None,
    };
    Ok(Ridden {
        found: found?,
        trainer: None,
        log,
        trouble: trouble.map(|error| format!("The trace could not be written: {error}.")),
    })
}

/// Tells a key that is to stop the check from one that has other reasons.
struct Keys {
    begun: Instant,
    beat: Beat,
    woke: Option<Instant>,
}

impl Keys {
    fn new(beat: Beat) -> Self {
        Self {
            begun: Instant::now(),
            beat,
            woke: None,
        }
    }

    /// To be called every [`BEAT`].
    fn tick(&mut self) {
        if self.beat.has_slept() {
            self.woke = Some(Instant::now());
        }
    }

    fn press(&mut self) -> Press {
        // The key may be here before the next beat.
        self.tick();
        let is_soon = |at: Instant, within| at.elapsed() < within;
        match self.woke {
            _ if is_soon(self.begun, TYPED_BEFORE) => Press::TypedBefore,
            Some(at) if is_soon(at, WAKES_WITHIN) => Press::Woke,
            _ => Press::Stop,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Press {
    TypedBefore,
    /// It has only woken the computer.
    Woke,
    Stop,
}

/// Shows the check until it is over. What is shown runs on a task of its own:
/// whatever happens to it, the trainer is let go of before this returns.
async fn guided(
    check: Check,
    input: &mut Input,
    signals: &Signals,
    beat: Beat,
) -> anyhow::Result<Findings> {
    let stopper = check.stopper();
    signals.riding(stopper.clone());
    let raw = Raw::start(input);
    let mut keys = Keys::new(beat);
    let mut beats = tokio::time::interval(BEAT);
    let (note, noted) = watch::channel(None);
    let view = check.view();
    let shown = tokio::spawn(show(view.clone(), noted));
    let found = {
        let end = check.end();
        tokio::pin!(end);
        let mut stopped = false;
        loop {
            tokio::select! {
                found = &mut end => break found,
                is_key = input.any_key(), if !stopped => match keys.press() {
                    Press::TypedBefore if is_key => {}
                    Press::Woke if is_key => {
                        note.send_replace(Some(Instant::now()));
                    }
                    _ => {
                        stopped = true;
                        stopper.stop();
                    }
                },
                _ = beats.tick() => keys.tick(),
            }
        }
    };
    let let_go = match (&found, view.borrow().brake) {
        // With what it may hold from before.
        (Ok(found), _) => words::outcome(found, &judge(found)).let_go,
        // Nobody knows what it left.
        (Err(_), Brake::Free) => LetGo::NothingAsked,
        (Err(_), Brake::Loaded | Brake::Unknown) => LetGo::NotConfirmed,
    };
    terminal::was_left(let_go);
    signals.is_over();
    // It ends with the check. If it did not, that is no reason to lose one.
    let _ = shown.await;
    drop(raw);
    if found.is_err() {
        say(&wrapped(words::last_word(let_go)));
    }
    Ok(found?)
}

async fn show(mut view: watch::Receiver<View>, woke: watch::Receiver<Option<Instant>>) {
    let mut canvas = Canvas::default();
    let mut said = None;
    let mut has_way_out = false;
    let mut last_note = None;
    loop {
        let own = *view.borrow_and_update();
        if own.now == Now::Over {
            return canvas.clear();
        }
        let woke = *woke.borrow();
        let note = woke.filter(|at| at.elapsed() < NOTED_FOR);
        let lines = screen::live(&own, note.map(|_| words::WOKEN));
        if Canvas::fits(lines.len()) {
            canvas.draw(lines);
        } else {
            let (title, text) = screen::what_to_do(&own);
            let step = (own.part, own.now, own.brake == Brake::Unknown);
            let left = own.left.map(|left| left.as_secs_f64().ceil() as u64);
            if note != last_note && note.is_some() {
                say(&[plain(words::WOKEN)]);
            }
            last_note = note;
            if said.map(|(step, _)| step) != Some(step) {
                say(&[format!("{title}. {text}")]);
                // This is what is left on the screen if the app is killed.
                let is_free = own.brake == Brake::Free;
                if !is_free && !has_way_out {
                    say(&[plain(words::WAY_OUT)]);
                }
                has_way_out = !is_free;
                said = Some((step, left));
            } else if let (Some(left), Some((_, Some(before)))) = (left, said)
                && before >= left + PRINT_EVERY
            {
                let rhythm = match own.rhythm {
                    Some(Rhythm::Cadence(rpm)) => format!(", {rpm:.0} turns a minute"),
                    Some(Rhythm::Speed(kph)) => format!(", {kph:.0} km/h"),
                    None => String::new(),
                };
                say(&[format!("   {left} s left{rhythm}")]);
                said = Some((step, Some(left)));
            }
        }
        if view.changed().await.is_err() {
            return canvas.clear();
        }
    }
}

// ---- after -------------------------------------------------------------

/// What comes after a check.
enum Next {
    End,
    Again,
    /// Once more, because the gear was changed in this one. There is no third.
    InOneGear,
}

/// Shows the result, and then what the rider wants of the report.
/// `in_one_gear`: it was ridden for [`Next::InOneGear`].
async fn after(
    args: &CheckArgs,
    ridden: Ridden,
    in_one_gear: bool,
    input: &mut Input,
    signals: &Signals,
) -> Next {
    let Ridden {
        mut found,
        trainer,
        log,
        trouble,
    } = ridden;
    found.in_one_gear = in_one_gear;
    let first = judge(&found);
    say(&screen::result(&found, &first));
    say(&[""]);
    if let Some(trouble) = trouble {
        say(&wrapped(&trouble));
        say(&[""]);
    }
    if signals.has_ended() {
        free_of_load(log.as_ref());
        terminal::leave();
    }

    let raw = Raw::start(input);
    ask(&mut found, input).await;
    if let Some(trainer) = &trainer {
        // The next program does not warn of it either.
        turns_easily(&mut args.data.doubts(), &trainer.id, found.turns_easily);
    }
    let judged = judge(&found);
    let own = words::outcome(&found, &judged);
    say_what_changed(&found, &first, &judged, &own);
    let again = go_on(&found, &own, input).await;
    drop(raw);
    if !again && own.has_report {
        let name = trainer.and_then(|own| own.name);
        report(args, &found, &judged, name.as_deref(), input).await;
        // The report has pushed it out of sight.
        if own.last_word != words::OFF_THE_BIKE {
            say(&[""]);
            say(&wrapped(own.last_word));
        }
    }
    free_of_load(log.as_ref());
    match again {
        false => Next::End,
        true if found.changed_gear == Some(true) => Next::InOneGear,
        true => Next::Again,
    }
}

/// Asks all that only the rider knows.
async fn ask(found: &mut Findings, input: &mut Input) {
    let mut last = None;
    while let Some(question) = Question::due(found, last) {
        let text = format!("   {} Press y or n:", question.text());
        question.answer(found, yes_or_no(input, &text).await);
        if question == Question::TurnsEasily && found.turns_easily == Some(false) {
            // Before anything else, and until it is read: the rider may be
            // sitting on it.
            let said = words::very_last_word(found.let_go, found.turns_easily);
            say(&wrapped(said));
            input.key("   Then press any key to go on:").await;
        }
        last = Some(question);
    }
}

/// What the answers have made of the result. `first`: what it was before them.
fn say_what_changed(found: &Findings, first: &Judged, judged: &Judged, own: &Outcome) {
    if (judged.verdict, judged.parts) != (first.verdict, first.parts) {
        say(&screen::result_in_the_end(found, judged));
        say(&[""]);
    } else if own.last_word != words::last_word(own.let_go) {
        say(&wrapped(own.last_word));
        say(&[""]);
    }
    if !own.about_gear.is_empty() {
        say(&wrapped(own.about_gear));
    }
}

/// Whether to ride once more. If not, the report comes next, once the rider has
/// read what stands above it.
async fn go_on(found: &Findings, own: &Outcome, input: &mut Input) -> bool {
    if !own.can_repeat {
        if !own.about_gear.is_empty() {
            say(&[""]);
        } else if found.let_go == LetGo::NothingAsked {
            // It was not asked for the pedals, and may not have read it all.
            input.key("   Press any key for the report.").await;
        }
        return false;
    }
    // A simulated rider does the same again, unless it was asked for its gear.
    if !found.simulated || found.changed_gear.is_some() {
        let key = input.key("   Try once more? Press y or n:").await;
        if key.is_some_and(|own| own.starts_with('y')) {
            return true;
        }
    }
    if !own.has_report {
        let nothing = words::NO_REPORT;
        say(&wrapped(&format!("Then that is all for today. {nothing}")));
    }
    false
}

async fn yes_or_no(input: &mut Input, question: &str) -> Option<bool> {
    let mut is_other_keyboard = false;
    for _ in 0..ASK_AGAIN {
        if is_other_keyboard {
            // Which key it was does not say what was meant.
            say(&[LATIN]);
        }
        let typed = input.key(question).await?;
        match typed.chars().next() {
            Some('y') => return Some(true),
            Some('n') => return Some(false),
            _ => is_other_keyboard = has_other_letters(&typed),
        }
    }
    None
}

/// Says of a simulated trainer whether it still brakes, for the tests that
/// end this program from outside.
fn free_of_load(log: Option<&LogHandle>) {
    if let Some(log) = log {
        let load = match log.read().load_w {
            None => "without a load".into(),
            Some(watts) => format!("with a load of {watts} W"),
        };
        say(&[format!("The simulated trainer was left {load}.")]);
    }
}

/// `name`: what the trainer was called when it was picked.
async fn report(
    args: &CheckArgs,
    found: &Findings,
    judged: &Judged,
    name: Option<&str>,
    input: &mut Input,
) {
    let typed_model = match found.details.model {
        Some(_) => None,
        None => ask_model(name, input).await,
    };
    let today = Local::now().date_naive();
    let date = (today.year(), today.month(), today.day());
    let about = About::here(VERSION, date, typed_model);
    let own = Submission::new(found, judged, &about);
    let report = own.report.as_str();
    say(&["This is the whole report, from the first line of dashes to the second:"]);
    say(&["", REPORT_BEGINS, ""]);
    let lines = report.lines();
    let indented = lines.map(|line| format!("   {line}").trim_end().to_string());
    say(&indented.collect::<Vec<_>>());
    say(&["", REPORT_ENDS, ""]);
    match write(args.out.as_deref(), report) {
        Ok(path) => {
            // One folder can be written in two ways: with a link, or on Windows
            // in small letters.
            let real = |own: PathBuf| fs::canonicalize(&own).unwrap_or(own);
            let home = std::env::home_dir().map(real);
            say(&wrapped(&where_it_is(&real(path), home.as_deref())));
        }
        Err(error) => say(&wrapped(&format!(
            "It could not be written to a file: {error}."
        ))),
    }
    match own.goes {
        Goes::Nowhere => say(&wrapped(&form::sends(own.goes, "", report))),
        _ => offer(&own, input).await,
    }
}

/// Opens the form, if the rider wants to send the report.
async fn offer(own: &Submission, input: &mut Input) {
    let report = own.report.as_str();
    say(&wrapped(words::WHY_A_REPORT));
    say(&[""]);
    say(&what_goes(own.goes, report));
    let answer = input
        .line("   Enter to open the form, n and Enter to send nothing:")
        .await;
    if answer.as_deref() != Some("") {
        say(&wrapped(form::NOT_SENT));
        return;
    }
    if own.goes == Goes::ByTheClipboard {
        say(&wrapped(match send::copy(report) {
            true => form::PASTE_IT,
            false => form::COPY_IT,
        }));
    }
    if send::open(&own.form.address) {
        say(&wrapped(form::OPENED));
    } else {
        say(&screen::by_lines(&form::by_hand(&form::blank_form())));
    }
}

/// What reaches GitHub, and what the two keys do.
fn what_goes(goes: Goes, report: &str) -> Vec<String> {
    let sends = form::sends(goes, "Enter", report);
    wrapped(&format!(
        "{sends} With n nothing goes anywhere, and the report stays with you"
    ))
}

/// For a trainer that does not say what it is.
async fn ask_model(name: Option<&str>, input: &mut Input) -> Option<TypedModel> {
    say(&wrapped(words::WHAT_IS_IT));
    for _ in 0..ASK_AGAIN {
        let typed = input
            .line("   Make and model, or Enter to leave it out:")
            .await?;
        if typed.is_empty() {
            return None;
        }
        if let Some(model) = TypedModel::new(&typed, name) {
            return Some(model);
        }
        say(&wrapped(words::ONLY_THE_MODEL));
    }
    None
}

/// Where the file is, without the name of the rider that is in most paths:
/// what stands in a terminal gets copied.
fn where_it_is(path: &Path, home: Option<&Path>) -> String {
    let name = |own: &Path| {
        own.file_name()
            .map(|own| own.to_string_lossy().into_owned())
    };
    let file = name(path).unwrap_or_default();
    let folder = path.parent();
    match folder {
        Some(own) if Some(own) == home => {
            format!("It is in the file {file}, in your home folder.")
        }
        Some(own) => match name(own) {
            Some(folder) => format!("It is in the file {file}, in the folder {folder}."),
            None => format!("It is in the file {file}."),
        },
        None => format!("It is in the file {file}."),
    }
}

/// Writes the report, never over another one that this command has named.
fn write(out: Option<&Path>, report: &str) -> std::io::Result<PathBuf> {
    if let Some(path) = out {
        fs::write(path, report)?;
        return absolute(path);
    }
    let folder = std::env::current_dir()?;
    let mut number = 1;
    loop {
        let name = match number {
            1 => format!("{FILE}.txt"),
            own => format!("{FILE}-{own}.txt"),
        };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(report.as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

// ---- the table -----------------------------------------------------------

fn row(args: &CheckArgs, file: &Path) -> anyhow::Result<String> {
    let text =
        fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
    let row = Row::parse(&text, args.named.as_deref())
        .with_context(|| format!("no row from {}", file.display()))?;
    let tested = match &args.link {
        _ if args.by_us => "by us".into(),
        Some(link) => format!("[by a rider]({link})"),
        None => "by a rider".into(),
    };
    Ok(row.markdown(&tested))
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use takeapull_ride::check::Halt;
    use takeapull_ride::check::words::{OFF_THE_BIKE, last_word, very_last_word};

    use super::*;

    #[derive(Parser)]
    struct Told {
        #[command(flatten)]
        args: CheckArgs,
    }

    /// What a trainer that does all leads to, as if it were a real one.
    async fn found() -> Findings {
        let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
        let check = Check::simulator(trainer, CheckPlan::default(), None);
        Findings {
            simulated: false,
            ..check.end().await.unwrap()
        }
    }

    /// What a rider reads after a check, who types these lines.
    async fn shown_after(name: &str, found: Findings, typed: &str) -> String {
        shown_of(name, None, found, typed).await
    }

    /// The same for the trainer that was picked.
    async fn shown_of(
        name: &str,
        trainer: Option<Identity>,
        found: Findings,
        typed: &str,
    ) -> String {
        let folder = std::env::temp_dir().join(format!("takeapull-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let out = folder.join("report.txt");
        let (out, data) = (out.to_str().unwrap(), folder.to_str().unwrap());
        let told = Told::parse_from(["check", "--out", out, "--data-dir", data]);
        let ridden = Ridden {
            found,
            trainer,
            log: None,
            trouble: None,
        };
        let mut input = Input::typed(typed);
        after(&told.args, ridden, false, &mut input, &Signals::default()).await;
        fs::remove_dir_all(folder).unwrap();
        terminal::SHOWN.take()
    }

    /// Where these stand, one after the other.
    fn in_order(shown: &str, texts: &[&str]) {
        let mut rest = shown;
        for text in texts {
            let at = rest.find(text);
            let at = at.unwrap_or_else(|| panic!("no {text:?} there: {shown}"));
            rest = &rest[at + text.len()..];
        }
    }

    /// The trainer says that it has let go, and the legs say something else.
    #[tokio::test(start_paused = true)]
    async fn a_rider_who_may_sit_on_a_brake_reads_that_first() {
        let found = found().await;
        let stop = wrapped(very_last_word(found.let_go, Some(false))).join("\n");
        let let_go = wrapped(last_word(found.let_go)).join("\n");
        let shown = shown_after("brake", found, "n\nx\nn\n").await;
        let asks = "Do they turn freely? Press y or n:";
        in_order(
            &shown,
            &[
                &let_go,
                asks,
                &stop,
                "Then press any key",
                "D O E S     N O T     W O R K",
                &stop,
                REPORT_BEGINS,
                REPORT_ENDS,
                &stop,
            ],
        );
        // Nothing comes between the answer and that, and what the trainer has
        // said does not come again.
        let (_, after) = shown.split_once(asks).unwrap();
        assert!(after.trim_start().starts_with(stop.trim_start()), "{after}");
        assert!(
            !after.contains(&let_go) && !after.contains(OFF_THE_BIKE),
            "{after}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_rider_whose_pedals_turn_freely_can_get_off() {
        let shown = shown_after("free", found().await, "y\nn\n").await;
        in_order(
            &shown,
            &[
                "W O R K S",
                "Do they turn freely?",
                OFF_THE_BIKE,
                REPORT_BEGINS,
                "Nothing was sent",
            ],
        );
        assert_eq!(shown.matches("W O R K S").count(), 1, "{shown}");
        assert!(!shown.contains("press any key"), "{shown}");
    }

    /// Nothing was asked of it here, and it may hold what another program asked.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_from_before_is_the_last_word_too() {
        let mut found = found().await;
        found.halt = Some(Halt::NoPower);
        found.let_go = LetGo::NothingAsked;
        found.earlier_load = true;
        let doubt = wrapped(words::DOUBT).join("\n");
        let shown = shown_after("before", found, "x\nn\n").await;
        in_order(&shown, &["W O R K", &doubt, REPORT_ENDS, &doubt]);
        for other in ["No load was set", OFF_THE_BIKE] {
            assert!(!shown.contains(other), "{shown}");
        }
    }

    /// The name was on the screen, and it has the number of this one trainer.
    #[tokio::test(start_paused = true)]
    async fn the_name_of_a_trainer_cannot_be_typed_into_a_report() {
        const NAME: &str = "KICKR CORE 1A2B";
        let mut found = found().await;
        found.details.model = None;
        let trainer = || {
            Some(Identity {
                id: "an id".into(),
                name: Some(NAME.into()),
            })
        };
        let typed = format!("y\n{NAME}\nkickr-1a2b\nWahoo KICKR CORE\nn\n");
        let shown = shown_of("name", trainer(), found.clone(), &typed).await;
        let refused = wrapped(words::ONLY_THE_MODEL).join("\n");
        assert_eq!(shown.matches(&refused).count(), 2, "{shown}");
        assert!(shown.contains("model: Wahoo KICKR CORE\n"), "{shown}");
        assert!(!shown.to_lowercase().contains("1a2b"), "{shown}");

        // Nothing is put in its place either.
        let typed = format!("y\n{NAME}\n{NAME}\n{NAME}\nn\n");
        let shown = shown_of("name-again", trainer(), found, &typed).await;
        assert!(shown.contains("model: -\n"), "{shown}");
        assert!(
            !shown.contains("1A2B") && !shown.contains("KICKR"),
            "{shown}"
        );
    }

    fn heard(name: Option<&str>, services: &[u16], rssi: i16) -> ScannedDevice {
        ScannedDevice {
            id: format!("id {rssi}"),
            name: name.map(String::from),
            rssi: Some(rssi),
            services: services.iter().map(|&own| gatt::uuid16(own)).collect(),
        }
    }

    #[test]
    fn trainers_come_first_and_the_nearest_of_them() {
        let names = |heard| {
            let (kept, trainers) = candidates(heard);
            let names = kept.into_iter().map(|own| own.name.unwrap_or_default());
            (names.collect::<Vec<_>>(), trainers)
        };
        let all = vec![
            heard(Some("Pedals"), &[service::CYCLING_POWER], -40),
            heard(Some("Far"), &[service::FITNESS_MACHINE], -80),
            heard(Some("Near"), &[service::FITNESS_MACHINE], -50),
            heard(Some("Strap"), &[service::HEART_RATE], -30),
            heard(None, &[], -20),
        ];
        let (own, trainers) = names(all);
        assert!(trainers);
        assert_eq!(own, ["Near", "Far", "Pedals"]);

        let none = vec![heard(None, &[], -20), heard(Some("Lamp"), &[], -30)];
        assert_eq!(names(none), (vec!["Lamp".into()], false));
    }

    #[test]
    fn no_path_names_the_rider() {
        let home = Path::new("/Users/anna");
        for (path, told) in [
            (
                "/Users/anna/Downloads/takeapull-macos/trainer-report.txt",
                "It is in the file trainer-report.txt, in the folder takeapull-macos.",
            ),
            (
                "/Users/anna/trainer-report-2.txt",
                "It is in the file trainer-report-2.txt, in your home folder.",
            ),
            ("/r.txt", "It is in the file r.txt."),
        ] {
            assert_eq!(where_it_is(Path::new(path), Some(home)), told);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_key_that_wakes_the_computer_does_not_stop_the_check() {
        let wall = std::sync::Arc::new(std::sync::Mutex::new(Duration::ZERO));
        let own = wall.clone();
        let mut keys = Keys::new(Beat::by(move || *own.lock().unwrap()));
        let wait = async |long: Duration| {
            tokio::time::advance(long).await;
            *wall.lock().unwrap() += long;
        };
        assert_eq!(keys.press(), Press::TypedBefore);
        wait(Duration::from_secs(1)).await;
        assert_eq!(keys.press(), Press::Stop);
        // It sleeps for an hour. The clock of the timers may stand still then.
        *wall.lock().unwrap() += Duration::from_secs(3_600);
        assert_eq!(keys.press(), Press::Woke);
        wait(BEAT).await;
        keys.tick();
        assert_eq!(keys.press(), Press::Woke, "the same key, repeated");
        for _ in 0..4 {
            wait(BEAT).await;
            keys.tick();
        }
        assert_eq!(keys.press(), Press::Stop);
    }

    #[test]
    fn bluetooth_trouble_is_told_in_plain_words() {
        for error in [
            ProbeError::PermissionDenied,
            ProbeError::PoweredOff,
            ProbeError::NoAdapter,
        ] {
            let text = trouble(&error);
            assert!(text.contains("Bluetooth"), "{text}");
        }
        if cfg!(target_os = "macos") {
            let text = trouble(&ProbeError::NotReady(Duration::from_secs(1)));
            assert!(text.contains("Privacy & Security"), "{text}");
        }
    }
}
