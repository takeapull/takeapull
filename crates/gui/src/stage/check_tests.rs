//! The check of the trainer in the window, from its key to the report. The trainers are emulated ones, and their time goes by
//! as fast as it can. The processor draws the window, so no graphics card is needed, and nothing leaves the program.
use super::{
    ride_tests::{store, until},
    *,
};
use crate::{
    feed::{
        live::{Live, Simulator},
        script,
    },
    headless::Paper,
    scratch::Lent,
    tones::Cue,
};
use slint::{
    ComponentHandle, LogicalPosition, Model, SharedString,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::channel,
    },
    time::Duration,
};
use takeapull_ride::{
    awake::Beat,
    check::{Findings, Habit},
};
use takeapull_store::Store;

/// Of the simulated trainer, for whoever looks at a real one.
const FORM: &str = "https://github.com/takeapull/takeapull/issues/new?";

/// There is more to report than one page takes, and than goes into an address.
pub(super) fn with_many_targets(found: &mut Findings) {
    let all = found.targets.iter().cloned().cycle();
    found.targets = all.take(60).collect();
}

/// Somebody at the window. What he sees is what Slint shows, and he has the keys and the pointer.
pub(super) struct Rider {
    pub stage: Stage,
    ui: ui::App,
    /// The time of day of his computer, in seconds.
    wall: Arc<AtomicU64>,
    store: Lent,
}

/// `like`: what is wrong with the trainer. Without it the one of the simulator is checked, which is linked all the time.
/// `real`: nobody is told that it is made up.
pub(super) fn sits(
    ui: &ui::App,
    name: &str,
    like: Option<Habit>,
    real: bool,
    is_new: bool,
) -> Rider {
    let store = store(name);
    if is_new {
        store.update_settings(|own| own.ftp_w = None).unwrap();
    }
    let (stage, wall) = opens(ui, &store, like, real);
    let ui = ui.clone_strong();
    Rider {
        stage,
        ui,
        wall,
        store,
    }
}

fn opens(ui: &ui::App, store: &Store, like: Option<Habit>, real: bool) -> (Stage, Arc<AtomicU64>) {
    let simulator = Simulator::new(250, &[]).unwrap();
    let simulator = simulator.keeping(Some(Box::new(store.doubts(true))));
    let known = simulator.known();
    let workout = script::workout("th-delta-60-3x9").unwrap();
    let mut live = Live::simulated(workout, 250, simulator, known, false, None).unwrap();
    live.like(like);
    if real {
        live.pass_for_real();
    }
    let wall = Arc::new(AtomicU64::new(0));
    let clock = wall.clone();
    let beats = move || {
        let clock = clock.clone();
        Beat::by(move || Duration::from_secs(clock.load(Relaxed)))
    };
    let world = World {
        devices: Devices::Live(Box::new(live.sensors(true))),
        feed: Feed::Live(Box::new(live)),
        own: Own::new(Ok(store.clone())),
        diary: Diary::new(Some(store.clone()), None),
        asked: true,
        last_on: None,
        beside: Beside {
            beats: Some(Arc::new(beats)),
            ..Beside::default()
        },
    };
    let stage = Stage::new(ui.clone_strong(), world, None);
    stage.listen(|| {});
    (stage, wall)
}

