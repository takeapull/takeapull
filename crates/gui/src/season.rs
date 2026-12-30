//! Twelve weeks that nobody rode, for pictures of the screens that look back and ahead.
//!
//! The rides come from the same [`Script`] as the ride on the screen and are stored as those of a simulator. There is what a
//! season has: an easy week, a week that was lost, days on which nothing came of the plan, and a workout that went wrong.
use crate::{
    diary::monday,
    feed::{Command, event::Event as Trouble, legs::noise, script, script::Script},
};
use anyhow::{Result, ensure};
use chrono::{Datelike, Days, NaiveDate};
use takeapull_core::{
    session::{EndReason, Event, Session, SessionTotals, Setup, Source, StartTime, StopReason},
    workout::Scaling,
};
use takeapull_store::{Schedule, Scheduled, Store, SurveyPost, write_survey};

/// The weeks from Monday to Sunday. `!` was planned and not ridden, `*` went wrong, and what comes after today is planned.
const WEEKS: [&str; 13] = [
    ".   TE  .   E60 .   E90 R30",
    ".   TE  R30 SS  .   E2H E60",
    ".   SS  .   TE  .   E2H E60!",
    ".   E60 .   .   .   E90 .",
    ".   SS  R30 T2  .   E2H E60",
    ".   T2  .   SS  R30 E2H E90",
    ".   T3! .   SS! .   .   R30",
    ".   E60 .   SS  .   E90 E60",
    ".   T3  R30 SS  .   E2H E60",
    ".   T2  .   VO* R30! E90 E60!",
    ".   SS  R30 TE  .   E2H .",
    ".   E60 T3  .   .   E2H R30",
    ".   VO  .   SS  .   E90 .",
];
/// Of these weeks this many are before the one that is under way.
const BEFORE: u64 = 11;
/// What each is called above, its key in the library, and how hard it is said to have been.
const WORKOUTS: [(&str, &str, u8); 9] = [
    ("R30", "rc-idle-30-20", 2),
    ("E60", "en-hold-60-45", 3),
    ("E90", "en-hold-90-75", 4),
    ("E2H", "en-hold-120-105", 5),
    ("TE", "tp-pull-60-2x20", 6),
    ("SS", "sw-delta-60-3x9", 6),
    ("T2", "th-launch-45-2x9", 7),
    ("T3", "th-delta-60-3x9", 7),
    ("VO", "vo-pull-45-5x3", 9),
];
/// Threshold power in watts before and after a week of the season.
const FTP: [u32; 2] = [262, 270];
const RAISED: u64 = 8;
/// By how many beats the heart is faster than at the end, week by week.
const BEATS: [f64; 13] = [
    9.5, 9.9, 8.3, 8.9, 6.6, 5.0, 8.2, 6.1, 3.6, 2.6, 1.2, 0., 0.,
];
/// The fourth effort falls apart, the rest is ridden at 90 per cent, and the fifth is not ridden to its end.
const FALLS: (f64, f64) = (1935., 1960.);
const STOPS: f64 = 2260.;

/// Fills a store without rides with a season that is under way on this day.
pub fn fill(store: &Store, today: NaiveDate) -> Result<()> {
    ensure!(
        store.session_dirs()?.is_empty(),
        "there are rides in {} already",
        store.root().display()
    );
    let library = takeapull_store::open_library_workouts();
    let first = monday(today) - Days::new(7 * BEFORE);
    let mut schedule = Schedule::default();
    for (week, days) in (0..).zip(WEEKS) {
        for (weekday, word) in (0..).zip(days.split_whitespace()) {
            let day = first + Days::new(7 * week + weekday);
            let name = word.trim_end_matches(['!', '*']);
            let Some(&(_, key, effort)) = WORKOUTS.iter().find(|own| own.0 == name) else {
                continue;
            };
            if day > today || word.ends_with('!') {
                let own = library.iter().find(|own| own.key == key);
                schedule.set(day, own.map(Scheduled::new));
            } else {
                let ftp = FTP[usize::from(week >= RAISED)];
                ride(store, day, week, key, effort, ftp, word.ends_with('*'))?;
            }
        }
    }
    store.save_schedule(&schedule)?;
    store.update_settings(|own| {
        (own.ftp_w, own.max_hr_bpm, own.title_seen) = (Some(FTP[1]), Some(186), true);
    })?;
    Ok(())
}

