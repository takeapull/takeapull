use super::{
    page::{Ask, Door, Page},
    show::{beside, date, replaces},
};
use crate::{
    diary::{Diary, Entry},
    feed::today::Offer,
    scratch::{self, Lent},
    season,
};
use chrono::{Datelike, NaiveDate, Weekday};
use std::rc::Rc;
use takeapull_core::session::{
    EndReason, Sample, Session, SessionTotals, Setup, Source, StartTime,
};
use takeapull_core::workout::Scaling;
use takeapull_store::{Store, open_library_workouts};

const FTP: u32 = 270;

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

/// One of the workouts of the library.
fn offer(place: usize) -> Offer {
    let own = open_library_workouts();
    Offer::new(&own[place].workout, Scaling::new(FTP), "")
}

/// A calendar on 23 December, with a season in it or empty, and the store that it is in.
fn calendar(name: &str, season: bool) -> (Page, Diary, Lent) {
    let (store, today) = (scratch::store(name), day("2026-12-23"));
    if season {
        season::fill(&store, today).unwrap();
    }
    let mut diary = Diary::new(Some(store.clone()), Some(today));
    let mut page = Page::default();
    page.open(&mut diary, FTP);
    (page, diary, store)
}

/// Asks for one after the other and says which day is in hand and where the page begins.
fn after(page: &mut Page, diary: &mut Diary, asks: &[Ask]) -> [String; 2] {
    for ask in asks {
        page.ask(*ask, diary, FTP);
    }
    [page.chosen, page.from].map(|day| day.to_string())
}

#[test]
fn the_page_follows_the_day_in_hand() {
    let (mut page, mut diary, _store) = calendar("page", true);
    let mut after = |asks: &[Ask]| after(&mut page, &mut diary, asks);
    // the next planned day, three weeks behind and one ahead
    assert_eq!(after(&[]), ["2026-12-26", "2026-11-30"]);
    assert_eq!(after(&[Ask::Days(-3)]), ["2026-12-23", "2026-11-30"]);
    assert_eq!(after(&[Ask::Weeks(2)]), ["2027-01-06", "2026-12-07"]);
    assert_eq!(after(&[Ask::Today]), ["2026-12-23", "2026-11-30"]);
    assert_eq!(after(&[Ask::Weeks(-4)]), ["2026-11-25", "2026-11-23"]);
    // a page is four weeks: its first row was the last one before, and the day stays in hand as long as it is there
    assert_eq!(after(&[Ask::Page(-1)]), ["2026-11-25", "2026-10-26"]);
    assert_eq!(after(&[Ask::Page(1)]), ["2026-11-25", "2026-11-23"]);
    assert_eq!(after(&[Ask::Page(1)]), ["2026-12-23", "2026-12-21"]);
    assert_eq!(after(&[Ask::Page(-1)]), ["2026-12-23", "2026-11-23"]);
    // the wheel goes by one
    assert_eq!(after(&[Ask::Scroll(0.6)]), ["2026-12-23", "2026-11-23"]);
    assert_eq!(after(&[Ask::Scroll(0.6)]), ["2026-12-23", "2026-11-30"]);
    // before the first ride there is nothing, and that is said
    assert_eq!(after(&[Ask::Weeks(-90)]), ["2026-10-05", "2026-10-05"]);
    assert_eq!(after(&[Ask::Days(-1), Ask::Page(-1)]), ["2026-10-05"; 2]);
    assert_eq!(after(&[Ask::Pick(8)]), ["2026-10-13", "2026-10-05"]);
    assert!(page.is_first(&diary));
    page.ask(Ask::Scroll(1.), &mut diary, FTP);
    assert!(!page.is_first(&diary));
}

#[test]
fn enter_leads_to_what_is_on_the_day() {
    let (mut page, mut diary, _store) = calendar("door", true);
    let mut on = |date: &str| {
        let days = (day(date) - page.chosen).num_days() as i32;
        page.ask(Ask::Weeks(days.div_euclid(7)), &mut diary, FTP);
        for _ in 0..days.rem_euclid(7) {
            page.ask(Ask::Days(1), &mut diary, FTP);
        }
        assert_eq!(page.chosen, day(date));
        page.ask(Ask::Enter, &mut diary, FTP)
    };
    let looks =
        |own: Option<Door>, date: &str| matches!(own, Some(Door::Library(own)) if own == day(date));
    assert!(
        matches!(on("2026-12-22"), Some(Door::Ride(own)) if own.past.name == "Endurance 60 min")
    );
    assert!(looks(on("2026-12-26"), "2026-12-26"));
    // an empty day to come, and one that is over
    assert!(looks(on("2026-12-25"), "2026-12-25"));
    assert!(on("2026-12-09").is_none());
    // a second click is Enter
    page.ask(Ask::Today, &mut diary, FTP);
    let place = (day("2026-12-23") - page.from).num_days() as usize;
    let own = page.ask(Ask::Pick(place), &mut diary, FTP);
    assert!(matches!(own, Some(Door::Ride(_))));
}

