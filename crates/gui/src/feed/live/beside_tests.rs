//! What goes on beside the pictures: the tones, and what stays awake.
use super::{
    beside::Beside,
    tests::{FTP, KEY, live, simulated},
    *,
};
use crate::{
    feed::{event::Event, script},
    scratch::Folder,
    tones::{Cue, Cues},
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use takeapull_ride::awake::Keeps;
use tokio::time::Instant;

/// What stays awake now, and when that changed.
#[derive(Default)]
struct Awake {
    app: i32,
    display: i32,
    changes: Vec<(Instant, Keeps, i32)>,
}

type Shared = Arc<Mutex<Awake>>;

struct Held(Shared, Keeps);

impl Held {
    fn count(&self, by: i32) {
        let mut own = self.0.lock().unwrap();
        *match self.1 {
            Keeps::App => &mut own.app,
            Keeps::Display => &mut own.display,
        } += by;
        own.changes.push((Instant::now(), self.1, by));
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.count(-1);
    }
}

fn beside() -> (Beside, Shared) {
    let awake = Shared::default();
    let own = awake.clone();
    let holds = move |keeps| {
        let held = Held(own.clone(), keeps);
        held.count(1);
        Box::new(held) as Box<dyn Send>
    };
    let beside = Beside {
        hears: None,
        holds: Some(Arc::new(holds)),
        ..Beside::default()
    };
    (beside, awake)
}

/// Whether the app and the display stay awake.
fn stays(awake: &Shared) -> (i32, i32) {
    let own = awake.lock().unwrap();
    (own.app, own.display)
}

/// Goes on in seconds, so that the rider does what he should in time.
fn goes(live: &mut Live, seconds: u32) {
    (0..seconds).for_each(|_| live.go_on(1.));
}

fn ride(events: &[&str], paced: bool) -> (Live, Shared) {
    let events: Vec<Event> = events.iter().map(|own| own.parse().unwrap()).collect();
    let mut live = simulated(script::workout(KEY).unwrap(), &events, paced);
    let (beside, awake) = beside();
    assert_eq!(stays(&awake), (0, 0));
    live.begin(None, beside).unwrap();
    live.go_on(0.5);
    (live, awake)
}

#[test]
fn the_tones_are_heard_beside_the_pictures_at_the_same_moments() {
    let events = ["pause:900-930".parse().unwrap()];
    let mut live = simulated(script::workout(KEY).unwrap(), &events, false);
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hears = heard.clone();
    let hears = move |cue| hears.lock().unwrap().push((Instant::now(), cue));
    let beside = Beside {
        hears: Some(Arc::new(hears)),
        ..Beside::default()
    };
    live.begin(None, beside).unwrap();
    let (mut cues, mut seen) = (Cues::default(), Vec::new());
    let mut look = |live: &mut Live, seconds: u32| {
        for _ in 0..seconds * 10 {
            live.go_on(0.1);
            let tick = live.at();
            if !tick.waits {
                let cue = cues.hear(tick.step.filter(|_| !tick.over), tick.paused);
                seen.extend(cue.map(|cue| (live.crew.clock.now(), cue)));
            }
        }
    };
    look(&mut live, 1000);
    live.command(Command::TogglePause);
    look(&mut live, 3);
    live.command(Command::SkipStep);
    live.command(Command::TogglePause);
    look(&mut live, 700);
    // on the screen this is one, in the file it is more
    live.command(Command::SkipStep);
    look(&mut live, 2300);
    assert!(live.recorded().is_some());
    let heard = heard.lock().unwrap();
    let heard: Vec<_> = heard
        .iter()
        .map(|own| (live.crew.clock.of(own.0), own.1))
        .collect();
    let cues = |own: &[(f64, Cue)]| own.iter().map(|own| own.1).collect::<Vec<_>>();
    assert_eq!(cues(&heard), cues(&seen));
    assert!(seen.len() > 60, "{}", seen.len());
    for (beside, picture) in heard.iter().zip(&seen) {
        let later = picture.0 - beside.0;
        assert!((-0.001..=0.101).contains(&later), "{beside:?} {picture:?}");
    }
}

#[test]
fn a_ride_keeps_the_computer_awake_from_start_until_the_trainer_has_let_go() {
    // it goes to its end
    let (mut live, awake) = ride(&[], false);
    assert_eq!(stays(&awake), (1, 1));
    live.go_to(1800.);
    assert_eq!(stays(&awake), (1, 1));
    live.go_to(3700.);
    assert!(live.recorded().is_some());
    live.go_on(5.);
    assert_eq!(stays(&awake), (0, 0));
    // and the next one begins anew
    let (beside, again) = beside();
    live.begin(None, beside).unwrap();
    live.go_on(5.);
    assert_eq!(stays(&again), (1, 1));
    // somebody ends it
    live.end();
    live.go_on(5.);
    assert!(live.recorded().is_some());
    assert_eq!(stays(&again), (0, 0));
}

#[test]
fn it_may_sleep_again_however_a_ride_ends() {
    // before the first pedal stroke
    let (mut live, awake) = ride(&["pause:0-100"], false);
    assert_eq!(stays(&awake), (1, 1));
    live.end();
    live.go_on(5.);
    assert_eq!(stays(&awake), (0, 0));
    // the window closes: on the ride, on a pause, while the trainer is lost, and before it has begun
    for (events, second) in [
        (&[][..], 100.),
        (&["pause:90-200"], 120.),
        (&["power:90-200"], 110.),
        (&["pause:0-100"], 0.),
    ] {
        let (mut live, awake) = ride(events, false);
        live.go_to(second);
        assert_eq!(stays(&awake).0, 1, "{events:?}");
        live.close();
        assert_eq!(stays(&awake), (0, 0), "{events:?}");
    }
    // or it is gone without a word
    let (live, awake) = ride(&[], false);
    drop(live);
    assert_eq!(stays(&awake), (0, 0));
    // on a thread of its own too
    let (mut live, awake) = ride(&[], true);
    let begins = Instant::now();
    while stays(&awake) != (1, 1) {
        assert!(begins.elapsed().as_secs() < 20, "{:?}", stays(&awake));
        std::thread::sleep(Duration::from_millis(5));
    }
    live.close();
    assert_eq!(stays(&awake), (0, 0));
}

#[test]
fn a_ride_that_cannot_begin_keeps_nothing_awake() {
    let mut live = live(KEY, &[]);
    live.go_to(20.);
    // there is one already
    let (beside, awake) = beside();
    live.begin(None, beside).unwrap();
    live.go_on(5.);
    assert_eq!(stays(&awake), (0, 0));
}

#[test]
fn the_display_may_sleep_after_ten_minutes_of_a_pause_and_not_the_app() {
    let (mut live, awake) = ride(&["pause:300-1500"], false);
    live.go_to(305.);
    let since = |live: &Live, own: Instant| live.crew.clock.of(own);
    let pauses = live.crew.clock.now();
    goes(&mut live, 590);
    assert_eq!(stays(&awake), (1, 1));
    goes(&mut live, 30);
    assert_eq!(stays(&awake), (1, 0));
    let last = awake.lock().unwrap().changes.last().copied().unwrap();
    // the engine calls it a pause three seconds after the legs let go
    let after = since(&live, last.0) - pauses;
    assert!((595. ..=602.).contains(&after), "{after}");
    // the pedals turn again
    goes(&mut live, 620);
    assert_eq!(stays(&awake), (1, 1));
    // the wait for the first stroke is no better
    let (mut live, awake) = ride(&["pause:0-1000"], false);
    goes(&mut live, 590);
    assert_eq!(stays(&awake), (1, 1));
    goes(&mut live, 20);
    assert_eq!(stays(&awake), (1, 0));
    goes(&mut live, 400);
    assert!(!live.at().waits);
    assert_eq!(stays(&awake), (1, 1));
    assert_eq!(live.ftp(), FTP);
}

#[test]
fn a_trace_says_how_regular_the_seconds_are() {
    let folder = Folder::new("trace");
    let file = folder.join("trace.txt");
    let trace = TraceFile::create(&file).unwrap();
    let simulator = Simulator::new(FTP, &[]).unwrap();
    let known = simulator.known();
    let workout = script::workout(KEY).unwrap();
    let mut live = Live::simulated(workout, FTP, simulator, known, false, Some(trace)).unwrap();
    let (mut beside, _) = beside();
    beside.hears = Some(Arc::new(|_| ()));
    live.begin(None, beside).unwrap();
    live.go_to(700.);
    live.close();
    let own = std::fs::read_to_string(&file).unwrap();
    let seconds: Vec<_> = own.lines().filter(|own| own.contains(" second ")).collect();
    assert!(seconds.len() > 690, "{own}");
    let late = |own: &&&str| !own.ends_with("after 1.000 s");
    // the last one is cut short, because the window closes in it
    let whole = &seconds[..seconds.len() - 1];
    let late: Vec<_> = whole.iter().filter(late).collect();
    assert!(late.is_empty(), "{late:?}");
    assert!(own.contains("Tick") && own.contains("ride") && own.contains("finished"));
}
