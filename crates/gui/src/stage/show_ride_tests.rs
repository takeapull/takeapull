//! The show ride of the simulator: when it is there, what it looks like, and what comes after it. The processor draws the
//! window, so no graphics card is needed.
use super::{ride_tests::until, *};
use crate::{
    args::Args,
    feed::{
        devices::scripted::Scripted,
        live::{Live, Simulator},
        script::Script,
        show_ride,
        today::KINDS,
    },
    first::Ask::{self, End, Home, Look, Pick},
    headless::Paper,
    scratch,
    summary::File,
};
use clap::Parser;
use slint::Model;
use takeapull_core::{
    device::AdapterState,
    session::{Choice, Source},
    workout::{Category, Origin},
};
use takeapull_figure::change::Position;
use takeapull_store::{Store, read_session};

const TEMPO: &str = "Tempo 3 × 4 min";
const SHOW: &str = "Two sprints";

/// The app as it opens with this command line.
fn stage(ui: &ui::App, store: &Store, line: &[&str]) -> Stage {
    let args = Args::parse_from(["gui"].iter().chain(line));
    let mut own = Own::new(Ok(store.clone()));
    own.measure_by(args.ftp);
    let diary = Diary::new(Some(store.clone()), None);
    let (workout, last_on) = crate::today(&args, &own, diary.has_rides()).unwrap();
    let ftp = own.ftp();
    let (feed, devices) = if args.simulator {
        let simulator = Simulator::new(ftp, &[]).unwrap();
        let known = simulator.known();
        let live = Live::simulated(workout, ftp, simulator, known, false, None).unwrap();
        let devices = Devices::Live(Box::new(live.sensors(true)));
        (Feed::Live(Box::new(live)), devices)
    } else {
        // nothing here is simulated, as far as the screens know
        let script = Script::new(workout, Vec::new(), None, Vec::new());
        let devices = Scripted::new(AdapterState::On, &["trainer:new@900".parse().unwrap()]);
        let devices = Devices::Script(Box::new(devices));
        (Feed::Script(Box::new(script)), devices)
    };
    let world = World {
        devices,
        feed,
        own,
        diary,
        asked: args.workout.is_some(),
        last_on,
        beside: Beside::default(),
    };
    Stage::new(ui.clone_strong(), world, None)
}

/// What stands in front on the first screen, and how many others the key says there are.
fn front(stage: &mut Stage) -> (String, i32) {
    if stage.shown == Shown::Launch {
        stage.grant(Wish::LookAround);
    }
    stage.go_on(FRAME);
    assert!(stage.shown == Shown::First);
    let others = stage.ui.global::<ui::First>().get_others();
    (stage.first.front().name.to_string(), others)
}

fn begin(stage: &mut Stage) {
    if stage.shown == Shown::First {
        stage.grant(Wish::Start);
        until(stage, FRAME, |own| {
            matches!(own.shown, Shown::Launch | Shown::Ride)
        });
    }
    if stage.shown == Shown::Launch {
        let is_ready = |own: &Stage| own.launch.as_ref().is_some_and(Launch::is_ready);
        until(stage, FRAME, is_ready);
        stage.grant(Wish::Begin);
    }
}

#[test]
fn it_is_there_on_the_simulator_only_and_only_if_nothing_was_chosen() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let nobody = scratch::store("nobody");
    let chosen = ["--simulator", "--workout=th-delta-60-3x9"];
    for (line, name, others) in [
        // on the simulator the show ride is in front, or one of the others
        (&["--simulator"][..], SHOW, 232),
        (&["--simulator", "--ftp=245"], SHOW, 232),
        (&chosen, "Threshold 3 × 9 min", 232),
        (&[], TEMPO, 231),
        (&chosen[1..], "Threshold 3 × 9 min", 231),
    ] {
        let mut stage = stage(&ui, &nobody, line);
        assert_eq!(front(&mut stage), (name.into(), others), "{line:?}");
    }
    let launch = stage(&ui, &nobody, &["--simulator"]);
    assert!(launch.launch.as_ref().is_some_and(Launch::is_first));
    let own = ui.global::<ui::Launch>();
    let name = format!("First ride: {SHOW}");
    assert_eq!((&*own.get_name(), &*own.get_minutes()), (&*name, "5"));
}