impl Rider {
    pub fn check(&self) -> ui::Check<'_> {
        self.ui.global::<ui::Check>()
    }

    pub fn page(&self) -> ui::CheckPage {
        assert!(self.ui.get_scene() == ui::Scene::Check);
        self.check().get_page()
    }

    pub fn waits(&mut self, seconds: f64) {
        let mut left = seconds;
        while left > 0. {
            self.stage.go_on(left.min(0.1));
            left -= 0.1;
        }
    }

    /// What the next check finds is changed by this.
    pub fn finds(&mut self, change: fn(&mut Findings)) {
        let Feed::Live(live) = &mut self.stage.feed else {
            panic!("a script checks nothing")
        };
        live.find(change);
    }

    /// The trainer that the app links to after the check confirms nothing.
    pub(super) fn deafens_trainer(&mut self) {
        let Feed::Live(live) = &mut self.stage.feed else {
            panic!("a script has no trainer")
        };
        live.deafen();
    }

    /// The trainer is there, and the workout could begin.
    pub fn wakes_trainer(&mut self) {
        until(&mut self.stage, FRAME, |own| {
            own.shown == Shown::Launch && own.launch.as_ref().is_some_and(Launch::is_awake)
        });
        self.stage.go_on(FRAME);
    }

    fn is_offered(&self) -> bool {
        self.ui.get_scene() == ui::Scene::Launch && self.ui.global::<ui::Launch>().get_checks()
    }

    pub fn opens_check(&mut self) {
        self.ui.global::<ui::Launch>().invoke_check();
        self.waits(0.6);
    }

    pub fn keys(&self) -> Vec<String> {
        let own = self.check().get_keys();
        own.iter().map(|own| own.text.to_string()).collect()
    }

    pub fn press(&mut self, name: &str) {
        let own = self.keys().iter().position(|own| own == name);
        let own = own.unwrap_or_else(|| panic!("there is no {name}: {:?}", self.keys()));
        self.check().invoke_press(own as i32);
        self.stage.go_on(FRAME);
    }

    fn strikes(&mut self, text: impl Into<SharedString>) {
        let text = text.into();
        // the window itself stops the check with a key, and knows which ones do: see `stop_by_key`
        if self.page() == ui::CheckPage::Ride {
            self.check().invoke_stop();
        }
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        self.stage.go_on(FRAME);
    }

    fn clicks(&mut self, x: f32, y: f32, button: PointerEventButton) {
        let position = LogicalPosition::new(x, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            self.ui.window().dispatch_event(event);
        }
        self.stage.go_on(FRAME);
    }

    fn moves(&mut self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        // the loop of the window does that after every event
        slint::platform::update_timers_and_animations();
        self.stage.go_on(FRAME);
    }

    /// The middle of a key on the bike, in a window as large as the design.
    fn place_of(&self, name: &str) -> [f32; 2] {
        let own = self.check().get_keys().iter().find(|own| own.text == name);
        let own = own.unwrap_or_else(|| panic!("there is no {name}: {:?}", self.keys()));
        let layout = self.ui.global::<ui::Layout>();
        [
            own.left + own.width / 2.,
            layout.get_keys() + layout.get_key_height() / 2.,
        ]
    }

    pub fn headline(&self) -> String {
        let own = self.check();
        format!("{} {}", own.get_over(), own.get_under())
            .trim()
            .into()
    }

    /// For how many seconds nothing has come from the pedals, as it is written.
    fn silent(&self) -> i32 {
        let own = self.ui.global::<ui::Riding>().get_cadence().silent;
        let seconds = own.strip_prefix("0:").and_then(|own| own.parse().ok());
        seconds.unwrap_or_else(|| panic!("{own:?}"))
    }

    /// Everything that is written on the ride.
    fn reads(&self) -> Vec<String> {
        let own = self.check();
        let mut all = vec![self.headline()];
        for lines in [own.get_said(), own.get_more(), own.get_doubt()] {
            all.extend(lines.iter().map(|own| own.to_string()));
        }
        for own in [
            own.get_part(),
            own.get_left(),
            own.get_aim(),
            own.get_rhythm(),
            own.get_rhythm_unit(),
            own.get_way(),
        ] {
            all.push(own.into());
        }
        all
    }

    /// Rides until this is so. Nobody may see any watts meanwhile.
    pub fn rides_until(&mut self, step: f64, is: impl Fn(&Self) -> bool) {
        for _ in 0..20_000 {
            if self.page() != ui::CheckPage::Ride || is(self) {
                return;
            }
            let has_watts = |own: &String| {
                let mut words = own.split_whitespace();
                words.any(|own| own == "W" || own.contains("watt"))
            };
            assert!(!self.reads().iter().any(has_watts), "{:?}", self.reads());
            self.stage.go_on(step);
        }
        panic!("the check never ends: {:?}", self.reads());
    }

    /// Rides all of it.
    pub fn rides(&mut self) {
        self.rides_until(0.25, |_| false);
    }

    /// Answers what is asked, and says what that was.
    fn answers(&mut self, yes: &str) -> Vec<String> {
        let mut asked = Vec::new();
        while self.page() == ui::CheckPage::Question {
            asked.push(self.headline());
            self.waits(0.6);
            self.press(yes);
        }
        asked
    }

    fn why(&self) -> String {
        let why = self.check().get_why();
        why.iter().collect::<Vec<_>>().join(" ")
    }

    /// Over the parts there is room for three lines. They are shorter beside the plate about the brake.
    fn has_room_for_why(&self) -> bool {
        let has_plate = self.check().get_doubt().row_count() > 0;
        let lines = crate::check::tests::lines_of(&self.why());
        lines[usize::from(has_plate)] <= 3
    }

    /// What stands under the name of each part, and whether the trainer did it.
    fn parts(&self) -> Vec<(String, bool)> {
        let parts = self.check().get_parts();
        parts
            .iter()
            .map(|own| (own.showed.into(), own.bright))
            .collect()
    }

    fn verdict(&self) -> String {
        assert!(self.page() == ui::CheckPage::Result);
        self.check().get_verdict().into()
    }

    /// What was sent, if anything.
    pub fn sent(&mut self) -> Vec<String> {
        let sent = self.stage.outside().into_iter();
        sent.map(|own| match own {
            Outside::Form(address) => address,
            other => panic!("{other:?}"),
        })
        .collect()
    }

    /// From the screen before the check to the end of it.
    fn goes_through(&mut self) -> Vec<String> {
        self.press("Start");
        self.rides();
        self.answers("Yes")
    }
}

/// The verdict on each trainer, if the rider says yes to everything: also that he has changed gear, and that the pedals of one
/// that never let go turn easily.
const VERDICTS: [(Habit, &str); 27] = [
    (Habit::Good, "Works"),
    (Habit::NeverFollows, "Works in part"),
    (Habit::RiderMatches, "Works in part"),
    (Habit::ShiftsDown, "Unclear"),
    (Habit::ComputedSpeed, "Works"),
    (Habit::NotSupported, "Works in part"),
    (Habit::NeverAnswers, "Works in part"),
    (Habit::PowerOnly, "Works in part"),
    (Habit::NoPower, "Does not work"),
    (Habit::NoCadence, "Works"),
    (Habit::CadenceAtZero, "Works"),
    (Habit::NoRhythm, "Unclear"),
    (Habit::SilentWhenStill, "Works"),
    (Habit::WheelRunsOn, "Works"),
    (Habit::RangeOfZero, "Works"),
    (Habit::RangeTooHigh, "Works in part"),
    (Habit::StaysAway, "Works in part"),
    (Habit::GoesAway, "Does not work"),
    (Habit::ComesBack, "Works"),
    (Habit::TakenOver, "Works in part"),
    (Habit::ComesBackSilent, "Works in part"),
    (Habit::NoLink, "Not connected"),
    (Habit::KeepsTheLoad, "Works in part"),
    (Habit::SilentReset, "Works"),
    (Habit::Overshoots, "Does not work"),
    (Habit::GivesLess, "Works"),
    (Habit::StaysOff, "Works"),
];

