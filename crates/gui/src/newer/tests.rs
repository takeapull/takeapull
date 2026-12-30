//! When somebody is asked, and what is said of the answer. Whoever answers here is made up.
use super::*;
use crate::scratch::store;
use std::{
    fs,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// Somebody who answers what he is told, and writes down when he was asked.
#[derive(Default)]
struct Someone {
    says: Mutex<Option<&'static str>>,
    /// What was in the file each time.
    noted: Mutex<Vec<Newer>>,
    /// He does not answer until he is stopped.
    hangs: AtomicBool,
    stopped: AtomicBool,
}

impl Someone {
    fn says(&self, version: Option<&'static str>) {
        *self.says.lock().unwrap() = version;
    }

    fn count(&self) -> usize {
        self.noted.lock().unwrap().len()
    }
}

/// The app is opened on these files.
fn open(store: &Store, someone: &Arc<Someone>) -> News {
    let mut news = News::new(Some(store));
    let (store, someone) = (store.clone(), someone.clone());
    news.asks = Some(Arc::new(move |stop: &Stop| {
        someone.noted.lock().unwrap().push(store.newer().unwrap());
        while someone.hangs.load(Ordering::Relaxed) && !stop.is_stopped() {
            thread::sleep(Duration::from_millis(1));
        }
        someone.stopped.store(stop.is_stopped(), Ordering::Relaxed);
        let says = *someone.says.lock().unwrap();
        says?.parse().ok()
    }));
    news.want(Some(true));
    news
}

fn at(hours: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_798_000_000, 0).unwrap() + TimeDelta::hours(hours)
}

/// So many seconds go by, some hours after the beginning of all.
fn go_on(news: &mut News, seconds: f64, quiet: bool, hours: i64) {
    for _ in 0..(4. * seconds) as u32 {
        news.go_on_at(0.25, quiet, || at(hours));
    }
}

/// Everything that was begun comes to its end.
fn settle(news: &mut News) {
    let is_over = |own: &News| own.busy.is_none() && !own.unkept;
    while !is_over(news) {
        thread::sleep(Duration::from_millis(1));
        news.hear();
        news.keep();
    }
}

/// Half a minute on a quiet screen, and what comes of it.
fn wait(news: &mut News, hours: i64) {
    go_on(news, 30., true, hours);
    settle(news);
}

#[test]
fn it_asks_once_a_day_whatever_comes_of_it() {
    let (store, someone) = (store("daily"), Arc::new(Someone::default()));
    let mut news = open(&store, &someone);
    // not at once
    go_on(&mut news, AFTER - 1., true, 0);
    assert!(news.under_way.is_none() && news.busy.is_none());
    // he has no answer, and is not asked again before the next day, not even by an app that is opened anew
    wait(&mut news, 0);
    assert_eq!(someone.count(), 1);
    wait(&mut news, 23);
    let mut news = open(&store, &someone);
    wait(&mut news, 23);
    assert_eq!((someone.count(), news.version()), (1, None));
    someone.says(Some("9.2.0"));
    wait(&mut news, 24);
    assert_eq!(someone.count(), 2);
    assert_eq!(news.version().as_deref(), Some("9.2.0"));
    // the day was in the file before anybody was asked
    let days = someone.noted.lock().unwrap();
    let days: Vec<_> = days.iter().map(|own| own.looked_at).collect();
    assert_eq!(days, [Some(at(0)), Some(at(24))]);
    // whoever opens the app later on that day knows it without asking
    assert_eq!(open(&store, &someone).version().as_deref(), Some("9.2.0"));
}

#[test]
fn it_never_asks_on_a_ride_and_what_is_under_way_ends_with_start() {
    let (store, someone) = (store("riding"), Arc::new(Someone::default()));
    let mut news = open(&store, &someone);
    go_on(&mut news, AFTER - 1., true, 0);
    go_on(&mut news, 3600., false, 0);
    // after the ride it is a while again
    go_on(&mut news, AFTER - 1., true, 0);
    assert!(news.busy.is_none() && someone.count() == 0);
    someone.says(Some("9.2.0"));
    someone.hangs.store(true, Ordering::Relaxed);
    go_on(&mut news, 2., true, 0);
    while someone.count() == 0 {
        thread::sleep(Duration::from_millis(1));
    }
    go_on(&mut news, 0.25, false, 0);
    assert!(news.under_way.is_none());
    settle(&mut news);
    assert!(someone.stopped.load(Ordering::Relaxed));
    // that was the look of the day, and nobody hears what he says after it
    wait(&mut news, 1);
    assert_eq!((someone.count(), news.version()), (1, None));
}

