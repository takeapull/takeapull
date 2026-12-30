use super::{
    Ask, OPENS_AT, Progress, ProgressPlaces, Told,
    show::{clear_of, said_of_best, said_of_heart, until},
    steady::{Mean, Steady},
    times,
};
use crate::{
    diary::Diary,
    places::{Box, Fit},
    scratch, season,
};
use chrono::NaiveDate;
use glam::vec2;

const FTP: u32 = 270;
const BEST: Box = Box {
    x: 44.,
    y: 432.,
    width: 732.,
    height: 392.,
};

fn progress(told: Told) -> Progress {
    Progress {
        places: ProgressPlaces {
            best: BEST,
            heart: Box { x: 824., ..BEST },
            middle: 590.,
            watt: 1.12,
            beat: 16.,
            beats_most: 150.,
            small: 20.,
            line: vec2(5., 16.),
            dot: vec2(8., 3.),
            ring: 14.,
        },
        at: OPENS_AT,
        told: Some(told),
        shown: None,
    }
}

/// These weeks and those before them, each with a mean power for every time up to a longest one.
fn told(now: [u32; 2], before: [u32; 2]) -> Told {
    let curve = |[most, watts]: [u32; 2]| {
        let times = times().take_while(move |own| *own <= most);
        times.map(|own| (own, f64::from(watts))).collect()
    };
    let day = |text: &str| text.parse::<NaiveDate>().unwrap();
    Told {
        today: day("2026-12-23"),
        from: day("2026-10-05"),
        now: curve(now),
        before: curve(before),
        steady: None,
        ridden: true,
    }
}

#[test]
fn the_time_in_hand_is_one_that_was_ridden() {
    let mut own = progress(told([3600, 200], [3600, 200]));
    let mut after = |ask| {
        own.ask(ask, Fit::default());
        own.at / 60
    };
    assert_eq!(after(Ask::Go(1)), 25);
    assert_eq!(after(Ask::Go(-2)), 15);
    assert_eq!(after(Ask::Go(-99)), 1);
    assert_eq!(after(Ask::Go(99)), 60);
    // a click takes the level under it
    assert_eq!(after(Ask::Pick(0.)), 1);
    assert_eq!(after(Ask::Pick(287.)), 5);
    assert_eq!(after(Ask::Pick(732.)), 60);

    // nobody has ridden for twenty minutes yet
    let mut own = progress(told([720, 200], [0, 0]));
    assert_eq!(own.told.as_ref().unwrap().at(own.at), Some(720));
    own.ask(Ask::Go(1), Fit::default());
    assert_eq!(own.at, 720);
    own.ask(Ask::Go(-1), Fit::default());
    assert_eq!(own.at, 600);
    own.ask(Ask::Pick(700.), Fit::default());
    assert_eq!(own.at, 720);
}

#[test]
fn it_says_how_these_weeks_compare_and_no_more() {
    let said = |told: Told| {
        let shown = told.now.iter().find(|own| own.0 == 600).copied();
        let (strong, rest) = said_of_best(&told, shown);
        format!("{strong}|{rest}")
    };
    let of = |now, before| said(told([1200, now], [1200, before]));
    assert_eq!(of(241, 234), "7 more|than in the six weeks before");
    assert_eq!(of(234, 241), "7 less|than in the six weeks before");
    assert_eq!(of(234, 234), "The same|as in the six weeks before");
    let first = told([1200, 200], [300, 200]);
    assert_eq!(said(first), "|In the last six weeks");
    assert_eq!(said(told([0, 0], [1200, 200])), "|After your next ride");
    let new = Told {
        ridden: false,
        ..told([0, 0], [0, 0])
    };
    assert_eq!(said(new), "|After your first ride");
}

#[test]
fn an_older_heart_rate_says_until_when_it_is() {
    let day = |text: &str| text.parse::<NaiveDate>().unwrap();
    let mean = |i: usize| {
        let mut means = [None; 4];
        means[i] = Some(Mean::new(&[140., 141., 142.]));
        Steady {
            means,
            ..Steady::default()
        }
    };
    let told = told([3600, 200], [3600, 200]);
    assert_eq!(until(&told, &mean(2)), "until 6 Dec");
    assert_eq!(until(&told, &mean(0)), "until 25 Oct");
    assert_eq!(until(&told, &mean(3)), "");
    let told = Told {
        today: day("2027-01-20"),
        from: day("2026-11-02"),
        ..told
    };
    assert_eq!(until(&told, &mean(2)), "until 3 Jan");
    assert_eq!(until(&told, &mean(1)), "until 13 Dec 2026");
}

#[test]
fn a_season_shows_what_became_of_it() {
    let (store, today) = (scratch::store("progress"), "2026-12-23".parse().unwrap());
    let mut diary = Diary::new(Some(store.clone()), Some(today));
    let told = Told::read(&mut diary, FTP);
    assert!(!told.ridden);
    // all this was ridden while the app was open
    season::fill(&store, today).unwrap();
    let mut own = progress(told);
    own.open(&mut diary);
    assert!(own.told.is_none());
    let told = Told::read(&mut diary, FTP);
    assert_eq!(told.from.to_string(), "2026-10-05");
    // the best of these weeks is an hour at least, and the threshold power went up in them
    let best = |own: &super::Curve| own.iter().find(|own| own.0 == 1200).unwrap().1;
    assert!(told.now.len() == 17 && best(&told.now) > best(&told.before) + 5.);
    let steady: &Steady = told.steady.as_ref().unwrap();
    assert!(steady.means.iter().all(Option::is_some));
    let (strong, rest) = said_of_heart(told.from, steady);
    assert!(strong.ends_with(" fewer") && rest == "than in October");
}

#[test]
fn a_dot_that_touches_the_ring_of_now_is_not_drawn() {
    let now = vec2(1514., 673.);
    // the last three rides of the season on 23 December, and two at the edge of the ring
    let dots = [
        vec2(1480., 680.),
        vec2(1505., 684.),
        vec2(1514., 673.),
        now - vec2(17.9, 0.),
        now - vec2(18., 0.),
    ];
    let drawn = |now| clear_of(now, 18., dots.into_iter());
    assert_eq!(drawn(Some(now)), [dots[0], dots[4]]);
    // without a ring all of them are there
    assert_eq!(drawn(None), dots);
}
