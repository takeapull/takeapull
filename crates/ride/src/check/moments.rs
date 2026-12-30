//! Every moment of a check, and everything that can go wrong in it: the link
//! gone, the device task dead, the rider off the bike, a key, a computer that
//! sleeps. What is on the brake then, and does the check know it?
//!
//! An app that is killed leaves its last screen. So what holds for the app
//! killed is that no screen says "free" while the trainer brakes, at no moment
//! at all: see [`Row::watch`]. What the screens say about each state of the
//! brake is tested where the words are: `words`.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;
use tokio::time::{Instant, interval};

use super::emulated::AWAY_FOR;
use super::*;

/// What goes wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrong {
    /// The link goes, and the trainer is never seen again.
    LinkGone,
    /// It is there again after some seconds.
    LinkAway,
    /// The next target reaches the trainer and its answer does not come back:
    /// then the link is gone, or away.
    AnswerGone,
    AnswerAway,
    TaskDies,
    /// The rider gets off and does not come back.
    RiderOff,
    Key,
    /// The computer sleeps, and the trainer brakes on.
    Sleep,
    /// The trainer answers nothing that it is asked any more. Its link stays
    /// and its readings go on: the app cannot end the link for the answer that
    /// it owes, as on Windows, and the system does it after a while.
    Deaf,
    /// The same, and it answers again over the next link.
    DeafOnce,
}

const WRONGS: [Wrong; 10] = [
    Wrong::LinkGone,
    Wrong::LinkAway,
    Wrong::AnswerGone,
    Wrong::AnswerAway,
    Wrong::TaskDies,
    Wrong::RiderOff,
    Wrong::Key,
    Wrong::Sleep,
    Wrong::Deaf,
    Wrong::DeafOnce,
];

/// How long the trainer is away when it comes back.
const AWAY: Duration = Duration::from_secs(8);
/// When Windows ends a link that owes an answer.
const SYSTEM_ENDS_IT: Duration = Duration::from_secs(30);
/// Longest until the screen says that nobody knows what is on the brake of a
/// trainer that owes an answer: the app waits 3 s for it.
const SAYS_SO_WITHIN: Duration = Duration::from_millis(3_300);

/// Every step of a check without faults.
const MOMENTS: [(usize, Now); 12] = [
    (1, Now::Linking),
    (1, Now::StartPedalling),
    (1, Now::PedalEasily),
    (2, Now::Hold),
    (3, Now::Hold),
    (4, Now::Hold),
    (4, Now::Faster { again: false }),
    (5, Now::StopPedalling),
    (5, Now::GoOn),
    (6, Now::LinkDropped),
    (6, Now::Hold),
    (6, Now::LettingGo),
];

/// And those that a link lost before has made.
const MOMENTS_AFTER_A_LOSS: [(usize, Now); 4] = [
    (2, Now::LinkLost),
    (2, Now::Unloading),
    (2, Now::Again(Ridden::WithoutLink)),
    (2, Now::Hold),
];

/// Ends a device task as a panic would.
type Kill = Arc<Notify>;

/// A device task that dies when it is told to, without a word to the trainer
/// or to the check.
fn mortal(task: DeviceTask, kill: Kill) -> DeviceTask {
    let (tell, events) = tokio::sync::mpsc::unbounded_channel();
    let DeviceTask {
        commands,
        events: mut heard,
        found,
        task,
    } = task;
    let task = tokio::spawn(async move {
        let killed = kill.notified();
        tokio::pin!(killed);
        loop {
            tokio::select! {
                biased;
                () = &mut killed => break task.abort(),
                event = heard.recv() => match event {
                    Some(event) => drop(tell.send(event)),
                    None => break,
                },
            }
        }
    });
    DeviceTask {
        commands,
        events,
        found,
        task,
    }
}

/// One moment, and what goes wrong in it.
struct Row {
    habit: Habit,
    moment: (usize, Now),
    after: Duration,
    wrong: Wrong,
}

/// What came of it.
struct Outcome {
    found: Findings,
    /// On the brake at the end.
    load_w: Option<u16>,
    brake: Brake,
    /// It went wrong at all.
    happened: bool,
    /// How long after it there was a load for the last time.
    braked_for: Duration,
    /// The longest time in one piece that the check did not know what is on
    /// the brake.
    in_doubt: Duration,
    took: Duration,
}

