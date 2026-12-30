//! The course of a check, and the watch over the trainer during it.

use std::future::{Future, poll_fn};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use takeapull_ble::device::{Cut, DeviceTask, Taps, TraceSender, Traffic, TrafficSender};
use takeapull_core::device::{
    Capabilities, Command, DeviceEvent, Hold, Notice, PowerRange, Reading, Refusal, Request, Status,
};
use takeapull_core::session::Sensor;
use tokio::sync::oneshot::error::TryRecvError;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep};

use super::judge::{Holder, SpeedFrom, speed_from, who_holds};
use super::plan::{self, PerSecond};
use super::rider::{Rider, Stretch};
use super::{
    AfterStop, Brake, COMES_DOWN_WITHIN, CheckPlan, FASTER, FASTER_AIM, FASTER_AIM_AGAIN,
    FASTER_JUDGED, FREE, Faster, Findings, Free, HOLD, HOLD_AGAIN, HOLD_UP, Halt, JUDGED,
    LINK_WAIT, LetGo, Linker, Loan, Now, PARTS, PEDAL_WAIT, RELINK, Relinked, Rhythm, Ridden,
    STAND, STILL_FOR, Stop, TAKES_UP_JUDGED, TAKES_UP_WITHIN, TOO_HARD_FOR, Target, View, Way,
    too_hard_w,
};
use crate::awake::Beat;
use crate::devices::{Closing, Last, SHUTDOWN_WAIT, ShutdownError};
use crate::doubt::{Keeper, Load};
use crate::steps::{StepAnalysis, band_w};

/// How often the view is brought up to date.
const TICK: Duration = Duration::from_millis(200);
/// How long the rider can read why a target comes again.
const NOTICE: Duration = Duration::from_secs(5);
/// After the pedals stood still the rider has this long to go on. Then the
/// load is taken away, so that the start is easier.
const GO_ON_WAIT: Duration = Duration::from_secs(20);
/// How long to wait for the pedals to stand still when that was asked for.
const STOP_WAIT: Duration = Duration::from_secs(12);
/// The target is held again for at least this long after the trainer was found
/// again.
const HOLD_AFTER_RELINK: Duration = Duration::from_secs(8);
/// A trainer that leaves out the power for this long while it holds a target
/// cannot be watched.
const WITHOUT_POWER: Duration = Duration::from_secs(5);
/// How long the pedals turn without a reading of power before the trainer
/// counts as one that sends none.
const POWER_WAIT: Duration = Duration::from_secs(10);
/// How often control is taken back from whoever took it.
const TAKE_BACK: u32 = 3;
/// How long to wait for the trainer to let go: longer than the device task
/// needs to give up.
const LET_GO_WAIT: Duration = Duration::from_secs(12);
/// How long the check waits for its make, a little longer than the device task
/// does.
const MAKE_WAIT: Duration = Duration::from_secs(3);
/// When the app closes: how long a trainer whose link went is waited for. It
/// leaves enough of [`SHUTDOWN_WAIT`] to ask it.
const COMES_BACK_WITHIN: Duration = Duration::from_secs(10);
/// How often it is asked to let go at the end, each time over a new link.
const LET_GO_TRIES: u32 = 2;

pub(super) fn start(
    way: Way,
    plan: CheckPlan,
    trace: Option<TraceSender>,
    simulated: bool,
    beat: Beat,
    stopped: watch::Receiver<Stop>,
) -> (watch::Receiver<View>, JoinHandle<Findings>) {
    let (seen, flow) = before_the_start(way, plan, trace, simulated, beat, stopped);
    (seen, tokio::spawn(flow.run()))
}

fn before_the_start(
    way: Way,
    plan: CheckPlan,
    trace: Option<TraceSender>,
    simulated: bool,
    beat: Beat,
    stopped: watch::Receiver<Stop>,
) -> (watch::Receiver<View>, Flow) {
    let (link, lender, is_unsure) = match way {
        Way::Own(link) => (Some(link), None, false),
        Way::Lent(loan) => {
            let is_unsure = loan.is_unsure;
            (None, Some(Lender::of(loan)), is_unsure)
        }
    };
    let (view, seen) = watch::channel(View {
        now: Now::Linking,
        brake: match is_unsure {
            true => Brake::Unknown,
            false => Brake::Free,
        },
        part: 1,
        left: None,
        second: 0,
        asked_w: None,
        power_w: None,
        rhythm: None,
        aim: None,
        simulated,
    });
    let (heard, traffic) = mpsc::unbounded_channel();
    let flow = Flow {
        link,
        lender,
        was_left: is_unsure,
        plan,
        trace,
        beat,
        stopped,
        view,
        now: Now::Linking,
        part: 1,
        until: None,
        second: 0,
        per_second: PerSecond::default(),
        aim: None,
        device: None,
        load: match is_unsure {
            true => Load::unknown(),
            false => Load::default(),
        },
        said: Hold::Nothing,
        heard,
        traffic,
        cut: Cut::default(),
        looks_since: None,
        linked: false,
        lost_at: None,
        stands_since: None,
        has_owed: false,
        in_control: false,
        asked_w: None,
        is_taken: false,
        has_asked: false,
        is_to_let_go: false,
        capabilities: None,
        rider: Rider::default(),
        turns_since: None,
        has_readings: false,
        hard_since: None,
        hard_until: None,
        found: Findings::new(plan, simulated),
    };
    (seen, flow)
}

/// What the check reacts to; everything else it has only noted down.
enum Heard {
    Reading(Reading),
    /// The link went.
    Lost,
    /// It let go in between, or did not.
    Released(bool),
    /// Somebody else changed what the trainer does.
    Taken,
    /// It has said its make, or nothing of it.
    Make,
    /// The computer slept.
    Slept,
    /// The view was brought up to date, and nothing else.
    Tick,
}

/// The trainer was asked to let go, over the link that is up.
struct Asked {
    at: Instant,
    /// It has let go and knows no reset: its link is dropped for that, and comes
    /// back.
    drops_it: bool,
}

/// What has come of that.
enum Word {
    /// Nothing is on the brake, and the next target can come.
    Free,
    Refused,
    Silent,
    LinkGone,
}

/// Whoever has lent the trainer.
struct Lender {
    /// `None`: it is here.
    free: Option<oneshot::Receiver<Free>>,
    stays: watch::Receiver<()>,
    word: mpsc::UnboundedSender<DeviceEvent>,
    /// What it has heard last of the brake.
    told: Option<Brake>,
    /// It does not wait any longer until the trainer lets go.
    is_done: bool,
}