#[test]
fn it_asks_nobody_who_was_switched_off_or_where_nothing_can_be_noted() {
    let (store, someone) = (store("off"), Arc::new(Someone::default()));
    let mut news = open(&store, &someone);
    news.want(Some(false));
    wait(&mut news, 0);
    assert!(someone.count() == 0 && !store.newer_path().exists());
    // switched off while it asks
    news.want(Some(true));
    someone.hangs.store(true, Ordering::Relaxed);
    go_on(&mut news, AFTER, true, 0);
    news.want(Some(false));
    settle(&mut news);
    assert!(someone.stopped.load(Ordering::Relaxed) || someone.count() == 0);
    let asked = someone.count();
    // a file that cannot be written, and none
    fs::remove_file(store.newer_path()).unwrap();
    fs::create_dir(store.newer_path()).unwrap();
    let mut news = open(&store, &someone);
    for hours in [48, 49, 96] {
        wait(&mut news, hours);
    }
    news.store = None;
    wait(&mut news, 200);
    // a picture, a test and the simulator have nobody to ask
    fs::remove_dir(store.newer_path()).unwrap();
    let mut news = News::new(Some(&store));
    news.want(Some(true));
    wait(&mut news, 300);
    assert!(someone.count() == asked && !store.newer_path().exists());
}

#[test]
fn it_asks_nobody_before_the_rider_has_said_that_it_may() {
    let (store, someone) = (store("undecided"), Arc::new(Someone::default()));
    let mut news = open(&store, &someone);
    news.want(None);
    for hours in [0, 24, 48, 480] {
        wait(&mut news, hours);
    }
    assert!(someone.count() == 0 && !store.newer_path().exists());
    // a while after the answer, and not at once
    news.want(Some(true));
    go_on(&mut news, AFTER - 1., true, 480);
    assert!(news.busy.is_none());
    wait(&mut news, 480);
    assert_eq!(someone.count(), 1);
}

#[test]
fn a_clock_that_was_wrong_costs_a_day_at_most() {
    let (store, someone) = (store("clock"), Arc::new(Someone::default()));
    let mut news = open(&store, &someone);
    wait(&mut news, 90_000);
    for hours in [0, 1, 23] {
        wait(&mut news, hours);
        assert_eq!(someone.count(), 1);
    }
    let mut news = open(&store, &someone);
    wait(&mut news, 24);
    assert_eq!(someone.count(), 2);
}

#[test]
fn a_version_is_open_until_somebody_answers_to_it() {
    let (store, someone) = (store("answered"), Arc::new(Someone::default()));
    let mut news = open(&store, &someone);
    // there is nothing to answer to
    news.answer();
    assert!(!news.is_open() && !news.unkept);
    someone.says(Some("9.2.0"));
    wait(&mut news, 0);
    let is = |news: &News| (news.version().is_some(), news.is_open());
    assert_eq!(is(&news), (true, true));
    // not by being seen, on whatever day and after whatever start
    let mut news = open(&store, &someone);
    wait(&mut news, 24);
    assert_eq!(is(&news), (true, true));
    assert_eq!(store.newer().unwrap().told, None);
    news.answer();
    settle(&mut news);
    assert_eq!(is(&news), (true, false));
    assert_eq!(store.newer().unwrap().told.as_deref(), Some("9.2.0"));
    // the same version again is no news, and the next one is
    let mut news = open(&store, &someone);
    wait(&mut news, 48);
    assert_eq!(is(&news), (true, false));
    someone.says(Some("9.3.0"));
    wait(&mut news, 72);
    assert_eq!(is(&news), (true, true));
    // whoever wants to hear nothing sees nothing, also of what is known
    news.want(Some(false));
    assert_eq!(is(&news), (false, false));
    news.want(None);
    assert_eq!(is(&news), (false, false));
    news.want(Some(true));
    // no answer changes nothing, and a version that was taken back is gone
    someone.says(None);
    wait(&mut news, 96);
    assert_eq!(news.version().as_deref(), Some("9.3.0"));
    assert!(news.is_open());
    someone.says(Some(env!("CARGO_PKG_VERSION")));
    wait(&mut news, 120);
    assert_eq!(is(&news), (false, false));
}
