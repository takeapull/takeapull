//! Whole checks of simulated trainers, each with something wrong: the verdict,
//! and that the load is gone in every case.

use std::sync::{Arc, Mutex};

use takeapull_ble::gatt::characteristic as ch;
use takeapull_ble::memory::{Memory, Said};
use takeapull_core::device::{Hold, PowerRange};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep};

use super::*;

fn about() -> About {
    About {
        app: "0.1.0+0123456789",
        os: "macos",
        os_version: Some("26.6.1".into()),
        arch: "aarch64",
        date: (2026, 12, 24),
        typed_model: None,
    }
}

/// How the rider pedals, by what the check shows.
type Pedals = Box<dyn FnMut(&View) -> f64 + Send>;

fn as_told() -> Pedals {
    Box::new(does_as_told)
}

/// What a test can do in the middle of a check.
struct Hand {
    stopper: Stopper,
    trainer: LogHandle,
}

struct Done {
    found: Findings,
    judged: Judged,
    report: Report,
    log: Log,
    took: Duration,
    /// What was shown, without repeats.
    shown: Vec<(usize, Now)>,
}

async fn ridden(habit: Habit, rider: Pedals) -> Done {
    checked(
        habit,
        Texts::default(),
        CheckPlan::default(),
        rider,
        |_, _| {},
    )
    .await
}

/// The same with somebody who does something on the way.
async fn meddled(
    habit: Habit,
    rider: Pedals,
    during: impl FnMut(&View, &Hand) + Send + 'static,
) -> Done {
    checked(habit, Texts::default(), CheckPlan::default(), rider, during).await
}

/// One check from start to end. `during` gets every view and may stop it.
async fn checked(
    habit: Habit,
    texts: Texts,
    plan: CheckPlan,
    rider: Pedals,
    during: impl FnMut(&View, &Hand) + Send + 'static,
) -> Done {
    let trainer = Emulated::start(habit, texts, 1);
    let log = trainer.log_handle();
    let check = Check::ridden_by(trainer, plan, None, rider);
    watched(check, log, habit, plan, during).await
}

/// Watches a check that has begun until its end.
async fn watched(
    check: Check,
    log: LogHandle,
    habit: Habit,
    plan: CheckPlan,
    mut during: impl FnMut(&View, &Hand) + Send + 'static,
) -> Done {
    let begun = Instant::now();
    let mut view = check.view();
    let hand = Hand {
        stopper: check.stopper(),
        trainer: log.clone(),
    };
    let shown = Arc::new(Mutex::new(Vec::new()));
    let watcher = shown.clone();
    let (over, is_over) = oneshot::channel();
    tokio::spawn(async move {
        loop {
            let own = *view.borrow_and_update();
            let step = (own.part, own.now);
            {
                let mut shown = watcher.lock().unwrap();
                if shown.last() != Some(&step) {
                    shown.push(step);
                }
            }
            during(&own, &hand);
            if view.changed().await.is_err() {
                break;
            }
        }
        let _ = over.send(());
    });
    let found = check.end().await.unwrap();
    is_over.await.unwrap();
    let took = begun.elapsed();
    let judged = judge(&found);
    let report = Report::new(&found, &judged, &about());
    let shown = shown.lock().unwrap().clone();
    let log = log.read();
    // Whatever happened: only what may be written was written, no target was
    // above the plan, and nobody asked for a serial number.
    for value in &log.wrote {
        match value.as_slice() {
            [0x00] | [0x01] | [0x07] | [0x08, 0x01] => {}
            [0x05, low, high] => {
                let watts = u16::from_le_bytes([*low, *high]);
                assert!(watts <= plan.up_w(), "{habit}: {watts} W");
            }
            other => panic!("{habit}: wrote {other:?}"),
        }
    }
    assert!(!log.read.contains(&ch::SERIAL_NUMBER));
    assert!(!log.read.contains(&ch::SYSTEM_ID));
    assert!(report.as_str().is_ascii());
    assert!(report.as_str().len() <= REPORT_LONGEST);
    Done {
        found,
        judged,
        report,
        log,
        took,
        shown,
    }
}