impl Lender {
    fn of(loan: Loan) -> Self {
        Self {
            free: Some(loan.free),
            stays: loan.stays,
            word: loan.word,
            told: None,
            is_done: false,
        }
    }

    /// The app closes, and gives everybody [`SHUTDOWN_WAIT`].
    fn wants_it_back(&self) -> bool {
        self.stays.has_changed().is_err()
    }

    /// Says what is on the brake, in the words of a device, whenever that is
    /// something else. A doubt is written down for that, and a program that is
    /// killed has no time for it later. `said`: what the trainer has said last.
    fn tell(&mut self, brake: Brake, said: Hold) {
        if self.told.replace(brake) == Some(brake) {
            return;
        }
        self.say(DeviceEvent::Holding(match brake {
            Brake::Free => Hold::Nothing,
            Brake::Loaded if said != Hold::Nothing => said,
            // The first target may be on the brake before there is an answer.
            Brake::Loaded => Hold::Coming,
            Brake::Unknown => Hold::Unsure,
        }));
    }

    /// Nobody has to wait any longer until the trainer lets go.
    fn release(&mut self) {
        if !std::mem::replace(&mut self.is_done, true) {
            self.say(DeviceEvent::Released);
        }
    }

    fn say(&self, own: DeviceEvent) {
        // The app may be gone, and then nobody hears it.
        let _ = self.word.send(own);
    }
}

struct Flow {
    /// `None` as long as somebody else has the trainer.
    link: Option<Linker>,
    lender: Option<Lender>,
    /// It came with a load from before, or may have, and has not said since that
    /// it let go of that.
    was_left: bool,
    plan: CheckPlan,
    trace: Option<TraceSender>,
    /// Every [`TICK`] at the latest.
    beat: Beat,
    stopped: watch::Receiver<Stop>,
    view: watch::Sender<View>,
    now: Now,
    part: usize,
    /// When the part shown is over.
    until: Option<Instant>,
    /// Of the plan: [`View::second`].
    second: u32,
    per_second: PerSecond,
    aim: Option<Rhythm>,
    /// `None`: no link was made, or it is closed, or its task is gone.
    device: Option<DeviceTask>,
    /// What the trainer may still brake for. It outlives every link.
    load: Load,
    /// What the task of this link has said last of the brake, which it does not say
    /// twice. It begins with what it was told when it was opened.
    said: Hold,
    heard: TrafficSender,
    traffic: mpsc::UnboundedReceiver<Traffic>,
    /// Set before its end cuts the link.
    cut: Cut,
    /// Since when it is looked for over this link. After a cut that may be later
    /// than the cut: see [`Cut`].
    looks_since: Option<Instant>,
    /// Its link is up, and what it is told gets there.
    linked: bool,
    lost_at: Option<Instant>,
    /// Since when its link stands still: it owes an answer, and the app cannot
    /// end the link for that, as on Windows. Nothing gets to it before the
    /// system has done so. For its load that is the same as no link at all.
    stands_since: Option<Instant>,
    /// It has left a target or the request to let go without an answer before, and
    /// its link has gone over that, or stood still.
    has_owed: bool,
    in_control: bool,
    asked_w: Option<u16>,
    /// It has confirmed that target.
    is_taken: bool,
    /// A target was asked for since a link was last closed.
    has_asked: bool,
    /// The trainer was asked to let go, and its link has been up since.
    is_to_let_go: bool,
    capabilities: Option<Capabilities>,
    rider: Rider,
    /// Since when the pedals turn without a stop.
    turns_since: Option<Instant>,
    /// There was a reading that tells of the pedals.
    has_readings: bool,
    /// Since when it gives far more than it was asked for.
    hard_since: Option<Instant>,
    /// It may do so until then.
    hard_until: Option<Instant>,
    found: Findings,
}

impl Flow {
    async fn run(mut self) -> Findings {
        let halt = match caught(self.course()).await {
            Some(Ok(())) => None,
            Some(Err(halt)) => Some(halt),
            None => Some(Halt::Failed),
        };
        self.found.halt = halt;
        self.found.ended_in = self.part;
        self.aim = None;
        self.show_letting_go();
        // It does not depend on what may have panicked before.
        if caught(self.close(true)).await.is_none() {
            let is_free = self.shut(true).await;
            if !is_free {
                self.found.let_go = LetGo::NotConfirmed;
            }
        }
        self.give_back();
        self.show(Now::Over, None);
        self.found.per_second = self.per_second.means();
        self.found
    }

    /// The trainer has let go. Whoever waits for that need not wait for the link.
    fn tell_the_lender(&mut self) {
        self.publish();
        if let Some(lender) = self.lender.as_mut().filter(|own| own.free.is_none()) {
            lender.release();
        }
    }

    /// The last word to whoever has lent the trainer. The link is closed.
    fn give_back(&mut self) {
        let Some(mut lender) = self.lender.take() else {
            return;
        };
        let brake = match lender.free.take() {
            None => self.brake(),
            // It may have become free this very moment.
            Some(mut free) => {
                free.close();
                match free.try_recv() {
                    Ok(Free { may_hold: true, .. }) => Brake::Unknown,
                    _ => Brake::Free,
                }
            }
        };
        lender.tell(brake, self.said);
        lender.release();
    }

    // ---- the course ----------------------------------------------------

    async fn course(&mut self) -> Result<(), Halt> {
        self.wait_until_free().await?;
        self.open();
        self.wait_for_link(Now::Linking, Instant::now() + LINK_WAIT, Halt::NoLink)
            .await?;
        if self.was_left {
            // Before anything else, as after a loss.
            self.come_back().await?;
            self.was_left = false;
        }
        self.pedal_easily().await?;

        for (part, watts, long) in [
            (2, self.plan.easy_w(), HOLD),
            (3, self.plan.up_w(), HOLD_UP),
        ] {
            self.part = part;
            let target = self.target(watts, long).await?;
            self.found.targets.push(target);
        }
        self.part = 4;
        self.last_target().await?;

        self.part = 5;
        self.found.after_stop = self.stand_still().await?;

        self.part = PARTS;
        self.drop_the_link().await
    }

