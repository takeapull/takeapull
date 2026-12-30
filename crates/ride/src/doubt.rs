//! A trainer that has not confirmed that it let go, and who has to know of it.
//!
//! That outlives the program: whoever closes the app in doubt and opens it again
//! sits on the same trainer. So a doubt is written down when it begins, and taken
//! away when the trainer has confirmed. The next program goes on with it as if it
//! had been its own. The window and everything in the command line that puts a load
//! on a trainer do so.
//!
//! What a program that is killed leaves behind was no doubt before, and it cannot
//! write it down any more. So a load is there from the first target on, in the
//! same place, though no program hears of it while the one that has it lives. The
//! next one after a crash finds it, and for that one it is a doubt.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use takeapull_core::device::{DeviceEvent, Doubt, Doubts, Hold};
use takeapull_core::text;
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{Instant, timeout};

#[cfg(not(test))]
use crate::awake::sleepless;
use crate::recording::WRITE_WAIT;
#[cfg(test)]
use tests::sleepless;

/// How long a trainer that has not confirmed that it let go is asked again by
/// itself. Later than that another app may be using it, unless it answers nothing
/// at all.
pub const DOUBT_FOR: Duration = Duration::from_secs(120);
/// How long after the ride somebody is told of it. Nobody sits on that load any
/// more then, and whoever rides next gets the load of this app, which ends the
/// doubt. Without a limit a trainer that is not used again would be warned of for
/// ever. It is no claim about the trainer: whether one lets go by itself after
/// some time, nobody has measured.
pub const TOLD_FOR: Duration = Duration::from_secs(60 * 60);

/// How long after its first target a load that was left counts as a doubt. When
/// the program was killed nobody has written down, so the two times above begin
/// when the next one is opened. After a day the trainer was used by others, or
/// unplugged.
pub const LEFT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// What the disk did not take is tried again so much later.
const AGAIN_AFTER: Duration = Duration::from_secs(5);

/// Where the doubts are kept. `None`: nowhere.
pub type Kept = Option<Box<dyn Doubts>>;

/// The ids of the trainers that may still brake because of a program before this
/// one. The rider has to hear of it from the first second on, not only once the
/// trainer is found: he may be sitting on it. Whoever opens Bluetooth by himself
/// says it there too, before he looks for anything: see
/// [`takeapull_ble::probe::Bluetooth::rest`].
pub fn in_doubt(kept: &mut Kept) -> Vec<String> {
    let left = kept.as_mut().map(|own| own.read().unwrap_or_default());
    let left = left.into_iter().flatten();
    let counts = left.filter(|own| !Since::read(own).is_over());
    counts.map(|own| own.trainer).collect()
}

/// The same as [`Connections::turns_easily`] for a check without connections,
/// once it is over: [`crate::check::Check::bluetooth`]. `trainer`: the id of the
/// one that was checked.
///
/// [`Connections::turns_easily`]: crate::Connections::turns_easily
pub fn turns_easily(kept: &mut Kept, trainer: &str, answer: Option<bool>) {
    if answer == Some(true)
        && let Some(Err(error)) = kept.as_mut().map(|own| own.end(trainer))
    {
        text::note(format!("A warning of the trainer stays: {error}"));
    }
}

/// A moment that may lie before the start of the computer. An [`Instant`] cannot
/// on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Moment {
    known: Instant,
    /// The same by a clock that goes on while the computer sleeps. That of the
    /// timers stands still meanwhile on some systems.
    awake: Duration,
    /// So much earlier than that.
    before: Duration,
}

impl Moment {
    fn ago(before: Duration) -> Self {
        Self {
            known: Instant::now(),
            awake: sleepless(),
            before,
        }
    }

    fn elapsed(self) -> Duration {
        let awake = sleepless().saturating_sub(self.awake);
        self.known.elapsed().max(awake) + self.before
    }
}

/// How old a doubt is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Since {
    /// Since when nobody knows whether the trainer has let go.
    lost: Moment,
    /// Until when somebody may have been riding on it.
    ridden: Moment,
}

impl Since {
    pub fn now() -> Self {
        let now = Moment::ago(Duration::ZERO);
        Self {
            lost: now,
            ridden: now,
        }
    }

    /// The ride is over, and the doubt is not.
    fn ridden_until_now(self) -> Self {
        Self {
            ridden: Moment::ago(Duration::ZERO),
            ..self
        }
    }

    /// Whether the app asks the trainer by itself to let go.
    pub fn is_young(self) -> bool {
        self.lost.elapsed() < DOUBT_FOR
    }

    /// When nobody has to hear of it any more.
    pub fn ends(self) -> Instant {
        Instant::now() + TOLD_FOR.saturating_sub(self.ridden.elapsed())
    }

    pub fn is_over(self) -> bool {
        self.ridden.elapsed() >= TOLD_FOR
    }

    fn read(own: &Doubt) -> Self {
        // A clock that was put back says nothing of the time between: then it is
        // as if it had been just now.
        let age = |at: SystemTime| at.elapsed().unwrap_or_default();
        if own.is_held && age(own.since) < LEFT_FOR {
            return Self::now();
        }
        let moment = |at| Moment::ago(age(at));
        Self {
            lost: moment(own.since),
            ridden: moment(own.ridden),
        }
    }

    fn written(self, trainer: &str, is_held: bool) -> Doubt {
        let at = |own: Moment| {
            let now = SystemTime::now();
            now.checked_sub(own.elapsed()).unwrap_or(now)
        };
        Doubt {
            trainer: trainer.into(),
            since: at(self.lost),
            ridden: at(self.ridden),
            is_held,
        }
    }
}

/// What is on the brake of a trainer for a target of ours, as far as it says so
/// itself, and since when nobody knows. Whoever has the trainer has one of these,
/// and hands it on together with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Load {
    hold: Hold,
    /// It stays as old as it is for as long as nobody knows, and the one after it is
    /// not as old as that.
    doubt: Option<Since>,
}

impl Default for Load {
    fn default() -> Self {
        Self::of(None)
    }
}

impl Load {
    /// Of a trainer that nobody has heard yet. `doubt`: since when nobody knows
    /// whether it has let go, if there is something to know.
    pub fn of(doubt: Option<Since>) -> Self {
        let hold = match doubt {
            Some(_) => Hold::Unsure,
            None => Hold::Nothing,
        };
        Self { hold, doubt }
    }

    /// Nobody knows, from now on.
    pub fn unknown() -> Self {
        Self::of(Some(Since::now()))
    }

    /// It may still brake for a target of ours.
    pub fn may_hold(self) -> bool {
        self.hold != Hold::Nothing
    }

    pub fn is_unsure(self) -> bool {
        self.hold == Hold::Unsure
    }

    /// It has a target of ours, and nobody doubts that.
    pub fn is_sure(self) -> bool {
        self.may_hold() && !self.is_unsure()
    }

    pub fn doubt(self) -> Option<Since> {
        self.doubt
    }

    /// Takes in what the trainer says.
    pub fn hear(&mut self, event: &DeviceEvent) {
        self.note(event);
        self.settle();
    }

    /// The same, though a doubt goes on until [`Load::settle`].
    pub fn note(&mut self, event: &DeviceEvent) {
        if let DeviceEvent::Holding(hold) = event {
            self.becomes(*hold);
        }
    }

    /// Whoever was in doubt is told how it ended. Where a trainer is to let go that
    /// is its last word and not the stop before it: nobody has measured whether a
    /// stop alone takes the load away.
    pub fn settle(&mut self) {
        self.doubt = self.doubt.filter(|_| self.is_unsure());
    }

