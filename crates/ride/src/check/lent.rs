//! Checks of a trainer that an app has linked: lent by [`Connections`], and
//! linked again afterwards, whatever has gone wrong. There is never more than
//! one link to it, and its load is gone or somebody says that it may not be.

use std::pin::pin;
use std::sync::{Arc, Mutex};

use takeapull_core::session::{MemorySink, Sensor};
use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
use takeapull_engine::UserCommand;
use takeapull_sim::SimConfig;
use tokio::time::{Instant, interval, sleep, timeout};

use super::words::{DOUBT, Outcome, outcome};
use super::*;
use crate::connections::{Connections, Known, LinkState, State};
use crate::devices::SHUTDOWN_WAIT;
use crate::in_memory::Strap;
use crate::ride::{Ride, RidePlan};

const TRAINER: Sensor = Sensor::Trainer;
/// How soon a trainer that is there is linked again.
const SOON: Duration = Duration::from_secs(20);

fn secs(own: u64) -> Duration {
    Duration::from_secs(own)
}

/// An app with a trainer and a heart-rate sensor.
struct App {
    connections: Connections,
    /// Until a check has it.
    trainer: Option<Emulated>,
    log: LogHandle,
    _strap: Arc<Strap>,
    /// Every trainer that the app has called the one in use.
    in_use: Arc<Mutex<Vec<Option<String>>>>,
}

impl App {
    async fn with(habit: Habit) -> Self {
        let trainer = Emulated::start(habit, Texts::default(), 1);
        trainer.pedal(85.0);
        let (strap, mut memory) = Strap::start(Duration::ZERO);
        // By the clock of the test.
        memory.blocks = None;
        let connections = Connections::in_memory([trainer.memory(), memory], None);
        let in_use = remember(&connections);
        let app = Self {
            connections,
            log: trainer.log_handle(),
            trainer: Some(trainer),
            _strap: strap,
            in_use,
        };
        if habit != Habit::NoLink {
            app.is_linked_within(SOON).await;
        }
        let mut state = app.connections.state();
        let beats = state.wait_for(|own| own.heart_rate.live.heart_rate_bpm.is_some());
        timeout(SOON, beats).await.expect("a heart rate").unwrap();
        app
    }

    fn trainer(&self) -> crate::SensorState {
        self.connections.state().borrow().trainer.clone()
    }

    async fn is_linked_within(&self, long: Duration) {
        let mut state = self.connections.state();
        let linked = state.wait_for(|own| own.trainer.link == LinkState::Connected);
        timeout(long, linked).await.expect("linked").unwrap();
    }

    /// A check of its trainer, with a rider who does as told.
    fn check(&mut self) -> Check {
        let check = self.connections.check(CheckPlan::default());
        let check = check.expect("there is a trainer");
        if let Some(trainer) = self.trainer.take() {
            check.is_ridden_on(trainer);
        }
        check
    }

    /// Rides a check to its end. `during` sees every view, and may do something.
    async fn ridden(&self, check: Check, mut during: impl FnMut(&View, &LogHandle)) -> Findings {
        let (view, state) = (check.view(), self.connections.state());
        let mut beat = interval(Duration::from_millis(50));
        let mut end = pin!(check.end());
        loop {
            tokio::select! {
                biased;
                found = &mut end => return found.unwrap(),
                _ = beat.tick() => {}
            }
            let shown = *view.borrow();
            let log = self.log.read();
            assert!(
                log.load_w.is_none() || shown.brake != Brake::Free,
                "it brakes, and the screen says that it is free: {shown:?}"
            );
            let is_begun = !matches!(shown.now, Now::Linking | Now::LettingGo | Now::Over);
            if is_begun {
                let link = state.borrow().trainer.link;
                assert_eq!(link, LinkState::Checked, "{shown:?}");
            }
            during(&shown, &self.log);
        }
    }