    /// The pedals turn and nothing is asked of the trainer: what does it send?
    async fn pedal_easily(&mut self) -> Result<(), Halt> {
        self.wait_for_pedals().await?;
        let mut begun = Instant::now();
        self.show(Now::PedalEasily, Some(begun + FREE));
        while Instant::now() < begun + FREE {
            match self.next().await? {
                heard @ (Heard::Lost | Heard::Slept) => {
                    self.come_back().await?;
                    if let Heard::Slept = heard {
                        begun = Instant::now();
                    }
                    self.show(Now::PedalEasily, Some(begun + FREE));
                }
                _ if self.rider.turns
                    && self.rider.last_power.is_none()
                    && begun.elapsed() >= POWER_WAIT =>
                {
                    return Err(Halt::NoPower);
                }
                _ => {}
            }
        }
        self.found.cadence = self.found.survey.cadence();
        if self.capabilities.is_some_and(|own| !own.target_power) {
            return Err(Halt::NoTargets);
        }
        Ok(())
    }

    /// One target. When the rider or the link kept it from being judged, it
    /// comes once more.
    async fn target(&mut self, watts: u16, long: Duration) -> Result<Target, Halt> {
        let first = self.one_target(watts, long).await?;
        if first.is_held() || !first.ridden.comes_again() {
            return Ok(first);
        }
        self.again(first.ridden).await?;
        self.one_target(watts, long).await
    }

    /// Takes the load away and says why the last part comes again.
    async fn again(&mut self, ridden: Ridden) -> Result<(), Halt> {
        self.show(Now::Again(ridden), None);
        self.unload().await?;
        let until = Instant::now() + NOTICE;
        self.show(Now::Again(ridden), Some(until));
        while Instant::now() < until {
            self.next().await?;
        }
        Ok(())
    }

    /// The easy target again, and at its end a faster rhythm. Both come once
    /// more if the faster one was cut short.
    async fn last_target(&mut self) -> Result<(), Halt> {
        let watts = self.plan.easy_w();
        let target = self.target(watts, HOLD_AGAIN).await?;
        self.found.targets.push(target);
        self.found.faster = match self.faster(&target).await? {
            Ok(own) => own,
            Err(ridden) => {
                self.again(ridden).await?;
                let target = self.one_target(watts, HOLD_AGAIN).await?;
                let own = self.faster(&target).await?.unwrap_or_default();
                if own.is_some() {
                    self.found.targets.pop();
                    self.found.targets.push(target);
                }
                own
            }
        };
        Ok(())
    }

    /// The target stays, and the pedals turn clearly faster: only a trainer in
    /// control keeps its watts then. `None` if there is nothing to compare.
    /// `Err` says what cut it short, and the load is gone then.
    async fn faster(&mut self, target: &Target) -> Result<Result<Option<Faster>, Ridden>, Halt> {
        let usual = target.pace.filter(|_| target.is_held());
        let Some((usual, rhythm)) = usual.and_then(|own| Some((own, own.rhythm()?))) else {
            return Ok(Ok(None));
        };
        let speed_tells = speed_from(&self.found.targets) != SpeedFrom::Watts;
        let mut taken = 0;
        let mut found = None;
        for (again, factor) in [(false, FASTER_AIM), (true, FASTER_AIM_AGAIN)] {
            self.aim = Some(rhythm.times(factor));
            let begun = Instant::now();
            self.show(Now::Faster { again }, Some(begun + FASTER));
            let mut stretch = Stretch::default();
            while begun.elapsed() < FASTER {
                let heard = self.next().await?;
                if let Heard::Reading(reading) = &heard
                    && begun.elapsed() >= FASTER - FASTER_JUDGED
                {
                    stretch.add(reading);
                }
                if let Some(cut) = self.cut_by(&heard, &mut taken)? {
                    self.aim = None;
                    self.after_a_cut(cut).await?;
                    return Ok(Err(cut));
                }
            }
            found = stretch.pace().map(|faster| Faster { usual, faster });
            let holder = found.map(|own| who_holds(&own, speed_tells));
            // Another gear stays another gear. Only the rider can tell more.
            if let Some(Holder::Trainer | Holder::Legs | Holder::OtherGear) = holder {
                break;
            }
        }
        self.aim = None;
        Ok(Ok(found))
    }

    async fn one_target(&mut self, watts: u16, long: Duration) -> Result<Target, Halt> {
        self.come_back().await?;
        self.wait_for_pedals().await?;
        let asked_w = self.fits(watts)?;
        let begun = Instant::now();
        let ms = |at: Instant| at.saturating_duration_since(begun).as_millis() as u64;
        let before = self.rider.power.iter();
        let before = before.map(|&(at, w)| (begun.duration_since(at).as_millis() as u64, w));
        let mut analysis = StepAnalysis::new(asked_w).after(before.collect());
        self.now = Now::Hold;
        self.until = Some(begun + long);
        self.ask(asked_w);
        let judged_from = long - JUDGED;
        let mut stretch = Stretch::default();
        let mut taken = 0;
        let mut cut = None;
        while begun.elapsed() < long && cut.is_none() {
            let heard = self.next().await?;
            if let Heard::Reading(reading) = &heard {
                if let Some(power_w) = reading.power_w {
                    analysis.add(ms(Instant::now()), power_w);
                }
                if begun.elapsed() >= judged_from {
                    stretch.add(reading);
                }
            }
            cut = self.cut_by(&heard, &mut taken)?;
        }
        if let Some(cut) = cut {
            self.after_a_cut(cut).await?;
        }
        let held = analysis.held(judged_from.as_millis() as u64);
        Ok(Target {
            asked_w,
            held: held.filter(|_| cut.is_none()),
            reached: analysis.reached_ms().map(Duration::from_millis),
            pace: stretch.pace().filter(|_| cut.is_none()),
            ridden: cut.unwrap_or_else(|| stretch.ridden()),
        })
    }

    /// Whether something ends a target before its time. One that somebody else
    /// took away is asked for again, some times.
    fn cut_by(&mut self, heard: &Heard, taken: &mut u32) -> Result<Option<Ridden>, Halt> {
        match heard {
            Heard::Lost => return Ok(Some(Ridden::WithoutLink)),
            Heard::Slept => return Ok(Some(Ridden::Slept)),
            Heard::Taken => {
                *taken += 1;
                if *taken > TAKE_BACK {
                    return Err(Halt::NoControl(Refusal::NotPermitted));
                }
                if let Some(watts) = self.asked_w {
                    self.ask(watts);
                }
            }
            Heard::Reading(_) | Heard::Released(_) | Heard::Make | Heard::Tick => {}
        }
        let stands = self.rider.stands_still(Instant::now());
        Ok(stands.then_some(Ridden::StoodStill))
    }