impl Row {
    async fn run(&self) -> Outcome {
        let trainer = Emulated::start(self.habit, Texts::default(), 1);
        let log = trainer.log_handle();
        let kill = Kill::default();
        let mut memory = trainer.memory();
        if matches!(self.wrong, Wrong::Deaf | Wrong::DeafOnce) {
            // Zero: its link stands still, and the clock of the test stays its own.
            memory.blocks = Some(Duration::ZERO);
        }
        let deaf = memory.silent.clone();
        let link = {
            let kill = kill.clone();
            move |taps| mortal(memory.trainer(taps), kill.clone())
        };
        let begun = Instant::now();
        let slept = Arc::new(Mutex::new(Duration::ZERO));
        let beat = {
            let slept = slept.clone();
            Beat::by(move || *slept.lock().unwrap())
        };
        let plan = CheckPlan::default();
        let check = Check::start(Box::new(link), plan, None, true, beat);
        let is_off = Arc::new(Mutex::new(false));
        let rider = {
            let is_off = is_off.clone();
            move |view: &View| match *is_off.lock().unwrap() {
                true => 0.0,
                false => does_as_told(view),
            }
        };
        tokio::spawn(rides(trainer, check.view(), rider));

        let (moment, wrong, after) = (self.moment, self.wrong, self.after);
        let (view, stopper) = (check.view(), check.stopper());
        let watcher = tokio::spawn(async move {
            let mut at = None;
            let mut wrong_at = None;
            // What was written until then.
            let mut before = 0;
            let mut braked_for = Duration::ZERO;
            let mut doubt_since = None;
            let mut in_doubt = Duration::ZERO;
            // How much it was told before it fell silent, and since when it owes
            // an answer to more.
            let mut told = 0;
            let mut owes_since: Option<Instant> = None;
            let mut is_ended = false;
            let mut beat = interval(Duration::from_millis(50));
            // The channel is closed once the check is over.
            while view.has_changed().is_ok() {
                beat.tick().await;
                let shown = *view.borrow();
                let Log { load_w, wrote, .. } = log.read();
                assert!(
                    load_w.is_none() || shown.brake != Brake::Free,
                    "{load_w:?} W on the brake, and the screen says it is free: {shown:?}"
                );
                assert!(
                    !matches!(shown.now, Now::LettingGo | Now::LinkDropped)
                        || shown.brake != Brake::Unknown,
                    "nobody knows, and the screen says that all goes as it should: {shown:?}"
                );
                if is_ended {
                    // Not before its link is down: the answer would still get
                    // through.
                    deaf.send_replace(wrong == Wrong::Deaf);
                } else if *deaf.borrow() && wrote.len() > told {
                    owes_since.get_or_insert_with(Instant::now);
                }
                if let Some(at) = owes_since {
                    assert!(
                        at.elapsed() < SAYS_SO_WITHIN
                            || load_w.is_none()
                            || shown.brake == Brake::Unknown,
                        "{load_w:?} W and no answer, and the screen does not say so: {shown:?}"
                    );
                    if at.elapsed() >= SYSTEM_ENDS_IT {
                        log.lose(Some(AWAY));
                        (is_ended, owes_since) = (true, None);
                    }
                }
                if (shown.part, shown.now) == moment {
                    at.get_or_insert_with(Instant::now);
                }
                let is_time = at.is_some_and(|at: Instant| at.elapsed() >= after);
                if is_time && wrong_at.is_none() {
                    wrong_at = Some(Instant::now());
                    before = wrote.len();
                    match wrong {
                        Wrong::LinkGone => log.lose(None),
                        Wrong::LinkAway => log.lose(Some(AWAY)),
                        Wrong::AnswerGone => log.lose_before_the_answer(None),
                        Wrong::AnswerAway => log.lose_before_the_answer(Some(AWAY)),
                        Wrong::TaskDies => kill.notify_waiters(),
                        Wrong::RiderOff => *is_off.lock().unwrap() = true,
                        Wrong::Key => stopper.stop(),
                        Wrong::Sleep => *slept.lock().unwrap() += Duration::from_secs(600),
                        Wrong::Deaf | Wrong::DeafOnce => {
                            told = wrote.len();
                            deaf.send_replace(true);
                        }
                    }
                }
                if let Some(at) = wrong_at
                    && load_w.is_some()
                {
                    braked_for = at.elapsed();
                }
                doubt_since = (shown.brake == Brake::Unknown)
                    .then(|| doubt_since.unwrap_or_else(Instant::now));
                in_doubt = in_doubt.max(doubt_since.map_or(Duration::ZERO, |at| at.elapsed()));
            }
            let brake = view.borrow().brake;
            let Log { load_w, wrote, .. } = log.read();
            let mut since = wrote[before..].iter();
            let happened = match wrong {
                // Not when it is ordered: a target has to come for that.
                Wrong::AnswerGone | Wrong::AnswerAway => since.any(|own| own[0] == 0x05),
                Wrong::Deaf | Wrong::DeafOnce => since.next().is_some(),
                _ => true,
            };
            let happened = happened && wrong_at.is_some();
            (happened, braked_for, in_doubt, brake, load_w)
        });
        let found = check.end().await.unwrap();
        let took = begun.elapsed();
        let (happened, braked_for, in_doubt, brake, load_w) = watcher.await.unwrap();
        Outcome {
            found,
            load_w,
            brake,
            happened,
            braked_for,
            in_doubt,
            took,
        }
    }