#[test]
fn what_is_taken_away_can_be_put_back_until_another_day_is_chosen() {
    let (mut page, mut diary, store) = calendar("undo", true);
    let kept = || store.schedule().unwrap().get(day("2026-12-26")).is_some();
    page.ask(Ask::Remove, &mut diary, FTP);
    assert!(page.can_undo() && !kept() && diary.on(page.chosen, FTP).is_empty());
    page.ask(Ask::Remove, &mut diary, FTP);
    assert!(!page.can_undo() && kept());
    page.ask(Ask::Remove, &mut diary, FTP);
    page.ask(Ask::Days(-1), &mut diary, FTP);
    page.ask(Ask::Days(1), &mut diary, FTP);
    assert!(!page.can_undo() && !kept());
    // a ride is not taken away
    page.ask(Ask::Today, &mut diary, FTP);
    page.ask(Ask::Remove, &mut diary, FTP);
    assert!(!page.can_undo() && diary.on(page.chosen, FTP).len() == 1);
}

/// A ride of some minutes at 200 watts, begun at this hour.
fn add(store: &Store, date: &str, hour: u8, minutes: u32) {
    let workout = &open_library_workouts()[0].workout;
    let mut session = Session::starting(
        format!("{hour:08}-0000-4000-8000-000000000000"),
        workout,
        Scaling::new(FTP),
        Source::Simulator,
        Setup::default(),
    );
    session.set_start_time(&StartTime {
        started_at: format!("{date}T{hour:02}:00:00Z"),
        date: date.into(),
        weekday: 3,
        local_hour: hour,
    });
    let row = |t_s| Sample {
        t_s,
        power_w: Some(200),
        ..Sample::default()
    };
    let rows: Vec<_> = (0..60 * minutes).map(row).collect();
    let mut totals = SessionTotals::for_ftp(FTP);
    rows.iter().for_each(|row| totals.push_sample(row));
    totals.finish(&mut session, EndReason::StoppedEarly, false);
    store.add_session(&session, &rows, &[]).unwrap();
}

#[test]
fn the_rides_of_a_day_come_one_after_the_other() {
    let (_, _, store) = calendar("two", false);
    add(&store, "2026-12-22", 7, 5);
    add(&store, "2026-12-22", 18, 9);
    let mut diary = Diary::new(Some(store.clone()), Some(day("2026-12-23")));
    let mut page = Page::default();
    page.open(&mut diary, FTP);
    // nothing is planned, and before the first ride nothing lies behind
    assert_eq!(
        [page.chosen, page.from],
        ["2026-12-23", "2026-12-21"].map(day)
    );
    let minutes = |page: &Page, diary: &mut Diary| {
        let entries = diary.on(page.chosen, FTP);
        let Some(Entry::Ridden(ride)) = entries.get(page.place) else {
            return 0;
        };
        ride.past.riding_s / 60
    };
    let mut seen = Vec::new();
    for by in [-1, -1, -1, 1, 1, 1] {
        page.ask(Ask::Days(by), &mut diary, FTP);
        seen.push(minutes(&page, &mut diary));
    }
    assert_eq!(seen, [9, 5, 0, 5, 9, 0]);
    // a click takes the first, one more the next, and after the last comes the first again; none of them leads away
    for expected in [5, 9, 5] {
        assert!(page.ask(Ask::Pick(1), &mut diary, FTP).is_none());
        assert_eq!(minutes(&page, &mut diary), expected);
    }
    page.ask(Ask::Pick(1), &mut diary, FTP);
    let own = page.ask(Ask::Enter, &mut diary, FTP);
    assert!(matches!(own, Some(Door::Ride(own)) if own.past.riding_s == 9 * 60));
    // the date says how many there are
    let entries = diary.on(page.chosen, FTP);
    assert_eq!(beside(&entries, 9000), "2 rides");
    assert_eq!(beside(&entries[..1], 9000), "2:30 h");
    assert_eq!(beside(&entries[..1], 7200), "");
    let planned = Entry::Planned(Rc::new(offer(3)));
    assert_eq!(beside(&[entries[0].clone(), planned], 3600), "2");
}