    /// Takes away the load of a target that ended before its time.
    async fn after_a_cut(&mut self, cut: Ridden) -> Result<(), Halt> {
        match cut {
            Ridden::WithoutLink | Ridden::Slept => self.come_back().await,
            _ => self.unload().await,
        }
    }

    /// The pedals stop under the easy target, and go on.
    async fn stand_still(&mut self) -> Result<Option<AfterStop>, Halt> {
        // The target before this one may have ended without its load.
        if self.asked_w.is_none() {
            self.come_back().await?;
            self.wait_for_pedals().await?;
            let watts = self.fits(self.plan.easy_w())?;
            self.ask(watts);
        }
        let asked = Instant::now();
        self.show(Now::StopPedalling, Some(asked + STILL_FOR + STAND));
        let mut stood = None;
        loop {
            if let Heard::Lost | Heard::Taken | Heard::Slept = self.next().await? {
                return Ok(None);
            }
            let now = Instant::now();
            match self.rider.still_since {
                Some(since) => stood = Some(since),
                None if stood.is_some() => break,
                None if asked.elapsed() >= STOP_WAIT => return Ok(Some(AfterStop::NotRidden)),
                None => {}
            }
            if stood.is_some_and(|at| now.duration_since(at) >= STAND) {
                break;
            }
        }

        let asked = Instant::now();
        self.show(Now::GoOn, None);
        while !self.rider.turns {
            if asked.elapsed() >= GO_ON_WAIT {
                self.unload().await?;
                return Ok(None);
            }
            if let Heard::Lost | Heard::Taken | Heard::Slept = self.next().await? {
                return Ok(None);
            }
        }
        let on = Instant::now();
        self.show(Now::GoOn, Some(on + TAKES_UP_WITHIN));
        // What it sent before the pedals turned says nothing of its target.
        self.rider.power.clear();
        let asked_w = self.asked_w.unwrap_or_default();
        let judged_from = TAKES_UP_WITHIN - TAKES_UP_JUDGED;
        let mut analysis = StepAnalysis::new(asked_w);
        let mut stretch = Stretch::default();
        while on.elapsed() < TAKES_UP_WITHIN {
            let reading = match self.next().await? {
                Heard::Lost | Heard::Taken | Heard::Slept => return Ok(None),
                Heard::Reading(own) => own,
                _ => continue,
            };
            let near = |own: f64| (own - f64::from(asked_w)).abs() <= band_w(asked_w);
            if self.rider.power_3s().is_some_and(near) {
                return Ok(Some(AfterStop::TookUp(on.elapsed())));
            }
            if on.elapsed() >= judged_from {
                stretch.add(&reading);
                if let Some(power_w) = reading.power_w {
                    analysis.add(on.elapsed().as_millis() as u64, power_w);
                }
            }
        }
        self.found.after_stop_target = Some(Target {
            asked_w,
            held: analysis.held(judged_from.as_millis() as u64),
            reached: None,
            pace: stretch.pace(),
            ridden: stretch.ridden(),
        });
        Ok(Some(AfterStop::LetItBe))
    }

    /// How long the trainer is looked for, or was until it was there.
    fn looked_for(&self) -> Duration {
        self.looks_since.map_or(Duration::ZERO, |at| at.elapsed())
    }

    /// Drops the link, as when the computer goes out of reach, and looks for
    /// the trainer again.
    ///
    /// The trainer lets go before the link does: what an unknown one does with
    /// its load once nobody is there is not for a stranger's legs to find out.
    async fn drop_the_link(&mut self) -> Result<(), Halt> {
        self.show(Now::LinkDropped, None);
        self.cut.set();
        self.close(false).await;
        if !self.found.let_go.is_sure() {
            return Err(Halt::DidNotLetGo);
        }
        let dropped = Instant::now();
        self.open();
        // It takes control and starts, as at the beginning of a ride. A target
        // has to wait until the pedals turn.
        self.send(Command::Start);
        let mut linked = None;
        while !self.in_control {
            let since = self.looks_since.unwrap_or_else(Instant::now);
            if since.elapsed() >= LINK_WAIT {
                self.found.relinked = Some(match linked {
                    Some(_) => Relinked::NoControl,
                    None => Relinked::NotFound,
                });
                return Ok(());
            }
            match self.next().await {
                Err(Halt::NoControl(_)) => {
                    self.found.relinked = Some(Relinked::NoControl);
                    return Ok(());
                }
                // Nobody knows how long it took then.
                Ok(Heard::Slept) => return Ok(()),
                // What was wanted over that link is forgotten with it.
                Ok(Heard::Lost) => {
                    linked = None;
                    self.send(Command::Start);
                }
                other => drop(other?),
            }
            if self.linked && linked.is_none() {
                linked = Some(self.looked_for());
            }
        }
        let in_control = self.looked_for();
        self.found.relinked = Some(Relinked::Found {
            linked: linked.unwrap_or(in_control),
            in_control,
        });
        let until = (dropped + RELINK).max(Instant::now() + HOLD_AFTER_RELINK);
        self.show(Now::Hold, Some(until));
        while Instant::now() < until {
            if self.asked_w.is_none() && self.rider.turns && self.linked {
                let watts = self.fits(self.plan.easy_w())?;
                self.ask(watts);
            }
            if let Heard::Lost | Heard::Taken | Heard::Slept = self.next().await? {
                return Ok(());
            }
            if self.rider.stands_still(Instant::now()) {
                // Off the bike already: nothing more is needed of the legs.
                return Ok(());
            }
        }
        Ok(())
    }

    // ---- waiting -------------------------------------------------------

    /// Waits until nobody else has a link to the trainer. Two at the same time
    /// must never be.
    async fn wait_until_free(&mut self) -> Result<(), Halt> {
        // Whoever has it needs no longer than this to let go of it.
        let until = Instant::now() + SHUTDOWN_WAIT;
        while let Some(lender) = &mut self.lender
            && let Some(free) = &mut lender.free
        {
            match free.try_recv() {
                Ok(own) => {
                    lender.free = None;
                    self.link = Some(own.link);
                    self.was_left = own.may_hold;
                    self.load = match own.may_hold {
                        true => Load::unknown(),
                        false => Load::default(),
                    };
                }
                // There is no trainer any more, or no app.
                Err(TryRecvError::Closed) => return Err(Halt::Stopped),
                Err(TryRecvError::Empty) if Instant::now() >= until => return Err(Halt::Failed),
                Err(TryRecvError::Empty) => {
                    self.next().await?;
                }
            }
        }
        Ok(())
    }