#[test]
fn every_trainer_goes_from_the_key_to_the_report() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let habits = VERDICTS.map(|own| own.0);
    assert!(Habit::ALL.iter().all(|own| habits.contains(own)));
    let (mut told, mut too_long, mut others) = (Vec::new(), Vec::new(), Vec::new());
    for (habit, verdict) in VERDICTS {
        let mut rider = sits(&ui, "every-trainer", Some(habit), true, true);
        rider.wakes_trainer();
        assert!(rider.is_offered(), "{habit}");
        rider.opens_check();
        let asked = rider.goes_through();
        if rider.verdict() != verdict {
            others.push(format!("{habit} {}: {}", rider.verdict(), rider.why()));
        }
        let verdict = rider.verdict();
        let parts = rider.parts();
        // without a link there was nothing to see, and otherwise there is a word for everything
        let is_reached = habit != Habit::NoLink;
        assert!(
            parts.iter().all(|own| own.0.is_empty() != is_reached),
            "{habit}: {parts:?}"
        );
        let did = |own: &(String, bool)| own.1;
        match habit {
            Habit::Good | Habit::GivesLess => assert!(parts.iter().all(did), "{habit}: {parts:?}"),
            Habit::StaysOff => {
                assert_eq!(parts[4], ("Stayed off".into(), false));
                assert_eq!(parts.iter().filter(|own| did(own)).count(), 5);
                assert!(rider.why().contains("After the stop"), "{}", rider.why());
            }
            _ => assert!(
                verdict != "Works in part" || !parts.iter().all(did),
                "{habit}: {parts:?}"
            ),
        }
        if !rider.has_room_for_why() {
            too_long.push(format!("{habit}: {}", rider.why()));
        }
        let has_report = rider.keys().contains(&"Report".to_owned());
        let mut pages = 0;
        if has_report {
            rider.waits(0.6);
            rider.press("Report");
            assert!(rider.page() == ui::CheckPage::Report, "{habit}");
            pages = 1;
            while rider.keys().contains(&"Next page".to_owned()) {
                rider.press("Next page");
                pages += 1;
            }
            let sends = rider.keys().pop().unwrap();
            assert!(
                ["Open on GitHub", "Copy and open"].contains(&&*sends),
                "{habit}: {sends}"
            );
            // so far nobody has sent anything
            assert!(rider.sent().is_empty(), "{habit}");
            rider.waits(0.6);
            rider.press(&sends);
            let sent = rider.sent();
            assert!(sent.len() == 1 && sent[0].starts_with(FORM), "{habit}");
            let has_report = sent[0].contains("&report=Take+a+Pull+trainer+report");
            assert_eq!(
                has_report,
                sends == "Open on GitHub",
                "{habit}: {}",
                sent[0]
            );
            let (tell, opened) = channel();
            rider.stage.wait_for_form(opened);
            tell.send(true).unwrap();
            rider.stage.go_on(FRAME);
            assert_eq!(rider.verdict(), verdict);
            assert!(rider.check().get_note().contains("was opened"), "{habit}");
        }
        rider.waits(0.6);
        rider.press("Done");
        // it leads to where "Start" is, and a trainer that has passed is not offered its check there any more
        rider.stage.go_on(FRAME);
        assert!(rider.ui.get_scene() == ui::Scene::Launch, "{habit}");
        // the trainer in use may have to be linked again
        rider.wakes_trainer();
        assert_eq!(!rider.is_offered(), verdict.starts_with("Works"), "{habit}");
        assert!(rider.sent().is_empty(), "{habit}");
        told.push(format!("{habit}: {pages} pages, asked {asked:?}"));
    }
    println!("{}", told.join("\n"));
    assert!(others.is_empty(), "{}", others.join("\n"));
    assert!(too_long.is_empty(), "{}", too_long.join("\n"));
}

#[test]
fn a_simulated_trainer_is_checked_without_questions_and_sends_nothing() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "simulated", None, false, true);
    rider.wakes_trainer();
    rider.opens_check();
    // its rider does not get off while somebody reads what is going to happen
    rider.waits(20.);
    let cadence = rider.stage.tick.cadence.value.unwrap();
    assert!(cadence > 60., "{cadence}");
    assert_eq!(rider.goes_through(), [""; 0]);
    assert_eq!(rider.verdict(), "Works");
    rider.waits(0.6);
    rider.strikes("r");
    while rider.keys() == ["Next page"] {
        rider.press("Next page");
    }
    assert_eq!(rider.keys(), ["Done"]);
    rider.waits(0.6);
    rider.press("Done");
    assert!(rider.page() == ui::CheckPage::Result && rider.sent().is_empty());
    rider.waits(0.6);
    rider.press("Done");
    rider.wakes_trainer();
    // it can be tried as often as somebody likes
    assert!(rider.is_offered() && !rider.stage.own.has_passed());
    // the same link carries a ride at once
    rider.stage.grant(Wish::Begin);
    assert!(rider.stage.shown == Shown::Ride);
    until(&mut rider.stage, 0.25, |own| own.tick.ridden.len() > 10);
    let power = rider.stage.tick.power.value.unwrap();
    assert!(power > 20., "{power}");
}