#[test]
fn what_was_missed_can_be_put_on_today() {
    let (mut page, mut diary, store) = calendar("missed", true);
    let (missed, today) = (day("2026-12-11"), day("2026-12-23"));
    let kept = |day| store.schedule().unwrap().get(day).cloned();
    let lost = kept(missed).unwrap();
    // something else is on today already, beside what was ridden
    diary.put_offer(today, &offer(3));
    let other = kept(today).unwrap();
    let replaced = |page: &Page, diary: &mut Diary| {
        let entries = diary.on(page.chosen, FTP);
        page.replaces(&entries, diary, FTP)
    };
    assert_eq!(replaced(&page, &mut diary), None);
    page.ask(Ask::Weeks(-2), &mut diary, FTP);
    page.ask(Ask::Days(-1), &mut diary, FTP);
    assert_eq!(page.chosen, missed);
    // it is said what would go from today, and nothing if only a ride is there
    let name = offer(3).name.to_string();
    assert_eq!(replaced(&page, &mut diary), Some(name));
    diary.put(today, None);
    assert_eq!(diary.on(today, FTP).len(), 1);
    assert_eq!(replaced(&page, &mut diary), None);
    diary.put(today, Some(other.clone()));
    // a second click changes no plan
    let place = (missed - page.from).num_days() as usize;
    assert!(page.ask(Ask::Pick(place), &mut diary, FTP).is_none());
    assert_eq!(kept(missed).as_ref(), Some(&lost));
    page.ask(Ask::Enter, &mut diary, FTP);
    assert_eq!((page.chosen, page.place), (today, 1));
    assert_eq!((kept(missed), kept(today)), (None, Some(lost.clone())));
    // and both days can be as they were
    assert!(page.can_undo());
    page.ask(Ask::Remove, &mut diary, FTP);
    assert_eq!(page.chosen, missed);
    assert_eq!((kept(missed), kept(today)), (Some(lost), Some(other)));
    assert!(!page.can_undo());
    // it can still be taken away alone
    page.ask(Ask::Remove, &mut diary, FTP);
    assert!(kept(missed).is_none() && page.can_undo());
}

#[test]
fn a_date_says_its_month_and_its_year_where_they_begin() {
    let today = day("2026-12-23");
    let of = |text: &str, first: bool| date(day(text), first, today);
    assert_eq!(
        [of("2026-12-23", false), of("2026-12-01", false)],
        ["23", "1 Dec"]
    );
    assert_eq!(of("2026-11-30", true), "30 Nov");
    assert_eq!(of("2027-01-01", false), "1 Jan 2027");
    // a page that begins in another year
    assert_eq!(
        [of("2027-01-18", true), of("2027-02-01", false)],
        ["18 Jan 2027", "1 Feb"]
    );
    assert_eq!(of("2026-01-01", false), "1 Jan 2026");
    // on every day there is room in its cell for what can stand after it, and for the ring of today
    let width = |text: &str| crate::ink::width(text, true) * 20.;
    for own in day("2026-12-01").iter_days().take(800) {
        for beside in ["10 rides", "3:30 h"] {
            let monday = own.weekday() == Weekday::Mon;
            let first = [today, own].map(|today| width(&date(own, monday, today)));
            let after = 8. + width("\u{b7}") + 8. + width(beside);
            let widest = first[0].max(first[1] + 16. + 8.) + after;
            assert!(widest <= 200., "{own}, {beside}: {widest}");
        }
    }
}

#[test]
fn an_empty_calendar_begins_with_this_week() {
    let (mut page, mut diary, _store) = calendar("empty", false);
    let after = after(&mut page, &mut diary, &[Ask::Weeks(-1)]);
    assert_eq!(after, ["2026-12-21", "2026-12-21"]);
    let offer = offer(3);
    diary.put_offer(day("2026-12-30"), &offer);
    page.open(&mut diary, FTP);
    assert_eq!(page.chosen, day("2026-12-30"));
    let entries = diary.on(page.chosen, FTP);
    assert!(matches!(&entries[..], [Entry::Planned(own)] if own.name == offer.name));
}

#[test]
fn there_is_room_for_the_name_of_what_is_replaced() {
    // the longest date, and the row as `ui/layout.slint` has it
    let said = ["Wed 30 Sep", "not ridden"];
    let row = |name: &str| replaces(name, &said, 964., [28., 14.]);
    for own in open_library_workouts() {
        let name = Offer::new(&own.workout, Scaling::new(FTP), "").name;
        assert_eq!(row(&name.to_string()), format!("replaces {name}"));
    }
    let own = row(&"A long name of a file ".repeat(9));
    assert!(own.ends_with('\u{2026}'), "{own}");
    let gaps = 2. * (2. * 14. + crate::ink::width("\u{b7}", false) * 28.);
    let texts = said.into_iter().chain([own.as_str()]);
    let ink: f32 = texts.map(|own| crate::ink::width(own, false) * 28.).sum();
    assert!(ink + gaps <= 964., "{own}");
}