    /// Of what the trainer cannot say itself.
    pub fn becomes(&mut self, hold: Hold) {
        self.hold = hold;
        if self.is_unsure() {
            self.doubt = self.doubt.or_else(|| Some(Since::now()));
        }
    }

    /// A target is on its way to the trainer, which has not heard it yet.
    pub fn is_asked_for(&mut self) {
        if !self.may_hold() {
            self.becomes(Hold::Coming);
        }
    }

    /// Nobody watches over it any more: its task has gone, or the computer slept.
    pub fn is_out_of_sight(&mut self) {
        if self.may_hold() {
            self.becomes(Hold::Unsure);
        }
    }

    /// The ride is over, and the load may not be.
    pub fn ridden_until_now(mut self) -> Self {
        self.doubt = self.doubt.map(Since::ridden_until_now);
        self
    }

    /// Nobody has the trainer any more. It was ridden until now.
    pub fn at_the_end(mut self) -> Self {
        self.is_out_of_sight();
        self.ridden_until_now()
    }
}

/// Writes the doubts and the loads down. The disk holds up nobody: only [`Keeper::finish`]
/// waits for it.
#[derive(Default)]
pub(crate) struct Keeper {
    /// The doubts there are, by the id of the trainer. The disk has them a moment
    /// later.
    known: HashMap<String, Since>,
    /// The trainers with a load of this program that nobody doubts.
    loads: HashSet<String>,
    /// `None`: nobody keeps them.
    news: Option<mpsc::UnboundedSender<News>>,
    task: Option<JoinHandle<()>>,
}

/// The id of a trainer, and what there is to say of it now, if there is anything.
type News = (String, Option<Word>);

#[derive(Debug, Clone, Copy)]
enum Word {
    Doubt(Since),
    /// It has a load since then.
    Load(Since),
}

impl Word {
    fn written(self, trainer: &str) -> Doubt {
        match self {
            Self::Doubt(since) => since.written(trainer, false),
            Self::Load(since) => since.written(trainer, true),
        }
    }
}

impl Keeper {
    /// Takes in what a program before this one has left. Call it inside a tokio
    /// runtime. What cannot be read holds nobody up.
    pub fn open(kept: Kept) -> Self {
        let Some(mut kept) = kept else {
            return Self::default();
        };
        let left = kept.read().unwrap_or_else(|error| {
            text::note(format!(
                "Whether a trainer may still brake cannot be read: {error}"
            ));
            Vec::new()
        });
        let (news, for_it) = mpsc::unbounded_channel();
        let mut own = Self {
            known: HashMap::new(),
            loads: HashSet::new(),
            news: Some(news),
            task: Some(tokio::spawn(write(kept, for_it))),
        };
        for doubt in left {
            let since = Since::read(&doubt);
            own.known.insert(doubt.trainer.clone(), since);
            if since.is_over() {
                own.end(&doubt.trainer);
            } else if doubt.is_held {
                // Its times count from now on, however often the app is opened.
                own.pass(&doubt.trainer, Some(Word::Doubt(since)));
            }
        }
        own
    }

    /// The doubts there are.
    pub fn all(&self) -> &HashMap<String, Since> {
        &self.known
    }

    /// These are the doubts now, and there is no other one. `loaded`: the trainers
    /// that have a load, those in doubt among them or not.
    pub fn tell(&mut self, all: &HashMap<String, Since>, loaded: &HashSet<String>) {
        let known = self.known.keys().chain(&self.loads);
        let is_over = |own: &&String| !all.contains_key(*own) && !loaded.contains(*own);
        let over: Vec<_> = known.filter(is_over).cloned().collect();
        over.iter().for_each(|trainer| self.end(trainer));
        for (trainer, since) in all {
            self.keep(trainer, *since);
        }
        let loaded = loaded.iter().filter(|own| !all.contains_key(*own));
        loaded.for_each(|trainer| self.load(trainer));
    }

    pub fn keep(&mut self, trainer: &str, since: Since) {
        let was_load = self.loads.remove(trainer);
        if self.known.insert(trainer.into(), since) != Some(since) || was_load {
            self.pass(trainer, Some(Word::Doubt(since)));
        }
    }

    /// It has a load, whichever that is. One word is enough for all of them.
    fn load(&mut self, trainer: &str) {
        self.known.remove(trainer);
        if !self.loads.contains(trainer) {
            self.loads.insert(trainer.into());
            self.pass(trainer, Some(Word::Load(Since::now())));
        }
    }

    pub fn end(&mut self, trainer: &str) {
        let was_load = self.loads.remove(trainer);
        if self.known.remove(trainer).is_some() || was_load {
            self.pass(trainer, None);
        }
    }

    /// This is what the trainer has now.
    pub fn set(&mut self, trainer: &str, load: Load) {
        match load.doubt() {
            _ if !load.may_hold() => self.end(trainer),
            Some(since) => self.keep(trainer, since),
            None => self.load(trainer),
        }
    }

    fn pass(&self, trainer: &str, word: Option<Word>) {
        if let Some(news) = &self.news {
            let _ = news.send((trainer.into(), word));
        }
    }

    /// Waits until everything is written, though not for ever.
    pub async fn finish(mut self) {
        self.news = None;
        if let Some(task) = self.task.take()
            && timeout(WRITE_WAIT, task).await.is_err()
        {
            text::note("That a trainer may still brake is not saved: the disk does not answer");
        }
    }
}

/// The trainer of a client that opens its devices itself and has neither a ride nor
/// a check, as a bench: what is on its brake is written down all the same.
/// [`Closing::after`] goes on with it at the end.
///
/// [`Closing::after`]: crate::Closing::after
#[derive(Default)]
pub struct Watched {
    pub(crate) trainer: String,
    pub(crate) load: Load,
    keeper: Keeper,
}

impl Watched {
    /// `trainer`: its id. `kept`: as in [`Connections::bluetooth`]. Call it inside
    /// a tokio runtime.
    ///
    /// [`Connections::bluetooth`]: crate::Connections::bluetooth
    pub fn new(trainer: &str, kept: Kept) -> Self {
        let keeper = Keeper::open(kept);
        let doubt = keeper.all().get(trainer).copied();
        Self {
            trainer: trainer.into(),
            // Until it says something of that itself.
            load: Load::of(doubt),
            keeper,
        }
    }

    /// Takes in what the trainer says: every event, in order.
    pub fn hear(&mut self, event: &DeviceEvent) {
        self.load.hear(event);
        self.keeper.set(&self.trainer, self.load);
    }

    /// Nobody asks anything more of it. It was ridden until now.
    pub(crate) fn given_up(mut self) -> Keeper {
        self.load = self.load.ridden_until_now();
        self.keeper.set(&self.trainer, self.load);
        self.keeper
    }
}

