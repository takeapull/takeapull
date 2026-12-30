//! What the screen says in words and figures.
use crate::{
    feed::{Step, Tick},
    ink, ui,
};
use chrono::NaiveDate;
use slint::SharedString;

const HOUR: u32 = 3600;

/// What a figure is without a reading.
pub const NOTHING: &str = "\u{2013} \u{2013}";

pub fn number(value: f64) -> SharedString {
    slint::format!("{}", value.max(0.).round())
}

/// A time and its unit: minutes and seconds have none, hours and minutes do.
pub fn clock(seconds: u32) -> (SharedString, SharedString) {
    let [great, small] = if seconds < HOUR {
        [seconds / 60, seconds % 60]
    } else {
        [seconds / HOUR, seconds % HOUR / 60]
    };
    let unit = if seconds < HOUR { "" } else { "h" };
    (slint::format!("{great}:{small:02}"), unit.into())
}

/// What stands before the time for which a sensor has been silent.
pub const SILENT: &str = "No signal";

/// That time: `0:23`, or in whole minutes where the room for both of them is less than that. `room`: in sizes of the text.
pub fn silent_for(seconds: u32, room: f32) -> SharedString {
    let exact = time_of(seconds, seconds);
    let words = ink::width(SILENT, false) + ink::width(&exact, true);
    if words <= room {
        exact.into()
    } else {
        slint::format!("{} min", seconds / 60)
    }
}

/// A time in a workout, to the second. Hours have their place when the whole workout is longer than one.
pub fn time_of(seconds: u32, whole: u32) -> String {
    let (minutes, rest) = (seconds / 60, seconds % 60);
    if whole > 3600 {
        format!("{}:{:02}:{rest:02}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}:{rest:02}")
    }
}

/// How long a ride is by now. An hour has its place from its first second on.
fn by_now(seconds: u32) -> String {
    time_of(seconds, seconds + 1)
}

/// A length of more than two hours: `3 h` or `2:30 h`.
pub fn hours(seconds: u32) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours}:{minutes:02} h"),
    }
}

/// `Sat 26 Dec`.
pub fn day_name(day: NaiveDate) -> String {
    day.format("%a %-d %b").to_string()
}

/// What a day is called in a sentence: `today`, `Saturday` or, if that could be another week, `2 Jan`. One that is so far
/// away that nobody would guess the year has that too.
pub fn day_near(day: NaiveDate, today: NaiveDate) -> String {
    let form = match (day - today).num_days().abs() {
        0 => return "today".into(),
        1..=6 => "%A",
        7..=300 => "%-d %b",
        _ => "%-d %b %Y",
    };
    day.format(form).to_string()
}

/// A value with so many places, or a dash.
pub fn figure(value: Option<f64>, places: usize) -> SharedString {
    value.map_or("\u{2013}".into(), |own| slint::format!("{own:.places$}"))
}

/// A number of the ride with its name and its unit. Without a value it has none.
pub fn told(name: &str, value: Option<f64>, places: usize, unit: &str) -> ui::Told {
    ui::Told {
        name: name.into(),
        text: figure(value, places),
        unit: if value.is_some() {
            unit.into()
        } else {
            SharedString::new()
        },
    }
}

/// How the workout is called on a pause, and the ride so far.
pub fn so_far(pause: &ui::Pause<'_>, tick: &Tick, name: String) {
    pause.set_name(name.into());
    let whole = tick.plan.duration_s();
    let ridden = tick.ridden.len() as u32;
    pause.set_ridden(time_of(ridden, whole).into());
    pause.set_whole(time_of(whole, whole).into());
    pause.set_scale(slint::format!("{}", tick.scale));
    let totals = tick.totals;
    pause.set_weighted(told("Weighted", totals.weighted_w, 0, "W"));
    pause.set_intensity(told("Intensity", totals.intensity, 2, ""));
    pause.set_work(told("Work", Some(totals.work_kj), 0, "kJ"));
    pause.set_load(told("Load", totals.load, 0, ""));
}