    /// What is true after every check, once the trainer is there again.
    async fn has_it_again(&self) -> State {
        self.is_linked_within(SOON).await;
        // Time for what it is still to be asked.
        sleep(secs(20)).await;
        let log = self.log.read();
        assert_eq!((log.open, log.most_open), (1, 1), "links at one time");
        let state = self.connections.state().borrow().clone();
        assert_eq!(state.trainer.link, LinkState::Connected);
        assert!(log.load_w.is_none() || state.trainer.unsure, "nobody knows");
        let in_use = self.in_use.lock().unwrap().clone();
        assert_eq!(in_use, [Some("simulated".into())], "the device in use");
        state
    }

    /// Whether the trainer lets go when the app is closed.
    async fn closes(self) -> bool {
        let mut closing = self.connections.closing().await.unwrap();
        let has_let_go = closing.has_let_go().await;
        assert_eq!(closing.wait().await.is_ok(), has_let_go);
        // It writes down what it hears a moment later.
        sleep(Duration::from_millis(10)).await;
        assert_eq!(self.log.read().open, 0, "a link is left");
        has_let_go
    }

    fn ride(&self) -> Ride<MemorySink> {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.push(Step::steady(StepRole::Work, 600, TargetKind::Watts, 120.0));
        let plan = RidePlan::new(workout, 250, 100, 400).unwrap();
        self.connections.ride(plan, MemorySink::new()).unwrap()
    }
}

/// Ends a ride, and waits until it has given its devices back.
async fn end(ride: Ride<MemorySink>) {
    let _ = ride.commands.send(UserCommand::End);
    let _ = ride.end().await.unwrap().devices.wait().await;
}

/// Every trainer that is called the one in use from now on.
fn remember(connections: &Connections) -> Arc<Mutex<Vec<Option<String>>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (own, mut state) = (seen.clone(), connections.state());
    tokio::spawn(async move {
        loop {
            let device = state.borrow_and_update().trainer.device.clone();
            let id = device.map(|own| own.id);
            {
                let mut seen = own.lock().unwrap();
                if seen.last() != Some(&id) {
                    seen.push(id);
                }
            }
            if state.changed().await.is_err() {
                return;
            }
        }
    });
    seen
}

fn told(found: &Findings) -> Outcome {
    outcome(found, &judge(found))
}

/// Waits until the check is under this target.
async fn is_loaded(log: &LogHandle, watts: u16) {
    while log.read().load_w != Some(watts) {
        sleep(Duration::from_millis(100)).await;
    }
    sleep(secs(5)).await;
}

#[tokio::test(start_paused = true)]
async fn every_trainer_is_lent_checked_and_linked_again() {
    for habit in Habit::ALL {
        // A check without an app around it. It comes first: a doubt that the other
        // one leaves would grow old meanwhile.
        let trainer = Emulated::start(habit, Texts::default(), 1);
        let alone = Check::simulator(trainer, CheckPlan::default(), None);
        let alone = judge(&alone.end().await.unwrap());

        let mut app = App::with(habit).await;
        let check = app.check();
        // Once a link to these is closed they are gone. That was the link of
        // the app, and the check is to have one too.
        let mut hides = matches!(habit, Habit::StaysAway | Habit::GoesAway);
        let found = app
            .ridden(check, |_, log| {
                if hides && log.read().open == 0 {
                    hides = false;
                    log.lose(Some(secs(2)));
                }
            })
            .await;
        assert_eq!(judge(&found).verdict, alone.verdict, "{habit}");

        let is_sure = found.let_go.is_sure();
        assert_eq!(told(&found).is_free, is_sure, "{habit}");
        assert!(!found.earlier_load, "{habit}");
        assert!(!is_sure || app.log.read().load_w.is_none(), "{habit}");
        sleep(Duration::from_millis(10)).await;
        assert_eq!(app.trainer().unsure, !is_sure, "{habit}");

        if matches!(habit, Habit::StaysAway | Habit::GoesAway | Habit::NoLink) {
            assert_ne!(app.trainer().link, LinkState::Connected, "{habit}");
            app.log.lose(Some(secs(1)));
        }
        let state = app.has_it_again().await;
        let keeps = matches!(
            habit,
            Habit::KeepsTheLoad | Habit::TakenOver | Habit::ComesBackSilent
        );
        assert_eq!(app.log.read().load_w.is_some(), keeps, "{habit}");
        assert_eq!(state.trainer.unsure, keeps, "{habit}");
        assert_eq!(app.closes().await, !keeps, "{habit}");
    }
}

