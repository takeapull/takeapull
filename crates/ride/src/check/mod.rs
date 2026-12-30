//! A check of a trainer in three guided minutes, for riders whose trainer
//! nobody here has seen: does it work with the app? Is it found, does the load
//! change when the app asks, does it let go, does it come back after a lost
//! link?
//!
//! It does not judge how exact a trainer is: the way a rider pedals moves the
//! watts more than the error of the trainer does.
//!
//! ```text
//! Connections::check the trainer that an open app has linked, lent
//! Check::bluetooth   the one the rider picked, for a client without that
//!   view    ──▶      what to do now, for how long, and the numbers
//!   Stopper ◀──      any key: the load goes away and the check ends
//! Check::end         what was found, once the trainer has been let go of
//! judge              the verdict, by fixed rules
//!   .parts           what each of the six parts has shown
//! Report             the text a rider may send, and the row made of it
//! ```
//!
//! What the rider reads of all that stands in [`words`], and the way of a report
//! to the project in [`form`]: the same for a terminal and for a window. The parts
//! and loads of a check as a picture of them needs it are in [`plan`].
//!
//! The rules are those of `docs/how-the-check-decides.md`, and the numbers behind
//! them stand here and nowhere else in the code. The test
//! `the_docs_state_the_rules_of_the_code` holds both against each other.
//!
//! The brake is unknown, so nothing is taken for granted:
//!
//! - The rider is asked for a rhythm and never for watts, and no view shows
//!   them the watts of a target: legs can hold a target that the trainer
//!   ignores. Once they turn faster under the same target, and only a trainer
//!   in control keeps its watts then.
//! - No target is above [`CheckPlan::up_w`], whatever range the trainer
//!   states, and none is sent before the pedals turn.
//! - When the pedals stand still in the middle of a target, or the link goes,
//!   the target is taken back at once.
//! - Every way out leads through the release that a ride ends with: the end,
//!   the rider's key, an error, and a panic of the check itself. After a loss
//!   it first waits for the link, to let go over it.
//! - What may be on the brake is known at every moment: [`View::brake`]. What
//!   the rider reads follows from it, and so does the last word.
//! - Written to is the Fitness Machine Control Point and nothing else, by the
//!   one function in `takeapull-ble` that can write.

pub mod browser;
mod emulated;
pub mod form;
mod judge;
#[cfg(test)]
mod lent;
#[cfg(test)]
mod moments;
mod parts;
pub mod plan;
mod report;
mod rider;
mod run;
mod system;
#[cfg(test)]
mod tests;
pub mod words;

use std::ops::RangeInclusive;
use std::time::Duration;

use takeapull_ble::device::{self, DeviceKind, DeviceTask, Taps, TraceSender};
use takeapull_ble::probe::Bluetooth;
use takeapull_ble::search::Rule;
use takeapull_ble::survey::{CadenceSeen, Survey};
use takeapull_core::device::{Details, DeviceEvent, Identity, Refusal};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

pub use emulated::{Emulated, Habit, Log, LogHandle, Texts};
pub use judge::{Judged, Reason, Then, Verdict, judge};
pub use parts::Showed;
pub use report::{About, REPORT_FORMAT, REPORT_LONGEST, Report, Row, RowError, TypedModel};

use crate::awake::Beat;
use crate::doubt::{Keeper, Kept, Load};
use crate::steps::Held;

/// The parts of a check, in order: easy pedalling, three targets, the pedals
/// standing still, the link dropped.
pub const PARTS: usize = 6;
/// Easy pedalling, without a target.
pub const FREE: Duration = Duration::from_secs(30);
/// The easy target, from a wheel that has only just run up.
pub const HOLD: Duration = Duration::from_secs(35);
/// The higher target.
pub const HOLD_UP: Duration = Duration::from_secs(30);
/// The easy target again.
pub const HOLD_AGAIN: Duration = Duration::from_secs(30);
/// And at a faster rhythm.
pub const FASTER: Duration = Duration::from_secs(15);
/// How long the pedals stand still.
pub const STAND: Duration = Duration::from_secs(5);
/// How long the part with the dropped link is, unless the trainer takes
/// longer to be found.
pub const RELINK: Duration = Duration::from_secs(25);

