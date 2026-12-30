//! The summary asks for the maximum heart rate where the settings have none.
use super::{
    ride_tests::{stage, store},
    *,
};
use crate::{
    diary::Entry,
    headless::Paper,
    input::Input,
    settings::Ask,
    summary::{About, File},
};
use std::fs;
use takeapull_core::session::{
    EndReason, Sample, Session, SessionTotals, Setup, Source, StartTime,
};
use takeapull_core::workout::Scaling;
use takeapull_store::{Store, open_library_workouts};

const FTP: u32 = 270;
const DAY: &str = "2026-12-22";

/// A ride of so many seconds that was begun at this hour.
fn add(store: &Store, hour: u8, seconds: u32, source: Source, heart: Option<u16>) {
    let mut session = Session::starting(
        format!("{hour:08}-0000-4000-8000-000000000000"),
        &open_library_workouts()[0].workout,
        Scaling::new(FTP),
        source,
        Setup::default(),
    );
    session.set_start_time(&StartTime {
        started_at: format!("{DAY}T{hour:02}:00:00Z"),
        date: DAY.into(),
        weekday: 2,
        local_hour: hour,
    });
    let row = |t_s| Sample {
        t_s,
        power_w: Some(180),
        hr_bpm: heart,
        ..Sample::default()
    };
    let rows: Vec<_> = (0..seconds).map(row).collect();
    let mut totals = SessionTotals::for_ftp(FTP);
    rows.iter().for_each(|row| totals.push_sample(row));
    totals.finish(&mut session, EndReason::StoppedEarly, false);
    store.add_session(&session, &rows, &[]).unwrap();
}

/// Opens the ride at this place of the day from the calendar.
fn opens(stage: &mut Stage, place: usize) {
    let entries = stage.diary.on(DAY.parse().unwrap(), FTP);
    let Some(Entry::Ridden(ride)) = entries.get(place) else {
        panic!("no ride at {place}");
    };
    stage.open_ride(ride.clone());
}

struct Hand<'a> {
    paper: &'a Paper,
    ui: &'a ui::App,
    stage: Stage,
}