#[test]
fn it_stays_until_a_ride_is_kept_and_then_the_library_goes_on() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = scratch::store("show");
    let mut stage = stage(&ui, &store, &["--simulator"]);
    // broken off in the first sprint: as every ride under a minute it is not kept, and changes nothing
    begin(&mut stage);
    until(&mut stage, 0.25, |own| own.tick.ridden.len() > 40);
    stage.grant(Wish::End);
    until(&mut stage, FRAME, |own| own.shown == Shown::Summary);
    assert_eq!(*stage.summary.as_ref().unwrap().file(), File::Short);
    stage.grant(Wish::Done);
    assert_eq!(front(&mut stage), (SHOW.into(), 232));

    begin(&mut stage);
    until(&mut stage, 0.25, |own| own.shown == Shown::Summary);
    stage.go_on(FRAME);
    let summary = ui.global::<ui::Summary>();
    assert_eq!(&*summary.get_headline(), "2 of 2 sets held");
    let ride = stage.told.clone().unwrap();
    assert_eq!(ride.past.name, SHOW);
    let session = read_session(ride.dir()).unwrap().session;
    let workout = session.workout.unwrap();
    // true words only: no library has it, and nobody has chosen it
    assert_eq!((workout.origin, workout.name), (Origin::Unknown, None));
    assert_eq!(session.source, Source::Simulator);
    let own = session.background;
    assert_eq!(own.front_reason, Some(FrontReason::FirstRide));
    assert_eq!(own.choice, Some(Choice::Front));

    // after it the first screen is what it is for whoever has a trainer, and so it is when the app opens again
    stage.grant(Wish::Done);
    assert_eq!(front(&mut stage), (TEMPO.into(), 232));
    assert_eq!(stage.feed.workout().id(), stage.last.id());
    let day = stage.diary.on(ride.day, 200);
    assert!(matches!(&day[..], [crate::diary::Entry::Ridden(own)] if own.past.name == SHOW));
    drop(stage);
    let mut again = self::stage(&ui, &store, &["--simulator"]);
    assert_eq!(front(&mut again), (TEMPO.into(), 232));
}

/// Name and second line of the first card, how many are found, and of how many.
fn list(stage: &mut Stage) -> [String; 4] {
    stage.go_on(FRAME);
    let first = stage.ui.global::<ui::First>();
    let card = first.get_cards().iter().find(|own| own.place == 0);
    let card = card.expect("the first card is to be seen");
    [card.name, card.way, first.get_found(), first.get_whole()].map(Into::into)
}

fn ask(stage: &mut Stage, asks: &[Ask]) {
    asks.iter().for_each(|ask| stage.grant(Wish::First(*ask)));
}

#[test]
fn on_the_simulator_it_is_the_first_card_of_the_list_and_nowhere_else() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let nobody = scratch::store("nobody");
    let easiest = ["Recovery 30 min", "Load 12"];
    let demo = [SHOW, "Demo · load 7"];
    let sprint = KINDS.iter().position(|own| *own == Category::Sprint);
    // five lengths and their unit stand before the kinds
    let sprint = Ask::Choose(6 + sprint.unwrap());
    for (line, shown, whole, sprints) in [
        (&["--simulator"][..], demo, "233", "10"),
        // whatever is in front
        (
            &["--simulator", "--workout=th-delta-60-3x9"],
            demo,
            "233",
            "10",
        ),
        (&[], easiest, "232", "9"),
    ] {
        let mut stage = stage(&ui, &nobody, line);
        let before = front(&mut stage);
        ask(&mut stage, &[Look, End(false)]);
        let expected = [shown[0], shown[1], whole, whole];
        assert_eq!(list(&mut stage), expected, "{line:?}");
        assert_eq!(stage.first.front().name.to_string(), shown[0]);
        // so many others are there as the key has said
        assert_eq!(whole.parse(), Ok(before.1 + 1));
        // it is a sprint, and is found as one
        ask(&mut stage, &[sprint]);
        let [name, _, found, of] = list(&mut stage);
        assert_eq!([&*found, &*of], [sprints, whole], "{line:?}");
        assert_eq!(name == SHOW, !line.is_empty());
        ask(&mut stage, &[Home]);
        assert_eq!(front(&mut stage), before);
        // nobody plans it
        stage.grant(Wish::Go(ui::Room::Calendar));
        stage.grant(Wish::Calendar(crate::calendar::Ask::Enter));
        assert!(stage.is_for_day());
        let expected = [easiest[0], easiest[1], "232", "232"];
        assert_eq!(list(&mut stage), expected, "{line:?}");
    }
}