/// Legs that have tried it know more than a trainer that confirms nothing, now and in the next app.
#[test]
fn whoever_says_that_the_pedals_turn_freely_is_not_warned_any_more() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    for (answer, warns) in [("Yes", false), ("No", true), ("Not sure", true)] {
        let mut rider = sits(&ui, "warns", Some(Habit::KeepsTheLoad), true, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider.press("Start");
        rider.rides();
        rider.deafens_trainer();
        assert!(rider.stage.feed.holds());
        assert_eq!(rider.headline(), "Do the pedals turn freely?");
        rider.waits(0.6);
        rider.press(answer);
        if answer == "No" {
            rider.waits(0.6);
            rider.press("Done");
        }
        rider.waits(0.6);
        rider.press("Done");
        rider.stage.grant(Wish::LookAround);
        for _ in 0..8 {
            rider.waits(5.);
            assert!(ui.get_scene() == ui::Scene::First);
            let said = ui.global::<ui::First>().get_said();
            assert_eq!(
                said == crate::alert::HOLDS_IN_SHORT,
                warns,
                "{answer}: {said}"
            );
        }
        assert_eq!(rider.stage.close(), !warns, "{answer}");
        // for the next app
        let left = takeapull_ride::in_doubt(&mut Some(Box::new(rider.store.doubts(true))));
        assert_eq!(left.len(), usize::from(warns), "{answer}: {left:?}");
        assert_eq!(rider.store.doubt_path().exists(), warns, "{answer}");
    }
}

/// The screen after the test of somebody who has never ridden is the one on which the trainer wakes up.
#[test]
fn a_new_rider_whose_trainer_did_not_let_go_reads_it_after_done_too() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    for (answer, warns) in [("Yes", false), ("Not sure", true)] {
        let mut rider = sits(&ui, "after-done", Some(Habit::KeepsTheLoad), true, true);
        rider.wakes_trainer();
        let launch = ui.global::<ui::Launch>();
        assert_eq!(launch.get_doubt(), "");
        rider.opens_check();
        rider.press("Start");
        rider.rides();
        rider.deafens_trainer();
        rider.waits(0.6);
        rider.press(answer);
        rider.waits(0.6);
        rider.press("Done");
        for _ in 0..4 {
            assert!(ui.get_scene() == ui::Scene::Launch);
            let is_said = launch.get_doubt() == crate::alert::HOLDS_IN_SHORT;
            assert_eq!(is_said, warns, "{answer}");
            assert_eq!(rider.stage.says_it_holds(), warns, "{answer}");
            rider.waits(5.);
        }
        // so nobody has to say it again when the window closes
        assert_eq!(rider.stage.close(), !warns, "{answer}");
        assert_eq!(rider.stage.says_it_holds(), warns, "{answer}");
    }
}

/// Whatever is wrong with it. That one can pass for a real one is only built for tests.
#[test]
fn no_report_of_a_simulated_trainer_can_be_sent() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    for habit in Habit::ALL {
        let mut rider = sits(&ui, "never-sent", Some(habit), false, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider.goes_through();
        rider.waits(0.6);
        if rider.keys().contains(&"Report".to_owned()) {
            rider.press("Report");
            while rider.keys() == ["Next page"] {
                rider.press("Next page");
            }
            assert_eq!(rider.keys(), ["Done"], "{habit}");
            rider.waits(0.6);
            rider.check().invoke_press(0);
            rider.check().invoke_press(1);
            rider.stage.go_on(FRAME);
        }
        assert!(rider.sent().is_empty(), "{habit}");
    }
}

#[test]
fn any_key_and_any_click_stop_it_in_every_part() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let keys = ["x", " ", "\u{1b}", "ы", "\n", "\t"];
    let buttons = [
        PointerEventButton::Left,
        PointerEventButton::Right,
        PointerEventButton::Middle,
    ];
    for part in 1..=6 {
        for by_key in [true, false] {
            let mut rider = sits(&ui, "stopped", Some(Habit::Good), true, true);
            rider.wakes_trainer();
            rider.opens_check();
            assert!(!rider.stage.is_hands_free());
            rider.press("Start");
            let begins = format!("Part {part} of 6");
            rider.rides_until(0.25, |own| own.check().get_part() == begins);
            rider.waits(1.);
            assert!(rider.page() == ui::CheckPage::Ride, "{part}");
            assert!(rider.stage.is_hands_free(), "{part}");
            match by_key {
                true => rider.strikes(keys[part - 1]),
                false => rider.clicks(20. + 150. * part as f32, 300., buttons[part % 3]),
            }
            let mut seconds = 0.;
            while rider.page() == ui::CheckPage::Ride {
                rider.stage.go_on(0.1);
                seconds += 0.1;
                assert!(seconds < 10., "{part}: {:?}", rider.reads());
            }
            assert!(!rider.stage.is_hands_free(), "{part}");
            rider.answers("Yes");
            assert_eq!(rider.verdict(), "Not finished", "{part}, {by_key}");
            assert!(rider.has_room_for_why(), "{}", rider.why());
            // the trainer has let go, and nobody has to unplug it
            assert_eq!(rider.check().get_doubt().row_count(), 0, "{part}");
        }
    }
}

#[test]
fn a_double_click_on_start_does_not_stop_it() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "double", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.clicks(900., 560., PointerEventButton::Left);
    rider.waits(0.2);
    rider.strikes("x");
    rider.waits(5.);
    assert!(rider.page() == ui::CheckPage::Ride && rider.check().get_part() == "Part 1 of 6");
    // later it does
    rider.clicks(900., 560., PointerEventButton::Left);
    rider.waits(5.);
    assert!(rider.page() != ui::CheckPage::Ride);
}