impl Hand<'_> {
    fn does(&mut self, text: &str) {
        let input: Input = format!("0:{text}").parse().unwrap();
        for event in input.events {
            self.ui.window().dispatch_event(event);
        }
        self.rests();
    }

    fn types(&mut self, keys: &[&str]) {
        keys.iter().for_each(|key| self.does(&format!("key:{key}")));
    }

    fn rests(&mut self) {
        for _ in 0..3 {
            self.stage.go_on(FRAME);
            self.paper.draw().unwrap();
        }
    }

    fn effort(&self) -> Option<usize> {
        self.stage.summary.as_ref().unwrap().effort()
    }

    /// In the settings and on the page.
    fn max_heart(&self) -> Option<u32> {
        let own = self.stage.own.settings().max_hr_bpm;
        let page = self.ui.global::<ui::Summary>().get_max_heart();
        assert_eq!(page, own.map_or(String::new(), |own| own.to_string()));
        own
    }
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn the_summary_asks_for_a_maximum_heart_rate_that_a_ride_could_have_used() {
    let store = store("max-heart-asks");
    add(&store, 6, 600, Source::Native, Some(140));
    add(&store, 7, 600, Source::Native, None);
    add(&store, 8, 600, Source::Simulator, Some(140));
    let (_paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let summary = ui.global::<ui::Summary>();
    let mut stage = stage(&ui, &store, &[]);
    for (place, asks) in [(0, true), (1, false), (2, false)] {
        opens(&mut stage, place);
        stage.go_on(FRAME);
        assert_eq!(summary.get_asks_max_heart(), asks, "{place}");
        // nobody has touched it
        stage.grant(Wish::Done);
        assert!(stage.shown == Shown::Calendar && stage.own.settings().max_hr_bpm.is_none());
    }
    // too short, and what nobody has ridden
    let past = stage.diary.on(DAY.parse().unwrap(), FTP);
    let Some(Entry::Ridden(ride)) = past.first() else {
        panic!("no ride");
    };
    for (file, asks) in [
        (File::Short, false),
        (File::Demonstration, false),
        (File::Writing, true),
        (File::NotWritten, true),
    ] {
        let about = About {
            day: "today".into(),
            survey: Default::default(),
            file: file.clone(),
            unread_s: 0,
            simulated: false,
        };
        let own = Summary::new(&ui, ride.past.clone(), about, None);
        assert_eq!(own.asks_max_heart(), asks, "{file:?}");
    }
    // whoever has one is not asked, and nothing on the page can change it
    stage.own.change(|own| own.max_hr_bpm = Some(186));
    opens(&mut stage, 0);
    stage.go_on(FRAME);
    assert!(!summary.get_asks_max_heart());
    let number = ui::Number::MaxHeart;
    stage.grant(Wish::Settings(Ask::By(number, 1)));
    assert_eq!(stage.own.settings().max_hr_bpm, Some(186));
}

/// The digits of the page say how hard it was, and Enter is "Done". It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn the_keyboard_belongs_to_the_number_only_while_it_is_typed() {
    let store = store("max-heart-keys");
    add(&store, 6, 600, Source::Native, Some(140));
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let mut stage = stage(&ui, &store, &[]);
    stage.listen(|| {});
    opens(&mut stage, 0);
    let mut hand = Hand {
        paper: &paper,
        ui: &ui,
        stage,
    };
    let made = crate::gallery::made("max-heart");
    fs::create_dir_all(&made).unwrap();
    let draws = |hand: &Hand, name: &str| {
        paper.draw_all();
        paper.draw().unwrap();
        assert!(hand.stage.shown == Shown::Summary, "{name}");
        paper.write(&made.join(name).with_extension("png")).unwrap();
    };
    hand.rests();
    draws(&hand, "asks");
    hand.types(&["5"]);
    assert_eq!((hand.effort(), hand.max_heart()), (Some(5), None));
    // the first is "Use my trainer", which is there on the simulator only
    hand.types(&["tab", "tab", "1", "8", "7"]);
    draws(&hand, "typed");
    hand.types(&["f", "e"]);
    assert_eq!((hand.effort(), hand.max_heart()), (Some(5), None));
    assert!(hand.stage.outside().is_empty());
    hand.types(&["enter"]);
    assert_eq!((hand.effort(), hand.max_heart()), (Some(5), Some(187)));
    draws(&hand, "set");
    // the page has the keyboard again
    hand.types(&["6"]);
    assert_eq!((hand.effort(), hand.max_heart()), (Some(6), Some(187)));
    // it can be put right, with the pointer too, and Escape leaves it as it was
    hand.does("click:580,675");
    hand.types(&["9", "9", "escape", "7"]);
    assert_eq!((hand.effort(), hand.max_heart()), (Some(7), Some(187)));
    hand.does("click:746,675");
    assert_eq!(hand.max_heart(), Some(188));
    hand.does("click:698,675");
    hand.does("click:698,675");
    assert_eq!(hand.max_heart(), Some(186));
    assert!(ui.global::<ui::Summary>().get_asks_max_heart());
    // what no heart does is the nearest that one can do, as in the settings
    for (typed, kept) in [(["9", "9"].as_slice(), 100), (&["9", "9", "9"], 230)] {
        hand.does("click:580,675");
        hand.types(typed);
        hand.types(&["enter"]);
        assert_eq!((hand.effort(), hand.max_heart()), (Some(7), Some(kept)));
    }
    hand.types(&["enter"]);
    assert!(hand.stage.shown == Shown::Calendar);
    // the next page does not ask
    opens(&mut hand.stage, 0);
    hand.rests();
    assert!(!ui.global::<ui::Summary>().get_asks_max_heart());
}

/// It opens no window.
#[test]
#[ignore = "needs a graphics card"]
fn the_first_press_on_a_key_of_the_number_gives_180_in_the_smallest_window_too() {
    let store = store("max-heart-first");
    add(&store, 6, 600, Source::Native, Some(96));
    let (paper, ui) = Paper::new([1000, 600], 1.).unwrap();
    // a mean of two digits moves everything to the left
    for place in ["457,405", "428,405"] {
        let mut stage = stage(&ui, &store, &[]);
        stage.own.change(|own| own.max_hr_bpm = None);
        stage.listen(|| {});
        opens(&mut stage, 0);
        let mut hand = Hand {
            paper: &paper,
            ui: &ui,
            stage,
        };
        hand.rests();
        let made = crate::gallery::made("max-heart");
        fs::create_dir_all(&made).unwrap();
        paper.draw_all();
        paper.draw().unwrap();
        paper.write(&made.join("small.png")).unwrap();
        hand.does(&format!("click:{place}"));
        assert_eq!(hand.max_heart(), Some(180), "{place}");
        hand.stage.own.write();
        assert_eq!(store.settings().unwrap().max_hr_bpm, Some(180));
    }
}