    /// Waits until the trainer is linked and has said what it can do.
    async fn wait_for_link(
        &mut self,
        now: Now,
        mut until: Instant,
        halt: Halt,
    ) -> Result<(), Halt> {
        while !(self.linked && self.capabilities.is_some()) {
            self.show(now, Some(until));
            if Instant::now() >= until {
                return Err(halt);
            }
            let stood_still = self.stands_since.is_some();
            let heard = self.next().await?;
            // One that stood still cannot be looked for before it is gone.
            let is_gone = stood_still && matches!(heard, Heard::Lost);
            if is_gone || matches!(heard, Heard::Slept) {
                until = Instant::now() + LINK_WAIT;
            }
        }
        Ok(())
    }

    /// Waits for a link that went, if it did, and takes the load away that the
    /// trainer may have kept. Also when the link goes once more meanwhile.
    async fn come_back(&mut self) -> Result<(), Halt> {
        let mut begun = Instant::now();
        loop {
            if let Some(gone_at) = self.gone_at() {
                let stood_still = self.stands_since.is_some();
                self.wait_for_link(Now::LinkLost, gone_at + LINK_WAIT, Halt::LinkLost)
                    .await?;
                if stood_still {
                    // As long as it stood, nobody could look for it.
                    begun = Instant::now();
                }
            }
            // A target that is still asked for is no load that was left.
            let is_left = self.load.may_hold() && self.asked_w.is_none();
            if !self.load.is_unsure() && !is_left {
                return Ok(());
            }
            if begun.elapsed() >= LINK_WAIT {
                return Err(Halt::LinkLost);
            }
            self.unload().await?;
        }
    }

    async fn wait_for_pedals(&mut self) -> Result<(), Halt> {
        let mut until = Instant::now() + PEDAL_WAIT;
        while !self.rider.turns {
            self.show(Now::StartPedalling, Some(until));
            if Instant::now() >= until {
                // Many send nothing at all before the wheel turns.
                return Err(match self.has_readings {
                    true => Halt::NotPedalled,
                    false => Halt::NothingCame,
                });
            }
            if let Heard::Lost | Heard::Slept = self.next().await? {
                self.come_back().await?;
                until = Instant::now() + PEDAL_WAIT;
            }
        }
        Ok(())
    }

    /// The next thing that happens, [`TICK`] later at the latest, unless the
    /// rider wants to stop.
    async fn next(&mut self) -> Result<Heard, Halt> {
        let mut stopped = self.stopped.clone();
        let stop = async move {
            // A client that is gone wants it stopped as well.
            let _asked = stopped.wait_for(|own| *own != Stop::No).await;
            #[cfg(test)]
            assert!(!_asked.is_ok_and(|own| *own == Stop::Panic), "made up");
        };
        let stays = self.lender.as_ref().map(|own| own.stays.clone());
        let is_wanted_back = async move {
            match stays {
                Some(mut own) => while own.changed().await.is_ok() {},
                None => std::future::pending().await,
            }
        };
        let heard = tokio::select! {
            biased;
            () = stop => return Err(Halt::Stopped),
            () = is_wanted_back => return Err(Halt::Stopped),
            heard = self.hear() => heard?,
        };
        self.watch()?;
        self.publish();
        Ok(heard)
    }

    /// The same whatever the rider wants.
    async fn hear(&mut self) -> Result<Heard, Halt> {
        let events = self.device.as_mut().map(|own| &mut own.events);
        let event = async move {
            match events {
                Some(events) => events.recv().await,
                None => std::future::pending().await,
            }
        };
        let event = tokio::select! {
            biased;
            event = event => Some(event),
            () = sleep(TICK) => None,
        };
        let has_slept = self.beat.has_slept();
        let heard = match event {
            Some(Some(event)) => self.take_in(event),
            // The device task has ended by itself: a fault of ours. Nobody has
            // told the trainer anything.
            Some(None) => {
                self.forget_target();
                self.load.is_out_of_sight();
                self.device = None;
                self.linked = false;
                self.stands_since = None;
                self.in_control = false;
                return Err(Halt::Failed);
            }
            None => Ok(Heard::Tick),
        };
        if !has_slept {
            return heard;
        }
        // Whatever it was told before, nobody has watched over it since.
        self.forget_target();
        self.load.is_out_of_sight();
        self.found.sleeps += 1;
        self.rider = self.rider.after_a_break();
        Ok(Heard::Slept)
    }

    /// The trainer has left something without an answer, and its link has gone over
    /// that or stands still, whichever the system does. Once is a link that was
    /// lost. A rider is not left a third time with a load that nobody can take away.
    fn leaves_unanswered(&mut self, own: Halt) -> Result<(), Halt> {
        match std::mem::replace(&mut self.has_owed, true) {
            false => Ok(()),
            true => Err(own),
        }
    }

    /// Nothing gets to the trainer any more, over this link at least.
    fn goes_out_of_reach(&mut self) {
        self.linked = false;
        self.in_control = false;
        self.is_to_let_go = false;
        self.rider = self.rider.after_a_break();
        // It is not to brake for the old target once it is back.
        self.send(Command::Release);
    }

    /// Since when the trainer cannot be asked. It is looked for from then on.
    fn gone_at(&self) -> Option<Instant> {
        self.lost_at.or(self.stands_since)
    }