/// A target counts as held by its last seconds.
pub const JUDGED: Duration = Duration::from_secs(20);
/// And as missed when the mean power is further away from it than this share of
/// it. The higher target is at least a third above the easy one, so no power
/// is close enough to both, and a trainer that ignores its targets misses one.
/// It is no measure of how exact a trainer is, and rides do not use it.
pub const MISSED_BY: f64 = 0.15;
/// The faster rhythm counts by its last seconds: until then the legs speed up
/// and the trainer gives way.
pub const FASTER_JUDGED: Duration = Duration::from_secs(8);
/// What the rider is asked for, in rhythms of their own.
pub const FASTER_AIM: f64 = 1.2;
/// The same when that has told nothing.
const FASTER_AIM_AGAIN: f64 = 1.3;
/// The faster rhythm tells something from this many of the usual one on.
const FASTER_LEAST: f64 = 1.12;
/// How much of the rise of the rhythm the watts may follow under a trainer
/// that holds them, up or down.
const HELD_SHARE: f64 = 1.0 / 3.0;
/// From here on they followed the legs. They rise as much as the rhythm with a
/// brake that stands still, and more with most.
const LEGS_SHARE: f64 = 2.0 / 3.0;
/// A wheel whose speed rises by less than this share of the rise of the rhythm
/// is turned in another gear.
const WHEEL_SHARE: f64 = 0.5;
/// A speed for each turn of the pedals that differs by this share between two
/// targets is not that of one gear. The means of 20 s are far closer together,
/// and a computed speed moves by more for half as many watts again.
const SPEED_MOVES: f64 = 0.05;
/// How long a trainer is looked for, at the start and after its link went.
pub const LINK_WAIT: Duration = Duration::from_secs(40);
/// How long the check waits for the pedals to turn.
pub const PEDAL_WAIT: Duration = Duration::from_secs(60);
/// After the pedals stood still: how long the trainer has to hold its target
/// again.
pub const TAKES_UP_WITHIN: Duration = Duration::from_secs(12);
/// If it does not: what it does with the target counts by the last seconds of
/// that.
pub const TAKES_UP_JUDGED: Duration = Duration::from_secs(6);
/// The pedals have stopped once they stood still for this long.
pub const STILL_FOR: Duration = Duration::from_secs(3);
/// Below this cadence a trainer cannot be blamed for a missed target.
pub const SLOWEST_RPM: f64 = 50.0;
/// Nor when the cadence scatters by more than this, as a standard deviation.
pub const UNEVEN_RPM: f64 = 12.0;
/// The same for a trainer that sends no cadence: by its speed, as a share of
/// the mean.
pub const UNEVEN_SPEED: f64 = 0.15;

/// Far more power than was asked: 3-second power above twice the target and
/// 100 W above it, for [`TOO_HARD_FOR`]. Then the check ends at once.
pub fn too_hard_w(asked_w: u16) -> f64 {
    let asked = f64::from(asked_w);
    (asked * 2.0).max(asked + 100.0)
}

/// See [`too_hard_w`].
pub const TOO_HARD_FOR: Duration = Duration::from_secs(3);
/// It is no fault of the trainer's for this long, if the rider pushed as hard
/// before the target was asked.
const COMES_DOWN_WITHIN: Duration = Duration::from_secs(10);

/// What the check will ask of the legs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckPlan {
    easy_w: u16,
}

impl CheckPlan {
    /// What a rider can call easy, in watts. With more than this the higher
    /// target, which ends at [`CheckPlan::HIGHEST_W`], is so close to the easy
    /// one that one power could count for both: see [`MISSED_BY`].
    pub const EASY_W: RangeInclusive<u16> = 50..=110;
    pub const USUAL_EASY_W: u16 = 100;
    /// No target is ever above this.
    pub const HIGHEST_W: u16 = 150;