#[test]
fn what_is_no_key_of_its_own_does_not_stop_it() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "held", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.waits(5.);
    // the key that was held on "Start" goes on
    let text = SharedString::from(Key::Return);
    for _ in 0..5 {
        let window = rider.ui.window();
        window.dispatch_event(WindowEvent::KeyPressRepeated { text: text.clone() });
        rider.stage.go_on(FRAME);
    }
    // and the pointer only moves
    let position = LogicalPosition::new(300., 300.);
    let window = rider.ui.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    rider.waits(5.);
    assert!(rider.page() == ui::CheckPage::Ride);
    assert_eq!(rider.check().get_way(), "Any key or a click stops it");
    rider.strikes(Key::Return);
    rider.waits(5.);
    assert!(rider.page() != ui::CheckPage::Ride);
}

#[test]
fn the_key_that_wakes_the_computer_does_not_stop_it_and_the_next_one_does() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "woken", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.waits(3.);
    // the key is there before the next picture
    rider.wall.fetch_add(3600, Relaxed);
    rider.strikes("x");
    rider.waits(1.);
    assert!(rider.page() == ui::CheckPage::Ride);
    assert_eq!(
        rider.check().get_way(),
        "Press again: the computer slept",
        "the rider has to know"
    );
    rider.strikes("x");
    rider.waits(5.);
    assert!(rider.page() != ui::CheckPage::Ride);
    // whoever comes long after that means it
    let mut rider = sits(&ui, "woken", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.waits(3.);
    rider.wall.fetch_add(3600, Relaxed);
    rider.waits(3.);
    rider.strikes("x");
    rider.waits(5.);
    assert!(rider.page() != ui::CheckPage::Ride);
}

#[test]
fn a_lost_link_says_how_long_it_is_gone_and_what_to_do_about_the_brake() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "lost", Some(Habit::GoesAway), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.rides_until(0.25, |own| own.headline() == "The link is lost");
    let before = rider.silent();
    rider.waits(4.);
    let after = rider.silent();
    assert!((3..=5).contains(&(after - before)), "{before} and {after}");
    let all = rider.reads().join(" ");
    assert!(all.contains("Your trainer may still brake"), "{all}");
    // how long the app goes on looking says nobody
    assert_eq!(rider.check().get_left(), "", "{all}");
    rider.rides();
    assert_eq!(rider.answers("Yes"), ["Do the pedals turn freely?"]);
}