    fn take_in(&mut self, event: DeviceEvent) -> Result<Heard, Halt> {
        self.survey();
        let is_unanswered = self.asked_w.is_some() && !self.is_taken;
        match event {
            DeviceEvent::Holding(own) => {
                self.said = own;
                self.is_taken |= own.watts().is_some();
            }
            // It may have reached the trainer before the link went.
            DeviceEvent::Status(Status::Lost) | DeviceEvent::Blocked => self.forget_target(),
            // The device task says what is left then.
            DeviceEvent::Refused {
                request: Request::TakeControl | Request::Command(Command::SetTargetPower { .. }),
                ..
            } => self.asked_w = None,
            _ => {}
        }
        self.load.hear(&event);
        let now = Instant::now();
        Ok(match event {
            DeviceEvent::Status(Status::Connected) => {
                self.linked = true;
                self.in_control = false;
                (self.lost_at, self.stands_since) = (None, None);
                Heard::Tick
            }
            DeviceEvent::Status(Status::InControl) => {
                self.in_control = true;
                Heard::Tick
            }
            DeviceEvent::Status(Status::Lost) => {
                self.lost_at = Some(now);
                if self.stands_since.take().is_none() {
                    self.found.losses += 1;
                }
                self.goes_out_of_reach();
                if is_unanswered {
                    self.leaves_unanswered(Halt::NoTarget(Refusal::NoResponse))?;
                }
                Heard::Lost
            }
            DeviceEvent::Blocked => {
                self.stands_since = Some(now);
                self.found.losses += 1;
                let lets_go = self.is_to_let_go;
                self.goes_out_of_reach();
                self.leaves_unanswered(match lets_go {
                    true => Halt::DidNotLetGo,
                    false => Halt::NoTarget(Refusal::NoResponse),
                })?;
                Heard::Lost
            }
            DeviceEvent::Status(Status::Connecting | Status::Reconnecting) => {
                self.looks_since.get_or_insert(now);
                Heard::Tick
            }
            DeviceEvent::Capabilities(own) => {
                self.capabilities = Some(own);
                if self.stands_since.take().is_some() {
                    // The answer came after all, and its link is good again.
                    self.linked = true;
                }
                Heard::Tick
            }
            DeviceEvent::Details(own) => {
                self.found.details = own;
                Heard::Make
            }
            DeviceEvent::Reading(reading) => {
                let told = (reading.power_w, reading.cadence_rpm, reading.speed_kph);
                if told != (None, None, None) {
                    self.has_readings = true;
                    self.rider.read(now, &reading);
                }
                if let (Some(second), Some(power_w)) = (self.stands_at(now), reading.power_w) {
                    self.per_second.add(second, power_w);
                }
                Heard::Reading(reading)
            }
            DeviceEvent::Refused { request, reason } => match request {
                // That comes of the link that stands still, which is known.
                Request::Command(_) if self.stands_since.is_some() => Heard::Tick,
                Request::TakeControl => return Err(Halt::NoControl(reason)),
                Request::Command(Command::SetTargetPower { .. }) => {
                    return Err(Halt::NoTarget(reason));
                }
                Request::Release => Heard::Released(false),
                // Many trainers know no start and no stop.
                Request::Command(_) => Heard::Tick,
            },
            DeviceEvent::Released => {
                // It says only that nobody waits any longer, and may still be
                // the answer to a question before the last one. Of the brake
                // counts what was said before it. If that is nothing, a target
                // that was on its way has never got to the trainer.
                if self.is_to_let_go && self.said == Hold::Nothing {
                    self.load = Load::default();
                }
                Heard::Released(true)
            }
            DeviceEvent::Notice(notice) => {
                self.found.surprises += 1;
                match notice {
                    Notice::ControlLost | Notice::Reset if self.asked_w.is_some() => Heard::Taken,
                    _ => Heard::Tick,
                }
            }
            _ => Heard::Tick,
        })
    }

    fn survey(&mut self) {
        while let Ok(traffic) = self.traffic.try_recv() {
            self.found.survey.hear(&traffic);
        }
    }

    /// Whether the trainer still does what it may, while it holds a target.
    fn watch(&mut self) -> Result<(), Halt> {
        let now = Instant::now();
        self.rider.listen(now);
        self.turns_since = match self.rider.turns {
            true => self.turns_since.or(Some(now)),
            false => None,
        };
        let Some(asked_w) = self.asked_w else {
            self.hard_since = None;
            return Ok(());
        };
        // Some say nothing while the pedals stand, and their cadence before their
        // power.
        let without_power = self.rider.last_power.zip(self.turns_since);
        let without_power = without_power.map(|(last, turns)| now - last.max(turns));
        if without_power.is_some_and(|own| own >= WITHOUT_POWER) {
            return Err(Halt::NoPower);
        }
        let may = self.hard_until.is_some_and(|until| now < until);
        match self.rider.power_3s() {
            Some(got) if got > too_hard_w(asked_w) && !may => {
                let since = *self.hard_since.get_or_insert(now);
                if now.duration_since(since) >= TOO_HARD_FOR {
                    return Err(Halt::TooHard {
                        asked_w,
                        got_w: got.round() as u16,
                    });
                }
            }
            _ => self.hard_since = None,
        }
        Ok(())
    }

    // ---- the trainer ---------------------------------------------------

    fn open(&mut self) {
        let Some(link) = &mut self.link else {
            return;
        };
        let may_hold = self.load.may_hold();
        self.cut = Cut::default();
        let task = link(Taps {
            traffic: Some(self.heard.clone()),
            only_listen_in: true,
            trace: self.trace.clone(),
            may_hold,
            cut: self.cut.clone(),
        });
        self.looks_since = None;
        self.said = match may_hold {
            true => Hold::Unsure,
            false => Hold::Nothing,
        };
        self.device = Some(task);
        self.linked = false;
        self.in_control = false;
        self.asked_w = None;
        self.is_to_let_go = false;
        (self.lost_at, self.stands_since) = (None, None);
        self.capabilities = None;
        self.rider = self.rider.after_a_break();
        // Nobody has listened while the link before was closed.
        self.beat.has_slept();
    }

    fn send(&mut self, command: Command) {
        if let Some(own) = &self.device {
            // One that is gone is noticed by its events.
            let _ = own.commands.send(command);
        }
    }

    /// The target nearest to `watts` that the trainer takes and that is not
    /// above it, or the lowest it takes.
    fn fits(&self, watts: u16) -> Result<u16, Halt> {
        let range = self.capabilities.and_then(|own| own.power_range);
        let fitting = range.map_or(watts, |own| at_most(own, watts));
        if fitting > self.plan.up_w() {
            return Err(Halt::LowestTooHigh);
        }
        Ok(fitting)
    }

    /// Asks for a target from [`Flow::fits`]. This is the only place that
    /// does.
    fn ask(&mut self, watts: u16) {
        let watts = watts.min(self.plan.up_w());
        self.asked_w = Some(watts);
        self.is_taken = self.said == Hold::Power(watts);
        self.has_asked = true;
        self.is_to_let_go = false;
        // What the rider reads is true before the trainer brakes.
        self.publish();
        self.hard_since = None;
        let hard = |own: f64| own > too_hard_w(watts);
        let is_hard = self.rider.power_3s().is_some_and(hard);
        self.hard_until = is_hard.then(|| Instant::now() + COMES_DOWN_WITHIN);
        self.send(Command::SetTargetPower { watts });
    }