    /// `None` for a power outside [`CheckPlan::EASY_W`].
    pub fn new(easy_w: u16) -> Option<Self> {
        Self::EASY_W.contains(&easy_w).then_some(Self { easy_w })
    }

    pub fn easy_w(self) -> u16 {
        self.easy_w
    }

    /// The highest target: half as much again, and never above
    /// [`CheckPlan::HIGHEST_W`].
    pub fn up_w(self) -> u16 {
        (self.easy_w + self.easy_w / 2).min(Self::HIGHEST_W)
    }
}

impl Default for CheckPlan {
    fn default() -> Self {
        Self {
            easy_w: Self::USUAL_EASY_W,
        }
    }
}

/// What the rider is to do now, or to wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// The trainer is being linked.
    Linking,
    /// The check goes on once the pedals turn.
    StartPedalling,
    PedalEasily,
    /// The trainer holds a target: turn the pedals in the same rhythm,
    /// whatever they feel like.
    Hold,
    /// The same target, and the pedals clearly faster: [`View::aim`].
    Faster {
        /// It comes for the second time, because the first told nothing.
        again: bool,
    },
    /// The part before did not count, and comes again. Its load goes, or is
    /// off.
    Again(Ridden),
    /// The load is being taken away.
    Unloading,
    StopPedalling,
    GoOn,
    /// We have dropped the link and look for the trainer.
    LinkDropped,
    /// The link went by itself.
    LinkLost,
    LettingGo,
    /// The link went under a target. The trainer is waited for, to take the
    /// load away over a new one.
    LetGoNeedsLink,
    Over,
}

/// What may be on the brake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brake {
    /// Nothing of ours: it was never asked, or it said that it let go.
    Free,
    /// A target of ours, or one on its way, over a link that is up.
    Loaded,
    /// Perhaps a target of ours. The link is gone, or the trainer did not
    /// confirm that it let go.
    Unknown,
}

/// How fast the pedals turn: by the cadence, or for a trainer that sends none
/// by the speed of its wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rhythm {
    /// Turns of the pedals a minute.
    Cadence(f64),
    /// In km/h.
    Speed(f64),
}

impl Rhythm {
    pub fn value(self) -> f64 {
        match self {
            Self::Cadence(own) | Self::Speed(own) => own,
        }
    }

    fn times(self, factor: f64) -> Self {
        match self {
            Self::Cadence(own) => Self::Cadence(own * factor),
            Self::Speed(own) => Self::Speed(own * factor),
        }
    }
}

/// What a client shows, some times a second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub now: Now,
    pub brake: Brake,
    /// From 1 to [`PARTS`].
    pub part: usize,
    /// Until this part is over; `None` while it waits for something.
    pub left: Option<Duration>,
    /// The second of the [`plan`] at which it stands, up to [`plan::LENGTH`]. It
    /// stands still while the check waits, jumps ahead when a part is over early,
    /// and goes back when one comes again.
    pub second: u32,
    /// Asked for, which does not say that it is on the brake: see `brake`.
    pub asked_w: Option<u16>,
    /// 3-second power, as long as no target is asked for. A rider who sees it
    /// under one matches it with the legs.
    pub power_w: Option<f64>,
    pub rhythm: Option<Rhythm>,
    /// The rhythm to reach, while it is to be a faster one.
    pub aim: Option<Rhythm>,
    /// It is not a real trainer, and nobody is asked anything afterwards:
    /// [`Findings::simulated`].
    pub simulated: bool,
}

/// How a target was ridden, as far as the readings tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ridden {
    Well,
    /// The pedals stood still.
    StoodStill,
    /// The cadence was below [`SLOWEST_RPM`].
    TooSlow,
    /// The cadence went up and down, or without one the speed.
    Unevenly,
    /// There is no cadence, so nobody can tell whether the pedals turned fast
    /// enough.
    NoCadence,
    /// The link was lost.
    WithoutLink,
    /// The computer slept.
    Slept,
}