fn ride(
    store: &Store,
    day: NaiveDate,
    week: u64,
    key: &str,
    effort: u8,
    ftp: u32,
    wrong: bool,
) -> Result<()> {
    let workout = script::workout(key)?;
    let duration = f64::from(workout.duration_s());
    let mut troubles = Vec::new();
    if wrong {
        troubles.push(Trouble::Off(0.65, FALLS.0..FALLS.1));
    }
    let mut script = Script::new(workout, Vec::new(), None, troubles);
    script.measure_by(ftp);
    if wrong {
        script.command(Command::Scale(-10), FALLS.1);
    }
    let mut samples = script.recorded(if wrong { STOPS } else { duration });
    let number = day.num_days_from_ce();
    let beats = BEATS[week as usize] + 1.7 * noise(9, number.into());
    for sample in &mut samples {
        // the strap had no battery on the day on which the rest went wrong too
        sample.hr_bpm = sample
            .hr_bpm
            .filter(|_| !wrong)
            .map(|bpm| (f64::from(bpm) + beats).round() as u16);
    }

    let mut session = Session::starting(
        format!("5ea50000-0000-4000-8000-{number:012}"),
        script.workout(),
        Scaling::new(ftp),
        Source::Simulator,
        Setup::default(),
    );
    session.set_start_time(&StartTime {
        started_at: format!("{day}T17:00:00Z"),
        date: day.to_string(),
        weekday: day.weekday().number_from_monday() as u8,
        local_hour: 18,
    });
    let reason = match wrong {
        true => EndReason::StoppedEarly,
        false => EndReason::Completed,
    };
    let mut events = Vec::new();
    if wrong {
        events.push(Event::intensity_change(FALLS.1 as u32, 100, 90));
    }
    events.push(Event::stop(samples.len() as u32, reason));
    let mut totals = SessionTotals::for_ftp(ftp);
    samples.iter().for_each(|own| totals.push_sample(own));
    events.iter().for_each(|own| totals.push_event(own));
    totals.finish(&mut session, reason, !wrong);
    let dir = store.add_session(&session, &samples, &events)?;
    let mut survey = SurveyPost::default();
    survey.say_rpe(Some(effort), &format!("{day}T19:05:00Z"));
    if wrong {
        survey.say_stop_reason(Some(StopReason::TooHard), &format!("{day}T19:05:00Z"));
    }
    write_survey(&dir, &survey)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        diary::{Diary, Entry},
        scratch,
    };
    use takeapull_core::session::Held;

    #[test]
    fn a_season_is_rides_and_a_plan() {
        let store = scratch::store("season");
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        let today = day("2026-12-23");
        fill(&store, today).unwrap();
        assert!(fill(&store, today).is_err());
        assert_eq!(store.session_dirs().unwrap().len(), 43);

        let mut diary = Diary::new(Some(store.clone()), Some(today));
        assert_eq!(diary.first_day(), Some(day("2026-10-06")));
        let next = diary.next(270).unwrap();
        assert_eq!(next.0, day("2026-12-26"));
        assert_eq!(next.1.name.to_string(), "Endurance 2 h");
        assert!(matches!(
            diary.on(day("2026-12-11"), 270)[..],
            [Entry::Planned(_)]
        ));
        assert!(diary.on(day("2026-12-09"), 270).is_empty());
        // the one that went wrong
        let own = diary.on(day("2026-12-10"), 270);
        let [Entry::Ridden(ride)] = &own[..] else {
            panic!("{own:?}");
        };
        let past = &ride.past;
        assert_eq!((past.ended_s, past.heart_mean), (Some(2260), None));
        assert_eq!(past.held, Some(Held::Sets { held: 3, of: 5 }));
        assert_eq!(ride.survey().rpe, Some(9));
        // what was asked after the fall was less
        let hardest = |from: usize| {
            let steps = past.plan.steps[from..].iter().filter_map(|own| own.power);
            steps.flatten().fold(0., f32::max)
        };
        assert!((hardest(6) - 1.13).abs() < 1e-3);
        assert!((hardest(past.plan.steps.len() - 3) - 1.017).abs() < 1e-3);
    }
}