/// The key "Yes" is where "Start" was. Whoever clicks twice to stop has not turned the pedals.
#[test]
fn the_second_click_of_whoever_stops_it_says_nothing_of_the_pedals() {
    const ASKED: &str = "Do the pedals turn freely?";
    let left = PointerEventButton::Left;
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut rider = sits(&ui, "stray", Some(Habit::KeepsTheLoad), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    let [x, y] = rider.place_of("Start");
    rider.clicks(x, y, left);
    // the trainer brakes, and hears nothing any more
    rider.rides_until(0.25, |own| own.check().get_part().starts_with("Part 2"));
    rider.waits(3.);
    rider.deafens_trainer();
    let warns = |rider: &Rider| {
        let is_said = rider.check().get_doubt().row_count() > 0;
        assert_eq!(rider.headline(), ASKED);
        assert!(is_said && rider.store.doubt_path().exists());
    };
    rider.clicks(x, y, left);
    rider.rides();
    assert_eq!(rider.place_of("Yes"), [x, y]);
    warns(&rider);
    // the same place again, as a window tells it that comes back, and a hand that trembles
    for (seconds, by) in [(0.6, 0.), (5., 0.), (0.1, 3.), (0.1, -3.)] {
        rider.waits(seconds);
        rider.clicks(x + by, y - by, left);
        warns(&rider);
    }
    // one that has gone there has read it
    rider.moves(x - 300., y - 200.);
    warns(&rider);
    rider.clicks(x, y, left);
    assert!(!rider.keys().contains(&"Yes".to_owned()));
    rider.waits(1.);
    assert!(!rider.store.doubt_path().exists());
}

/// With nobody left who could say how it ended, the window says so by itself.
#[test]
fn a_check_whose_thread_is_gone_does_not_go_on_for_ever() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    for leaves in [false, true] {
        let mut rider = sits(&ui, "broken-off", Some(Habit::Good), true, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider.press("Start");
        rider.waits(5.);
        if leaves {
            rider.stage.stay(0.);
        }
        let Feed::Live(live) = &mut rider.stage.feed else {
            panic!("a script has no trainer")
        };
        live.breaks_off();
        rider.waits(1.);
        if leaves {
            assert!(rider.page() == ui::CheckPage::Ride);
            continue;
        }
        assert!(rider.page() == ui::CheckPage::Result);
        assert_eq!(rider.verdict(), "Not finished");
        assert!(rider.why().starts_with("Something went wrong in the app"));
        // nobody knows what is on the brake
        assert_ne!(rider.check().get_doubt().row_count(), 0);
    }
}

/// "Nothing has been sent" is no longer true once a browser has the form, wherever the rider is by then.
#[test]
fn a_form_that_opens_late_is_told_on_the_page_of_the_result_as_well() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    for opens in [true, false] {
        let mut rider = sits(&ui, "late", Some(Habit::Good), true, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider.goes_through();
        rider.waits(0.6);
        rider.press("Report");
        while rider.keys() == ["Next page"] {
            rider.press("Next page");
        }
        let sends = rider.keys().pop().unwrap();
        rider.waits(0.6);
        rider.press(&sends);
        assert_eq!(rider.sent().len(), 1);
        let (tell, opened) = channel();
        rider.stage.wait_for_form(opened);
        rider.strikes(Key::Escape);
        assert!(rider.page() == ui::CheckPage::Result);
        assert!(!rider.check().get_note().contains("was opened"));
        tell.send(opens).unwrap();
        rider.stage.go_on(FRAME);
        assert!(rider.page() == ui::CheckPage::Result);
        assert_eq!(rider.check().get_note().contains("was opened"), opens);
    }
}

/// It stands on the page on which the check begins as well, for as long as it is true.
#[test]
fn whoever_begins_a_check_is_told_that_the_trainer_may_brake() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut rider = sits(&ui, "begins", Some(Habit::KeepsTheLoad), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    let says = |rider: &Rider| rider.check().get_doubt().row_count();
    assert_eq!(says(&rider), 0);
    let said = rider.check().get_more().row_count();
    rider.deafens_trainer();
    rider.press("Start");
    rider.rides();
    rider.answers("Not sure");
    rider.waits(0.6);
    rider.press("Done");
    rider.wakes_trainer();
    rider.opens_check();
    assert!(rider.page() == ui::CheckPage::Before && says(&rider) == 3);
    assert!(rider.stage.says_it_holds);
    assert_eq!(rider.keys(), ["Back", "Start"]);
    // the plate has the place of three lines, and what is under it may not reach the names of the parts
    let own = rider.check();
    assert!(own.get_said().row_count() == 0 && own.get_more().row_count() < said);
    let layout = ui.global::<ui::CheckLayout>();
    let tokens = ui.global::<ui::Tokens>();
    let lines = own.get_more().row_count() as f32;
    let foot = layout.get_plate().y + 178. + layout.get_said_under_plate();
    let foot = foot + (lines - 1.) * layout.get_more_pitch() - layout.get_said_pitch();
    let names = ui.global::<ui::Layout>().get_words().y - tokens.get_note();
    assert!(
        foot + layout.get_more_under() + 10. < names,
        "{foot} {names}"
    );
}

/// Whoever goes through the keys with Tab goes on with the keyboard when the next question comes, which is on the same page.
#[test]
fn the_keyboard_is_heard_after_a_key_that_was_gone_to_with_tab() {
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut rider = sits(&ui, "tab", Some(Habit::ShiftsDown), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.rides();
    rider.waits(0.6);
    assert_eq!(rider.headline(), "Do the pedals turn freely?");
    rider.strikes(Key::Tab);
    rider.strikes(Key::Return);
    assert_eq!(rider.headline(), "Did you change gear?");
    rider.waits(0.6);
    // Tab was on a key that is gone, and somebody has to hear this one
    rider.strikes("n");
    assert!(rider.page() == ui::CheckPage::Result);
}

/// On a touch screen, and with a key: neither has a way to go first.
#[test]
fn a_tap_elsewhere_and_a_key_answer_at_once() {
    let left = PointerEventButton::Left;
    let (_paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    for by_key in [false, true] {
        let mut rider = sits(&ui, "tap", Some(Habit::KeepsTheLoad), true, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider.press("Start");
        rider.rides_until(0.25, |own| own.check().get_part().starts_with("Part 2"));
        rider.waits(3.);
        rider.clicks(300., 300., left);
        rider.rides();
        rider.waits(0.6);
        assert_eq!(rider.headline(), "Do the pedals turn freely?");
        let [x, y] = rider.place_of("No");
        match by_key {
            true => rider.strikes("n"),
            false => rider.clicks(x, y, left),
        }
        assert_eq!(rider.headline(), "Stop pedalling", "{by_key}");
    }
}

#[test]
fn whoever_turns_the_pages_of_a_report_with_clicks_sends_nothing_by_that() {
    let left = PointerEventButton::Left;
    let (paper, ui) = Paper::by_processor([1600, 1000], 1.).unwrap();
    let mut rider = sits(&ui, "clicks", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.goes_through();
    rider.stage.report_else(with_many_targets);
    rider.waits(0.6);
    rider.press("Report");
    let keys = ui.global::<ui::FirstLayout>().get_keys();
    let mut turned = 0;
    let [mut x, mut y] = [0.; 2];
    while rider.keys().contains(&"Next page".to_owned()) {
        [x, y] = rider.place_of("Next page");
        y += keys - ui.global::<ui::Layout>().get_keys();
        paper.draw().unwrap();
        rider.clicks(x, y, left);
        turned += 1;
        assert!(turned < 20);
    }
    assert!(turned > 0);
    for seconds in [0.6, 5.] {
        rider.waits(seconds);
        rider.clicks(x, y, left);
        assert!(rider.sent().is_empty());
    }
    rider.moves(x - 100., y - 100.);
    rider.clicks(x, y, left);
    assert_eq!(rider.sent().len(), 1);
}

#[test]
fn whoever_cannot_turn_the_pedals_is_told_to_unplug_before_anything_else() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "heavy", Some(Habit::KeepsTheLoad), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.rides();
    assert_eq!(rider.headline(), "Do the pedals turn freely?");
    assert!(rider.check().get_doubt().row_count() > 0);
    // a key that was meant for the ride is no answer
    rider.strikes("y");
    assert_eq!(rider.headline(), "Do the pedals turn freely?");
    rider.waits(0.6);
    rider.strikes("n");
    assert_eq!(rider.headline(), "Stop pedalling");
    assert_eq!(rider.keys(), ["Done"]);
    rider.waits(0.6);
    rider.strikes(Key::Return);
    assert_eq!(rider.verdict(), "Does not work");
    assert!(rider.check().get_doubt().row_count() > 0);
    // and the window says it no more when it closes
    rider.stage.go_on(FRAME);
    assert!(rider.stage.says_it_holds());
}

#[test]
fn only_its_own_key_sends_a_report_and_never_in_the_first_moment() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "send", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.goes_through();
    rider.waits(0.6);
    rider.strikes("r");
    assert!(rider.page() == ui::CheckPage::Report);
    while rider.keys().contains(&"Next page".to_owned()) {
        rider.strikes(Key::Return);
    }
    let sends = rider.keys().pop().unwrap();
    // somebody who turned the page twice
    rider.press(&sends);
    assert!(rider.sent().is_empty());
    rider.waits(0.6);
    for key in ["\n", " ", "y", "n", "o", "g"] {
        rider.strikes(key);
        assert!(rider.sent().is_empty(), "{key:?}");
        assert!(rider.page() == ui::CheckPage::Report, "{key:?}");
    }
    rider.press(&sends);
    assert_eq!(rider.sent().len(), 1);
    // the browser is still coming
    rider.press(&sends);
    assert!(rider.sent().is_empty());
    let (tell, opened) = channel();
    rider.stage.wait_for_form(opened);
    tell.send(false).unwrap();
    rider.stage.go_on(FRAME);
    // none came
    let all = rider.check().get_sends();
    let all = all.iter().collect::<Vec<_>>().join(" ");
    assert!(all.contains("No browser could be opened"), "{all}");
    assert_eq!(rider.keys(), ["Done"]);
    // the report can be copied by hand
    rider.check().invoke_copy();
    rider.stage.go_on(FRAME);
    let copied = crate::headless::copied().unwrap();
    assert!(copied.contains("make: ") && copied.lines().count() > 20);
    rider.waits(0.6);
    rider.press("Done");
    assert!(!rider.check().get_note().contains("opened"));
}

#[test]
fn a_report_of_several_pages_is_sent_from_its_last_one_only() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "pages", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.goes_through();
    rider.stage.report_else(with_many_targets);
    rider.waits(0.6);
    rider.press("Report");
    let which = |rider: &Rider| rider.check().get_which().to_string();
    let count: usize = which(&rider)
        .split(' ')
        .next_back()
        .unwrap()
        .parse()
        .unwrap();
    assert!(count >= 2 && which(&rider) == format!("Page 1 of {count}"));
    for page in 1..count {
        assert_eq!(rider.keys(), ["Send nothing", "Next page"]);
        assert_eq!(which(&rider), format!("Page {page} of {count}"));
        rider.press("Next page");
        if page + 1 == count {
            // the key that sends has the same place, and somebody may have clicked twice
            assert!(rider.keys()[1] != "Next page");
            rider.check().invoke_press(1);
            rider.stage.go_on(FRAME);
            assert!(rider.sent().is_empty());
        }
        rider.waits(0.6);
        if page + 1 < count {
            assert_eq!(which(&rider), format!("Page {} of {count}", page + 1));
        }
    }
    assert_eq!(which(&rider), format!("Page {count} of {count}"));
    // it is too long for an address, so all of its pages go by the clipboard
    assert_eq!(rider.keys(), ["Send nothing", "Copy and open"]);
    assert!(crate::headless::copied().is_none());
    rider.press("Copy and open");
    let sent = rider.sent();
    assert!(sent.len() == 1 && sent[0].starts_with(FORM) && !sent[0].contains("&report="));
    let copied = crate::headless::copied().unwrap();
    assert!(copied.contains("target 1: ") && copied.contains("target 60: "));
    let (tell, opened) = channel();
    rider.stage.wait_for_form(opened);
    tell.send(true).unwrap();
    rider.stage.go_on(FRAME);
    rider.waits(0.6);
    rider.press("Report");
    (1..count).for_each(|_| rider.press("Next page"));
    // back, and from there it cannot be sent
    rider.check().invoke_turn_back();
    rider.waits(0.6);
    assert_eq!(rider.keys(), ["Send nothing", "Next page"]);
    rider.press("Send nothing");
    assert!(rider.page() == ui::CheckPage::Result && rider.sent().is_empty());
}

#[test]
fn it_is_reached_from_the_settings_and_leads_back_unless_the_trainer_works() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    for (habit, verdict, leads_to) in [
        (Habit::NotSupported, "Works in part", ui::Scene::Settings),
        (Habit::Good, "Works", ui::Scene::First),
    ] {
        let mut rider = sits(&ui, "settings", Some(habit), true, false);
        until(&mut rider.stage, FRAME, |own| own.can_check());
        let opens = |rider: &mut Rider| {
            let settings = rider.ui.global::<ui::Settings>();
            assert!(settings.get_trainer().can_check, "{habit}");
            settings.invoke_check();
            rider.waits(0.6);
            assert!(rider.page() == ui::CheckPage::Before);
        };
        rider.stage.grant(Wish::Go(ui::Room::Settings));
        rider.stage.go_on(FRAME);
        // the list of the trainers has the place of the key
        rider
            .ui
            .global::<ui::Settings>()
            .invoke_open(ui::Source::Trainer);
        rider.stage.go_on(FRAME);
        let seat = rider.ui.global::<ui::Settings>().get_trainer();
        assert!(seat.open && !seat.can_check);
        rider.ui.global::<ui::Settings>().invoke_close();
        rider.stage.go_on(FRAME);
        opens(&mut rider);
        // back again
        rider.strikes(Key::Escape);
        assert!(rider.ui.get_scene() == ui::Scene::Settings);
        opens(&mut rider);
        rider.goes_through();
        assert_eq!(rider.verdict(), verdict);
        rider.waits(0.6);
        rider.press("Done");
        rider.stage.go_on(FRAME);
        let scene = rider.ui.get_scene();
        assert!(scene == leads_to, "{habit}: {scene:?}");
        // the settings go on offering it, also when it has passed
        rider.stage.grant(Wish::Go(ui::Room::Settings));
        rider.stage.go_on(FRAME);
        let seat = rider.ui.global::<ui::Settings>().get_trainer();
        assert!(seat.can_check && rider.stage.own.has_passed());
        // and that is known the next time
        rider.stage.close();
        assert!(
            rider
                .store
                .settings()
                .unwrap()
                .trainer
                .unwrap()
                .passed_check
        );
    }
}

#[test]
fn a_tone_says_that_there_is_something_else_to_do() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    for has_tones in [true, false] {
        let mut rider = sits(&ui, "tones", Some(Habit::Good), true, true);
        rider
            .stage
            .own
            .change(|own| own.step_tones = Some(has_tones));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let tells = heard.clone();
        rider.stage.beside.hears = Some(Arc::new(move |cue| tells.lock().unwrap().push(cue)));
        rider.wakes_trainer();
        rider.opens_check();
        rider.press("Start");
        let mut changes = 0;
        let mut last = rider.headline();
        while rider.page() == ui::CheckPage::Ride {
            rider.stage.go_on(0.25);
            if rider.page() == ui::CheckPage::Ride && rider.headline() != last {
                last = rider.headline();
                changes += 1;
            }
        }
        let heard = heard.lock().unwrap();
        assert!(heard.iter().all(|own| *own == Cue::Change));
        match has_tones {
            // also from one target to the next, where the headline stays
            true => assert!(changes > 4 && heard.len() >= changes, "{}", heard.len()),
            false => assert!(heard.is_empty()),
        }
    }
}