impl Ridden {
    /// It may go better the next time.
    fn comes_again(self) -> bool {
        !matches!(self, Self::Well | Self::NoCadence)
    }

    /// It ended before its time, and without its load.
    fn is_cut(self) -> bool {
        matches!(self, Self::StoodStill | Self::WithoutLink | Self::Slept)
    }
}

/// How the pedals turned and what came of it, as means over some seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    pub power_w: f64,
    pub cadence_rpm: Option<f64>,
    pub speed_kph: Option<f64>,
}

impl Pace {
    pub fn rhythm(self) -> Option<Rhythm> {
        let cadence = self.cadence_rpm.map(Rhythm::Cadence);
        cadence.or(self.speed_kph.map(Rhythm::Speed))
    }

    /// Speed for each turn of the pedals a minute, in km/h: it is that of the
    /// gear, if the speed is that of a wheel.
    pub fn kph_per_rpm(self) -> Option<f64> {
        let rpm = self.cadence_rpm.filter(|own| *own > 0.0)?;
        Some(self.speed_kph? / rpm)
    }
}

/// The last target at the rider's own rhythm, and at a faster one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Faster {
    pub usual: Pace,
    pub faster: Pace,
}

/// One target and what became of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub asked_w: u16,
    /// Over the last [`JUDGED`].
    pub held: Option<Held>,
    /// Until 3-second power first was within the band of the target, as
    /// [`crate::steps`] has it: closer than [`MISSED_BY`]. The report does not
    /// say it, because it would read like a mark for the trainer.
    pub reached: Option<Duration>,
    /// Over the last [`JUDGED`] too.
    pub pace: Option<Pace>,
    pub ridden: Ridden,
}

impl Target {
    /// How far the mean power is from it, as a share of it.
    fn off_by(&self) -> Option<f64> {
        let asked_w = f64::from(self.asked_w);
        Some((self.held?.mean_w - asked_w).abs() / asked_w)
    }

    /// Whether the load was what was asked, as far as [`MISSED_BY`] tells.
    pub fn is_held(&self) -> bool {
        self.off_by().is_some_and(|own| own <= MISSED_BY)
    }

    /// It was not, and that was not up to the rider.
    fn is_missed(&self) -> bool {
        self.ridden == Ridden::Well && !self.is_held()
    }
}

/// What the trainer did with its target after the pedals had stood still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterStop {
    /// The rider pedalled on.
    NotRidden,
    /// It held the target again this long after the pedals turned.
    TookUp(Duration),
    /// Not within [`TAKES_UP_WITHIN`].
    LetItBe,
}

/// Whether the trainer was found again after its link was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relinked {
    /// Time until it was linked, and until it was under control as well.
    Found {
        linked: Duration,
        in_control: Duration,
    },
    /// Linked again, and it did not give control again.
    NoControl,
    /// Not within [`LINK_WAIT`].
    NotFound,
}

/// Whether the trainer let go of what it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LetGo {
    /// It was never told a target.
    NothingAsked,
    /// It confirmed both the stop and the reset, or what it knows of them.
    Confirmed(Duration),
    /// It did not confirm it, and its link was closed all the same.
    NotConfirmed,
    /// Its link went under a target and did not come back.
    LinkGone,
}

impl LetGo {
    pub fn is_sure(self) -> bool {
        matches!(self, Self::NothingAsked | Self::Confirmed(_))
    }
}

/// Why a check ended before its end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Halt {
    /// The rider stopped it, or the terminal was closed.
    Stopped,
    /// The trainer did not let itself be linked.
    NoLink,
    /// Readings without power while the pedals turned.
    NoPower,
    /// No reading at all. Many trainers send none before the wheel turns, so
    /// only the rider knows whose fault that is: [`Findings::pedalled`].
    NothingCame,
    /// The pedals did not turn for [`PEDAL_WAIT`].
    NotPedalled,
    /// It takes no targets, and says so before it is asked.
    NoTargets,
    /// It refused control, or did not answer.
    NoControl(Refusal),
    /// It refused a target, or did not answer.
    NoTarget(Refusal),
    /// The lowest target it states is above the highest of the plan.
    LowestTooHigh,
    /// It gave far more power than it was asked for.
    TooHard { asked_w: u16, got_w: u16 },
    /// The link went and did not come back within [`LINK_WAIT`].
    LinkLost,
    /// It was to let go in between and did not confirm it.
    DidNotLetGo,
    /// A fault of the check itself.
    Failed,
}

