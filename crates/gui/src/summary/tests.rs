use super::*;
use crate::feed::script::{self, Script};

const OWN: SummaryPlaces = SummaryPlaces {
    workout: Box {
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
    },
    percent: 0.,
    heart: Box {
        x: 0.,
        y: 0.,
        width: 0.,
        height: 0.,
    },
    heart_absent: 0.,
    effort: 44.,
    effort_gap: 0.,
    efforts_gap: 0.,
    beside: 0.,
    note: 28.,
    small: 20.,
    why: WhyPlaces {
        right: 1556.,
        gap: 30.,
        question_gap: 12.,
        beside: 16.,
        size: 28.,
    },
    headline_most: 960.,
    headline_sizes: [104., 64.],
    row: [44., 1556.],
    file_before: 32.,
    file_most: 640.,
    gaps: [14., 7.],
};

fn script(key: &str) -> Script {
    Script::new(script::workout(key).unwrap(), Vec::new(), None, Vec::new())
}

#[test]
fn a_few_words_say_how_it_went() {
    let of = |key: &str, seconds: f64| headline(&script(key).past(seconds));
    assert_eq!(of("th-delta-60-3x9", 1e9), "3 of 3 sets held");
    assert_eq!(of("th-delta-60-3x9", 1700.), "1 of 3 sets held");
    assert_eq!(of("th-delta-60-3x9", 40.), "Ended at 0:40");
    // twice a ladder is two sets, and three times is three
    assert_eq!(of("vo-step-45-2x3-2-1", 1e9), "2 of 2 sets held");
    assert_eq!(of("vo-step-75-3x4-3-2-1", 1e9), "3 of 3 sets held");
    assert!(of("en-hold-60-45", 1e9).ends_with(" min held"));
    let mut past = script("th-delta-60-3x9").past(2520.);
    past.held = None;
    assert_eq!(headline(&past), "42 min");
}

#[test]
fn a_ride_to_its_end_says_how_long_it_was_once() {
    let of = |key: &str| length(&script(key).past(1e9));
    assert_eq!(of("th-delta-60-3x9"), "60 min");
    assert_eq!(of("en-kick-120-6x30s-6x40s"), "120 min");
    // Endurance 60 min, Endurance 2 h, Tempo 1 x 25 min
    assert_eq!(of("en-hold-60-50"), "");
    assert_eq!(of("en-rise-120-100"), "");
    assert_eq!(of("tp-rise-45-25"), "45 min");
    // one that was cut short says where, and one without a target says it in the headline
    let mut past = script("th-delta-60-3x9").past(1700.);
    assert_eq!(length(&past), "");
    past = script("th-delta-60-3x9").past(1e9);
    past.held = None;
    assert_eq!(length(&past), "");
}

#[test]
fn what_is_missing_is_said_in_place_of_the_name_of_the_file() {
    let told = |file, unread_s| {
        let about = About {
            day: "today".into(),
            survey: SurveyPost::default(),
            file,
            unread_s,
            simulated: false,
        };
        about.told()
    };
    let file = || File::of("2026-12-23", "Ride");
    assert_eq!(told(file(), 0), file().told());
    let own = ("3 s could not be read".to_owned(), "Show file");
    assert_eq!(told(file(), 3), own);
    assert_eq!(told(File::Gone, 3), File::Gone.told());
}

#[test]
fn the_name_of_the_file_is_one_that_a_file_can_have() {
    let told = |name: &str| File::of("2026-12-23", name).told().0;
    assert_eq!(
        told("Threshold 3 \u{d7} 9 min"),
        format!("On this computer: Rides{MAIN_SEPARATOR}2026-12-23 Threshold 3x9 min.fit")
    );
    let name = "Over/under 2 \u{d7} 10: \"hard\"?";
    assert!(told(name).ends_with("23 Over-under 2x10- -hard--.fit"));
}

#[test]
fn every_name_of_the_library_has_room_beside_its_file() {
    for own in takeapull_store::open_library_workouts() {
        let name = own.shown_name().to_string();
        let file = File::of("2026-12-23", &name).told().0;
        let file = ink::cut(&file, false, OWN.file_most / OWN.small);
        assert!(file.ends_with(".fit"), "{file}");
        // the longest that can be said of a ride that was cut short
        for day in ["today", "Wed 30 Dec"] {
            let room = OWN.name_room(day, &file, "1:28:88", "1:30:00", "");
            let width = ink::width(&name, false) * OWN.note;
            assert!(width <= room, "{name}, {day}: {width} of {room}");
        }
    }
}