/// Rides what is in front for a little more than a minute, and goes back to the first screen.
fn ride(stage: &mut Stage) {
    begin(stage);
    until(stage, 0.25, |own| own.tick.ridden.len() > 70);
    stage.grant(Wish::End);
    until(stage, FRAME, |own| own.shown == Shown::Summary);
    stage.grant(Wish::Done);
}

#[test]
fn it_can_be_ridden_again_and_leaves_the_workout_in_front_as_it_was() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let store = scratch::store("again");
    let mut stage = stage(&ui, &store, &["--simulator"]);
    ride(&mut stage);
    // before any other workout was ridden, and after one
    for other in [TEMPO, "Recovery 30 min"] {
        if other != TEMPO {
            // the show ride is before it
            ask(&mut stage, &[Look, End(false), Pick(1)]);
            ride(&mut stage);
        }
        assert_eq!(front(&mut stage), (other.into(), 232));
        let before = (stage.last_on, stage.ui.global::<ui::First>().get_reason());
        ask(&mut stage, &[Look, End(false)]);
        // what is chosen and not ridden is forgotten when the app closes, as every other one
        let mut closed = self::stage(&ui, &store, &["--simulator"]);
        assert_eq!(front(&mut closed), (other.into(), 232));
        assert_eq!(front(&mut stage).0, SHOW);
        ride(&mut stage);
        // it was taken from the list, and the session says so
        let dirs = store.session_dirs().unwrap();
        let sessions = dirs.iter().map(|own| read_session(own).unwrap().session);
        let shown = sessions.filter(|own| own.workout_id == Some(show_ride::workout().id()));
        let taken = shown.filter(|own| own.background.choice == Some(Choice::Library));
        assert_eq!(taken.count(), if other == TEMPO { 1 } else { 2 });
        for own in [&mut stage, &mut self::stage(&ui, &store, &["--simulator"])] {
            assert_eq!(front(own), (other.into(), 232));
            let after = (own.last_on, own.ui.global::<ui::First>().get_reason());
            assert_eq!(after, before);
        }
    }
}

/// At thresholds on both sides of the guess, with what the simulated trainer and strap send.
#[test]
fn whoever_rides_it_stands_up_twice_and_holds_both_sprints() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    for ftp in [100, 350] {
        let store = scratch::store("both");
        let mut stage = stage(&ui, &store, &["--simulator", &format!("--ftp={ftp}")]);
        begin(&mut stage);
        let (mut stands, mut hearts, mut legs) = (Vec::new(), Vec::new(), Vec::new());
        until(&mut stage, 0.25, |own| own.tick.ridden.len() == 1);
        while stage.shown == Shown::Ride && !stage.tick.over {
            if stage.tick.ridden.len() > hearts.len() {
                stands.push(stage.tick.pose == Position::Standing);
                hearts.push(stage.tick.heart.value.unwrap_or(0.));
                legs.push(stage.tick.cadence.value.unwrap_or(0.));
            }
            stage.go_on(0.25);
        }
        let changes = stands.windows(2).filter(|own| own[0] != own[1]).count();
        assert_eq!(changes, 4, "{ftp} W");
        assert!(stands[40] && stands[205] && !stands[100], "{ftp} W");
        // the heart comes after the legs: it climbs in the sprint, is highest behind it, and falls again
        for (begins, ends) in [(30, 45), (195, 215)] {
            let after = &hearts[ends..ends + 30];
            let highest = after.iter().copied().fold(0., f64::max);
            assert!(hearts[ends - 1] > hearts[begins] + 12., "{ftp} W");
            assert!(highest >= hearts[ends - 1] + 3., "{ftp} W");
            assert!(hearts[ends + 60] <= highest - 5., "{ftp} W");
            assert!(legs[ends - 2] > legs[begins - 2] + 10., "{ftp} W");
        }
        until(&mut stage, 0.25, |own| own.shown == Shown::Summary);
        stage.go_on(FRAME);
        let headline = ui.global::<ui::Summary>().get_headline();
        assert_eq!(&*headline, "2 of 2 sets held", "{ftp} W");
    }
}