#[tokio::test(start_paused = true)]
async fn a_good_trainer_works_in_three_minutes() {
    let done = ridden(Habit::Good, as_told()).await;
    assert_eq!(done.judged.verdict, Verdict::Works, "{}", done.report);
    let minutes = done.took.as_secs_f64() / 60.0;
    assert!((2.8..3.4).contains(&minutes), "{minutes} min");
    assert_eq!(done.log.load_w, None);
    assert_eq!(done.log.links, 2);
    assert_eq!(done.found.halt, None);
    let asked: Vec<u16> = done.found.targets.iter().map(|own| own.asked_w).collect();
    assert_eq!(asked, [100, 150, 100]);
    assert!(matches!(done.found.after_stop, Some(AfterStop::TookUp(_))));
    assert!(matches!(done.found.relinked, Some(Relinked::Found { .. })));
    assert!(matches!(done.found.let_go, LetGo::Confirmed(_)));
    assert_eq!((done.found.losses, done.found.surprises), (0, 0));
    assert_eq!(
        done.shown,
        [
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
            (6, Now::Over),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn every_trainer_gets_its_verdict_and_loses_its_load() {
    use Verdict::{DoesNotWork, NotFinished, Unclear, Works, WorksInPart};
    for (habit, verdict, why) in [
        (Habit::Good, Works, "it let go, and it came back"),
        (
            Habit::NeverFollows,
            WorksInPart,
            "its load stayed far from what the app asked",
        ),
        (Habit::RiderMatches, WorksInPart, "rose with"),
        (Habit::ShiftsDown, Unclear, "as after a gear change"),
        (
            Habit::ComputedSpeed,
            Works,
            "the load changed at every target",
        ),
        (Habit::NotSupported, WorksInPart, "not supported"),
        (Habit::NeverAnswers, WorksInPart, "did not answer"),
        (Habit::PowerOnly, WorksInPart, "offers no target power"),
        (Habit::NoPower, DoesNotWork, "no power"),
        (Habit::NoCadence, Works, "the load changed at every target"),
        (
            Habit::CadenceAtZero,
            Works,
            "the load changed at every target",
        ),
        (Habit::NoRhythm, Unclear, "no cadence and no speed"),
        (
            Habit::SilentWhenStill,
            Works,
            "the load changed at every target",
        ),
        (
            Habit::WheelRunsOn,
            Works,
            "the load changed at every target",
        ),
        (
            Habit::RangeOfZero,
            Works,
            "the load changed at every target",
        ),
        (Habit::RangeTooHigh, WorksInPart, "lowest target"),
        (
            Habit::StaysAway,
            WorksInPart,
            "it let go, but it was not found again",
        ),
        (Habit::GoesAway, DoesNotWork, "did not come back"),
        (Habit::ComesBack, Works, "the load changed at every target"),
        (Habit::TakenOver, DoesNotWork, "did not let go"),
        (Habit::ComesBackSilent, DoesNotWork, "did not let go"),
        (Habit::NoLink, NotFinished, "could not connect"),
        (Habit::KeepsTheLoad, DoesNotWork, "did not let go"),
        // To stop is to let go. The app drops the link for the reset, and that
        // costs it nothing.
        (
            Habit::SilentReset,
            Works,
            "the load changed at every target",
        ),
        (
            Habit::Overshoots,
            DoesNotWork,
            "much harder than it was asked",
        ),
        // Neither is a reason against it: it is no measure of how exact a
        // trainer is, and in a ride the app asks again after a stop.
        (Habit::GivesLess, Works, "the load changed at every target"),
        (Habit::StaysOff, Works, "the load changed at every target"),
    ] {
        let done = ridden(habit, as_told()).await;
        let judged = &done.judged;
        assert_eq!(judged.verdict, verdict, "{habit}: {}", done.report);
        let reason = judged.reason.to_string();
        assert!(reason.contains(why), "{habit}: {reason}");
        match habit {
            // It is not there any more, or it does not do what it is told. The
            // app has asked for as long as it could, and says so.
            Habit::GoesAway => assert_eq!(done.found.let_go, LetGo::LinkGone),
            Habit::KeepsTheLoad | Habit::TakenOver | Habit::ComesBackSilent => {
                assert_eq!(done.found.let_go, LetGo::NotConfirmed, "{habit}");
            }
            Habit::NeverAnswers => {
                assert_eq!(done.log.load_w, None);
                assert_eq!(done.found.let_go, LetGo::NothingAsked);
            }
            _ => {
                assert_eq!(done.log.load_w, None, "{habit}");
                assert!(done.found.let_go.is_sure(), "{habit}");
            }
        }
        // Whatever it is like, its report can be read again.
        let row = Row::parse(done.report.as_str(), None);
        assert_eq!(row, Err(RowError::Simulated), "{habit}");
    }
}

#[tokio::test(start_paused = true)]
async fn far_too_much_power_ends_the_check_within_seconds() {
    let done = ridden(Habit::Overshoots, as_told()).await;
    let first = done.shown.iter().position(|own| *own == (2, Now::Hold));
    assert_eq!(done.shown[first.unwrap() + 1], (2, Now::LettingGo));
    // The first part has 30 s and the wheel runs up. The power needs some 4 s
    // to rise, and then 3 s are enough.
    assert!(done.took < Duration::from_secs(48), "{:?}", done.took);
    assert!(matches!(
        done.found.halt,
        Some(Halt::TooHard { asked_w: 100, .. })
    ));
}

#[tokio::test(start_paused = true)]
async fn a_key_takes_the_load_away_at_any_moment() {
    for (part, now) in [
        (1, Now::Linking),
        (1, Now::StartPedalling),
        (1, Now::PedalEasily),
        (2, Now::Hold),
        (3, Now::Hold),
        (5, Now::StopPedalling),
        (5, Now::GoOn),
        (6, Now::LinkDropped),
        (6, Now::Hold),
    ] {
        let mut stopped_at = None;
        let (tell, told) = std::sync::mpsc::channel();
        let during = move |view: &View, hand: &Hand| {
            if (view.part, view.now) == (part, now) && stopped_at.is_none() {
                stopped_at = Some(Instant::now());
                hand.stopper.stop();
            }
            if view.now == Now::Over {
                tell.send(stopped_at.unwrap().elapsed()).unwrap();
            }
        };
        let done = meddled(Habit::Good, as_told(), during).await;
        let took = told.recv().unwrap();
        assert!(took < Duration::from_secs(2), "{part} {now:?}: {took:?}");
        assert_eq!(done.log.load_w, None, "{part} {now:?}");
        assert!(done.found.let_go.is_sure());
        assert_eq!(done.found.halt, Some(Halt::Stopped));
        // Until it was found again nobody knows whether it comes back.
        let verdict = match (part, now) {
            (6, Now::Hold) => Verdict::Works,
            _ => Verdict::NotFinished,
        };
        assert_eq!(done.judged.verdict, verdict, "{part} {now:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_that_comes_back_takes_the_load_away_first() {
    let done = ridden(Habit::ComesBack, as_told()).await;
    assert_eq!(done.found.losses, 1);
    assert!(done.shown.contains(&(2, Now::LinkLost)));
    assert!(done.shown.contains(&(2, Now::Again(Ridden::WithoutLink))));
    // Over the new link it is stopped and reset before it hears of a target.
    let target = vec![0x05, 100, 0];
    let first = done.log.wrote.iter().position(|own| *own == target);
    let next = &done.log.wrote[first.unwrap() + 1..];
    let expected = [vec![0x00], vec![0x08, 0x01], vec![0x01]];
    assert_eq!(next[..3], expected, "{next:?}");
    assert_eq!(next[3..6], [vec![0x00], vec![0x07], target]);
}

#[tokio::test(start_paused = true)]
async fn a_key_without_a_link_takes_the_load_away_over_a_new_one() {
    let during = |view: &View, hand: &Hand| {
        if view.now == Now::LinkLost {
            hand.stopper.stop();
        }
    };
    for (habit, let_go) in [(Habit::ComesBack, true), (Habit::GoesAway, false)] {
        let done = meddled(habit, as_told(), during).await;
        assert!(done.shown.contains(&(2, Now::LetGoNeedsLink)), "{habit}");
        assert_eq!(done.found.halt, Some(Halt::Stopped));
        assert_eq!(done.found.let_go.is_sure(), let_go, "{habit}");
        assert_eq!(done.log.load_w.is_none(), let_go, "{habit}");
        // It does not look for ever.
        assert!(done.took < Duration::from_secs(100), "{:?}", done.took);
    }
}

/// The controller says that it is done then, because it has no way to ask. That
/// is no word of the trainer.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_gives_no_control_after_a_loss_has_not_let_go() {
    for habit in [Habit::TakenOver, Habit::ComesBackSilent] {
        for is_stopped in [false, true] {
            let during = move |view: &View, hand: &Hand| {
                let is_loaded = hand.trainer.read().load_w.is_some();
                assert!(!is_loaded || view.brake != Brake::Free, "{view:?}");
                if is_stopped && view.now == Now::LinkLost {
                    hand.stopper.stop();
                }
            };
            let done = meddled(habit, as_told(), during).await;
            assert_eq!(done.log.load_w, Some(100), "{habit} {is_stopped}");
            let let_go = done.found.let_go;
            assert_eq!(let_go, LetGo::NotConfirmed, "{habit} {is_stopped}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_client_that_is_gone_leaves_no_load() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let check = Check::simulator(trainer, CheckPlan::default(), None);
    let mut view = check.view();
    view.wait_for(|own| own.now == Now::Hold).await.unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(log.read().load_w, Some(100));
    drop(check);
    while view.changed().await.is_ok() {}
    assert_eq!(log.read().load_w, None);
}

#[tokio::test(start_paused = true)]
async fn a_panic_of_the_check_leaves_no_load() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let memory = trainer.memory();
    trainer.pedal(85.0);
    let mut links = 0;
    // The second link, at the end of the check, cannot be made.
    let link = move |taps| {
        links += 1;
        assert!(links < 2, "made up for this test");
        memory.trainer(taps)
    };
    let check = Check::start(
        Box::new(link),
        CheckPlan::default(),
        None,
        true,
        Beat::never(),
    );
    let found = check.end().await.unwrap();
    assert_eq!(found.halt, Some(Halt::Failed));
    assert_eq!(log.read().load_w, None);
    assert_eq!(judge(&found).verdict, Verdict::NotFinished);
}

#[tokio::test(start_paused = true)]
async fn a_panic_under_a_target_leaves_no_load() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let check = Check::simulator(trainer, CheckPlan::default(), None);
    let mut view = check.view();
    view.wait_for(|own| own.part == 3).await.unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(log.read().load_w, Some(150));
    check.stopper().panic();
    let found = check.end().await.unwrap();
    assert_eq!(found.halt, Some(Halt::Failed));
    assert!(matches!(found.let_go, LetGo::Confirmed(_)));
    assert_eq!(log.read().load_w, None);
}

#[tokio::test(start_paused = true)]
async fn a_rider_who_does_not_pedal_is_not_the_trainers_fault() {
    // Never on the bike.
    let done = ridden(Habit::Good, Box::new(|_| 0.0)).await;
    assert_eq!(done.found.halt, Some(Halt::NotPedalled));
    assert_eq!(done.judged.verdict, Verdict::NotFinished);
    assert_eq!(done.judged.reason, Reason::NobodyPedalled);
    let targets = done.log.wrote.iter().filter(|own| own[0] == 0x05);
    assert_eq!(targets.count(), 0, "no target before the pedals turn");

    // Gets off in the second target, for good.
    let gets_off = |view: &View| match (view.part, view.now, view.left) {
        (3, Now::Hold, Some(left)) if left < Duration::from_secs(25) => 0.0,
        (3.., ..) if view.now != Now::Hold => 0.0,
        _ => 85.0,
    };
    let done = ridden(Habit::Good, Box::new(gets_off)).await;
    assert_eq!(done.judged.verdict, Verdict::NotFinished, "{}", done.report);
    assert_eq!(done.log.load_w, None);

    // Too slowly, both times.
    let slow = |view: &View| match (view.part, view.now) {
        (2, Now::Hold) => 35.0,
        (_, Now::StopPedalling) => 0.0,
        _ => 85.0,
    };
    let done = ridden(Habit::NeverFollows, Box::new(slow)).await;
    assert_eq!(done.found.targets[0].ridden, Ridden::TooSlow);
    assert!(done.shown.contains(&(2, Now::Again(Ridden::TooSlow))));
}

#[tokio::test(start_paused = true)]
async fn a_target_that_was_ridden_badly_comes_again() {
    // The second one has its link dropped for that, which is no loss.
    for habit in [Habit::Good, Habit::SilentReset] {
        let mut stops = 1;
        let once = move |view: &View| match (view.part, view.now, view.left) {
            (3, Now::Hold, Some(left)) if left < Duration::from_secs(25) && stops > 0 => 0.0,
            (3, Now::Again(_), _) => {
                stops = 0;
                0.0
            }
            _ => does_as_told(view),
        };
        let done = ridden(habit, Box::new(once)).await;
        assert_eq!(done.judged.verdict, Verdict::Works, "{}", done.report);
        assert!(done.shown.contains(&(3, Now::Again(Ridden::StoodStill))));
        assert_eq!(done.found.targets.len(), 3);
        assert_eq!(done.found.losses, 0, "{habit}");
        assert_eq!(done.log.load_w, None);
    }
}

/// On some systems the clock of the app goes on while the computer sleeps: the time
/// that the trainer had for its answer is over at once, and nobody has waited. Its
/// link stands still for that answer, as on Windows, and it comes a second later.
#[tokio::test(start_paused = true)]
async fn a_computer_that_sleeps_while_the_trainer_lets_go_waits_for_it_anew() {
    let stood_still = Now::Again(Ridden::StoodStill);
    for moment in [(3, stood_still), (6, Now::LettingGo)] {
        let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
        let log = trainer.log_handle();
        let mut memory = trainer.memory();
        memory.blocks = Some(Duration::ZERO);
        let silent = memory.silent.clone();
        let link = move |taps| memory.trainer(taps);
        let plan = CheckPlan::default();
        let slept = Arc::new(Mutex::new(Duration::ZERO));
        let wall = slept.clone();
        let beat = Beat::by(move || *wall.lock().unwrap());
        let check = Check::start(Box::new(link), plan, None, true, beat);
        let mut stops = moment.1 == stood_still;
        let once = move |view: &View| {
            stops &= view.now != stood_still;
            let is_late = view.left.is_some_and(|own| own < Duration::from_secs(25));
            match (view.part, view.now) {
                (3, Now::Hold) if is_late && stops => 0.0,
                _ => does_as_told(view),
            }
        };
        tokio::spawn(rides(trainer, check.view(), once));
        let mut view = check.view();
        tokio::spawn(async move {
            let is_time = |own: &View| (own.part, own.now) == moment;
            view.wait_for(is_time).await.unwrap();
            silent.send_replace(true);
            sleep(Duration::from_secs(1)).await;
            let night = Duration::from_secs(600);
            *slept.lock().unwrap() += night;
            tokio::time::advance(night).await;
            sleep(Duration::from_secs(1)).await;
            silent.send_replace(false);
        });
        let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
        assert!(done.found.let_go.is_sure(), "{moment:?}: {}", done.report);
        assert_eq!(done.found.halt, None, "{moment:?}");
        assert_eq!((done.found.sleeps, done.log.load_w), (1, None));
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_rider_feels_decides_whether_it_let_go() {
    let done = ridden(Habit::Good, as_told()).await;
    let hard = Findings {
        turns_easily: Some(false),
        ..done.found
    };
    let judged = judge(&hard);
    assert_eq!(judged.verdict, Verdict::DoesNotWork);
    assert_eq!(judged.reason, Reason::StayedHard);

    let done = ridden(Habit::KeepsTheLoad, as_told()).await;
    let easy = Findings {
        turns_easily: Some(true),
        ..done.found
    };
    let judged = judge(&easy);
    // The app did not know that, so it did not drop the link.
    assert_eq!(easy.relinked, None);
    assert_eq!(judged.verdict, Verdict::WorksInPart);
    assert!(sets_load(&judged));
    let says_so = false;
    let then = Then::NotSeen;
    assert_eq!(judged.reason, Reason::Changed { says_so, then });
    let reason = judged.reason.to_string();
    assert!(reason.contains("the pedals turn easily"), "{reason}");
}

/// Every end of the part with the dropped link, for a trainer that did all the
/// rest.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_does_not_come_back_works_only_in_part() {
    let good = ridden(Habit::Good, as_told()).await.found;
    let in_part = Verdict::WorksInPart;
    for (relinked, halt, sleeps, verdict, why) in [
        (
            Some(Relinked::NotFound),
            None,
            0,
            in_part,
            "not found again within 40 s",
        ),
        (
            Some(Relinked::NoControl),
            None,
            0,
            in_part,
            "gave no control again",
        ),
        (
            None,
            Some(Halt::Stopped),
            0,
            Verdict::NotFinished,
            "stopped before the end",
        ),
        (None, None, 1, Verdict::NotFinished, "the computer slept"),
    ] {
        let found = Findings {
            relinked,
            halt,
            sleeps,
            ..good.clone()
        };
        let judged = judge(&found);
        assert_eq!(judged.verdict, verdict, "{relinked:?} {halt:?}");
        assert_eq!(sets_load(&judged), verdict == in_part);
        let reason = judged.reason.to_string();
        assert!(reason.contains(why), "{reason}");
        // Whether it lets go decides first.
        for (let_go, turns_easily) in [
            (LetGo::NotConfirmed, None),
            (LetGo::LinkGone, Some(true)),
            (good.let_go, Some(false)),
        ] {
            let doubtful = Findings {
                let_go,
                turns_easily,
                ..found.clone()
            };
            let verdict = match (let_go, sleeps) {
                // The computer slept, so the link says nothing.
                (LetGo::LinkGone, 1) => Verdict::NotFinished,
                _ => Verdict::DoesNotWork,
            };
            assert_eq!(judge(&doubtful).verdict, verdict);
        }
    }
}

/// Another app has the trainer, it went before it was asked for anything, or the
/// rider had no time: none of that is a line about the trainer.
#[tokio::test(start_paused = true)]
async fn what_was_not_tested_says_nothing_about_the_trainer() {
    let stops_at = |now: Now| {
        move |view: &View, hand: &Hand| {
            if view.now == now {
                hand.stopper.stop();
            }
        }
    };
    let goes = |view: &View, hand: &Hand| {
        let is_late = view.left.is_some_and(|left| left < Duration::from_secs(10));
        if view.now == Now::PedalEasily && is_late {
            hand.trainer.lose(None);
        }
    };
    let ends = [
        (Halt::NoLink, ridden(Habit::NoLink, as_told()).await),
        (Halt::LinkLost, meddled(Habit::Good, as_told(), goes).await),
        (
            Halt::Stopped,
            meddled(Habit::NoLink, as_told(), stops_at(Now::Linking)).await,
        ),
        (
            Halt::Stopped,
            meddled(Habit::Good, as_told(), stops_at(Now::PedalEasily)).await,
        ),
        (
            Halt::NotPedalled,
            ridden(Habit::Good, Box::new(|_| 0.0)).await,
        ),
    ];
    for (halt, done) in ends {
        assert_eq!(done.found.halt, Some(halt));
        assert_eq!(done.found.let_go, LetGo::NothingAsked, "{halt:?}");
        let own = words::outcome(&done.found, &done.judged);
        assert_eq!(own.verdict, Verdict::NotFinished, "{halt:?}: {}", own.why);
        assert!(own.can_repeat && !own.has_report, "{halt:?}");
        assert!(own.is_free, "{halt:?}");
    }

    // The computer slept under a target, and the trainer was not there any more.
    // It may still brake, and that is said all the same.
    let gone = ridden(Habit::GoesAway, as_told()).await.found;
    assert_eq!(judge(&gone).verdict, Verdict::DoesNotWork);
    let slept = Findings { sleeps: 1, ..gone };
    let own = words::outcome(&slept, &judge(&slept));
    assert_eq!(own.verdict, Verdict::NotFinished);
    assert!(own.can_repeat && !own.has_report && !own.is_free);

    // It refuses control: often another app has it, and can be closed.
    let good = ridden(Habit::Good, as_told()).await.found;
    for (reason, can_repeat) in [
        (Refusal::NotPermitted, true),
        (Refusal::NotSupported, false),
        (Refusal::NoResponse, false),
    ] {
        let refused = Findings {
            halt: Some(Halt::NoControl(reason)),
            targets: Vec::new(),
            let_go: LetGo::NothingAsked,
            ..good.clone()
        };
        let own = words::outcome(&refused, &judge(&refused));
        assert_eq!(own.verdict, Verdict::WorksInPart);
        assert_eq!(own.can_repeat, can_repeat, "{reason:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_make_is_asked_for_last_and_not_on_the_way_out() {
    let asked = |done: &Done| {
        let read = done.log.read.iter();
        read.filter(|own| **own == ch::MODEL_NUMBER).count()
    };
    let done = ridden(Habit::Good, as_told()).await;
    assert_eq!(asked(&done), 1);
    assert_eq!(done.found.details.model.as_deref(), Some("Simulator"));
    // After everything on the second link.
    let last = &done.log.read[done.log.read.len() - 4..];
    assert!(last.contains(&ch::MODEL_NUMBER) && done.log.links == 2);

    let stopped = meddled(Habit::Good, as_told(), |view, hand| {
        if view.part == 2 {
            hand.stopper.stop();
        }
    });
    assert_eq!(asked(&stopped.await), 0);
    // Without a link, and with a load that it may still hold.
    for habit in [Habit::StaysAway, Habit::KeepsTheLoad] {
        assert_eq!(asked(&ridden(habit, as_told()).await), 0, "{habit}");
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_that_names_the_unit_or_the_rider_gets_into_the_report() {
    let secrets = [
        "Annas trainer 90210",
        "SN-20231105",
        "C0:FF:EE:12:34:56",
        "anna@example.org",
        "00-1A-7D-DA-71-13",
    ];
    let information = |text: &str| {
        let shorts = [
            ch::MANUFACTURER_NAME,
            ch::MODEL_NUMBER,
            ch::FIRMWARE_REVISION,
            ch::HARDWARE_REVISION,
            ch::SOFTWARE_REVISION,
            ch::SERIAL_NUMBER,
            ch::SYSTEM_ID,
        ];
        shorts.map(|short| (short, text.to_string())).to_vec()
    };
    for secret in secrets {
        let texts = Texts {
            name: secret.into(),
            information: information(secret),
        };
        for habit in [Habit::Good, Habit::GoesAway, Habit::NotSupported] {
            let plan = CheckPlan::default();
            let done = checked(habit, texts.clone(), plan, as_told(), |_, _| {}).await;
            let about = About {
                typed_model: TypedModel::new(secret, None),
                os_version: Some(secret.into()),
                ..about()
            };
            let report = Report::new(&done.found, &done.judged, &about);
            let text = format!("{report}{}", report.trainer()).to_lowercase();
            for part in secret.to_lowercase().split([' ', ':', '-', '@']) {
                if part.len() > 2 && part != "trainer" {
                    assert!(!text.contains(part), "{part} of {secret} in {text}");
                }
            }
            assert!(!text.contains(&secret.to_lowercase()));
            assert!(text.contains("\nmodel: -\n"), "{text}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_report_has_known_lines_only() {
    let keys = [
        "verdict",
        "why",
        "found again",
        "make",
        "model",
        "model from",
        "firmware",
        "hardware",
        "date",
        "app",
        "system",
        "ridden on",
        "services",
        "says it measures",
        "says it takes",
        "power range",
        "resistance range",
        "readings",
        "cadence",
        "target 1",
        "target 2",
        "target 3",
        "braked too hard",
        "faster rhythm",
        "speed",
        "gear",
        "pedals stopped",
        "link dropped",
        "let go",
        "link lost by itself",
        "changed by itself",
        "answer",
        "answers left out",
    ];
    for habit in Habit::ALL {
        let done = ridden(habit, as_told()).await;
        let lines = done.report.as_str().lines().skip(3);
        for line in lines.filter(|line| !line.is_empty()) {
            let key = line.split(": ").next().unwrap();
            assert!(keys.contains(&key), "{line}");
        }
        let text = done.report.as_str().to_lowercase();
        for word in ["heart", "bpm", "serial", "sim-", "04711"] {
            assert!(!text.contains(word), "{habit}: {word} in {text}");
        }
        // What was asked and what came of it has a line of its own, and nothing
        // above those lines reads like a mark.
        let has_line = text.contains("\nbraked too hard: asked 100 w, average");
        assert_eq!(has_line, habit == Habit::Overshoots, "{habit}: {text}");
        let (head, _) = done.report.as_str().split_once("\nmake: ").unwrap();
        let why = words::outcome(&done.found, &done.judged).why;
        for own in [head, why.as_str()] {
            assert!(!own.contains(" W") && !own.contains('%'), "{habit}: {own}");
        }
    }
}

/// The page of the rules shows a whole report. To renew it, copy what this
/// test prints.
#[tokio::test(start_paused = true)]
async fn the_example_in_the_docs_is_what_the_app_writes() {
    let page = include_str!("../../../../docs/how-the-check-decides.md");
    let done = ridden(Habit::Good, as_told()).await;
    let example = page.split("```text\n").nth(1).unwrap();
    let example = example.split("```").next().unwrap();
    assert_eq!(example, done.report.as_str());
    // Its figures stand in the lines of the targets and nowhere above them.
    let (head, _) = example.split_once("\nmake: ").unwrap();
    assert!(!head.contains(" W"), "{head}");
    // The page explains these by the first of the lines.
    let line = example.lines().find(|own| own.starts_with("target 1: "));
    let mut parts = line.unwrap().split(", ").skip(1);
    for own in [parts.next().unwrap(), parts.next().unwrap()] {
        assert!(page.contains(&format!("`{own}`")), "{own}");
    }
}

/// The pages state the rules with their numbers: the guide what a rider
/// types, the page of the rules how the check decides. Each number is looked
/// for on its own page, so that none can leave it unnoticed.
#[test]
fn the_docs_state_the_rules_of_the_code() {
    let guide = include_str!("../../../../docs/test-your-trainer.md");
    let rules = include_str!("../../../../docs/how-the-check-decides.md");
    let seconds = |own: Duration| own.as_secs();
    let share = |own: f64| {
        let names = [
            (1.0 / 3.0, "a third"),
            (0.5, "half"),
            (2.0 / 3.0, "two thirds"),
        ];
        let named = names.iter().find(|(of, _)| (own - of).abs() < 0.001);
        named.unwrap_or_else(|| panic!("no words for {own}")).1
    };
    let highest = format!("never above {} W", CheckPlan::HIGHEST_W);
    for text in [
        highest.clone(),
        format!("Enter for {} W", CheckPlan::USUAL_EASY_W),
        format!(
            "from {} to {}",
            CheckPlan::EASY_W.start(),
            CheckPlan::EASY_W.end()
        ),
    ] {
        assert!(guide.contains(&text), "the guide: {text}");
    }
    for text in [
        format!("pedal easily for {} s", seconds(FREE)),
        format!("| 2 | keep the same rhythm for {} s", seconds(HOLD)),
        format!("| 3 | keep the same rhythm for {} s", seconds(HOLD_UP)),
        format!("| 4 | keep the same rhythm for {} s", seconds(HOLD_AGAIN)),
        format!("No link within {} seconds", seconds(LINK_WAIT)),
        format!("come back within {} seconds", seconds(LINK_WAIT)),
        format!("the last {} seconds", seconds(JUDGED)),
        format!("more than {:.0} % away from the target", MISSED_BY * 100.0),
        format!("fewer than {} values", crate::steps::FEWEST_SAMPLES),
        format!("turn them faster for {} s", seconds(FASTER)),
        format!("the last {} seconds of the faster", seconds(FASTER_JUDGED)),
        format!("at least {:.0} % faster", (FASTER_LEAST - 1.0) * 100.0),
        format!("rise by {} as much as the rhythm", share(LEGS_SHARE)),
        format!("change by {} as much or less", share(HELD_SHARE)),
        format!("less than {} as much", share(WHEEL_SHARE)),
        format!("the first {} seconds do not", seconds(COMES_DOWN_WITHIN)),
        format!("by {:.0} % or more", SPEED_MOVES * 100.0),
        format!("more than {:.0} % of the mean speed", UNEVEN_SPEED * 100.0),
        format!("above it, for {} seconds", seconds(TOO_HARD_FOR)),
        format!(
            "over the last {} of the {} seconds",
            seconds(TAKES_UP_JUDGED),
            seconds(TAKES_UP_WITHIN)
        ),
        words::AFTER_THE_STOP.into(),
        format!("at least {SLOWEST_RPM:.0} turns a minute"),
        format!("standard deviation of at most {UNEVEN_RPM:.0}"),
        highest,
    ] {
        assert!(rules.contains(&text), "the rules: {text}");
    }
    assert_eq!(
        (too_hard_w(50), too_hard_w(100), too_hard_w(150)),
        (150.0, 200.0, 300.0)
    );
    // The table of the results has a row for every verdict, and the guide
    // names the three that give a trainer its row.
    for verdict in Verdict::ALL {
        let name = verdict.name();
        let row = [format!("| **{name}** |"), format!("| *{name}* |")];
        assert!(row.iter().any(|own| rules.contains(own)), "{verdict}");
    }
    for verdict in [Verdict::Works, Verdict::WorksInPart, Verdict::DoesNotWork] {
        let name = format!("**{}**", verdict.name());
        assert!(guide.contains(&name), "the guide: {verdict}");
    }
}

#[test]
fn a_plan_stays_easy() {
    assert_eq!(CheckPlan::default().easy_w(), 100);
    assert_eq!(CheckPlan::default().up_w(), 150);
    for watts in 0..=u16::MAX {
        if let Some(plan) = CheckPlan::new(watts) {
            assert!((50..=110).contains(&watts));
            assert!(plan.up_w() <= CheckPlan::HIGHEST_W && plan.up_w() > watts);
        }
    }
}

/// A trainer that gives the same watts whatever it is asked misses a target,
/// also one that takes its targets in steps of 5 or 10 W.
#[test]
fn no_power_counts_for_both_targets() {
    let holds = |asked_w, mean_w| {
        let held = Some(Held {
            mean_w,
            scatter_w: 0.0,
        });
        let own = Target {
            asked_w,
            held,
            reached: None,
            pace: None,
            ridden: Ridden::Well,
        };
        own.is_held()
    };
    assert!(holds(100, 85.0) && holds(100, 115.0));
    assert!(!holds(100, 84.9) && !holds(100, 115.1));
    // At every power, and with no least number of watts.
    assert!(holds(50, 57.5) && !holds(50, 57.6));
    for easy_w in CheckPlan::EASY_W {
        let plan = CheckPlan::new(easy_w).unwrap();
        // As the page says.
        assert!(f64::from(plan.up_w()) / f64::from(easy_w) > 4.0 / 3.0);
        for step_w in [1, 5, 10] {
            let range = PowerRange {
                min_w: 0,
                max_w: 2_000,
                step_w,
            };
            let [easy, up] = [easy_w, plan.up_w()].map(|own| run::at_most(range, own));
            for tenths in 0..=3_000 {
                let mean_w = f64::from(tenths) / 10.0;
                let both = holds(easy, mean_w) && holds(up, mean_w);
                assert!(!both, "{mean_w} W for {easy} and for {up} W");
            }
        }
    }
}

/// The legs hold the target, and the watts look fine.
#[tokio::test(start_paused = true)]
async fn legs_that_hold_a_target_are_told_from_a_trainer() {
    use Verdict::{Unclear, Works, WorksInPart};
    use emulated::Sends;
    for (habit, sends, verdict) in [
        (Habit::RiderMatches, Sends::Both, WorksInPart),
        (Habit::RiderMatches, Sends::Speed, WorksInPart),
        // Nobody can tell, and nobody is called good for it.
        (Habit::RiderMatches, Sends::Neither, Unclear),
        (Habit::Good, Sends::Both, Works),
        (Habit::Good, Sends::Speed, Works),
        (Habit::Good, Sends::Neither, Unclear),
    ] {
        let trainer = Emulated::sending(sends, habit, Texts::default(), 1);
        let log = trainer.log_handle();
        let check = Check::ridden_by(trainer, CheckPlan::default(), None, does_as_told);
        let done = watched(check, log, habit, CheckPlan::default(), |_, _| {}).await;
        assert!(
            done.found.targets.iter().all(Target::is_held),
            "{habit} {sends:?}: {}",
            done.report
        );
        assert_eq!(
            done.judged.verdict, verdict,
            "{habit} {sends:?}: {}",
            done.report
        );
        assert!(!done.judged.repeat, "{habit} {sends:?}");
        assert_eq!(done.log.load_w, None);
    }
}

/// The number before " km/h per rpm" in the line of the report that begins so,
/// the last one if there are two.
fn ratio(report: &Report, line: &str) -> f64 {
    let mut lines = report.as_str().lines();
    let line = lines.find(|own| own.starts_with(line)).unwrap();
    let before = line.strip_suffix(" km/h per rpm").unwrap();
    before.rsplit(' ').next().unwrap().parse().unwrap()
}

#[tokio::test(start_paused = true)]
async fn only_the_rider_knows_of_a_gear_change() {
    let done = ridden(Habit::ShiftsDown, as_told()).await;
    assert!(done.judged.asks_for_gear && done.judged.repeat);
    // To turn even faster would tell no more.
    assert!(!done.shown.contains(&(4, Now::Faster { again: true })));

    let answered = |changed_gear| {
        let found = Findings {
            changed_gear: Some(changed_gear),
            ..done.found.clone()
        };
        let judged = judge(&found);
        let report = Report::new(&found, &judged, &about());
        (judged, report)
    };
    let (judged, report) = answered(true);
    assert_eq!(judged.verdict, Verdict::Unclear);
    assert!(judged.repeat && !judged.asks_for_gear);
    assert_eq!(judged.reason, Reason::OtherGear, "{report}");
    assert!(
        report
            .as_str()
            .contains("\ngear: changed, says the rider\n")
    );

    // This rider says what is not so, and the app cannot see it. Whoever reads
    // the report can: at the faster rhythm the speed is that of another gear.
    let (judged, report) = answered(false);
    assert_eq!(judged.verdict, Verdict::Works);
    assert!(
        report
            .as_str()
            .contains("\ngear: unchanged, says the rider\n")
    );
    assert!(
        report.as_str().contains("\nspeed: goes with the pedals"),
        "{report}"
    );
    let usual = ratio(&report, "target 1");
    for own in ["target 2", "target 3"] {
        assert!((ratio(&report, own) / usual - 1.0).abs() < 0.02, "{report}");
    }
    assert!(ratio(&report, "faster rhythm") / usual < 0.88, "{report}");
}

#[tokio::test(start_paused = true)]
async fn a_computed_speed_needs_no_question() {
    let done = ridden(Habit::ComputedSpeed, as_told()).await;
    assert_eq!(done.judged.verdict, Verdict::Works, "{}", done.report);
    assert!(!done.judged.asks_for_gear);
    let text = done.report.as_str();
    assert!(text.contains("\nspeed: goes with the watts, so it is computed\n"));
    assert!(text.contains("\ngear: the rider was not asked\n"));
    let usual = ratio(&done.report, "target 1");
    assert!(ratio(&done.report, "target 2") / usual > 1.1, "{text}");

    // With a real wheel in one gear there is no question either.
    let done = ridden(Habit::Good, as_told()).await;
    assert!(!done.judged.asks_for_gear);
    assert!(
        done.report
            .as_str()
            .contains("\nspeed: goes with the pedals")
    );
}

#[tokio::test(start_paused = true)]
async fn a_rider_who_keeps_the_rhythm_is_asked_once_more_and_then_it_is_unclear() {
    let same = |view: &View| match view.now {
        Now::StopPedalling => 0.0,
        _ => 85.0,
    };
    for habit in [Habit::Good, Habit::RiderMatches] {
        let done = ridden(habit, Box::new(same)).await;
        assert!(done.shown.contains(&(4, Now::Faster { again: true })));
        assert_eq!(done.judged.verdict, Verdict::Unclear, "{}", done.report);
        assert!(done.judged.repeat && done.judged.reason == Reason::NotFaster);
        // Its report can be sent and makes no row.
        let real = done.report.as_str().replace("a simulated", "a real");
        assert_eq!(Row::parse(&real, None), Err(RowError::Unclear));
    }
}

/// Many trainers are silent while the wheel stands, so silence alone tells
/// nothing.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_sent_nothing_is_blamed_only_by_the_rider() {
    let done = ridden(Habit::SilentWhenStill, Box::new(|_| 0.0)).await;
    assert_eq!(done.found.halt, Some(Halt::NothingCame));
    assert_eq!(done.judged.verdict, Verdict::NotFinished);
    for (pedalled, verdict) in [
        (Some(true), Verdict::DoesNotWork),
        (Some(false), Verdict::NotFinished),
    ] {
        let found = Findings {
            pedalled,
            ..done.found.clone()
        };
        assert_eq!(judge(&found).verdict, verdict);
    }
}

/// Off the bike for good, from the middle of the second target on.
fn gets_off() -> Pedals {
    let mut is_off = false;
    Box::new(move |view| {
        let late = view.left.is_some_and(|left| left < Duration::from_secs(15));
        is_off |= view.part == 3 && view.now == Now::Hold && late;
        match is_off || view.now == Now::StopPedalling {
            true => 0.0,
            false => 85.0,
        }
    })
}

#[tokio::test(start_paused = true)]
async fn a_rider_who_gets_off_leaves_no_load_and_no_blame() {
    for habit in [Habit::WheelRunsOn, Habit::Good, Habit::SilentWhenStill] {
        let mut off_since = None;
        let (tell, told) = std::sync::mpsc::channel();
        let during = move |view: &View, hand: &Hand| {
            let late = view.left.is_some_and(|left| left < Duration::from_secs(15));
            if view.part == 3 && view.now == Now::Hold && late {
                off_since.get_or_insert_with(Instant::now);
            }
            if let Some(since) = off_since
                && hand.trainer.read().load_w.is_none()
            {
                let _ = tell.send(since.elapsed());
            }
        };
        let done = meddled(habit, gets_off(), during).await;
        let first = done.found.targets.first().expect("a target");
        assert!(first.is_held(), "{habit}: {}", done.report);
        assert_eq!(
            done.found.halt,
            Some(Halt::NotPedalled),
            "{habit}: {}",
            done.report
        );
        assert_eq!(done.judged.verdict, Verdict::NotFinished, "{habit}");
        assert_eq!(done.log.load_w, None, "{habit}");
        let after = told.recv().unwrap();
        assert!(after < Duration::from_secs(8), "{habit}: {after:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_uneven_ride_without_a_cadence_is_not_called_even() {
    // Three seconds slow, three seconds fast.
    let begun = Instant::now();
    let uneven = move |view: &View| match view.now {
        Now::StopPedalling => 0.0,
        _ if (begun.elapsed().as_secs() / 3).is_multiple_of(2) => 55.0,
        _ => 105.0,
    };
    let done = ridden(Habit::NoCadence, Box::new(uneven)).await;
    for target in &done.found.targets {
        assert_ne!(target.ridden, Ridden::Well, "{}", done.report);
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_gone_for_good_is_never_called_good() {
    // In the last part, when every target has been held.
    let mut has_gone = false;
    let during = move |view: &View, hand: &Hand| {
        let is_held = view.now == Now::Hold && view.asked_w.is_some();
        if view.part == PARTS && is_held && !std::mem::replace(&mut has_gone, true) {
            hand.trainer.lose(None);
        }
    };
    let done = meddled(Habit::Good, as_told(), during).await;
    assert_eq!(done.log.load_w, Some(100));
    for turns_easily in [None, Some(true), Some(false)] {
        let found = Findings {
            turns_easily,
            ..done.found.clone()
        };
        let judged = judge(&found);
        assert_eq!(judged.verdict, Verdict::DoesNotWork, "{turns_easily:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_lost_before_the_answer_leaves_a_doubt() {
    // Before the first target is answered, and for good.
    let mut told = false;
    let during = move |view: &View, hand: &Hand| {
        if view.now == Now::PedalEasily && !std::mem::replace(&mut told, true) {
            hand.trainer.lose_before_the_answer(None);
        }
        if view.now == Now::LinkLost {
            hand.stopper.stop();
        }
    };
    let done = meddled(Habit::Good, as_told(), during).await;
    assert_eq!(done.log.load_w, Some(100));
    assert!(!done.found.let_go.is_sure(), "{}", done.report);
}

/// Of a trainer that has taken a target and does not say so, over a link that
/// the app cannot end for that, as on Windows.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fate {
    /// The system ends the link, and the trainer is there again so much later.
    Back(Duration),
    /// The same, and it never comes back.
    Gone,
    /// The answer comes so late, and the link stays.
    Answers(Duration),
}

/// When Windows ends a link that owes an answer.
const SYSTEM_ENDS_IT: Duration = Duration::from_secs(30);
/// Longest until the app says that it does not know what is on the brake: it
/// waits 3 s for an answer.
const SAYS_SO_WITHIN: Duration = Duration::from_millis(3_300);

/// A check in which the trainer takes the target of the third part and leaves
/// it without an answer, and that of the fourth too if it does so two `times`.
/// The rider presses a key as long after that as `key` says. Whatever happens:
/// nobody says that the load is off or goes off before the trainer has said so.
async fn left_without_an_answer(times: u32, then: Fate, key: Option<Duration>) -> Done {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let mut memory = trainer.memory();
    // Its link stands still for an answer, and blocks nobody.
    memory.blocks = Some(Duration::ZERO);
    let silent = memory.silent.clone();
    let link = move |taps| memory.trainer(taps);
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    tokio::spawn(rides(trainer, check.view(), does_as_told));
    let mut parts = (2..).take(times as usize);
    let mut before = parts.next();
    // How much it was told before it fell silent.
    let mut told = 0;
    let mut taken_at: Option<Instant> = None;
    let (mut is_gone, mut is_back, mut is_dropped) = (false, false, false);
    let during = move |view: &View, hand: &Hand| {
        let Log {
            load_w,
            wrote,
            open,
            ..
        } = hand.trainer.read();
        // It is told nothing in the last seconds of the part before.
        let is_time = view.left.is_some_and(|own| own < Duration::from_secs(3));
        if Some(view.part) == before && view.now == Now::Hold && is_time {
            before = parts.next();
            told = wrote.len();
            silent.send_replace(true);
        }
        if *silent.borrow() && wrote.len() > told {
            taken_at.get_or_insert_with(Instant::now);
        }
        assert!(load_w.is_none() || view.brake != Brake::Free, "{view:?}");
        if is_back && !is_dropped && view.now == Now::LinkDropped && open == 0 {
            // From a link that the app has dropped it does not come back by
            // itself any more.
            is_dropped = true;
            hand.trainer.lose(Some(Duration::from_secs(1)));
        }
        let Some(at) = taken_at else {
            return;
        };
        if load_w.is_none() {
            // It has said so, and what comes is another load.
            (taken_at, is_gone) = (None, false);
            return;
        }
        if at.elapsed() >= SAYS_SO_WITHIN {
            assert_eq!(view.brake, Brake::Unknown, "{view:?}");
            assert_eq!(view.asked_w, None, "nobody can ask it for that");
            let own = words::advice(view);
            assert_eq!(own.doubt, words::DOUBT, "{view:?}");
            // The result takes the place of the last one at once.
            let is_shown = view.now != Now::Over;
            assert!(!(is_shown && own.said.contains("goes off")), "{view:?}");
        }
        if key.is_some_and(|key| at.elapsed() >= key) {
            hand.stopper.stop();
        }
        let ends_at = match then {
            Fate::Back(_) | Fate::Gone => SYSTEM_ENDS_IT,
            Fate::Answers(late) => late,
        };
        if !is_gone && at.elapsed() >= ends_at {
            (is_gone, is_back) = (true, false);
            if !matches!(then, Fate::Answers(_)) {
                // One that is away for a time is back as soon as the app has
                // closed its end of that link.
                hand.trainer.lose(None);
            }
        }
        // Not before its link is down: the answer would still get through.
        if is_gone && at.elapsed() >= ends_at + Duration::from_millis(100) {
            silent.send_replace(false);
        }
        if let Fate::Back(away) = then
            && !is_back
            && at.elapsed() >= ends_at + away
        {
            is_back = true;
            hand.trainer.lose(Some(Duration::ZERO));
        }
    };
    watched(check, log, Habit::Good, plan, during).await
}

/// What was written after the target of the third part, for the first time.
fn after_the_higher_target(log: &Log) -> &[Vec<u8>] {
    let target = [0x05, 150, 0];
    let first = log.wrote.iter().position(|own| *own == target);
    &log.wrote[first.expect("the higher target") + 1..]
}

/// Take control, stop, reset.
const LETS_GO: [&[u8]; 3] = [&[0x00], &[0x08, 0x01], &[0x01]];

/// The link goes under the higher target, for as long as it says here. Nothing
/// of before comes on the brake then: the trainer is asked to let go, and the
/// target comes again when the rider can hold it. What the check says gets there
/// late, as in a busy computer: nothing hangs on who is faster once it is back.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_is_back_does_not_brake_for_the_target_of_before() {
    let secs = Duration::from_secs;
    for away in [secs(1), secs(8), secs(30)] {
        let mut lost_at = None;
        let mut linked_at = None;
        let during = move |view: &View, hand: &Hand| {
            let log = hand.trainer.read();
            if lost_at.is_none() && log.load_w == Some(150) {
                lost_at = Some(Instant::now());
                hand.trainer.lose(Some(away));
            }
            if log.links == 2 && linked_at.is_none() {
                linked_at = Some(Instant::now());
                let took = lost_at.expect("a loss").elapsed();
                // The app looks for it now and then.
                assert!(took >= away && took < away + secs(3), "{took:?}");
            }
            let is_away = lost_at.is_some() && linked_at.is_none();
            assert!(!is_away || view.brake != Brake::Free, "{view:?}");
        };
        let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
        let (memory, log) = (trainer.memory(), trainer.log_handle());
        let link = move |taps| {
            let mut own = memory.trainer(taps);
            let (commands, mut said) = mpsc::unbounded_channel();
            let gets = std::mem::replace(&mut own.commands, commands);
            tokio::spawn(async move {
                while let Some(command) = said.recv().await {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    let _ = gets.send(command);
                }
            });
            own
        };
        let plan = CheckPlan::default();
        let check = Check::start(Box::new(link), plan, None, true, Beat::never());
        tokio::spawn(rides(trainer, check.view(), as_told()));
        let done = watched(check, log, Habit::Good, plan, during).await;
        let next = after_the_higher_target(&done.log);
        assert_eq!(next[..3], LETS_GO, "{away:?}: {next:?}");
        assert_eq!(done.found.losses, 1, "{away:?}");
        assert_eq!(done.judged.verdict, Verdict::Works, "{away:?}");
    }
}

/// The trainer has taken the target and does not say so. That is a link lost
/// under a load, also as long as the link is still there.
#[tokio::test(start_paused = true)]
async fn a_target_without_an_answer_is_a_link_lost_under_a_load() {
    let secs = Duration::from_secs;
    // The second is there again 41 s after the target: longer than the check
    // waits for a trainer, and not longer than it does from the moment on that
    // the link is gone.
    for then in [
        Fate::Back(secs(1)),
        Fate::Back(secs(11)),
        Fate::Back(secs(35)),
        Fate::Answers(secs(10)),
    ] {
        let done = left_without_an_answer(1, then, None).await;
        assert!(done.shown.contains(&(3, Now::LinkLost)), "{then:?}");
        let again = (3, Now::Again(Ridden::WithoutLink));
        assert!(done.shown.contains(&again), "{then:?}: {:?}", done.shown);
        let next = after_the_higher_target(&done.log);
        assert_eq!(next[..3], LETS_GO, "{then:?}: {next:?}");
        assert_eq!(done.found.losses, 1, "{then:?}");
        assert_eq!(done.judged.verdict, Verdict::Works, "{then:?}");
        assert_eq!(done.log.load_w, None, "{then:?}");
        // Over the same link, and once more over the one that the check drops.
        let links = if let Fate::Answers(_) = then { 2 } else { 3 };
        assert_eq!(done.log.links, links, "{then:?}");
    }
}

/// It gives control and leaves the start without an answer, so no target has got
/// to it. As long as it cannot be asked the screen names none.
#[tokio::test(start_paused = true)]
async fn a_start_without_an_answer_is_no_target_that_is_asked_for() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let mut memory = trainer.memory();
    memory.blocks = Some(Duration::ZERO);
    let silent = memory.silent.clone();
    let link = move |taps| memory.trainer(taps);
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    tokio::spawn(rides(trainer, check.view(), does_as_told));
    let during = move |view: &View, hand: &Hand| {
        let Log { load_w, wrote, .. } = hand.trainer.read();
        assert_eq!(load_w, None);
        if wrote.last().is_some_and(|own| *own == [0x07]) {
            silent.send_replace(true);
        }
        if view.now == Now::LinkLost {
            assert_eq!((view.asked_w, view.brake), (None, Brake::Unknown));
            hand.stopper.stop();
        }
    };
    let done = watched(check, log, Habit::Good, plan, during).await;
    assert!(done.shown.contains(&(2, Now::LinkLost)), "{:?}", done.shown);
    assert_eq!(done.found.halt, Some(Halt::Stopped));
}

/// The rider has had enough meanwhile.
#[tokio::test(start_paused = true)]
async fn a_key_while_the_link_stands_still_takes_the_load_away_once_it_is_back() {
    let secs = Duration::from_secs;
    for key in [secs(1), secs(5), secs(32)] {
        let done = left_without_an_answer(1, Fate::Back(secs(11)), Some(key)).await;
        assert_eq!(done.found.halt, Some(Halt::Stopped), "{key:?}");
        assert!(done.shown.contains(&(3, Now::LetGoNeedsLink)), "{key:?}");
        let next = after_the_higher_target(&done.log);
        assert_eq!(next[..3], LETS_GO, "{key:?}: {next:?}");
        assert!(matches!(done.found.let_go, LetGo::Confirmed(_)), "{key:?}");
        assert_eq!(done.log.load_w, None, "{key:?}");
        // Now it is true.
        let last = [(3, Now::LettingGo), (3, Now::Over)];
        assert!(done.shown.ends_with(&last), "{key:?}: {:?}", done.shown);
    }
    let done = left_without_an_answer(1, Fate::Gone, Some(secs(5))).await;
    assert_eq!(done.found.let_go, LetGo::LinkGone);
    assert_eq!(done.log.load_w, Some(150));
}

#[tokio::test(start_paused = true)]
async fn a_trainer_that_leaves_a_target_without_an_answer_and_is_gone_has_not_let_go() {
    let done = left_without_an_answer(1, Fate::Gone, None).await;
    assert_eq!(done.found.halt, Some(Halt::LinkLost));
    assert_eq!(done.found.let_go, LetGo::LinkGone);
    assert_eq!(done.judged.verdict, Verdict::DoesNotWork);
    assert_eq!(done.log.load_w, Some(150));
}

/// Nobody is left with a load that cannot be taken away for a third try.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_leaves_two_targets_without_an_answer_gets_no_third_one() {
    let then = Fate::Back(Duration::from_secs(5));
    let done = left_without_an_answer(2, then, None).await;
    let halt = Some(Halt::NoTarget(Refusal::NoResponse));
    assert_eq!(done.found.halt, halt, "{}", done.report);
    assert_eq!(done.judged.verdict, Verdict::WorksInPart);
    assert!(matches!(done.found.let_go, LetGo::Confirmed(_)));
    assert_eq!(done.log.load_w, None);
    let wrote = &done.log.wrote;
    let last = wrote.iter().rposition(|own| own[0] == 0x05).unwrap();
    assert_eq!(wrote[last], [0x05, 100, 0], "that of the fourth part");
    assert_eq!(wrote[last + 1..], LETS_GO);
}

/// The same where the app ends the link for an answer that it owes, as on macOS
/// and Linux.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_costs_the_link_over_two_targets_gets_no_third_one() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let mut memory = trainer.memory();
    let mut heard = listens_in(&mut memory);
    let silent = memory.silent.clone();
    tokio::spawn(async move {
        while let Some(said) = heard.recv().await {
            match said {
                // It does what it is told, and answers only over the next link.
                Said::Wrote(own) if own == [0x05, 150, 0] => silent.send_replace(true),
                Said::Unlinked => silent.send_replace(false),
                _ => continue,
            };
        }
    });
    let link = move |taps| memory.trainer(taps);
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    tokio::spawn(rides(trainer, check.view(), does_as_told));
    let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
    let halt = Some(Halt::NoTarget(Refusal::NoResponse));
    assert_eq!(done.found.halt, halt, "{}", done.report);
    assert_eq!(done.found.losses, 2);
    assert!(matches!(done.found.let_go, LetGo::Confirmed(_)));
    assert_eq!(done.log.load_w, None);
    // Each is sent a second time before the link is given up for it.
    let targets = done.log.wrote.iter().filter(|own| own[0] == 0x05);
    let targets: Vec<_> = targets.map(|own| own[1]).collect();
    assert_eq!(targets, [100, 150, 150, 150, 150]);
}

/// What the app does on the links to this trainer, which hears it all the same.
fn listens_in(memory: &mut Memory) -> mpsc::UnboundedReceiver<Said> {
    let (said, mut heard) = mpsc::unbounded_channel();
    let on = std::mem::replace(&mut memory.said, said);
    let (tell, told) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(said) = heard.recv().await {
            let copy = match &said {
                Said::Linked(own) => Said::Linked(own.clone()),
                Said::Unlinked => Said::Unlinked,
                Said::Read(own) => Said::Read(*own),
                Said::Subscribed(own) => Said::Subscribed(*own),
                Said::Wrote(own) => Said::Wrote(own.clone()),
            };
            // Whoever listens goes first.
            let _ = tell.send(copy);
            tokio::task::yield_now().await;
            let _ = on.send(said);
        }
    });
    told
}

/// Another app takes control while the last try of a target waits for its answer.
/// The link is as good as before, and the check does not wait for another one.
#[tokio::test(start_paused = true)]
async fn control_that_goes_with_a_target_on_its_way_is_no_link_that_stands_still() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let mut memory = trainer.memory();
    let mut heard = listens_in(&mut memory);
    let hand = log.clone();
    tokio::spawn(async move {
        let mut notify = None;
        let mut tries = 0;
        while let Some(said) = heard.recv().await {
            match said {
                Said::Linked(own) => notify = Some(own),
                Said::Wrote(own) if own == [0x05, 150, 0] => {
                    tries += 1;
                    hand.deafen(true);
                }
                _ => {}
            }
            if tries == 3 {
                tries += 1;
                let taken = (ch::FITNESS_MACHINE_STATUS, vec![0xFF]);
                notify.as_ref().unwrap().send(taken).unwrap();
                let hand = hand.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    hand.deafen(false);
                });
            }
        }
    });
    let link = move |taps| memory.trainer(taps);
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    tokio::spawn(rides(trainer, check.view(), does_as_told));
    let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
    assert!(
        !done.shown.contains(&(3, Now::LinkLost)),
        "{:?}",
        done.shown
    );
    assert_eq!((done.found.losses, done.log.links), (0, 1));
    let halt = Some(Halt::NoTarget(Refusal::NoResponse));
    assert_eq!(done.found.halt, halt, "{}", done.report);
    assert_eq!(done.log.load_w, None);
}

/// Windows keeps a link for a while after the app has closed it. Whoever links
/// again too soon gets that one, and the trainer never comes back from anything.
#[tokio::test(start_paused = true)]
async fn a_trainer_is_found_again_only_after_it_has_really_lost_its_link() {
    for keeps_links in [true, false] {
        let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
        let log = trainer.log_handle();
        let mut memory = trainer.memory();
        let mut heard = listens_in(&mut memory);
        memory.blocks = keeps_links.then_some(Duration::ZERO);
        let gaps = tokio::spawn(async move {
            let (mut gone_at, mut gaps) = (None, Vec::new());
            while let Some(said) = heard.recv().await {
                match said {
                    Said::Linked(_) => {
                        gaps.extend(gone_at.map(|own: Instant| own.elapsed()));
                    }
                    Said::Unlinked => gone_at = Some(Instant::now()),
                    _ => {}
                }
            }
            gaps
        });
        let link = move |taps| memory.trainer(taps);
        let plan = CheckPlan::default();
        let check = Check::start(Box::new(link), plan, None, true, Beat::never());
        tokio::spawn(rides(trainer, check.view(), does_as_told));
        let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
        assert_eq!(done.judged.verdict, Verdict::Works, "{}", done.report);
        let gaps = gaps.await.unwrap();
        let rest = Duration::from_secs(10);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0] >= rest, keeps_links, "{gaps:?}");
        // The time that the app has left it in peace is not the trainer's.
        let Some(Relinked::Found { linked, in_control }) = done.found.relinked else {
            panic!("{:?}", done.found.relinked);
        };
        assert!(linked < Duration::from_secs(2), "{linked:?}");
        assert!(in_control < Duration::from_secs(3), "{in_control:?}");
        assert!(done.took < Duration::from_secs(205), "{:?}", done.took);
    }
}

/// In the sixth part the new link goes as well, before the trainer has given
/// control over it. It is there again a moment later, and is asked once more.
#[tokio::test(start_paused = true)]
async fn a_new_link_that_goes_before_there_is_control_is_not_the_last_one() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let memory = trainer.memory();
    let silent = memory.silent.clone();
    let link = move |taps| memory.trainer(taps);
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    tokio::spawn(rides(trainer, check.view(), does_as_told));
    let hand = log.clone();
    // The screen says nothing of that moment.
    tokio::spawn(async move {
        loop {
            let Log { links, wrote, .. } = hand.read();
            if links == 2 && wrote.last().is_some_and(|own| *own == [0x00]) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Its answer is on the way, and does not get through.
        silent.send_replace(true);
        hand.lose(Some(Duration::from_secs(1)));
        tokio::time::sleep(Duration::from_millis(100)).await;
        silent.send_replace(false);
    });
    let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
    assert_eq!(done.log.links, 3);
    let found = done.found.relinked;
    assert!(matches!(found, Some(Relinked::Found { .. })), "{found:?}");
    assert!(done.shown.contains(&(6, Now::Hold)), "{:?}", done.shown);
}

/// Once this trainer has said nothing for a while, its power comes so much later
/// than its cadence.
fn power_comes_later(task: DeviceTask, later: Duration) -> DeviceTask {
    let (tell, events) = tokio::sync::mpsc::unbounded_channel();
    let mut heard = task.events;
    tokio::spawn(async move {
        let mut last: Option<Instant> = None;
        let mut from: Option<Instant> = None;
        while let Some(mut event) = heard.recv().await {
            if let DeviceEvent::Reading(reading) = &mut event {
                let now = Instant::now();
                if last.is_some_and(|at| now - at >= Duration::from_secs(2)) {
                    from = Some(now);
                }
                last = Some(now);
                if from.is_some_and(|at| now - at < later) {
                    reading.power_w = None;
                }
            }
            let _ = tell.send(event);
        }
    });
    DeviceTask { events, ..task }
}

/// This one says nothing while the pedals stand still in the fifth part. The
/// time without power begins once they turn again, and not when they stopped.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_was_silent_with_the_pedals_has_time_to_send_its_power() {
    for (later, sends_none) in [(2, false), (7, true)] {
        let habit = Habit::SilentWhenStill;
        let trainer = Emulated::start(habit, Texts::default(), 1);
        let log = trainer.log_handle();
        let memory = trainer.memory();
        let later = Duration::from_secs(later);
        let link = move |taps| power_comes_later(memory.trainer(taps), later);
        let plan = CheckPlan::default();
        let check = Check::start(Box::new(link), plan, None, true, Beat::never());
        tokio::spawn(rides(trainer, check.view(), does_as_told));
        let done = watched(check, log, habit, plan, |_, _| {}).await;
        let halt = sends_none.then_some(Halt::NoPower);
        assert_eq!(done.found.halt, halt, "{later:?}: {}", done.report);
    }
}

/// A check whose device task dies under the first target, and what it leaves.
#[tokio::test(start_paused = true)]
async fn a_device_task_that_dies_under_a_target_is_no_reason_to_say_all_is_well() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let memory = trainer.memory();
    let is_loaded = log.clone();
    let mut links = 0;
    let link = move |taps| {
        links += 1;
        let task = memory.trainer(taps);
        match links {
            1 => dies(task, is_loaded.clone()),
            _ => task,
        }
    };
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    trainer.pedal(85.0);
    let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
    assert_eq!(done.found.halt, Some(Halt::Failed));
    assert_ne!(done.found.let_go, LetGo::NothingAsked);
    assert_eq!(done.log.load_w.is_none(), done.found.let_go.is_sure());
}

/// The check has heard that the load is off, and then its device task says at
/// its very end that something is left.
#[tokio::test(start_paused = true)]
async fn the_last_word_of_the_device_task_counts() {
    let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
    let log = trainer.log_handle();
    let memory = trainer.memory();
    let link = move |taps| takes_it_back(memory.trainer(taps));
    let plan = CheckPlan::default();
    let check = Check::start(Box::new(link), plan, None, true, Beat::never());
    trainer.pedal(85.0);
    let view = check.view();
    let done = watched(check, log, Habit::Good, plan, |_, _| {}).await;
    assert_eq!(done.found.let_go, LetGo::NotConfirmed);
    assert_eq!(view.borrow().brake, Brake::Unknown);
}

/// The same task, with another last word.
fn takes_it_back(task: DeviceTask) -> DeviceTask {
    let (event_tx, events) = tokio::sync::mpsc::unbounded_channel();
    let DeviceTask {
        commands,
        events: mut heard,
        found,
        task,
    } = task;
    let task = tokio::spawn(async move {
        while let Some(event) = heard.recv().await {
            let _ = event_tx.send(event);
        }
        for own in [DeviceEvent::Holding(Hold::Unsure), DeviceEvent::Released] {
            let _ = event_tx.send(own);
        }
        let _ = task.await;
    });
    DeviceTask {
        commands,
        events,
        found,
        task,
    }
}

/// The same task, whose events end once the trainer has had its load for a
/// second, as if it had panicked.
fn dies(task: DeviceTask, trainer: LogHandle) -> DeviceTask {
    let (event_tx, events) = tokio::sync::mpsc::unbounded_channel();
    let DeviceTask {
        commands,
        events: mut heard,
        found,
        task,
    } = task;
    let task = tokio::spawn(async move {
        let mut loaded = None;
        while let Some(event) = heard.recv().await {
            if trainer.read().load_w.is_some() {
                loaded.get_or_insert_with(Instant::now);
            }
            if loaded.is_some_and(|at: Instant| at.elapsed() > Duration::from_secs(1)) {
                break;
            }
            let _ = event_tx.send(event);
        }
        // The task is gone without a word to the trainer.
        task.abort();
    });
    DeviceTask {
        commands,
        events,
        found,
        task,
    }
}

/// The load of a second, unless it is one at which another one begins.
fn planned_w(plan: CheckPlan, second: u32) -> Option<Option<u16>> {
    let pieces = plan.pieces();
    if pieces.iter().any(|own| own.ends == second) {
        return None;
    }
    let piece = pieces.iter().find(|own| second < own.ends)?;
    let watts = |share: f64| (f64::from(plan.up_w()) * share).round() as u16;
    Some(piece.load.map(watts))
}

#[tokio::test(start_paused = true)]
async fn a_good_check_goes_as_the_plan_says() {
    use plan::{AWAY, BORDERS, LENGTH};
    assert_eq!(BORDERS, [0, 30, 65, 95, 140, 160, 185]);
    for easy_w in [60, 100, 110] {
        let plan = CheckPlan::new(easy_w).unwrap();
        assert_eq!(plan.pieces().last().unwrap().ends, LENGTH);
        let (tell, told) = std::sync::mpsc::channel();
        let during = move |view: &View, _: &Hand| tell.send(*view).unwrap();
        let done = checked(Habit::Good, Texts::default(), plan, as_told(), during).await;
        let views: Vec<View> = told.iter().collect();
        assert!(views.is_sorted_by_key(|own| own.second));
        assert_eq!(views.last().unwrap().second, LENGTH);
        for view in &views {
            let count = match view.now {
                Now::PedalEasily => 30,
                Now::Hold if view.part == 2 => 65,
                Now::Hold if view.part == 3 => 95,
                Now::Hold if view.part == 4 => 125,
                Now::Faster { .. } => 140,
                Now::StopPedalling => 148,
                _ => continue,
            };
            // What the rider reads as left, and where it stands.
            let left = view.left.unwrap().as_secs_f64().ceil() as u32;
            assert_eq!(view.second + left, count, "{view:?}");
            if let Some(watts) = planned_w(plan, view.second) {
                assert_eq!(view.asked_w, watts, "{view:?}");
            }
        }
        let is_loaded =
            |own: &&View| own.part == PARTS && own.now == Now::Hold && own.asked_w.is_some();
        let back = views.iter().find(is_loaded).unwrap();
        assert_eq!(back.second, BORDERS[5] + AWAY);

        let power = &done.found.per_second;
        assert_eq!(power.len(), LENGTH as usize);
        for (second, watts) in (0..).zip(power) {
            let settled = [50..65, 80..95, 110..125, 170..184];
            if settled.iter().any(|own| own.contains(&second)) {
                let asked = f64::from(planned_w(plan, second).unwrap().unwrap());
                let watts = watts.expect("a reading");
                assert!((watts / asked - 1.0).abs() < 0.3, "{second} s: {watts} W");
            }
        }
        // It took its load up at once, and it was away for a moment.
        assert!(power[150..160].iter().all(Option::is_none), "{power:?}");
        assert!(power[161..165].iter().all(Option::is_none), "{power:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_check_stands_in_its_part_whatever_happens() {
    for habit in Habit::ALL {
        let during = |view: &View, _: &Hand| {
            let part = plan::BORDERS[view.part - 1]..=plan::BORDERS[view.part];
            assert!(part.contains(&view.second), "{view:?}");
        };
        let done = meddled(habit, as_told(), during).await;
        let power = &done.found.per_second;
        assert!(power.len() <= plan::LENGTH as usize, "{habit}");
        let has_none = matches!(habit, Habit::NoLink | Habit::NoPower);
        assert_eq!(power.is_empty(), has_none, "{habit}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_part_that_comes_again_goes_back_in_the_plan_and_is_drawn_once() {
    // The pedals stand still in the middle of the second target, once.
    let mut has_stood = false;
    let once = move |view: &View| {
        has_stood |= matches!(view.now, Now::Again(_));
        let stands = view.part == 3 && view.second >= 80 && !has_stood;
        if stands { 0.0 } else { does_as_told(view) }
    };
    let (tell, told) = std::sync::mpsc::channel();
    let during = move |view: &View, _: &Hand| tell.send((view.now, view.second)).unwrap();
    let done = meddled(Habit::Good, Box::new(once), during).await;
    let views: Vec<_> = told.iter().collect();
    let is_again = |own: &(Now, u32)| matches!(own.0, Now::Again(_));
    let again = views.iter().position(is_again).expect("it comes again");
    assert!(views[again - 1].1 > 80, "{:?}", views[again - 1]);
    assert_eq!(views[again].1, 65);
    // Of the pedals that stood still nothing is left.
    let up = &done.found.per_second[72..95];
    assert!(
        up.iter().all(|own| own.is_some_and(|w| w > 100.0)),
        "{up:?}"
    );

    // One that is stopped stays where it was, and so does its picture.
    let during = |view: &View, hand: &Hand| {
        if view.second == 50 {
            hand.stopper.stop();
        }
        assert!(view.second <= 51, "{view:?}");
    };
    let done = meddled(Habit::Good, as_told(), during).await;
    let power = &done.found.per_second;
    assert!((50..=52).contains(&power.len()), "{}", power.len());
}

/// Answers what is asked, in order, and says what was asked and what came of it.
fn answered(found: &Findings, answers: &[Option<bool>]) -> (Vec<words::Question>, words::Outcome) {
    let mut found = found.clone();
    let mut asked = Vec::new();
    while let Some(own) = words::Question::due(&found, asked.last().copied()) {
        own.answer(&mut found, answers.get(asked.len()).copied().flatten());
        asked.push(own);
    }
    let own = words::outcome(&found, &judge(&found));
    (asked, own)
}

/// Everything that only the rider knows, with every answer.
#[tokio::test(start_paused = true)]
async fn the_answers_of_the_rider_change_the_result() {
    use Verdict::{DoesNotWork, NotFinished, Unclear, Works, WorksInPart};
    use words::Question::{ChangedGear, Pedalled, TurnsEasily};
    const YES: Option<bool> = Some(true);
    const NO: Option<bool> = Some(false);
    let real = |own: Findings| Findings {
        simulated: false,
        ..own
    };
    let good = real(ridden(Habit::Good, as_told()).await.found);
    let holds = real(ridden(Habit::KeepsTheLoad, as_told()).await.found);
    let shifts = real(ridden(Habit::ShiftsDown, as_told()).await.found);
    let still = ridden(Habit::SilentWhenStill, Box::new(|_| 0.0));
    let nothing = real(still.await.found);
    let no_link = real(ridden(Habit::NoLink, as_told()).await.found);

    // The questions, the verdict, whether the brake is known to be free, and
    // whether to repeat it.
    for (found, answers, asked, verdict, is_free, can_repeat) in [
        (&good, [YES, None], &[TurnsEasily][..], Works, true, false),
        (&good, [None, None], &[TurnsEasily], Works, true, false),
        (&good, [NO, None], &[TurnsEasily], DoesNotWork, false, false),
        (
            &holds,
            [YES, None],
            &[TurnsEasily],
            WorksInPart,
            true,
            false,
        ),
        (
            &holds,
            [None, None],
            &[TurnsEasily],
            DoesNotWork,
            false,
            false,
        ),
        (
            &holds,
            [NO, None],
            &[TurnsEasily],
            DoesNotWork,
            false,
            false,
        ),
        (
            &shifts,
            [YES, YES],
            &[TurnsEasily, ChangedGear],
            Unclear,
            true,
            true,
        ),
        (
            &shifts,
            [YES, NO],
            &[TurnsEasily, ChangedGear],
            Works,
            true,
            false,
        ),
        (
            &shifts,
            [YES, None],
            &[TurnsEasily, ChangedGear],
            Unclear,
            true,
            true,
        ),
        (
            &shifts,
            [None, NO],
            &[TurnsEasily, ChangedGear],
            Works,
            true,
            false,
        ),
        // It is over with the first answer.
        (
            &shifts,
            [NO, YES],
            &[TurnsEasily],
            DoesNotWork,
            false,
            false,
        ),
        (&nothing, [YES, None], &[Pedalled], DoesNotWork, true, false),
        (&nothing, [NO, None], &[Pedalled], NotFinished, true, true),
        (&nothing, [None, None], &[Pedalled], NotFinished, true, true),
        (&no_link, [None, None], &[], NotFinished, true, true),
    ] {
        let (own, outcome) = answered(found, &answers);
        assert_eq!(own, asked, "{answers:?}");
        assert_eq!(outcome.verdict, verdict, "{asked:?} {answers:?}");
        assert_eq!(outcome.is_free, is_free, "{asked:?} {answers:?}");
        assert_eq!(outcome.can_repeat, can_repeat, "{asked:?} {answers:?}");
        assert_eq!(outcome.let_go, found.let_go);
        let mut said = asked.iter().zip(answers);
        let feels = said.find(|(own, _)| **own == TurnsEasily);
        assert_eq!(outcome.turns_easily, feels.and_then(|own| own.1));
        let was_reached = found.halt != Some(Halt::NoLink);
        assert_eq!(outcome.parts.is_some(), was_reached);
    }

    // A simulated rider has no legs that could tell. The gear is asked for.
    let simulated = |own: &Findings| Findings {
        simulated: true,
        ..own.clone()
    };
    assert_eq!(answered(&simulated(&good), &[]).0, []);
    assert_eq!(answered(&simulated(&nothing), &[]).0, []);
    assert_eq!(answered(&simulated(&shifts), &[]).0, [ChangedGear]);

    // Once more in one gear, and not a third time.
    let (_, first) = answered(&shifts, &[YES, YES]);
    assert_eq!(first.about_gear, words::IN_ONE_GEAR);
    let (_, not_sure) = answered(&shifts, &[YES, None]);
    assert_eq!(not_sure.about_gear, words::ONCE_IN_ONE_GEAR);
    let why = not_sure.why_in_the_end();
    assert!(why.starts_with(&not_sure.why) && why.ends_with(not_sure.about_gear));
    let again = Findings {
        in_one_gear: true,
        ..shifts.clone()
    };
    let (_, second) = answered(&again, &[YES, YES]);
    assert_eq!(second.about_gear, words::STAYS_UNCLEAR);
    assert_eq!(second.why_in_the_end(), words::STAYS_UNCLEAR);
    assert!(!second.can_repeat && second.has_report);
    let (_, kept) = answered(&again, &[YES, NO]);
    assert_eq!((kept.verdict, kept.about_gear), (Works, ""));

    // A load from before the check is no word of this one, and is told.
    let before = Findings {
        earlier_load: true,
        ..no_link
    };
    let (_, own) = answered(&before, &[]);
    assert_eq!(own.let_go, LetGo::NotConfirmed);
    assert!(!own.is_free);
}

#[tokio::test(start_paused = true)]
async fn a_typed_name_with_the_make_in_it_is_named_once() {
    let done = ridden(Habit::Good, as_told()).await;
    let found = Findings {
        simulated: false,
        details: Details {
            make: Some("Elite".into()),
            ..Details::default()
        },
        ..done.found
    };
    let typed_model = TypedModel::new("Elite Suito", None);
    let about = About {
        typed_model,
        ..about()
    };
    let own = form::Submission::new(&found, &done.judged, &about);
    assert_eq!(own.report.trainer(), "Elite Suito");
    assert!(
        own.form.address.contains("&trainer=Elite+Suito&"),
        "{own:?}"
    );
    let row = Row::parse(own.report.as_str(), None).unwrap();
    assert_eq!(row.trainer, own.report.trainer());
}

/// Nothing is said of it that somebody may take for what the trainer has done.
#[test]
fn a_check_that_broke_off_has_an_outcome_too() {
    let own = words::Outcome::cut_off();
    assert_eq!(
        (own.verdict, own.heading),
        (Verdict::NotFinished, "Not finished")
    );
    assert!(own.why.starts_with("Something went wrong in the app"));
    assert!(own.parts.is_none() && !own.let_go.is_sure() && !own.is_free);
    assert_eq!(own.last_word, words::DOUBT);
    assert!(own.can_repeat && !own.has_report && !own.can_send);
}

/// Whoever shows a check or its report reads this there, and carries nothing
/// along.
#[tokio::test(start_paused = true)]
async fn a_simulated_check_says_so_and_a_report_says_who_named_the_model() {
    let during = |view: &View, _: &Hand| assert!(view.simulated);
    let done = meddled(Habit::Good, as_told(), during).await;
    let own = words::outcome(&done.found, &done.judged);
    assert!(own.has_report && !own.can_send);
    let simulated = done.found;
    let real = Findings {
        simulated: false,
        ..simulated.clone()
    };
    assert!(words::outcome(&real, &judge(&real)).can_send);

    // Whatever the address has room for.
    let way = |found| form::Submission::new(found, &done.judged, &about()).goes;
    assert_eq!(way(&simulated), form::Goes::Nowhere);
    assert_ne!(way(&real), form::Goes::Nowhere);

    let has = |report: &Report, line: &str| report.as_str().lines().any(|own| own == line);
    assert!(has(&done.report, "model from: the trainer"));
    let nameless = Findings {
        details: Details::default(),
        ..real
    };
    for (typed, from, line) in [
        (Some("Cycplus T2"), "the rider", "model: Cycplus T2"),
        // A text that may name one unit is none.
        (Some("SN-20231105"), "nobody", "model: -"),
        (None, "nobody", "model: -"),
    ] {
        let about = About {
            typed_model: typed.and_then(|own| TypedModel::new(own, None)),
            ..about()
        };
        let report = Report::new(&nameless, &done.judged, &about);
        assert!(has(&report, &format!("model from: {from}")), "{report}");
        assert!(has(&report, line), "{report}");
    }
}

/// The trainer changed the load at every target, and not the legs. It may still
/// have failed at something else.
fn sets_load(judged: &Judged) -> bool {
    use Reason::{Changed, LaterNoControl, LaterNoTarget};
    matches!(
        judged.reason,
        Changed { .. } | LaterNoControl(_) | LaterNoTarget(_)
    )
}

/// All that a part can show. A screen needs a word for each of them.
pub(super) fn can_show(part: usize) -> &'static [Showed] {
    use Showed::{
        AsLegsDo, Done, NoAnswer, NoControl, NotClear, NotDone, NotTried, Refused, StayedOff,
        TooHard,
    };
    match part {
        1 => &[Done, NotDone, NotTried],
        2 | 3 => &[
            Done, NotDone, TooHard, NoAnswer, Refused, NotClear, NotTried,
        ],
        4 => &[
            Done, NotDone, TooHard, AsLegsDo, NoAnswer, Refused, NotClear, NotTried,
        ],
        5 => &[
            Done, NotDone, TooHard, StayedOff, NoAnswer, Refused, NotClear, NotTried,
        ],
        _ => &[
            Done, NotDone, TooHard, NoControl, NoAnswer, Refused, NotClear, NotTried,
        ],
    }
}

/// What the parts have shown agrees with the verdict and with what is said of it.
fn agrees(what: &str, found: &Findings) -> [Showed; PARTS] {
    let judged = judge(found);
    let own = words::outcome(found, &judged);
    let ends = judged.parts;
    let what = format!("{what}: {} {ends:?}", judged.verdict);
    // The four that the targets decide, and whether the trainer came back.
    let (first, last) = (&ends[..4], ends[5]);
    for (i, own) in ends.iter().enumerate() {
        assert!(can_show(i + 1).contains(own), "{what}");
    }
    let is_done = |own: &Showed| *own == Showed::Done;
    let is_blamed =
        |own: &Showed| !matches!(own, Showed::Done | Showed::NotClear | Showed::NotTried);
    let says_no = matches!(judged.verdict, Verdict::WorksInPart | Verdict::DoesNotWork);
    if judged.verdict == Verdict::Works {
        assert!(first.iter().all(is_done), "{what}");
        assert!(is_done(&last), "{what}");
    }
    assert!(!sets_load(&judged) || first.iter().all(is_done), "{what}");
    assert!(says_no || !first.iter().any(is_blamed), "{what}");
    if ends.iter().all(is_done) {
        // It keeps its load, or the app has failed: neither is one of the parts.
        let is_else = !own.is_free || found.halt == Some(Halt::Failed);
        assert!(judged.verdict == Verdict::Works || is_else, "{what}");
    }
    if judged.verdict == Verdict::Unclear {
        assert!(first[1..].contains(&Showed::NotClear), "{what}");
    }
    // The dim part of a trainer that works is explained, and no other one.
    let has_works = judged.verdict == Verdict::Works;
    let is_said = own.why.contains(words::AFTER_THE_STOP);
    assert_eq!(
        is_said,
        has_works && is_blamed(&ends[4]),
        "{what}: {}",
        own.why
    );
    ends
}

#[tokio::test(start_paused = true)]
async fn every_part_says_what_it_has_shown() {
    use Showed::{
        AsLegsDo, Done, NoAnswer, NotClear, NotDone, NotTried, Refused, StayedOff, TooHard,
    };
    const NO_TARGETS: [Showed; PARTS] = [Done, NotTried, NotTried, NotTried, NotTried, NotTried];
    for habit in Habit::ALL {
        let mut expected = [Done; PARTS];
        match habit {
            Habit::Good
            | Habit::ComputedSpeed
            | Habit::NoCadence
            | Habit::CadenceAtZero
            | Habit::SilentWhenStill
            | Habit::WheelRunsOn
            | Habit::RangeOfZero
            | Habit::ComesBack
            | Habit::SilentReset
            | Habit::GivesLess => {}
            Habit::NeverFollows => expected = [Done, NotDone, NotDone, NotDone, StayedOff, Done],
            Habit::RiderMatches => expected[3] = AsLegsDo,
            Habit::ShiftsDown | Habit::NoRhythm => expected[3] = NotClear,
            // They were never asked, or went away under the first target.
            Habit::PowerOnly | Habit::RangeTooHigh | Habit::GoesAway => expected = NO_TARGETS,
            // Those that are taken are so under the first target.
            Habit::NotSupported | Habit::TakenOver => {
                expected = NO_TARGETS;
                expected[1] = Refused;
            }
            Habit::NeverAnswers | Habit::ComesBackSilent => {
                expected = NO_TARGETS;
                expected[1] = NoAnswer;
            }
            Habit::NoPower => {
                expected = NO_TARGETS;
                expected[0] = NotDone;
            }
            Habit::StaysAway => expected[5] = NotDone,
            Habit::NoLink => expected = [NotTried; PARTS],
            Habit::KeepsTheLoad => expected[5] = NotTried,
            Habit::Overshoots => {
                expected = NO_TARGETS;
                expected[1] = TooHard;
            }
            Habit::StaysOff => expected[4] = StayedOff,
        }
        let done = ridden(habit, as_told()).await;
        assert_eq!(agrees(habit.name(), &done.found), expected, "{habit}");
    }
}

/// Whether a check can end so in this part.
fn can_end(halt: Option<Halt>, part: usize, relinked: Option<Relinked>) -> bool {
    match halt {
        None => part == PARTS,
        Some(Halt::NoLink | Halt::NothingCame | Halt::NoTargets) => part == 1,
        Some(Halt::LowestTooHigh) => part == 2,
        Some(Halt::NotPedalled | Halt::LinkLost) => part < PARTS,
        Some(Halt::DidNotLetGo) => relinked.is_none(),
        Some(Halt::NoControl(_) | Halt::NoTarget(_) | Halt::TooHard { .. }) => part > 1,
        Some(Halt::Stopped | Halt::NoPower | Halt::Failed) => true,
    }
}

/// The same for what no simulated trainer does: each of them with every other
/// end at every part, and with every answer of the rider.
#[tokio::test(start_paused = true)]
async fn no_part_contradicts_the_verdict_whatever_was_found() {
    let halts = [
        None,
        Some(Halt::Stopped),
        Some(Halt::NoLink),
        Some(Halt::NoPower),
        Some(Halt::NothingCame),
        Some(Halt::NotPedalled),
        Some(Halt::NoTargets),
        Some(Halt::NoControl(Refusal::NotPermitted)),
        Some(Halt::NoTarget(Refusal::Failed)),
        Some(Halt::LowestTooHigh),
        Some(Halt::TooHard {
            asked_w: 100,
            got_w: 301,
        }),
        Some(Halt::LinkLost),
        Some(Halt::DidNotLetGo),
        Some(Halt::Failed),
    ];
    let let_gos = [
        LetGo::NothingAsked,
        LetGo::Confirmed(Duration::ZERO),
        LetGo::NotConfirmed,
        LetGo::LinkGone,
    ];
    let answers = [None, Some(true), Some(false)];
    let mut count = 0;
    for habit in Habit::ALL {
        let whole = ridden(habit, as_told()).await.found;
        let ends = (1..=whole.ended_in).flat_map(|part| halts.map(|own| (part, own)));
        for (part, halt) in ends.filter(|(part, own)| can_end(*own, *part, whole.relinked)) {
            // What came before that part is as it was ridden.
            let targets = whole.targets.len().min(part.saturating_sub(2));
            let cut = Findings {
                halt,
                ended_in: part,
                targets: whole.targets[..targets].to_vec(),
                faster: whole.faster.filter(|_| part > 4),
                after_stop: whole.after_stop.filter(|_| part > 5),
                relinked: whole.relinked.filter(|_| part == PARTS),
                ..whole.clone()
            };
            for (let_go, answer) in let_gos
                .into_iter()
                .flat_map(|own| answers.map(|answer| (own, answer)))
            {
                for sleeps in [0, 1] {
                    let own = Findings {
                        let_go,
                        turns_easily: answer,
                        changed_gear: answer,
                        pedalled: answer,
                        sleeps,
                        ..cut.clone()
                    };
                    let what = format!("{habit}, {part}: {halt:?}, {let_go:?}, {answer:?}");
                    agrees(&what, &own);
                    count += 1;
                }
            }
        }
    }
    assert!(count > 10_000, "{count}");
}

/// The part in which it came says it, and none of those before it.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_takes_no_target_shows_where_it_did_not() {
    let whole = ridden(Habit::Good, as_told()).await.found;
    for (halt, word) in [
        (Halt::NoTarget(Refusal::NoResponse), "No answer"),
        (Halt::NoControl(Refusal::NoResponse), "No answer"),
        (Halt::NoTarget(Refusal::Failed), "Refused"),
        (Halt::NoControl(Refusal::NotPermitted), "Refused"),
    ] {
        for part in 2..=PARTS {
            let found = Findings {
                halt: Some(halt),
                ended_in: part,
                targets: whole.targets[..(part - 2).min(whole.targets.len())].to_vec(),
                after_stop: whole.after_stop.filter(|_| part > 5),
                ..whole.clone()
            };
            let own = judge(&found).parts;
            let words = |at: usize| words::showed(at, own[at]);
            // It was found again by then.
            let last = match halt {
                Halt::NoControl(_) if part == PARTS => "Found, no control",
                _ if part == PARTS => "Found, no load",
                _ => word,
            };
            assert_eq!(words(part - 1), last, "{halt:?} in part {part}");
            assert!(own[..part - 1].iter().all(|own| *own == Showed::Done));
        }
    }
    // One that takes no targets at all was asked for none.
    let never = ridden(Habit::PowerOnly, as_told()).await.judged.parts;
    assert_eq!(words::showed(1, never[1]), "Not tried");
}

/// The numbers of what went well stand in the report beside it.
#[tokio::test(start_paused = true)]
async fn what_ends_a_check_late_does_not_deny_what_came_before() {
    let whole = ridden(Habit::Good, as_told()).await.found;
    let ended = |halt, part: usize, whole: &Findings| {
        let targets = part.saturating_sub(2).min(whole.targets.len());
        let found = Findings {
            halt: Some(halt),
            ended_in: part,
            targets: whole.targets[..targets].to_vec(),
            faster: whole.faster.filter(|_| part > 4),
            after_stop: whole.after_stop.filter(|_| part > 5),
            relinked: whole.relinked.filter(|_| part == PARTS),
            ..whole.clone()
        };
        let judged = judge(&found);
        let why = words::outcome(&found, &judged).why;
        (judged, why)
    };
    for part in 1..=PARTS {
        let (judged, why) = ended(Halt::NoPower, part, &whole);
        assert_eq!(judged.verdict, Verdict::DoesNotWork, "{part}");
        assert_eq!(judged.reason, Reason::PowerEnded, "{part}");
        assert!(why.contains("sent power at first"), "{part}: {why}");
        assert!(!why.contains("no power came"), "{part}: {why}");
    }
    let never = Findings {
        per_second: Vec::new(),
        ..whole.clone()
    };
    assert_eq!(ended(Halt::NoPower, 1, &never).0.reason, Reason::NoPower);

    let legs = ridden(Habit::RiderMatches, as_told()).await.found;
    for halt in [
        Halt::NoControl(Refusal::NotPermitted),
        Halt::NoControl(Refusal::Failed),
        Halt::NoTarget(Refusal::Failed),
        Halt::NoTarget(Refusal::NoResponse),
    ] {
        for (part, own) in (2..=PARTS).flat_map(|part| [(part, &whole), (part, &legs)]) {
            let (judged, why) = ended(halt, part, own);
            let what = format!("{halt:?} in part {part}: {}. {why}", judged.reason);
            assert_eq!(judged.verdict, Verdict::WorksInPart, "{what}");
            // The faster rhythm shows whether it was the trainer.
            let has_changed = part > 4 && std::ptr::eq(own, &whole);
            assert_eq!(
                why.contains("changed the load at all"),
                has_changed,
                "{what}"
            );
            let denies = why.contains("could not set the load") && !why.contains("each time");
            assert_eq!(denies, part == 2, "{what}");
            let reason = judged.reason.to_string();
            let says_so = reason.starts_with("the load changed at every target, and later it");
            assert_eq!(says_so, has_changed, "{what}");
            let answer = form::answer(&judged);
            assert_eq!(
                answer.starts_with("The load changed"),
                has_changed,
                "{what}"
            );
        }
    }
}

/// The load after the stop is judged like that of a target, and not by the band
/// of a ride: one that is always some per cent off is no trainer that stays off.
#[tokio::test(start_paused = true)]
async fn a_load_after_the_stop_is_there_or_far_off_or_not_there() {
    let found = ridden(Habit::StaysOff, as_told()).await.found;
    assert_eq!(found.after_stop, Some(AfterStop::LetItBe));
    let target = found.after_stop_target.expect("it was measured");
    let free_w = target.held.unwrap().mean_w;
    assert!(free_w < 60.0, "{free_w} W without a load");
    for (mean_w, ridden, end) in [
        (93.0, Ridden::Well, Showed::Done),
        (107.0, Ridden::Well, Showed::Done),
        (86.0, Ridden::Well, Showed::Done),
        (80.0, Ridden::Well, Showed::NotDone),
        (140.0, Ridden::Well, Showed::NotDone),
        (free_w + 1.0, Ridden::Well, Showed::StayedOff),
        (0.0, Ridden::Well, Showed::StayedOff),
        // The legs may have been the reason.
        (free_w, Ridden::TooSlow, Showed::NotClear),
        (free_w, Ridden::NoCadence, Showed::NotClear),
        (93.0, Ridden::NoCadence, Showed::Done),
    ] {
        let held = Some(Held {
            mean_w,
            scatter_w: 5.0,
        });
        let own = Findings {
            after_stop_target: Some(Target {
                held,
                ridden,
                ..target
            }),
            ..found.clone()
        };
        let ends = agrees(&format!("{mean_w} W, {ridden:?}"), &own);
        assert_eq!(ends[4], end, "{mean_w} W, {ridden:?}");
        assert_eq!(judge(&own).verdict, Verdict::Works);
    }
}