/// Tells the screen what is asked, for how long still, and what comes next.
pub fn say(screen: &ui::Riding<'_>, tick: &Tick) {
    screen.set_step(tick.label.as_ref().into());
    let (name, watts) = match tick.target_w {
        None => ("Average", tick.average_w),
        target => ("Target", target),
    };
    screen.set_target_name(name.into());
    // before the first second of a step without a target there is no mean
    screen.set_target(watts.map_or(NOTHING.into(), number));
    let (time, unit) = clock(tick.step.map_or(0, |step| step.remaining_s));
    screen.set_time(time);
    screen.set_time_unit(unit);
    screen.set_ridden(by_now(tick.ridden.len() as u32).into());
    screen.set_work(figure(Some(tick.totals.work_kj), 0));
    let (power, unit, time) = next(tick.next);
    screen.set_next_power(power);
    screen.set_next_unit(unit);
    screen.set_next_time(time);
}

/// Power, its unit and the duration of the next step. Neither an end nor a step without a target has a unit.
fn next(step: Option<Step>) -> (SharedString, SharedString, SharedString) {
    let Some(step) = step else {
        return ("End".into(), SharedString::new(), SharedString::new());
    };
    let (time, unit) = clock(step.duration_s);
    let time = if unit.is_empty() {
        time
    } else {
        slint::format!("{time} {unit}")
    };
    match step.start_w {
        Some(watts) => (number(watts), "W".into(), time),
        None => ("Free".into(), SharedString::new(), time),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ride_has_an_hour_from_its_first_second_on() {
        let own = [0, 9, 1040, 3599, 3600, 7325].map(by_now);
        assert_eq!(
            own,
            ["0:00", "0:09", "17:20", "59:59", "1:00:00", "2:02:05"]
        );
    }

    #[test]
    fn a_pause_tells_the_time_to_the_second() {
        assert_eq!(time_of(1943, 3600), "32:23");
        assert_eq!(time_of(3600, 3600), "60:00");
        assert_eq!(
            [0, 7651].map(|own| time_of(own, 10800)),
            ["0:00:00", "2:07:31"]
        );
    }

    #[test]
    fn a_silent_sensor_says_for_how_long_in_the_room_of_its_trace() {
        // 192 pixels, without the space between the two
        let room = (192. - 8.) / 28.;
        for (seconds, own) in [
            (5, "0:05"),
            (23, "0:23"),
            (599, "9:59"),
            (4320, "72 min"),
            (11000, "183 min"),
        ] {
            let said = silent_for(seconds, room);
            assert_eq!(said, own);
            // three digits go a little beyond it, and still end 8 pixels before the wire
            let room = if seconds < 6000 {
                room
            } else {
                room + 12. / 28.
            };
            assert!(ink::width(SILENT, false) + ink::width(&said, true) <= room);
        }
    }

    #[test]
    fn a_day_has_the_shortest_name_that_says_which() {
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        let today = day("2026-12-23");
        for (own, name) in [
            ("2026-12-23", "today"),
            ("2026-12-26", "Saturday"),
            ("2026-12-29", "Tuesday"),
            ("2026-12-30", "30 Dec"),
            ("2027-01-02", "2 Jan"),
            ("2026-12-17", "Thursday"),
            ("2026-12-16", "16 Dec"),
            ("2025-11-03", "3 Nov 2025"),
        ] {
            assert_eq!(day_near(day(own), today), name);
        }
        assert_eq!(day_name(today), "Wed 23 Dec");
        assert_eq!([7200, 9000].map(hours), ["2 h", "2:30 h"]);
    }

    #[test]
    fn a_time_of_an_hour_says_so() {
        let own = |seconds| {
            let (text, unit) = clock(seconds);
            format!("{text}{unit}")
        };
        for (seconds, text) in [
            (0, "0:00"),
            (97, "1:37"),
            (599, "9:59"),
            (754, "12:34"),
            (3599, "59:59"),
            (3600, "1:00h"),
            (7650, "2:07h"),
        ] {
            assert_eq!(own(seconds), text);
        }
    }

    #[test]
    fn the_next_step_is_said_with_what_it_has() {
        let step = |start_w| Step {
            begins_s: 0,
            duration_s: 600,
            remaining_s: 600,
            start_w,
            end_w: start_w,
        };
        let own = |step| {
            let (power, unit, time) = next(step);
            [power, unit, time].map(|own| own.to_string())
        };
        assert_eq!(own(Some(step(Some(284.4)))), ["284", "W", "10:00"]);
        assert_eq!(own(Some(step(None))), ["Free", "", "10:00"]);
        assert_eq!(own(None), ["End", "", ""]);
    }
}