#[test]
fn the_easy_target_stays_in_its_range_and_is_the_one_that_is_asked() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "easy", Some(Habit::Good), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    let ftp = rider.stage.own.ftp();
    let numbers = rider.ui.clone_strong();
    let numbers = numbers.global::<ui::Numbers>();
    let easy = |rider: &mut Rider| {
        rider.stage.go_on(FRAME);
        rider.check().get_easy().to_string()
    };
    assert_eq!(easy(&mut rider), "100");
    numbers.invoke_by(ui::Number::Easy, -1);
    assert_eq!(easy(&mut rider), "95");
    for _ in 0..5 {
        numbers.invoke_by(ui::Number::Easy, 1);
    }
    assert_eq!(easy(&mut rider), "110");
    for (typed, shown) in [(300, "110"), (7, "50"), (72, "72")] {
        numbers.invoke_set(ui::Number::Easy, typed);
        assert_eq!(easy(&mut rider), shown);
    }
    assert_eq!(rider.check().get_highest(), "108 W");
    // it is no threshold power
    assert_eq!(rider.stage.own.ftp(), ftp);
    rider.goes_through();
    rider.waits(0.6);
    rider.press("Report");
    let text = rider.check().get_report();
    let all: Vec<_> = text.iter().map(|own| own.text.to_string()).collect();
    assert!(all.iter().any(|own| own.contains("72 W")), "{all:?}");
}