/// Everything a check has found out.
#[derive(Debug, Clone)]
pub struct Findings {
    pub plan: CheckPlan,
    /// It was not a real trainer.
    pub simulated: bool,
    /// What the trainer says of its make: checked by `takeapull-ble`, and
    /// never its name.
    pub details: Details,
    pub survey: Survey,
    /// How the cadence came while the rider pedalled easily.
    pub cadence: CadenceSeen,
    /// The targets, in order: easy, higher, easy again.
    pub targets: Vec<Target>,
    /// The last of them at a faster rhythm. `None`: not ridden to its end.
    pub faster: Option<Faster>,
    pub after_stop: Option<AfterStop>,
    /// For [`AfterStop::LetItBe`]: how the target was held at the end of
    /// [`TAKES_UP_WITHIN`], by the measure of the other targets.
    pub after_stop_target: Option<Target>,
    pub relinked: Option<Relinked>,
    pub let_go: LetGo,
    /// It may still brake for a target from before this check, over another
    /// link, and was not there to be asked. That says nothing of the check, and
    /// the rider has to know it all the same.
    pub earlier_load: bool,
    /// How often the link went by itself.
    pub losses: u32,
    /// How often the trainer changed something that nobody had asked for: took
    /// control back, was stopped, or was given another target.
    pub surprises: u32,
    /// How often the computer slept.
    pub sleeps: u32,
    pub halt: Option<Halt>,
    /// The part in which it ended, from 1 to [`PARTS`].
    pub ended_in: usize,
    /// Whether the pedals turn easily now, by the rider. `None`: not asked, or
    /// no answer.
    pub turns_easily: Option<bool>,
    /// Whether the pedals turned, by the rider, after [`Halt::NothingCame`].
    pub pedalled: Option<bool>,
    /// Whether the gear was another one while the pedals turned faster, by the
    /// rider, if [`Judged::asks_for_gear`].
    pub changed_gear: Option<bool>,
    /// It was ridden because the gear had been changed in the one before. Whoever
    /// starts that check says so here, for [`words::outcome`].
    pub in_one_gear: bool,
    /// By the [`plan`], to be drawn over [`CheckPlan::pieces`]: the mean power of
    /// every second of it, up to the last one that was ridden. `None` where no
    /// reading came, or where the check did not stand because a part was over
    /// early. A part that came again is there as it was ridden the last time.
    /// The first part is judged by it, and so is a load that stayed off after the
    /// stop: see [`parts`]. The report has the means of the parts and never this.
    pub per_second: Vec<Option<f64>>,
}