/// Writes down what was said last of each trainer, until the disk has it. At the
/// end that is tried once more, and then nobody waits for it.
async fn write(mut kept: Box<dyn Doubts>, mut news: mpsc::UnboundedReceiver<News>) {
    let mut open: HashMap<String, Option<Word>> = HashMap::new();
    let mut is_told = false;
    loop {
        let heard = match open.is_empty() {
            true => Ok(news.recv().await),
            false => timeout(AGAIN_AFTER, news.recv()).await,
        };
        let is_over = matches!(heard, Ok(None));
        if let Ok(Some((trainer, word))) = heard {
            open.insert(trainer, word);
        }
        for (trainer, word) in std::mem::take(&mut open) {
            let doubt = word.map(|own| own.written(&trainer));
            let id = trainer.clone();
            let job = move || {
                let written = match &doubt {
                    Some(doubt) => kept.keep(doubt),
                    None => kept.end(&id),
                };
                (written, kept)
            };
            let Ok((written, own)) = spawn_blocking(job).await else {
                return;
            };
            kept = own;
            let Err(error) = written else {
                continue;
            };
            open.insert(trainer, word);
            if !std::mem::replace(&mut is_told, true) {
                text::note(format!(
                    "That a trainer may still brake is not saved: {error}"
                ));
            }
        }
        if is_over {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io;
    use std::sync::{Arc, Mutex};

    use takeapull_core::device::{Identity, Status};
    use takeapull_core::session::{MemorySink, Sensor};
    use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
    use takeapull_engine::UserCommand;
    use takeapull_sim::SimConfig;
    use tokio::sync::watch;
    use tokio::time::sleep;

    use super::*;
    use crate::check::words::DOUBT;
    use crate::check::{
        Brake, Check, CheckPlan, Emulated, Habit, LetGo, LogHandle, Now, Texts, View, words,
    };
    use crate::connections::{Connections, Known, LinkState, State};
    use crate::devices::{Closing, Last, ShutdownError};
    use crate::ride::{Ride, RidePlan};

    fn secs(own: u64) -> Duration {
        Duration::from_secs(own)
    }

    thread_local! {
        /// How long the computer of this test has slept.
        static SLEPT: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    }

    pub fn sleepless() -> Duration {
        crate::awake::sleepless() + SLEPT.get()
    }

    /// What is on the disk, for one program after another.
    #[derive(Clone, Default)]
    struct Paper {
        doubts: Arc<Mutex<Vec<Doubt>>>,
        is_broken: bool,
        /// So many times more it takes nothing.
        is_full_for: Arc<Mutex<u32>>,
        /// So often it was written.
        writes: Arc<Mutex<u32>>,
    }

    impl Doubts for Paper {
        fn read(&mut self) -> io::Result<Vec<Doubt>> {
            match self.is_broken {
                true => Err(io::ErrorKind::InvalidData.into()),
                false => Ok(self.doubts.lock().unwrap().clone()),
            }
        }

        fn keep(&mut self, doubt: &Doubt) -> io::Result<()> {
            self.put(&doubt.trainer, Some(doubt))
        }

        fn end(&mut self, trainer: &str) -> io::Result<()> {
            self.put(trainer, None)
        }
    }

    impl Paper {
        /// It was left so long ago, and somebody rode until so long ago.
        fn of(trainer: &str, since: Duration, ridden: Duration) -> Self {
            let now = SystemTime::now();
            let doubt = Doubt {
                trainer: trainer.into(),
                since: now - since,
                ridden: now - ridden,
                is_held: false,
            };
            let own = Self::default();
            own.doubts.lock().unwrap().push(doubt);
            own
        }

        fn kept(&self) -> Kept {
            Some(Box::new(self.clone()))
        }

        /// The old line and the new one change places at once, as on the disk: there
        /// is no moment without either.
        fn put(&self, trainer: &str, doubt: Option<&Doubt>) -> io::Result<()> {
            *self.writes.lock().unwrap() += 1;
            let mut is_full_for = self.is_full_for.lock().unwrap();
            if let Some(left) = is_full_for.checked_sub(1) {
                *is_full_for = left;
                return Err(io::ErrorKind::StorageFull.into());
            }
            let mut all = self.doubts.lock().unwrap();
            all.retain(|own| own.trainer != trainer);
            all.extend(doubt.cloned());
            Ok(())
        }

        /// Those in doubt.
        fn trainers(&self) -> Vec<String> {
            self.those(false)
        }

        /// Those with a load, as long as nobody doubts it.
        fn held(&self) -> Vec<String> {
            self.those(true)
        }

        fn those(&self, is_held: bool) -> Vec<String> {
            let all = self.doubts.lock().unwrap();
            let own = all.iter().filter(|own| own.is_held == is_held);
            own.map(|own| own.trainer.clone()).collect()
        }

        fn is_empty(&self) -> bool {
            self.doubts.lock().unwrap().is_empty()
        }

        /// Waits until nothing is on it.
        async fn is_taken_away(&self) {
            self.comes_to(<[Doubt]>::is_empty).await;
        }

        /// Waits until that is on it. It is written by a thread of its own, and the
        /// clock of a test stands still for as long as that takes.
        async fn comes_to(&self, is_so: impl Fn(&[Doubt]) -> bool) {
            let begun = Instant::now();
            loop {
                let all = self.doubts.lock().unwrap().clone();
                if is_so(&all) {
                    return;
                }
                assert!(begun.elapsed() < secs(1), "it stays on the disk: {all:?}");
                sleep(Duration::from_millis(1)).await;
            }
        }

        /// The same disk after its program was killed so long after that began.
        fn left(&self, after: Duration) -> Self {
            let own = Self::default();
            let mut all = self.doubts.lock().unwrap().clone();
            for doubt in &mut all {
                (doubt.since, doubt.ridden) = (doubt.since - after, doubt.ridden - after);
            }
            *own.doubts.lock().unwrap() = all;
            own
        }
    }

    /// A trainer that outlives the programs that use it.
    struct Bench {
        trainer: Emulated,
        other: Emulated,
        log: LogHandle,
        paper: Paper,
    }

    const TRAINER: &str = "simulated";
    /// Take control, stop, reset.
    const ASKED: [&[u8]; 3] = [&[0x00], &[0x08, 0x01], &[0x01]];

    impl Bench {
        fn new(habit: Habit, paper: Paper) -> Self {
            let [trainer, other] = [1, 2].map(|n| Emulated::start(habit, Texts::default(), n));
            trainer.pedal(85.0);
            Self {
                log: trainer.log_handle(),
                trainer,
                other,
                paper,
            }
        }

        /// An app is opened.
        fn open(&self) -> (Connections, watch::Receiver<State>) {
            let devices = [self.trainer.memory(), self.other.memory()];
            let connections = Connections::in_memory(devices, self.paper.kept());
            let state = connections.state();
            (connections, state)
        }

        async fn is_loaded(&self) {
            while self.log.read().load_w.is_none() {
                sleep(Duration::from_millis(100)).await;
            }
            sleep(secs(1)).await;
        }

        /// A check as the command line has it, without connections.
        fn check(&self) -> Check {
            let memory = self.trainer.memory();
            let link = Box::new(move |taps| memory.trainer(taps));
            let plan = CheckPlan::default();
            Check::kept(link, TRAINER, plan, self.paper.kept(), true)
        }

        /// The same, or one in an app.
        async fn checks(&self, is_app: bool) -> (Option<Connections>, Check) {
            if !is_app {
                return (None, self.check());
            }
            let (connections, mut state) = self.open();
            is_linked(&mut state).await;
            let check = connections.check(CheckPlan::default()).unwrap();
            (Some(connections), check)
        }
    }

    fn ride(connections: &Connections) -> Ride<MemorySink> {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.push(Step::steady(StepRole::Work, 600, TargetKind::Watts, 120.0));
        let plan = RidePlan::new(workout, 250, 100, 400).unwrap();
        let ride = connections.ride(plan, MemorySink::new()).unwrap();
        ride.commands.send(UserCommand::Start).unwrap();
        ride
    }

    async fn end(ride: Ride<MemorySink>) {
        let _ = ride.commands.send(UserCommand::End);
        let _ = ride.end().await.unwrap().devices.wait().await;
    }

    async fn is_linked(state: &mut watch::Receiver<State>) {
        let linked = state.wait_for(|own| own.trainer.link == LinkState::Connected);
        timeout(secs(60), linked).await.expect("linked").unwrap();
    }

    /// Closed in doubt and opened at once: the sentence is there before anything
    /// else, the trainer is left alone until its old link is gone for certain, and
    /// then it is asked once.
    #[tokio::test(start_paused = true)]
    async fn an_app_that_is_opened_again_goes_on_with_the_doubt() {
        let bench = Bench::new(Habit::Good, Paper::default());
        let (connections, _) = bench.open();
        let first = ride(&connections);
        bench.is_loaded().await;
        bench.log.lose(None);
        sleep(secs(1)).await;
        // As soon as nobody knows, and not only at the end.
        assert_eq!(bench.paper.trainers(), [TRAINER]);
        end(first).await;
        let closed = connections.close().await;
        assert!(matches!(closed, Err(ShutdownError::NotReleased)));
        assert_eq!(bench.paper.trainers(), [TRAINER]);
        assert_eq!(in_doubt(&mut bench.paper.kept()), [TRAINER]);

        // It is around again.
        bench.log.lose(Some(Duration::ZERO));
        sleep(Duration::from_millis(10)).await;
        assert!(bench.log.read().load_w.is_some(), "it brakes on");
        let before = bench.log.read().wrote.len();
        let (connections, mut state) = bench.open();
        assert!(state.borrow().trainer.unsure, "from the first moment");
        sleep(secs(10) - Duration::from_millis(100)).await;
        assert_eq!(bench.log.read().open, 0, "the old link may still be there");
        assert!(state.borrow().trainer.unsure);
        is_linked(&mut state).await;
        sleep(secs(5)).await;
        let after = bench.log.read();
        assert_eq!(after.wrote[before..], ASKED);
        assert_eq!((after.load_w, after.most_open), (None, 1));
        assert!(!state.borrow().trainer.unsure);
        assert!(bench.paper.trainers().is_empty());
        connections.close().await.unwrap();
        assert!(bench.paper.trainers().is_empty());

        // Nothing is left for the one after that, and nobody waits.
        bench.log.lose(Some(Duration::ZERO));
        sleep(Duration::from_millis(10)).await;
        let (connections, mut state) = bench.open();
        assert!(!state.borrow().trainer.unsure);
        let begun = Instant::now();
        is_linked(&mut state).await;
        assert!(begun.elapsed() < secs(5));
        connections.close().await.unwrap();
    }

    /// The trainer has taken a target and does not say so, and the app cannot end
    /// the link for that, as on Windows. That is a doubt as soon as nobody waits
    /// for the answer any longer, in the middle of the ride and in a pause, and not
    /// at its end.
    #[tokio::test(start_paused = true)]
    async fn a_target_without_an_answer_is_a_doubt_during_the_ride() {
        for (asks, comes_late) in [
            (UserCommand::IntensityUp, false),
            (UserCommand::IntensityUp, true),
            (UserCommand::Pause, false),
        ] {
            let bench = Bench::new(Habit::Good, Paper::default());
            let mut devices = [bench.trainer.memory(), bench.other.memory()];
            devices[0].blocks = Some(Duration::ZERO);
            let silent = devices[0].silent.clone();
            let connections = Connections::in_memory(devices, bench.paper.kept());
            let state = connections.state();
            // On the screen, and on the disk a moment later.
            let is_in_doubt = async || {
                let unsure = state.borrow().trainer.unsure;
                sleep(Duration::from_millis(10)).await;
                assert_eq!(!bench.paper.trainers().is_empty(), unsure);
                unsure
            };
            let own = ride(&connections);
            bench.is_loaded().await;
            sleep(secs(10)).await;
            assert!(!is_in_doubt().await, "it holds its target");

            silent.send_replace(true);
            let begun = Instant::now();
            own.commands.send(asks).unwrap();
            while !is_in_doubt().await {
                sleep(Duration::from_millis(100)).await;
                // The app waits 3 s for an answer.
                assert!(begun.elapsed() < Duration::from_millis(3_300), "{asks:?}");
            }
            assert!(bench.log.read().load_w.is_some());

            sleep(secs(5)).await;
            assert!(is_in_doubt().await);
            if comes_late {
                // It says what it holds, and the ride goes on.
                silent.send_replace(false);
                sleep(secs(2)).await;
                assert!(!is_in_doubt().await && bench.log.read().load_w.is_some());
                end(own).await;
            } else {
                let before = bench.log.read().wrote.len();
                bench.log.lose(Some(secs(11)));
                sleep(Duration::from_millis(100)).await;
                silent.send_replace(false);
                end(own).await;
                assert!(is_in_doubt().await, "nobody has asked it yet");
                sleep(secs(20)).await;
                assert_eq!(bench.log.read().wrote[before..], ASKED);
            }
            assert!(!is_in_doubt().await && bench.log.read().load_w.is_none());
            connections.close().await.unwrap();
        }
    }

    /// One that never confirms is asked for two minutes, however often the app is
    /// opened, and told of for an hour.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_does_not_grow_younger_when_the_app_is_opened_again() {
        for (since, is_asked) in [(secs(100), true), (secs(121), false)] {
            let paper = Paper::of(TRAINER, since, since);
            let bench = Bench::new(Habit::Good, paper);
            let (connections, mut state) = bench.open();
            assert!(state.borrow().trainer.unsure);
            is_linked(&mut state).await;
            sleep(secs(5)).await;
            assert_eq!(state.borrow().trainer.unsure, !is_asked, "{since:?}");
            assert_eq!(bench.log.read().wrote.is_empty(), !is_asked);
            assert_eq!(bench.paper.trainers().is_empty(), is_asked);
            if is_asked {
                connections.close().await.unwrap();
                continue;
            }
            // A ride has it under control.
            let own = ride(&connections);
            bench.is_loaded().await;
            assert!(!state.borrow().trainer.unsure);
            end(own).await;
            connections.close().await.unwrap();
            assert!(bench.paper.trainers().is_empty());
        }

        let bench = Bench::new(Habit::KeepsTheLoad, Paper::of(TRAINER, secs(60), secs(60)));
        for _ in 0..3 {
            let (connections, mut state) = bench.open();
            is_linked(&mut state).await;
            sleep(secs(40)).await;
            assert!(state.borrow().trainer.unsure);
            assert!(connections.close().await.is_err());
            // As old as before, by the clock of the test: that stands still
            // between the programs.
            let left = bench.paper.doubts.lock().unwrap()[0]
                .since
                .elapsed()
                .unwrap();
            assert!((secs(60)..secs(65)).contains(&left), "{left:?}");
        }
    }

    /// An hour after the ride nobody sits on it.
    #[tokio::test(start_paused = true)]
    async fn an_hour_after_the_ride_nobody_is_told_any_more() {
        let hour = secs(60 * 60);
        // Before the app is opened.
        let bench = Bench::new(Habit::Good, Paper::of(TRAINER, hour * 2, hour));
        assert!(in_doubt(&mut bench.paper.kept()).is_empty());
        let (connections, mut state) = bench.open();
        assert!(!state.borrow().trainer.unsure);
        is_linked(&mut state).await;
        assert!(bench.log.read().wrote.is_empty());
        connections.close().await.unwrap();
        assert!(bench.paper.trainers().is_empty());

        // While it is open, with the trainer there or not.
        for is_there in [true, false] {
            let paper = Paper::of(TRAINER, hour, hour - secs(300));
            let bench = Bench::new(Habit::Good, paper);
            if !is_there {
                bench.log.lose(None);
            }
            let (connections, state) = bench.open();
            sleep(secs(290)).await;
            assert!(state.borrow().trainer.unsure);
            sleep(secs(20)).await;
            assert!(!state.borrow().trainer.unsure, "there: {is_there}");
            assert!(bench.paper.trainers().is_empty());
            assert!(bench.log.read().wrote.is_empty());
            connections.close().await.unwrap();
        }

        // The hour begins with the end of the ride, however long that has waited
        // for the trainer.
        let bench = Bench::new(Habit::Good, Paper::default());
        let (connections, state) = bench.open();
        let own = ride(&connections);
        bench.is_loaded().await;
        bench.log.lose(None);
        sleep(hour * 2).await;
        assert!(state.borrow().trainer.unsure);
        end(own).await;
        sleep(hour - secs(60)).await;
        assert!(state.borrow().trainer.unsure);
        assert_eq!(in_doubt(&mut bench.paper.kept()), [TRAINER]);
        sleep(secs(70)).await;
        assert!(!state.borrow().trainer.unsure);
        assert!(bench.paper.trainers().is_empty());
        connections.close().await.unwrap();
    }

    /// In the morning the doubt of the evening is a night old, though the timers
    /// have stood still: by then another app may be using the trainer.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_grows_older_while_the_computer_sleeps() {
        for (sleeps, is_asked, is_told) in [
            (secs(30), true, true),
            (secs(300), false, true),
            (secs(8 * 60 * 60), false, false),
        ] {
            let bench = Bench::new(Habit::Good, Paper::default());
            let (connections, mut state) = bench.open();
            let own = ride(&connections);
            bench.is_loaded().await;
            bench.log.lose(None);
            sleep(secs(1)).await;
            end(own).await;
            assert!(state.borrow().trainer.unsure);
            assert_eq!(bench.paper.trainers(), [TRAINER]);

            SLEPT.set(SLEPT.get() + sleeps);
            let before = bench.log.read().wrote.len();
            bench.log.lose(Some(Duration::ZERO));
            is_linked(&mut state).await;
            sleep(secs(20)).await;
            let after = bench.log.read();
            let wrote = &after.wrote[before..];
            assert_eq!(wrote == ASKED, is_asked, "after {sleeps:?}: {wrote:?}");
            assert!(is_asked || wrote.is_empty(), "after {sleeps:?}: {wrote:?}");
            let is_warned = is_told && !is_asked;
            assert_eq!(state.borrow().trainer.unsure, is_warned, "{sleeps:?}");
            assert_eq!(!bench.paper.trainers().is_empty(), is_warned);
            let _ = connections.close().await;
        }

        // Nor is anybody warned of it for long who does not see that trainer again.
        let bench = Bench::new(Habit::Good, Paper::default());
        let (connections, state) = bench.open();
        let own = ride(&connections);
        bench.is_loaded().await;
        bench.log.lose(None);
        sleep(secs(1)).await;
        end(own).await;
        sleep(secs(300)).await;
        assert!(state.borrow().trainer.unsure);
        SLEPT.set(SLEPT.get() + TOLD_FOR);
        sleep(secs(61)).await;
        assert!(!state.borrow().trainer.unsure);
        assert!(bench.paper.trainers().is_empty());
        connections.close().await.unwrap();
    }

    /// The doubt is about that trainer, whichever is in use now.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_about_another_trainer_ends_with_the_word_of_that_one() {
        let rider = |name: &str| {
            let identity = |kind: &str| Identity {
                id: format!("{name}-{kind}"),
                name: None,
            };
            SimConfig {
                trainer_identity: identity("trainer"),
                heart_rate_identity: identity("strap"),
                ..SimConfig::default()
            }
        };
        let (me, other) = (rider("me"), rider("other"));
        let paper = Paper::of("other-trainer", secs(5), secs(5));
        let known = Known {
            trainer: Some(me.trainer_identity.clone()),
            heart_rate: None,
        };
        let riders = vec![me, other.clone()];
        let (connections, _faults) = Connections::simulator_after(riders, known, paper.kept());
        let mut state = connections.state();
        assert!(state.borrow().trainer.unsure);
        is_linked(&mut state).await;
        let own = ride(&connections);
        sleep(secs(30)).await;
        end(own).await;
        assert!(state.borrow().trainer.unsure, "it is not this one");
        assert_eq!(paper.trainers(), ["other-trainer"]);
        connections.choose(Sensor::Trainer, other.trainer_identity);
        sleep(secs(10)).await;
        assert!(!state.borrow().trainer.unsure);
        assert!(paper.trainers().is_empty());
        connections.close().await.unwrap();
    }

    /// Neither a file that cannot be read nor none at all holds anybody up.
    #[tokio::test(start_paused = true)]
    async fn what_cannot_be_read_holds_up_no_start() {
        let mut paper = Paper::of(TRAINER, secs(5), secs(5));
        paper.is_broken = true;
        let mut bench = Bench::new(Habit::Good, paper);
        assert!(in_doubt(&mut bench.paper.kept()).is_empty());
        let (connections, mut state) = bench.open();
        assert!(!state.borrow().trainer.unsure);
        is_linked(&mut state).await;
        connections.close().await.unwrap();

        // The clock was put back since: that is no reason to forget it.
        let later = SystemTime::now() + secs(60 * 60 * 24);
        bench.paper = Paper::default();
        bench.paper.doubts.lock().unwrap().push(Doubt {
            trainer: TRAINER.into(),
            since: later,
            ridden: later,
            is_held: false,
        });
        let (connections, mut state) = bench.open();
        assert!(state.borrow().trainer.unsure);
        is_linked(&mut state).await;
        sleep(secs(5)).await;
        assert!(!state.borrow().trainer.unsure);
        connections.close().await.unwrap();
        assert!(in_doubt(&mut None).is_empty());
    }

    /// The app is killed in the middle of a ride, or the battery is empty. Until then
    /// nobody had a doubt, so the load itself has to be on the disk: once for the
    /// whole ride, and no longer than that.
    #[tokio::test(start_paused = true)]
    async fn an_app_that_is_killed_under_load_leaves_it_to_the_next_one() {
        let bench = Bench::new(Habit::Good, Paper::default());
        let (connections, state) = bench.open();
        let own = ride(&connections);
        while bench.log.read().load_w.is_none() {
            assert!(bench.paper.is_empty());
            sleep(Duration::from_millis(1)).await;
        }
        sleep(Duration::from_millis(1)).await;
        assert_eq!(bench.paper.held(), [TRAINER], "with the first target");
        for _ in 0..3 {
            own.commands.send(UserCommand::IntensityUp).unwrap();
            sleep(secs(10)).await;
        }
        assert!(!state.borrow().trainer.unsure);
        assert_eq!(bench.paper.held(), [TRAINER]);
        assert_eq!(*bench.paper.writes.lock().unwrap(), 1);
        // It may have been killed now, or at any time later.
        let left = [secs(6), secs(60 * 60 * 23), LEFT_FOR].map(|own| bench.paper.left(own));
        end(own).await;
        sleep(secs(1)).await;
        assert!(bench.log.read().load_w.is_none() && bench.paper.is_empty());
        assert_eq!(*bench.paper.writes.lock().unwrap(), 2);
        connections.close().await.unwrap();
        assert!(bench.paper.is_empty());

        let [now, later, too_late] = left;
        for paper in [now, later] {
            assert_eq!(in_doubt(&mut paper.kept()), [TRAINER]);
            let mut bench = Bench::new(Habit::Good, paper);
            // The trainer is not there yet, and the app is closed once more.
            bench.log.lose(None);
            let (connections, state) = bench.open();
            assert!(state.borrow().trainer.unsure, "from the first moment");
            sleep(secs(1)).await;
            assert_eq!(bench.paper.trainers(), [TRAINER], "now it is a doubt");
            assert!(connections.close().await.is_err());
            // Its time counts from then on.
            bench.paper = bench.paper.left(secs(50));
            bench.log.lose(Some(Duration::ZERO));
            let (connections, mut state) = bench.open();
            assert!(state.borrow().trainer.unsure);
            is_linked(&mut state).await;
            sleep(secs(5)).await;
            // Nobody has begun a ride.
            assert_eq!(bench.log.read().wrote, ASKED);
            assert!(!state.borrow().trainer.unsure && bench.paper.is_empty());
            connections.close().await.unwrap();
        }
        let bench = Bench::new(Habit::Good, too_late);
        assert!(in_doubt(&mut bench.paper.kept()).is_empty());
        let (connections, mut state) = bench.open();
        assert!(!state.borrow().trainer.unsure);
        is_linked(&mut state).await;
        bench.paper.is_taken_away().await;
        assert!(bench.log.read().wrote.is_empty(), "nobody doubts it");
        connections.close().await.unwrap();
    }

    /// The disk takes nothing: that holds up no ride, and the trainer lets go.
    #[tokio::test(start_paused = true)]
    async fn a_load_that_is_not_written_holds_up_no_ride() {
        let bench = Bench::new(Habit::Good, Paper::default());
        *bench.paper.is_full_for.lock().unwrap() = u32::MAX;
        let (connections, _) = bench.open();
        let own = ride(&connections);
        timeout(secs(60), bench.is_loaded()).await.expect("a load");
        sleep(secs(30)).await;
        assert!(bench.log.read().load_w.is_some() && bench.paper.is_empty());
        end(own).await;
        assert!(bench.log.read().load_w.is_none());
        connections.close().await.unwrap();
    }

    /// As on a bench, which has neither a ride nor a check.
    #[tokio::test(start_paused = true)]
    async fn a_watched_trainer_stays_in_doubt_until_it_says_what_it_holds() {
        let paper = Paper::of("one", secs(1800), secs(1500));
        let mut own = Watched::new("one", paper.kept());
        // That it is linked again says nothing of its brake.
        own.hear(&DeviceEvent::Status(Status::Connected));
        own.given_up().finish().await;
        assert_eq!(paper.trainers(), ["one"]);
        let doubt = paper.doubts.lock().unwrap()[0].clone();
        let [since, ridden] = [doubt.since, doubt.ridden].map(|at| at.elapsed().unwrap());
        // As old as it was, and somebody may have been riding until now.
        assert!(since >= secs(1800) && ridden < secs(60), "{doubt:?}");

        let mut own = Watched::new("one", paper.kept());
        own.hear(&DeviceEvent::Holding(Hold::Nothing));
        own.given_up().finish().await;
        assert!(paper.is_empty());
    }

    /// A system that ends the program before the trainer has answered leaves the
    /// doubt behind; an answer takes it away.
    #[tokio::test(start_paused = true)]
    async fn an_app_that_closes_under_load_writes_that_down_first() {
        for (habit, lets_go) in [(Habit::Good, true), (Habit::KeepsTheLoad, false)] {
            let bench = Bench::new(habit, Paper::default());
            let (connections, _) = bench.open();
            let own = ride(&connections);
            bench.is_loaded().await;
            assert!(bench.paper.trainers().is_empty(), "it is under control");
            drop(own);
            let mut closing = connections.closing().await.unwrap();
            tokio::task::yield_now().await;
            // Nobody has heard an answer yet.
            assert_eq!(bench.paper.held(), [TRAINER], "{habit}");
            assert_eq!(closing.has_let_go().await, lets_go, "{habit}");
            assert_eq!(closing.wait().await.is_ok(), lets_go, "{habit}");
            assert_eq!(bench.paper.trainers().is_empty(), lets_go, "{habit}");
            assert!(bench.paper.held().is_empty(), "{habit}");
        }
    }

    /// The app is closed while a target is on its way, and then the trainer says
    /// nothing any more. If it has taken the target, it is told to stop as well,
    /// though nobody hears that it does. A link that owes the answer to the target
    /// itself takes nothing else, whether it can be ended, as on a Mac and on Linux,
    /// or not, as on Windows. The rider is told both times, and the next app takes
    /// the load away.
    #[tokio::test(start_paused = true)]
    async fn an_app_that_closes_over_a_target_tells_the_trainer_to_stop_if_it_can() {
        let own = [Some(Duration::ZERO), None].map(|blocks| [(blocks, true), (blocks, false)]);
        for (blocks, is_taken) in own.into_iter().flatten() {
            let what = format!("{blocks:?}, taken: {is_taken}");
            let bench = Bench::new(Habit::Good, Paper::default());
            let mut devices = [bench.trainer.memory(), bench.other.memory()];
            devices[0].blocks = blocks;
            let silent = devices[0].silent.clone();
            let connections = Connections::in_memory(devices, bench.paper.kept());
            let own = ride(&connections);
            // A ride begins easier than its target.
            sleep(secs(30)).await;
            let before = bench.log.read().wrote.len();
            silent.send_replace(!is_taken);
            own.commands.send(UserCommand::IntensityUp).unwrap();
            while bench.log.read().wrote.len() == before {
                sleep(Duration::from_millis(1)).await;
            }
            silent.send_replace(true);

            let begun = Instant::now();
            drop(own);
            let mut closing = connections.closing().await.unwrap();
            assert!(!closing.has_let_go().await, "{what}");
            let took = begun.elapsed().as_millis();
            let after = bench.log.read();
            let asked = &after.wrote[before + 1..];
            match is_taken {
                true => assert_eq!(asked, [[0x08, 0x01]], "{what}"),
                false => assert!(asked.is_empty(), "{what}: {asked:?}"),
            }
            assert_eq!(after.load_w.is_none(), is_taken, "{what}");
            // Three seconds for each answer that does not come.
            let most = if is_taken { 6000 } else { 3000 };
            assert!((most - 100..most + 100).contains(&took), "{what}: {took}");
            assert!(closing.wait().await.is_err(), "{what}");
            assert_eq!(bench.paper.trainers(), [TRAINER], "{what}");

            silent.send_replace(false);
            let before = bench.log.read().wrote.len();
            let (connections, mut state) = bench.open();
            assert!(state.borrow().trainer.unsure, "{what}");
            is_linked(&mut state).await;
            sleep(secs(5)).await;
            assert_eq!(bench.log.read().wrote[before..], ASKED, "{what}");
            assert!(bench.log.read().load_w.is_none(), "{what}");
            assert!(!state.borrow().trainer.unsure, "{what}");
            connections.close().await.unwrap();
            assert!(bench.paper.is_empty(), "{what}");
        }
    }

    /// A disk that was full for a moment has the doubt a little later, and loses it
    /// a little later. Whoever closes the app meanwhile does not wait for it.
    #[tokio::test(start_paused = true)]
    async fn what_was_not_written_is_written_again() {
        let bench = Bench::new(Habit::Good, Paper::default());
        let (connections, state) = bench.open();
        let own = ride(&connections);
        bench.is_loaded().await;
        let is_full_for = |times| *bench.paper.is_full_for.lock().unwrap() = times;
        is_full_for(2);
        bench.log.lose(None);
        sleep(secs(1)).await;
        assert!(state.borrow().trainer.unsure);
        assert!(bench.paper.trainers().is_empty(), "it was full");
        sleep(AGAIN_AFTER * 2).await;
        assert_eq!(bench.paper.trainers(), [TRAINER]);

        // It is there again, and the ride goes on.
        is_full_for(1);
        bench.log.lose(Some(Duration::ZERO));
        let mut state = connections.state();
        let is_known = state.wait_for(|own| !own.trainer.unsure);
        timeout(secs(60), is_known)
            .await
            .expect("it is there")
            .unwrap();
        assert_eq!(bench.paper.trainers(), [TRAINER], "it was full");
        sleep(AGAIN_AFTER + secs(1)).await;
        assert!(bench.paper.trainers().is_empty());
        end(own).await;

        // Once more as the app closes, and no more than that.
        for (times, is_written) in [(1, true), (100, false)] {
            let mut keeper = Keeper::open(bench.paper.kept());
            is_full_for(times);
            keeper.keep(TRAINER, Since::now());
            tokio::task::yield_now().await;
            let begun = Instant::now();
            keeper.finish().await;
            assert!(begun.elapsed() < secs(1), "{times}");
            assert_eq!(!bench.paper.trainers().is_empty(), is_written, "{times}");
            bench.paper.doubts.lock().unwrap().clear();
        }
        is_full_for(0);
        connections.close().await.unwrap();
    }

    /// Its task ends without a last word, or never does.
    #[tokio::test(start_paused = true)]
    async fn a_trainer_that_is_gone_without_a_word_is_written_down() {
        for is_gone in [true, false] {
            for (before, hold, is_doubt) in [
                // It has stopped, and then nothing more.
                (Load::unknown(), Hold::Nothing, !is_gone),
                (Load::default(), Hold::Coming, true),
                (Load::default(), Hold::Power(150), true),
                (Load::default(), Hold::Unsure, true),
            ] {
                let paper = Paper::default();
                let (events, heard) = mpsc::unbounded_channel();
                let mut last = Last::new(Sensor::Trainer, heard, before);
                last.id = Some(TRAINER.into());
                let closing = Closing::of(vec![last], false, Keeper::open(paper.kept()));
                events.send(DeviceEvent::Holding(hold)).unwrap();
                let events = (!is_gone).then_some(events);
                let is_err = closing.wait().await.is_err();
                assert_eq!(is_err, is_doubt, "{hold:?}, gone: {is_gone}");
                let written = (paper.trainers().len(), paper.held().len());
                assert_eq!(written, (is_err.into(), 0), "{hold:?}, gone: {is_gone}");
                drop(events);
            }
        }
    }

    /// A check through the connections, and one that ends with the app before it
    /// had the trainer: what that holds is not its own.
    #[tokio::test(start_paused = true)]
    async fn a_check_in_the_app_leaves_its_doubt_and_no_other() {
        let bench = Bench::new(Habit::KeepsTheLoad, Paper::default());
        let (connections, mut state) = bench.open();
        is_linked(&mut state).await;
        let check = connections.check(CheckPlan::default()).unwrap();
        bench.is_loaded().await;
        check.stopper().stop();
        let found = check.end().await.unwrap();
        assert_eq!(found.let_go, LetGo::NotConfirmed);
        sleep(secs(1)).await;
        assert_eq!(bench.paper.trainers(), [TRAINER], "while the app is open");
        assert!(connections.close().await.is_err());
        assert_eq!(bench.paper.trainers(), [TRAINER]);

        for wait in [Duration::ZERO, secs(3), secs(20)] {
            let paper = Paper::of(TRAINER, secs(5), secs(5));
            let bench = Bench::new(Habit::Good, paper);
            bench.log.lose(None);
            let (connections, _) = bench.open();
            let check = connections.check(CheckPlan::default()).unwrap();
            sleep(wait).await;
            assert!(connections.close().await.is_err());
            assert_eq!(bench.paper.trainers(), [TRAINER], "after {wait:?}");
            let _ = check.end().await;
        }
    }

    /// The disk says of a check what its screen says, from the first moment to the
    /// last: a program that is killed in the middle of it leaves the doubt behind.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_of_a_check_is_on_the_disk_as_soon_as_on_its_screen() {
        for is_app in [true, false] {
            let bench = Bench::new(Habit::Good, Paper::default());
            let (app, check) = bench.checks(is_app).await;
            let view = check.view();
            let (mut losses, mut doubts) = (0, 0);
            let mut before = Brake::Free;
            while view.has_changed().is_ok() {
                let shown = *view.borrow();
                bench.trainer.pedal(match shown.now {
                    Now::StopPedalling => 0.0,
                    _ => 85.0,
                });
                // The link goes under the first load, and under the third.
                let is_loaded = shown.now == Now::Hold && bench.log.read().load_w.is_some();
                if is_loaded && [2, 4].get(losses) == Some(&shown.part) {
                    bench.log.lose(Some(secs(11)));
                    losses += 1;
                }
                sleep(Duration::from_millis(50)).await;
                let now = view.borrow().brake;
                if now == shown.brake {
                    let is_unknown = now == Brake::Unknown;
                    let is_written = !bench.paper.trainers().is_empty();
                    assert_eq!(is_written, is_unknown, "app: {is_app}, {shown:?}");
                    let is_load = !bench.paper.held().is_empty();
                    assert_eq!(is_load, now == Brake::Loaded, "app: {is_app}, {shown:?}");
                    doubts += u32::from(is_unknown && before != now);
                    before = now;
                }
            }
            assert_eq!(doubts, 2, "app: {is_app}");
            assert!(check.end().await.unwrap().let_go.is_sure());
            if let Some(connections) = app {
                connections.close().await.unwrap();
            }
            assert!(bench.paper.trainers().is_empty());
        }
    }

    /// A check has ended the doubt from before and lost its own load. That one has
    /// just begun, and the app asks for it by itself.
    #[tokio::test(start_paused = true)]
    async fn the_doubt_of_a_check_is_not_as_old_as_the_one_it_has_ended() {
        for is_app in [true, false] {
            let old = Paper::of(TRAINER, secs(600), secs(600));
            let bench = Bench::new(Habit::Good, old);
            let (app, check) = bench.checks(is_app).await;
            let is_ended = async {
                while !bench.paper.trainers().is_empty() {
                    sleep(Duration::from_millis(50)).await;
                }
            };
            timeout(secs(60), is_ended).await.expect("it lets go");
            assert_eq!(bench.log.read().wrote, ASKED, "of that first");
            bench.is_loaded().await;
            bench.log.lose(None);
            sleep(secs(5)).await;
            check.stopper().stop();
            assert_eq!(check.end().await.unwrap().let_go, LetGo::LinkGone);
            // The rider sat on it until the check was over. The app writes that down
            // after the check, and nobody waits for it there.
            let is_so = |own: &Doubt| {
                let sat = own.ridden.duration_since(own.since).unwrap_or_default();
                own.since.elapsed().unwrap() < secs(60) && sat >= secs(4)
            };
            bench.paper.comes_to(|all| all.iter().any(is_so)).await;

            let before = bench.log.read();
            assert!(before.load_w.is_some(), "it brakes on");
            bench.log.lose(Some(Duration::ZERO));
            let connections = app.unwrap_or_else(|| bench.open().0);
            sleep(secs(30)).await;
            let after = bench.log.read();
            assert_eq!(after.wrote[before.wrote.len()..], ASKED, "app: {is_app}");
            assert_eq!(after.load_w, None);
            connections.close().await.unwrap();
            assert!(bench.paper.trainers().is_empty());
        }
    }

    /// One that stays gets no younger, and the one after it is not as old.
    #[tokio::test(start_paused = true)]
    async fn a_doubt_is_as_old_as_it_is_until_the_trainer_says_what_it_holds() {
        let old = Load::unknown();
        sleep(secs(600)).await;
        let ages = |own: Load| {
            let doubt = own.doubt();
            doubt.map(|own| [own.lost, own.ridden].map(|at| at.elapsed().as_secs()))
        };
        let after = |mut own: Load, hold| {
            own.hear(&DeviceEvent::Holding(hold));
            own
        };
        let fresh = Load::default();
        assert_eq!(ages(after(fresh, Hold::Unsure)), Some([0, 0]));
        assert_eq!(ages(after(old, Hold::Unsure)), Some([600, 600]));
        for known in [Hold::Nothing, Hold::Coming, Hold::Power(150), Hold::Aside] {
            for before in [old, fresh] {
                let own = after(before, known);
                assert_eq!(ages(own), None, "{known:?}");
                assert_eq!(ages(after(own, Hold::Unsure)), Some([0, 0]), "{known:?}");
            }
        }
        // While it lets go, whoever was in doubt waits for the end of that.
        let mut own = old;
        own.note(&DeviceEvent::Holding(Hold::Nothing));
        assert_eq!((own.may_hold(), ages(own)), (false, Some([600, 600])));
        own.settle();
        assert_eq!(own, fresh);
        // Nobody has it any more, and nobody watches over its load.
        assert_eq!(ages(old.at_the_end()), Some([600, 0]));
        assert_eq!(
            ages(after(fresh, Hold::Power(150)).at_the_end()),
            Some([0, 0])
        );
        assert_eq!(fresh.at_the_end(), fresh);
    }

    /// The rider is asked after a check whether the pedals turn easily, right away
    /// or once the app has asked the trainer again. Only yes ends the warning, at
    /// every place where there is one.
    #[tokio::test(start_paused = true)]
    async fn a_rider_who_says_that_the_pedals_turn_easily_is_warned_no_more() {
        for answer in [Some(true), None, Some(false)] {
            let stays = answer != Some(true);
            for waits in [secs(1), secs(40)] {
                let what = format!("{answer:?} after {waits:?}");
                let bench = Bench::new(Habit::KeepsTheLoad, Paper::default());
                let (connections, mut state) = bench.open();
                is_linked(&mut state).await;
                let check = connections.check(CheckPlan::default()).unwrap();
                bench.is_loaded().await;
                check.stopper().stop();
                let found = check.end().await.unwrap();
                assert_eq!(found.let_go, LetGo::NotConfirmed);
                let before = bench.log.read().wrote.len();
                sleep(waits).await;
                assert!(state.borrow().trainer.unsure, "{what}");
                assert_eq!(bench.paper.trainers(), [TRAINER], "{what}");

                connections.turns_easily(answer);
                // Nor when the trainer is asked once more and is silent again.
                for later in [Duration::from_millis(10), secs(60)] {
                    sleep(later).await;
                    assert_eq!(state.borrow().trainer.unsure, stays, "{what}");
                    assert_eq!(!bench.paper.trainers().is_empty(), stays, "{what}");
                }
                // It was asked to let go, more than once, and for nothing else.
                let log = bench.log.read();
                let wrote = &log.wrote[before..];
                let is_asked = |own: &[u8]| ASKED.contains(&own);
                assert!(wrote.len() > ASKED.len(), "{what}");
                assert!(wrote.iter().all(|own| is_asked(own)), "{what}: {wrote:?}");
                assert!(log.load_w.is_some(), "it never confirms");

                let mut closing = connections.closing().await.unwrap();
                assert_eq!(closing.has_let_go().await, !stays, "{what}");
                assert_eq!(closing.wait().await.is_ok(), !stays, "{what}");
                assert_eq!(!bench.paper.trainers().is_empty(), stays, "{what}");
                let (connections, state) = bench.open();
                assert_eq!(state.borrow().trainer.unsure, stays, "{what}");
                let _ = connections.close().await;
            }

            // The command line, and the app after it.
            let bench = Bench::new(Habit::KeepsTheLoad, Paper::default());
            let check = bench.check();
            bench.is_loaded().await;
            check.stopper().stop();
            assert_eq!(check.end().await.unwrap().let_go, LetGo::NotConfirmed);
            assert_eq!(in_doubt(&mut bench.paper.kept()), [TRAINER]);
            turns_easily(&mut bench.paper.kept(), TRAINER, answer);
            let left = in_doubt(&mut bench.paper.kept());
            assert_eq!(!left.is_empty(), stays, "{answer:?}");
            let (connections, state) = bench.open();
            assert_eq!(state.borrow().trainer.unsure, stays, "{answer:?}");
            let _ = connections.close().await;
        }
    }

    /// The legs have tried this trainer, and with that load.
    #[tokio::test(start_paused = true)]
    async fn what_the_rider_has_felt_says_nothing_of_a_new_load_or_another_trainer() {
        for is_ride in [true, false] {
            let bench = Bench::new(Habit::KeepsTheLoad, Paper::default());
            let (connections, mut state) = bench.open();
            is_linked(&mut state).await;
            let checked = async || {
                let check = connections.check(CheckPlan::default()).unwrap();
                sleep(secs(60)).await;
                check.stopper().stop();
                check.end().await.unwrap();
                sleep(secs(1)).await;
            };
            checked().await;
            connections.turns_easily(Some(true));
            is_linked(&mut state).await;
            assert!(!state.borrow().trainer.unsure);
            if is_ride {
                let own = ride(&connections);
                sleep(secs(60)).await;
                assert!(!state.borrow().trainer.unsure, "it is under control");
                end(own).await;
                // That was said of the load before.
                connections.turns_easily(Some(true));
                sleep(secs(1)).await;
            } else {
                checked().await;
            }
            assert!(state.borrow().trainer.unsure, "ride: {is_ride}");
            assert_eq!(bench.paper.trainers(), [TRAINER], "ride: {is_ride}");
            let _ = connections.close().await;
        }

        let paper = Paper::of("another", secs(5), secs(5));
        let bench = Bench::new(Habit::KeepsTheLoad, paper);
        let (connections, mut state) = bench.open();
        is_linked(&mut state).await;
        let check = connections.check(CheckPlan::default()).unwrap();
        bench.is_loaded().await;
        check.stopper().stop();
        check.end().await.unwrap();
        connections.turns_easily(Some(true));
        sleep(secs(1)).await;
        assert!(state.borrow().trainer.unsure);
        assert_eq!(bench.paper.trainers(), ["another"]);
        assert!(connections.close().await.is_err());
        assert_eq!(bench.paper.trainers(), ["another"]);
    }

    /// The command line has no connections, and the same record.
    #[tokio::test(start_paused = true)]
    async fn a_check_of_the_command_line_reads_and_leaves_the_same_doubt() {
        let bench = Bench::new(Habit::Good, Paper::default());
        let check = bench.check();
        bench.is_loaded().await;
        bench.log.lose(None);
        sleep(secs(1)).await;
        check.stopper().stop();
        let found = check.end().await.unwrap();
        assert_eq!(found.let_go, LetGo::LinkGone);
        assert_eq!(bench.paper.trainers(), [TRAINER]);

        // The next one reads it at once, and asks before anything else. So does
        // the app.
        for is_app in [false, true] {
            bench.log.lose(Some(Duration::ZERO));
            sleep(Duration::from_millis(10)).await;
            let before = bench.log.read().wrote.len();
            if is_app {
                bench
                    .paper
                    .clone()
                    .keep(&Doubt {
                        trainer: TRAINER.into(),
                        since: SystemTime::now(),
                        ridden: SystemTime::now(),
                        is_held: false,
                    })
                    .unwrap();
                let (connections, state) = bench.open();
                assert!(state.borrow().trainer.unsure);
                sleep(secs(20)).await;
                connections.close().await.unwrap();
            } else {
                let check = bench.check();
                let first: View = *check.view().borrow();
                assert_eq!((first.now, first.brake), (Now::Linking, Brake::Unknown));
                assert_eq!(words::advice(&first).doubt, DOUBT);
                sleep(secs(20)).await;
                check.stopper().stop();
                let found = check.end().await.unwrap();
                assert!(found.let_go.is_sure() && !found.earlier_load);
            }
            assert_eq!(bench.log.read().wrote[before..][..3], ASKED);
            assert_eq!(bench.log.read().load_w, None);
            assert!(bench.paper.trainers().is_empty(), "app: {is_app}");
        }
    }
}