/// The link goes under the higher target. The trainer brakes on until it can be
/// asked.
#[tokio::test(start_paused = true)]
async fn a_link_lost_under_load_is_waited_for_and_the_doubt_is_passed_on() {
    for away in [Some(secs(8)), None] {
        let mut app = App::with(Habit::Good).await;
        let check = app.check();
        let mut is_lost = false;
        let found = app
            .ridden(check, |view, log| {
                if view.part == 3 && view.now == Now::Hold && !is_lost {
                    is_lost = true;
                    log.lose(away);
                }
            })
            .await;
        assert_eq!(found.losses, 1);
        sleep(Duration::from_millis(10)).await;
        if away.is_some() {
            assert_eq!(told(&found).verdict, Verdict::Works);
        } else {
            assert_eq!(found.let_go, LetGo::LinkGone);
            assert_eq!(app.log.read().load_w, Some(150));
            let own = told(&found);
            assert!(!own.is_free && own.last_word.contains("may still brake"));
            assert!(app.trainer().unsure);
            // Somebody brings it back: now the app asks it.
            app.log.lose(Some(secs(1)));
        }
        let state = app.has_it_again().await;
        assert_eq!(app.log.read().load_w, None);
        assert!(!state.trainer.unsure);
        assert!(app.closes().await);
    }
}

/// One does not answer the question to let go, and another one brakes three
/// times as hard as it was asked.
#[tokio::test(start_paused = true)]
async fn a_trainer_that_does_not_confirm_leaves_a_doubt_everywhere() {
    for habit in [
        Habit::KeepsTheLoad,
        Habit::ComesBackSilent,
        Habit::TakenOver,
    ] {
        let mut app = App::with(habit).await;
        let check = app.check();
        let view = check.view();
        let found = app.ridden(check, |_, _| {}).await;
        assert_eq!(found.let_go, LetGo::NotConfirmed, "{habit}");
        let last = *view.borrow();
        assert_eq!((last.now, last.brake), (Now::Over, Brake::Unknown));
        assert_eq!(words::advice(&last).doubt, DOUBT);
        let own = told(&found);
        assert!(!own.is_free, "{habit}");
        assert_eq!(own.last_word, words::last_word(LetGo::NotConfirmed));
        let state = app.has_it_again().await;
        assert!(state.trainer.unsure, "{habit}");
        assert!(!app.closes().await, "{habit}");
    }
    let mut app = App::with(Habit::Overshoots).await;
    let check = app.check();
    let found = app.ridden(check, |_, _| {}).await;
    assert!(matches!(found.halt, Some(Halt::TooHard { .. })));
    assert_eq!(app.log.read().load_w, None);
    assert!(told(&found).is_free);
    assert!(!app.has_it_again().await.trainer.unsure);
}

/// The rider stops it, whoever shows it is gone, or it fails: each under a
/// target.
#[tokio::test(start_paused = true)]
async fn a_check_cut_short_under_a_target_leaves_no_load() {
    for way in ["stopped", "dropped", "failed"] {
        let mut app = App::with(Habit::Good).await;
        let check = app.check();
        is_loaded(&app.log, 150).await;
        let cut = Instant::now();
        let mut view = check.view();
        let halt = match way {
            "dropped" => {
                drop(check);
                while view.changed().await.is_ok() {}
                None
            }
            own => {
                match own {
                    "stopped" => check.stopper().stop(),
                    _ => check.stopper().panic(),
                }
                let found = app.ridden(check, |_, _| {}).await;
                assert!(told(&found).is_free, "{way}");
                found.halt
            }
        };
        let expected = match way {
            "stopped" => Some(Halt::Stopped),
            "failed" => Some(Halt::Failed),
            _ => None,
        };
        assert_eq!(halt, expected, "{way}");
        assert_eq!(app.log.read().load_w, None, "{way}");
        assert!(cut.elapsed() < secs(8), "{way}: {:?}", cut.elapsed());
        assert!(!app.has_it_again().await.trainer.unsure, "{way}");
        assert!(app.closes().await, "{way}");
    }
}