impl Findings {
    /// Of a check that has only just begun.
    pub fn new(plan: CheckPlan, simulated: bool) -> Self {
        Self {
            plan,
            simulated,
            details: Details::default(),
            survey: Survey::default(),
            cadence: CadenceSeen::default(),
            targets: Vec::new(),
            faster: None,
            after_stop: None,
            after_stop_target: None,
            relinked: None,
            let_go: LetGo::NothingAsked,
            earlier_load: false,
            losses: 0,
            surprises: 0,
            sleeps: 0,
            halt: None,
            ended_in: 1,
            turns_easily: None,
            pedalled: None,
            changed_gear: None,
            in_one_gear: false,
            per_second: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    No,
    Now,
    /// With a panic in the course of the check.
    #[cfg(test)]
    Panic,
}

/// Ends a check early.
#[derive(Clone)]
pub struct Stopper(watch::Sender<Stop>);

impl Stopper {
    /// The load goes away now.
    pub fn stop(&self) {
        self.0.send_replace(Stop::Now);
    }

    #[cfg(test)]
    pub(crate) fn panic(&self) {
        self.0.send_replace(Stop::Panic);
    }
}

/// Makes a new link to the trainer each time it is called.
pub(crate) type Linker = Box<dyn FnMut(Taps) -> DeviceTask + Send>;

/// A new link each time to a trainer that a search has heard.
pub(crate) fn over_the_air(
    bluetooth: &Bluetooth,
    trainer: &Identity,
    trace: Option<TraceSender>,
) -> Linker {
    let bluetooth = bluetooth.clone();
    let rule = Rule::Remembered {
        id: trainer.id.clone(),
        name: trainer.name.clone(),
    };
    Box::new(move |taps| {
        let often = device::always_often();
        let taps = Taps {
            trace: trace.clone(),
            ..taps
        };
        device::spawn_later(&bluetooth, DeviceKind::Trainer, rule.clone(), often, taps)
    })
}

/// A trainer that somebody else has a link to, and lends for a check.
pub(crate) struct Loan {
    /// It may still brake for something from before, as far as is known now:
    /// the rider reads that from the start.
    pub is_unsure: bool,
    /// The way to it, once that link is gone. Nobody makes one meanwhile.
    pub free: oneshot::Receiver<Free>,
    /// Closed when it is wanted back, which ends the check.
    pub stays: watch::Receiver<()>,
    /// What is on the brake, as a device task says it and as soon as the check
    /// shows it, and once that nobody has to wait any longer until it lets go. It
    /// is closed once the check has no link any more. Closed without a word,
    /// nobody knows.
    pub word: mpsc::UnboundedSender<DeviceEvent>,
}

pub(crate) struct Free {
    pub link: Linker,
    /// It may still brake for something from before. Only the check can ask it to
    /// let go now.
    pub may_hold: bool,
}

/// The cadence of a rider who does what the check says.
fn does_as_told(view: &View) -> f64 {
    match (view.now, view.aim) {
        (Now::StopPedalling, _) => 0.0,
        (Now::Faster { .. }, Some(Rhythm::Cadence(rpm))) => rpm,
        (Now::Faster { again: false }, _) => 85.0 * FASTER_AIM,
        (Now::Faster { again: true }, _) => 85.0 * FASTER_AIM_AGAIN,
        _ => 85.0,
    }
}

/// Turns the pedals of a simulated trainer until its check is over.
async fn rides(
    trainer: Emulated,
    mut view: watch::Receiver<View>,
    mut rider: impl FnMut(&View) -> f64,
) {
    loop {
        let shown = *view.borrow_and_update();
        trainer.pedal(rider(&shown));
        if view.changed().await.is_err() {
            return;
        }
    }
}

/// How a check gets to its trainer.
enum Way {
    Own(Linker),
    Lent(Loan),
}

/// A check that runs on its own task: whatever becomes of the client that
/// shows it, the trainer is let go of. Dropping it stops it, and the runtime
/// has to live on until then: use [`Check::end`].
pub struct Check {
    view: watch::Receiver<View>,
    stopper: Stopper,
    task: JoinHandle<Findings>,
    /// Until it is written down whether the trainer may still brake, for a check
    /// that has it for itself.
    keeps: Option<JoinHandle<()>>,
}

/// The task of the check is gone, and with it what it found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the check failed")]
pub struct CheckFailed;

impl Check {
    /// Checks the trainer that a search has just heard. `kept`: as in
    /// [`Connections::bluetooth`]; those in doubt have to rest already, see
    /// [`in_doubt`].
    ///
    /// [`Connections::bluetooth`]: crate::Connections::bluetooth
    /// [`in_doubt`]: crate::in_doubt
    pub fn bluetooth(
        bluetooth: &Bluetooth,
        trainer: &Identity,
        plan: CheckPlan,
        kept: Kept,
        trace: Option<TraceSender>,
    ) -> Self {
        let link = over_the_air(bluetooth, trainer, trace);
        Self::kept(link, &trainer.id, plan, kept, false)
    }

    /// One that has the trainer for itself, and lends it to itself: it hears what
    /// the last program has left, and the next one what this check leaves.
    pub(crate) fn kept(
        link: Linker,
        trainer: &str,
        plan: CheckPlan,
        kept: Kept,
        simulated: bool,
    ) -> Self {
        let mut keeper = Keeper::open(kept);
        let doubt = keeper.all().get(trainer).copied();
        let may_hold = doubt.is_some();
        let (free_tx, free) = oneshot::channel();
        let _ = free_tx.send(Free { link, may_hold });
        let (stays_tx, stays) = watch::channel(());
        let (word, mut said) = mpsc::unbounded_channel();
        let loan = Loan {
            is_unsure: !keeper.all().is_empty(),
            free,
            stays,
            word,
        };
        let mut check = Self::lent(loan, plan, simulated);
        let trainer = trainer.to_string();
        check.keeps = Some(tokio::spawn(async move {
            // Nobody wants it back before the check is over.
            let _stays = stays_tx;
            // It says so before it asks for a target. Until then there is what the
            // trainer came with.
            let mut load = Load::of(doubt);
            while let Some(event) = said.recv().await {
                load.hear(&event);
                keeper.set(&trainer, load);
            }
            keeper.set(&trainer, load.at_the_end());
            keeper.finish().await;
        }));
        check
    }

    /// Checks a trainer once it is free. Until then it can be looked at and
    /// stopped as at any other time.
    pub(crate) fn lent(loan: Loan, plan: CheckPlan, simulated: bool) -> Self {
        let beat = match simulated {
            true => Beat::never(),
            false => Beat::of_the_system(),
        };
        Self::run(Way::Lent(loan), plan, None, simulated, beat)
    }

    /// The rider of a simulated trainer does what this check says, until it is
    /// over.
    pub(crate) fn is_ridden_on(&self, trainer: Emulated) {
        tokio::spawn(rides(trainer, self.view(), does_as_told));
    }

    /// Checks a simulated trainer. Its rider does what the check says.
    pub fn simulator(trainer: Emulated, plan: CheckPlan, trace: Option<TraceSender>) -> Self {
        Self::ridden_by(trainer, plan, trace, does_as_told)
    }

    /// The same with a rider of one's own: the cadence for what the check
    /// shows.
    pub fn ridden_by(
        trainer: Emulated,
        plan: CheckPlan,
        trace: Option<TraceSender>,
        rider: impl FnMut(&View) -> f64 + Send + 'static,
    ) -> Self {
        let memory = trainer.memory();
        let link = move |taps| memory.trainer(taps);
        let check = Self::start(Box::new(link), plan, trace, true, Beat::never());
        tokio::spawn(rides(trainer, check.view(), rider));
        check
    }

    fn start(
        link: Linker,
        plan: CheckPlan,
        trace: Option<TraceSender>,
        simulated: bool,
        beat: Beat,
    ) -> Self {
        Self::run(Way::Own(link), plan, trace, simulated, beat)
    }

    fn run(
        way: Way,
        plan: CheckPlan,
        trace: Option<TraceSender>,
        simulated: bool,
        beat: Beat,
    ) -> Self {
        let (stop, stopped) = watch::channel(Stop::No);
        let (view, task) = run::start(way, plan, trace, simulated, beat, stopped);
        Self {
            view,
            stopper: Stopper(stop),
            task,
            keeps: None,
        }
    }

    pub fn view(&self) -> watch::Receiver<View> {
        self.view.clone()
    }

    pub fn stopper(&self) -> Stopper {
        self.stopper.clone()
    }

    /// Waits until the check is over and the trainer has been let go of.
    pub async fn end(self) -> Result<Findings, CheckFailed> {
        let found = self.task.await.map_err(|_| CheckFailed);
        if let Some(keeps) = self.keeps {
            let _ = keeps.await;
        }
        found
    }
}