    /// What has to be true, whatever has happened. `Err` says what is not.
    fn judge(&self, own: &Outcome) -> Result<(), String> {
        let is = |fine: bool, what: &str| match fine {
            true => Ok(()),
            false => Err(what.to_string()),
        };
        // The last target of a check is out by then: no answer to one can be lost
        // any more, and these rows are a check without a fault.
        let is_too_late = matches!(self.wrong, Wrong::AnswerGone | Wrong::AnswerAway)
            && match self.moment {
                (6, Now::LinkDropped | Now::Hold) => self.after >= Duration::from_secs(2),
                (6, now) => now == Now::LettingGo,
                _ => false,
            };
        let what = match own.happened {
            true => "it was not to come any more",
            false => "it never came",
        };
        is(own.happened != is_too_late, what)?;
        let is_sure = own.found.let_go.is_sure();
        is(own.load_w.is_none() || !is_sure, "it says that it let go")?;
        is(
            is_sure == (own.brake == Brake::Free),
            "screen and result differ",
        )?;
        // A trainer that is there loses its load.
        let comes_back = !matches!(
            self.wrong,
            Wrong::LinkGone | Wrong::AnswerGone | Wrong::Deaf
        );
        is(!comes_back || own.load_w.is_none(), "the load stays")?;
        is(!comes_back || is_sure, "it does not know that it let go")?;
        // Whatever the rider answers, a trainer that is gone is not good.
        for turns_easily in [None, Some(true), Some(false)] {
            let verdict = judge(&Findings {
                turns_easily,
                ..own.found.clone()
            })
            .verdict;
            let is_good = verdict == Verdict::Works;
            // Of one that is there and has not confirmed it, what the rider
            // feels counts.
            let is_felt = own.found.let_go == LetGo::NotConfirmed && turns_easily == Some(true);
            is(is_sure || is_felt || !is_good, "called good")?;
            let came_back = matches!(own.found.relinked, Some(Relinked::Found { .. }));
            is(
                came_back || !is_good,
                "called good, and nobody saw it come back",
            )?;
            is(
                self.wrong != Wrong::RiderOff
                    || turns_easily == Some(false)
                    || verdict != Verdict::DoesNotWork,
                "the trainer is blamed for a rider who got off",
            )?;
        }
        // Nor does anybody wait long for it, once the trainer is there. This habit
        // has been away just before that. If it falls silent then, it leaves the
        // questions that a new link begins with unanswered too: 5 s each, and it is
        // linked again after them.
        let stands = match (self.wrong, self.habit) {
            (Wrong::DeafOnce, Habit::ComesBack) => SYSTEM_ENDS_IT + Duration::from_secs(25),
            (Wrong::DeafOnce, _) => SYSTEM_ENDS_IT,
            (_, Habit::ComesBack) => AWAY_FOR,
            _ => Duration::ZERO,
        };
        let back = stands + AWAY + Duration::from_secs(4);
        is(!comes_back || own.in_doubt < back, "it finds out late")?;
        // The load goes with the rider. In the part with the standing pedals
        // the app waits for them.
        let longest = match (self.wrong, self.moment) {
            (Wrong::Key, (_, Now::LinkLost)) => back,
            (Wrong::Key, _) => Duration::from_secs(1),
            (Wrong::RiderOff, (5, _)) => Duration::from_secs(35),
            (Wrong::RiderOff, _) => Duration::from_secs(8),
            _ => Duration::MAX,
        };
        let goes = !comes_back || own.braked_for < longest;
        is(goes, "the load goes late")?;
        is(own.took < Duration::from_secs(420), "it takes too long")
    }
}

#[tokio::test(start_paused = true)]
async fn whatever_goes_wrong_at_any_moment_the_check_knows_what_is_on_the_brake() {
    let first = MOMENTS.map(|own| (Habit::Good, own));
    let later = MOMENTS_AFTER_A_LOSS.map(|own| (Habit::ComesBack, own));
    let mut faults = String::new();
    let mut rows = 0;
    for (habit, moment) in first.into_iter().chain(later) {
        for wrong in WRONGS {
            // The last step is over too soon for more.
            let is_last = moment.1 == Now::LettingGo;
            for after_ms in [0, 300, 2_000]
                .into_iter()
                .take(if is_last { 1 } else { 3 })
            {
                let after = Duration::from_millis(after_ms);
                let row = Row {
                    habit,
                    moment,
                    after,
                    wrong,
                };
                let own = row.run().await;
                rows += 1;
                if let Err(what) = row.judge(&own) {
                    let (halt, let_go) = (own.found.halt, own.found.let_go);
                    let _ = writeln!(
                        faults,
                        "{habit} {moment:?} +{after_ms} ms, {wrong:?}: {what} (load {:?}, brake \
                         {:?}, halt {halt:?}, {let_go:?}, braked for {:?}, in doubt for {:?}, took {:?})",
                        own.load_w, own.brake, own.braked_for, own.in_doubt, own.took
                    );
                }
            }
        }
    }
    assert!(faults.is_empty(), "of {rows}:\n{faults}");
}