/// The window is closed, or the system asks the app to quit: both close the
/// connections, and wait for them alone.
#[tokio::test(start_paused = true)]
async fn an_app_that_closes_under_a_target_waits_until_the_trainer_has_let_go() {
    for (habit, lets_go) in [(Habit::Good, true), (Habit::KeepsTheLoad, false)] {
        let mut app = App::with(habit).await;
        let check = app.check();
        is_loaded(&app.log, 150).await;
        let begun = Instant::now();
        let log = app.log.clone();
        assert_eq!(app.closes().await, lets_go, "{habit}");
        assert_eq!(log.read().load_w.is_none(), lets_go, "{habit}");
        let longest = if lets_go { secs(2) } else { SHUTDOWN_WAIT };
        assert!(begun.elapsed() < longest, "{habit}: {:?}", begun.elapsed());
        // It says the same as the connections.
        let found = check.end().await.unwrap();
        assert_eq!(found.halt, Some(Halt::Stopped), "{habit}");
        assert_eq!(found.let_go.is_sure(), lets_go, "{habit}");
        assert_eq!(log.read().most_open, 1, "{habit}");
    }
}

/// The link is gone when the app closes, and the trainer brakes: nobody says
/// that all is well, and nobody waits for ever.
#[tokio::test(start_paused = true)]
async fn an_app_that_closes_without_a_link_says_that_it_does_not_know() {
    for away in [Some(secs(5)), None] {
        let mut app = App::with(Habit::Good).await;
        let check = app.check();
        is_loaded(&app.log, 100).await;
        app.log.lose(away);
        sleep(secs(1)).await;
        let begun = Instant::now();
        let log = app.log.clone();
        let mut closing = app.connections.closing().await.unwrap();
        // One that comes back in time is asked.
        assert_eq!(closing.has_let_go().await, away.is_some());
        assert!(begun.elapsed() < secs(12), "{:?}", begun.elapsed());
        assert_eq!(log.read().load_w.is_none(), away.is_some());
        assert_eq!(closing.wait().await.is_ok(), away.is_some());
        drop(check);
    }
}

/// A ride has left the trainer with its target, and the check is told: it is
/// stopped and reset before it hears of another one.
#[tokio::test(start_paused = true)]
async fn a_load_from_before_goes_first() {
    let mut app = App::with(Habit::Good).await;
    let ride = app.ride();
    ride.commands.send(UserCommand::Start).unwrap();
    is_loaded(&app.log, 120).await;
    app.log.lose(Some(secs(6)));
    sleep(secs(1)).await;
    end(ride).await;
    assert!(app.trainer().unsure);

    let before = app.log.read().wrote.len();
    let check = app.check();
    assert_eq!(check.view().borrow().brake, Brake::Unknown);
    let mut has_doubt = false;
    let found = app
        .ridden(check, |view, _| {
            let shown = words::advice(view);
            has_doubt |= view.now == Now::Linking && shown.doubt == DOUBT;
        })
        .await;
    assert!(has_doubt, "the rider reads it from the start");
    let asked = [vec![0x00], vec![0x08, 0x01], vec![0x01]];
    assert_eq!(app.log.read().wrote[before..][..3], asked);
    assert_eq!(judge(&found).verdict, Verdict::Works);
    assert!(!app.has_it_again().await.trainer.unsure);
}