/// A trainer that sends nothing at all: only the rider knows whose fault that is.
#[test]
fn whoever_got_no_reading_is_asked_whether_he_turned_the_pedals() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    for (answer, verdict) in [
        ("Yes", "Does not work"),
        ("No", "Not finished"),
        ("Not sure", "Not finished"),
    ] {
        let mut rider = sits(&ui, "nothing", Some(Habit::NoPower), true, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider.finds(|own| own.halt = Some(takeapull_ride::check::Halt::NothingCame));
        rider.press("Start");
        rider.rides();
        let asked = rider.answers(answer);
        assert_eq!(asked, ["Did you turn the pedals?"]);
        assert_eq!(rider.verdict(), verdict, "{answer}");
        assert!(rider.has_room_for_why(), "{}", rider.why());
    }
}

#[test]
fn whoever_is_not_sure_of_the_gear_reads_why_and_of_no_more_questions() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "not-sure", Some(Habit::ShiftsDown), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.rides();
    let asked = rider.answers("Not sure");
    assert_eq!(asked.last().unwrap(), "Did you change gear?");
    assert_eq!(rider.verdict(), "Unclear");
    let why = rider.why();
    assert!(why.contains("as after a change of gear"), "{why}");
    assert!(why.contains("once more in one gear"), "{why}");
    assert!(!why.contains("question"), "{why}");
    assert!(!why.contains("The reason"), "{why}");
    assert!(rider.keys().contains(&"Try again".to_owned()));
    assert!(rider.has_room_for_why());
}

#[test]
fn a_changed_gear_asks_for_one_more_test_in_one_gear() {
    let (_paper, ui) = Paper::by_processor([1000, 600], 1.).unwrap();
    let mut rider = sits(&ui, "gear", Some(Habit::ShiftsDown), true, true);
    rider.wakes_trainer();
    rider.opens_check();
    rider.press("Start");
    rider.rides();
    let asked = rider.answers("Yes");
    assert_eq!(
        asked,
        ["Do the pedals turn freely?", "Did you change gear?"]
    );
    assert_eq!(rider.verdict(), "Unclear");
    assert!(rider.why().contains("in one gear"), "{}", rider.why());
    assert!(rider.has_room_for_why());
    // a key that is struck twice does not begin the next one with it
    rider.waits(0.6);
    rider.strikes(Key::Return);
    rider.strikes(Key::Return);
    assert!(rider.page() == ui::CheckPage::Before);
    rider.waits(0.6);
    rider.strikes(Key::Return);
    assert!(rider.page() == ui::CheckPage::Ride);
    // there is no third one
    rider.rides();
    rider.answers("Yes");
    assert_eq!(rider.verdict(), "Unclear");
    assert!(rider.why().contains("changed again"), "{}", rider.why());
    assert!(rider.has_room_for_why());
    assert!(!rider.keys().contains(&"Try again".to_owned()));
}