    /// No target is asked for any more. The last one may be on the brake until
    /// the trainer says otherwise.
    fn forget_target(&mut self) {
        if self.asked_w.take().is_some() {
            self.load.is_asked_for();
        }
    }

    /// Asks the trainer to let go, over a link that is up. [`Flow::word`] says what
    /// comes of it.
    fn ask_to_let_go(&mut self) -> Asked {
        self.forget_target();
        if self.load.is_unsure() {
            // To stop is a command, so control is taken for it.
            self.send(Command::Stop);
        }
        self.send(Command::Release);
        self.is_to_let_go = self.linked;
        Asked {
            at: Instant::now(),
            drops_it: false,
        }
    }

    /// What has come of the request to let go, now that this was heard. `None`: it
    /// may still say so.
    fn word(&mut self, asked: &mut Asked, heard: &Heard) -> Option<Word> {
        match heard {
            Heard::Released(true) if !self.load.may_hold() => Some(Word::Free),
            Heard::Released(false) if self.load.may_hold() => Some(Word::Refused),
            Heard::Released(false) => {
                asked.drops_it = true;
                None
            }
            Heard::Lost => {
                if asked.drops_it {
                    // Not a loss of the trainer's.
                    self.found.losses -= 1;
                }
                Some(Word::LinkGone)
            }
            // Nobody knows what became of the request.
            Heard::Slept => {
                *asked = self.ask_to_let_go();
                None
            }
            _ if asked.at.elapsed() >= LET_GO_WAIT => Some(Word::Silent),
            _ => None,
        }
    }

    /// Takes the load away and waits until the trainer has confirmed it. The
    /// link stays. Without a link it does nothing: see [`Flow::come_back`].
    async fn unload(&mut self) -> Result<(), Halt> {
        self.forget_target();
        if !self.linked || !self.load.may_hold() {
            return Ok(());
        }
        if !matches!(self.now, Now::Again(_)) {
            self.show(Now::Unloading, None);
        }
        let mut asked = self.ask_to_let_go();
        loop {
            let heard = self.next().await?;
            match self.word(&mut asked, &heard) {
                None => {}
                Some(Word::Free | Word::LinkGone) => return Ok(()),
                Some(Word::Refused | Word::Silent) => return Err(Halt::DidNotLetGo),
            }
        }
    }

    /// Lets go of the trainer and closes its link. Never fails and never
    /// waits for the rider: it is the last thing on every way out. `for_good`:
    /// there is no other link after this one.
    async fn close(&mut self, for_good: bool) {
        if self.device.is_none() && !self.found.let_go.is_sure() {
            // All of this was tried before.
            return;
        }
        self.forget_target();
        let losses = self.found.losses;
        let let_go = self.let_go().await;
        if for_good && let_go.is_sure() {
            self.show_letting_go();
            self.tell_the_lender();
            self.ask_make().await;
        }
        // One in here says nothing of the trainer.
        self.found.losses = losses;
        if std::mem::take(&mut self.has_asked) || !let_go.is_sure() {
            self.found.let_go = let_go;
        }
        if let_go == LetGo::LinkGone && self.lender.is_none() {
            // Nobody links to it after this, and there is nothing to be heard.
            self.device = None;
        }
        let begun = Instant::now();
        // The last word of its task counts, whatever was known before.
        match (self.shut(for_good).await, let_go.is_sure()) {
            (true, false) => self.found.let_go = LetGo::Confirmed(begun.elapsed()),
            (false, true) => self.found.let_go = LetGo::NotConfirmed,
            _ => {}
        }
        self.survey();
        if self.found.survey.target_was_sent() {
            return;
        }
        match self.found.let_go {
            LetGo::LinkGone if self.was_left => {
                // Whoever lent it goes on looking for it.
                self.found.earlier_load = true;
                self.found.let_go = LetGo::NothingAsked;
            }
            // It was there, and did not let go of what it came with.
            LetGo::NotConfirmed if self.was_left => {}
            _ => {
                self.load = Load::default();
                self.found.let_go = LetGo::NothingAsked;
            }
        }
    }

    /// Closes the link and waits until it is gone, as at the end of a ride.
    /// Returns whether nothing is on the brake then, as far as the trainer says.
    async fn shut(&mut self, for_good: bool) -> bool {
        self.linked = false;
        if let Some(own) = self.device.take() {
            // That is the request to shut down.
            drop(own.commands);
            let last = Last::new(Sensor::Trainer, own.events, self.load);
            let mut closing = Closing::of(vec![last], false, Keeper::default());
            if closing.has_let_go().await {
                self.load = Load::default();
                if for_good {
                    self.tell_the_lender();
                }
            }
            match closing.wait().await {
                Ok(()) => self.load = Load::default(),
                Err(ShutdownError::NotReleased) => self.load.becomes(Hold::Unsure),
                // It did not end in time, and that says nothing new.
                Err(_) => {}
            }
        }
        !self.load.may_hold()
    }

    /// Asks the trainer for its make, for the report. Some never answer and
    /// take their link with them, so this comes last, and not at all when
    /// somebody wants to leave.
    async fn ask_make(&mut self) {
        if !self.linked || self.found.halt == Some(Halt::Stopped) {
            return;
        }
        // A link that goes over the question did not go by itself.
        let losses = self.found.losses;
        self.send(Command::Describe);
        let until = Instant::now() + MAKE_WAIT;
        while Instant::now() < until {
            if let Ok(Heard::Make | Heard::Lost) | Err(_) = self.hear().await {
                break;
            }
        }
        self.found.losses = losses;
    }