/// The same, and the trainer is not there. The check has nothing to do with
/// that load, and says that it is there. The app goes on looking.
#[tokio::test(start_paused = true)]
async fn a_load_from_before_is_not_forgotten_by_a_check() {
    for is_stopped in [true, false] {
        let mut app = App::with(Habit::Good).await;
        let ride = app.ride();
        ride.commands.send(UserCommand::Start).unwrap();
        is_loaded(&app.log, 120).await;
        app.log.lose(None);
        sleep(secs(1)).await;
        end(ride).await;

        let check = app.check();
        if is_stopped {
            check.stopper().stop();
        }
        let begun = Instant::now();
        let found = app.ridden(check, |_, _| {}).await;
        let longest = if is_stopped { secs(4) } else { secs(50) };
        assert!(begun.elapsed() < longest, "{:?}", begun.elapsed());
        assert!(found.earlier_load, "stopped: {is_stopped}");
        let own = told(&found);
        assert!(!own.is_free && own.last_word.contains("may still brake"));
        // It was not even there to be blamed for that.
        let halt = if is_stopped {
            Halt::Stopped
        } else {
            Halt::NoLink
        };
        assert_eq!(found.halt, Some(halt));
        assert_eq!(found.let_go, LetGo::NothingAsked);
        sleep(Duration::from_millis(10)).await;
        assert!(app.trainer().unsure);
        app.log.lose(Some(secs(1)));
        assert!(!app.has_it_again().await.trainer.unsure);
        assert_eq!(app.log.read().load_w, None);
    }
}

/// A check may begin while the ride before still lets go, one check after
/// another, and a ride during a check: each gets the trainer in its turn.
#[tokio::test(start_paused = true)]
async fn rides_and_checks_take_turns() {
    let mut app = App::with(Habit::Good).await;
    let ride = app.ride();
    ride.commands.send(UserCommand::Start).unwrap();
    is_loaded(&app.log, 120).await;
    ride.commands.send(UserCommand::End).unwrap();
    let check = app.check();
    // Until then its load is that of the ride.
    let _ = ride.end().await.unwrap().devices.wait().await;
    while app.log.read().load_w.is_some() {
        assert_eq!(check.view().borrow().now, Now::Linking);
        sleep(Duration::from_millis(10)).await;
    }
    let found = app.ridden(check, |_, _| {}).await;
    assert_eq!(judge(&found).verdict, Verdict::Works);

    // Once more, at once.
    let check = app.check();
    is_loaded(&app.log, 100).await;
    let ride = app.ride();
    ride.commands.send(UserCommand::Start).unwrap();
    sleep(secs(5)).await;
    assert_eq!(app.log.read().load_w, Some(100), "that of the check");
    check.stopper().stop();
    assert_eq!(check.end().await.unwrap().halt, Some(Halt::Stopped));
    is_loaded(&app.log, 120).await;
    end(ride).await;
    assert_eq!(app.log.read().load_w, None);
    app.has_it_again().await;
    assert!(app.closes().await);
}

/// A ride goes on, and nobody takes its trainer away.
#[tokio::test(start_paused = true)]
async fn a_check_during_a_ride_does_not_get_the_trainer() {
    let mut app = App::with(Habit::Good).await;
    let ride = app.ride();
    ride.commands.send(UserCommand::Start).unwrap();
    is_loaded(&app.log, 120).await;
    let links = app.log.read().links;
    let found = app.check().end().await.unwrap();
    assert_eq!(found.halt, Some(Halt::Failed));
    let log = app.log.read();
    assert_eq!((log.links, log.load_w), (links, Some(120)));
    assert_eq!(app.trainer().link, LinkState::Connected);
    end(ride).await;
    app.has_it_again().await;
}

/// Its heart rate goes on over a link of its own.
#[tokio::test(start_paused = true)]
async fn the_strap_stays_linked_during_a_check() {
    let mut app = App::with(Habit::Good).await;
    let state = app.connections.state();
    let check = app.check();
    app.ridden(check, |_, _| {
        let own = state.borrow().heart_rate.clone();
        assert_eq!(own.link, LinkState::Connected);
        let (at, _) = own.live.heart_rate_bpm.expect("a heart rate");
        assert!(at.elapsed() < secs(2), "{:?}", at.elapsed());
    })
    .await;
}

/// What the rider does with the devices meanwhile counts once it is over.
#[tokio::test(start_paused = true)]
async fn another_trainer_or_none_waits_for_the_end_of_the_check() {
    for takes in [true, false] {
        let mut app = App::with(Habit::Good).await;
        let check = app.check();
        is_loaded(&app.log, 100).await;
        let another = Identity {
            id: "another".into(),
            name: None,
        };
        match takes {
            true => app.connections.choose(TRAINER, another.clone()),
            false => app.connections.forget(TRAINER),
        }
        sleep(secs(3)).await;
        assert_eq!(app.log.read().load_w, Some(100), "the check goes on");
        let device = takes.then_some(another.id);
        assert_eq!(app.trainer().device.map(|own| own.id), device);
        assert_ne!(app.trainer().link, LinkState::Connected);
        check.stopper().stop();
        check.end().await.unwrap();
        sleep(secs(3)).await;
        let links = app.log.read();
        // In memory every trainer is the same one.
        assert_eq!((links.open, links.most_open), (u32::from(takes), 1));
        assert_eq!(links.load_w, None);
    }
}

#[tokio::test(start_paused = true)]
async fn an_app_without_a_trainer_checks_none() {
    let (connections, _faults) = Connections::simulator(Vec::new(), Known::default());
    assert!(connections.check(CheckPlan::default()).is_none());
    let app = App::with(Habit::Good).await;
    // Only the simulator has trainers to choose from.
    let own = app
        .connections
        .check_like(CheckPlan::default(), Habit::Good);
    assert!(own.is_none());
}

/// The whole way without hardware, as the window shows it.
#[tokio::test(start_paused = true)]
async fn the_simulator_checks_another_trainer_and_has_its_own_again() {
    for habit in [Habit::Good, Habit::GoesAway, Habit::KeepsTheLoad] {
        let mut still = SimConfig {
            seed: 2,
            cadence_rpm: 0.0,
            heart_rate: false,
            ..SimConfig::default()
        };
        still.trainer_identity.id = "another".into();
        let riders = vec![SimConfig::default(), still];
        let (connections, _faults) = Connections::simulator(riders, Known::default());
        let mut state = connections.state();
        let linked = |own: &State| own.trainer.link == LinkState::Connected;
        timeout(secs(30), state.wait_for(linked))
            .await
            .expect("linked")
            .unwrap();
        let device = state.borrow().trainer.device.clone();
        // Somebody looks at the list of trainers.
        let _looks = connections.look(TRAINER);
        let both = state.wait_for(|own| own.trainer.nearby.len() == 2);
        timeout(secs(30), both).await.expect("a list").unwrap();
        let check = connections.check_like(CheckPlan::default(), habit).unwrap();
        let (view, own) = (check.view(), connections.state());
        let mut end = pin!(check.end());
        let mut beat = interval(Duration::from_millis(200));
        let found = loop {
            tokio::select! {
                biased;
                found = &mut end => break found.unwrap(),
                _ = beat.tick() => {}
            }
            let now = view.borrow().now;
            if !matches!(now, Now::Linking | Now::LettingGo | Now::Over) {
                let trainer = &own.borrow().trainer;
                assert_eq!(trainer.link, LinkState::Checked, "{habit}: {now:?}");
                assert_eq!(trainer.device, device);
                assert!(trainer.nearby.is_empty(), "{habit}: {now:?}");
            }
        };
        assert!(found.simulated);
        assert_eq!(told(&found).is_free, habit == Habit::Good, "{habit}");
        sleep(Duration::from_millis(10)).await;
        assert_eq!(state.borrow().trainer.unsure, habit != Habit::Good);
        timeout(secs(30), state.wait_for(linked))
            .await
            .expect("linked again")
            .unwrap();
        assert_eq!(state.borrow().trainer.device, device);
        connections.close().await.unwrap();
    }
}