    /// Takes away what may be on the brake, for as long as there is a way to
    /// do it: over a link that comes back, and over a new one if the task of
    /// the old one is gone.
    async fn let_go(&mut self) -> LetGo {
        let begun = Instant::now();
        let mut until = self.gone_at().unwrap_or(begun) + LINK_WAIT;
        let mut asked: Option<Asked> = None;
        let mut refused = 0;
        let mut is_new = false;
        while self.load.may_hold() {
            if self.lender.as_ref().is_some_and(Lender::wants_it_back) {
                // There is no time for more than what a ride does at its end:
                // the task of the link asks, and it has that long for it.
                until = until.min(begun + COMES_BACK_WITHIN);
                if self.linked {
                    if asked.is_none() {
                        self.ask_to_let_go();
                    }
                    return LetGo::NotConfirmed;
                }
            }
            if self.device.is_none() {
                if is_new {
                    return LetGo::LinkGone;
                }
                is_new = true;
                self.open();
                until = Instant::now() + LINK_WAIT;
            }
            if self.linked {
                // It may have come to a doubt since it was asked.
                if self.now != Now::LinkDropped || self.load.is_unsure() {
                    self.show_letting_go();
                }
                if asked.is_none() {
                    asked = Some(self.ask_to_let_go());
                }
            } else {
                if self.was_left {
                    // It is not the check's own load, and others look for it too.
                    return LetGo::LinkGone;
                }
                asked = None;
                self.show(Now::LetGoNeedsLink, Some(until));
                if Instant::now() >= until {
                    return LetGo::LinkGone;
                }
            }
            let stood_still = self.stands_since.is_some();
            let heard = self.hear().await;
            let stands_still = self.stands_since.is_some();
            let word = match (&mut asked, &heard) {
                (Some(asked), Ok(heard)) => self.word(asked, heard),
                _ => None,
            };
            if stands_still != stood_still {
                // One that stands still cannot be looked for before it is gone.
                asked = None;
            }
            if stands_still != stood_still || matches!(heard, Ok(Heard::Slept)) {
                until = Instant::now() + LINK_WAIT;
            }
            if matches!(word, Some(Word::Silent)) && self.load.may_hold() {
                return LetGo::NotConfirmed;
            }
            if !stood_still && (stands_still || matches!(word, Some(Word::Refused))) {
                refused += 1;
                if refused == LET_GO_TRIES {
                    return LetGo::NotConfirmed;
                }
                // Its link is dropped for that, by us or by the system, and
                // comes back.
            }
            self.publish();
        }
        LetGo::Confirmed(begun.elapsed())
    }

    // ---- the view ------------------------------------------------------

    /// The load goes for good. "It goes off" is not said of a trainer that may
    /// keep it.
    fn show_letting_go(&mut self) {
        let now = match self.linked {
            _ if !self.load.is_unsure() => Now::LettingGo,
            true => Now::Unloading,
            false => Now::LetGoNeedsLink,
        };
        self.show(now, None);
    }

    fn show(&mut self, now: Now, until: Option<Instant>) {
        self.now = now;
        self.until = until;
        self.publish();
    }

    fn left(&self, now: Instant) -> Option<Duration> {
        self.until.map(|at| at.saturating_duration_since(now))
    }

    /// `None`: the plan stands still.
    fn stands_at(&self, now: Instant) -> Option<u32> {
        plan::second(self.now, self.part, self.left(now))
    }

    fn publish(&mut self) {
        let now = Instant::now();
        let second = plan::stands(self.now, self.part, self.left(now), self.second);
        if second < self.second {
            self.per_second.goes_back_to(second);
        }
        self.second = second;
        let brake = self.brake();
        // Of one that somebody else still has, the check knows nothing.
        if let Some(lender) = self.lender.as_mut().filter(|own| own.free.is_none()) {
            lender.tell(brake, self.said);
        }
        let view = View {
            now: self.now,
            brake,
            part: self.part,
            left: self.left(now),
            second: self.second,
            asked_w: self.asked_w,
            power_w: self.rider.power_3s().filter(|_| self.asked_w.is_none()),
            rhythm: self.rider.rhythm(now),
            aim: self.aim,
            simulated: self.found.simulated,
        };
        self.view.send_replace(view);
    }

    fn brake(&self) -> Brake {
        let may_hold = self.load.may_hold() || self.asked_w.is_some();
        match may_hold {
            false => Brake::Free,
            true if self.linked && !self.load.is_unsure() => Brake::Loaded,
            true => Brake::Unknown,
        }
    }
}

/// The highest target in `range` that is not above `watts`, or the lowest
/// there is.
pub(super) fn at_most(range: PowerRange, watts: u16) -> u16 {
    if watts <= range.min_w {
        return range.min_w;
    }
    let step = range.step_w.max(1);
    let highest = watts.min(range.max_w.max(range.min_w));
    range.min_w + (highest - range.min_w) / step * step
}

/// The output of `course`, or `None` if it panicked. The panic has told its
/// story on stderr already.
async fn caught<T>(course: impl Future<Output = T>) -> Option<T> {
    let mut course = pin!(course);
    poll_fn(
        |cx| match catch_unwind(AssertUnwindSafe(|| course.as_mut().poll(cx))) {
            Ok(Poll::Ready(output)) => Poll::Ready(Some(output)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => Poll::Ready(None),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_rounded_down_to_what_the_trainer_takes() {
        let range = |min_w, max_w, step_w| PowerRange {
            min_w,
            max_w,
            step_w,
        };
        for (own, watts, fits) in [
            (range(0, 2000, 1), 150, 150),
            // To the nearest step would be 160.
            (range(0, 2000, 20), 150, 140),
            (range(25, 1000, 10), 150, 145),
            (range(0, 100, 1), 150, 100),
            (range(200, 2000, 1), 150, 200),
            (range(200, 100, 0), 150, 200),
        ] {
            assert_eq!(at_most(own, watts), fits, "{own:?}");
        }
    }

    /// The answer to a request before this one may be on its way still. What the
    /// check knows of the brake counts, and not that one word.
    #[tokio::test]
    async fn a_word_that_does_not_fit_what_may_be_on_the_brake_ends_no_wait() {
        let link: Linker = Box::new(|_| unreachable!("nobody links here"));
        let (_stop, stopped) = watch::channel(Stop::No);
        let (plan, beat) = (CheckPlan::default(), Beat::never());
        let (_seen, mut flow) = before_the_start(Way::Own(link), plan, None, true, beat, stopped);
        let mut asked = flow.ask_to_let_go();
        let mut word = |load: Load, lets_go: bool| {
            flow.load = load;
            flow.word(&mut asked, &Heard::Released(lets_go))
        };
        let (free, held) = (Load::default(), Load::unknown());
        assert!(word(held, true).is_none() && word(free, false).is_none());
        assert!(matches!(word(free, true), Some(Word::Free)));
        assert!(matches!(word(held, false), Some(Word::Refused)));
    }
}
