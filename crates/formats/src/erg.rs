//! `.erg` and `.mrc` course files.
//!
//! Both are plain text in bracketed sections. The header holds `KEY = value`
//! lines and a column line; the data section holds one point per line, the
//! time in minutes from the start and a value:
//!
//! ```text
//! [COURSE HEADER]
//! VERSION = 2
//! UNITS = ENGLISH
//! DESCRIPTION = Three 12-minute efforts
//! FILE NAME = three-by-twelve.erg
//! FTP = 200
//! MINUTES WATTS
//! [END COURSE HEADER]
//! [COURSE DATA]
//! 0.00    100
//! 10.00   150
//! 10.00   190
//! 22.00   190
//! [END COURSE DATA]
//! ```
//!
//! - The column line `MINUTES WATTS` means absolute watts and `MINUTES
//!   PERCENT` means percent of FTP. Without one, `.erg` is watts and
//!   `.mrc` is percent.
//! - Watts in a file whose header states `FTP` are converted to percent of
//!   that FTP, so the workout scales with the rider's FTP as its author
//!   intended. Without `FTP` they stay absolute watts.
//! - Each pair of consecutive points is a step: steady when both values are
//!   equal, a ramp otherwise. Two points at the same time are a jump.
//! - Times are rounded to whole seconds point by point, so step durations
//!   add up to the time of the last point.
//! - `DESCRIPTION` is the description and `FILE NAME`, without folders and
//!   extension, the name. Other header keys and the `[COURSE TEXT]`
//!   section, which holds text events, are ignored.

use takeapull_core::workout::{Origin, Step, TargetKind, Workout, WorkoutError};

use crate::{ParseError, Size, inferred_role, non_empty, tidy};

/// Parses an `.erg` file: watts unless its header says otherwise.
pub fn parse_erg(text: &str) -> Result<Workout, ParseError> {
    parse(text, Unit::Watts, Origin::ImportedErg)
}

/// Parses an `.mrc` file: percent of FTP unless its header says otherwise.
pub fn parse_mrc(text: &str) -> Result<Workout, ParseError> {
    parse(text, Unit::Percent, Origin::ImportedMrc)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Watts,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Outside,
    Header,
    Data,
    Ignored,
}

/// A data point: line, minutes, value.
struct Point {
    line: u32,
    minutes: f64,
    value: f64,
}

fn parse(text: &str, default_unit: Unit, origin: Origin) -> Result<Workout, ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut section = Section::Outside;
    let mut saw_data = false;
    let mut unit = None;
    let mut ftp_w = None;
    let mut workout = Workout::new(origin);
    let mut points = Vec::new();

    for (index, raw) in text.lines().enumerate() {
        let line_no = u32::try_from(index + 1).unwrap_or(u32::MAX);
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(tag) = line.strip_prefix('[') {
            let Some(tag) = tag.strip_suffix(']') else {
                return Err(ParseError::line(
                    line_no,
                    format!("unclosed section tag `{line}`"),
                ));
            };
            section = match tag.trim().to_ascii_uppercase().as_str() {
                "COURSE HEADER" => Section::Header,
                "COURSE DATA" => {
                    saw_data = true;
                    Section::Data
                }
                t if t.starts_with("END ") => Section::Outside,
                _ => Section::Ignored,
            };
            continue;
        }
        match section {
            Section::Header => {
                if let Some((key, value)) = line.split_once('=') {
                    let value = value.trim();
                    match key.trim().to_ascii_uppercase().as_str() {
                        "FTP" => ftp_w = Some(positive(value, line_no, "FTP")?),
                        "DESCRIPTION" => workout.description = non_empty(value),
                        "FILE NAME" => workout.name = file_stem(value),
                        _ => {}
                    }
                } else if let Some(columns) = column_unit(line, line_no)? {
                    unit = Some(columns);
                }
            }
            Section::Data => points.push(point(line, line_no)?),
            Section::Outside | Section::Ignored => {}
        }
    }

    if !saw_data {
        return Err(ParseError::file("no [COURSE DATA] section"));
    }
    let (Some(first), true) = (points.first(), points.len() >= 2) else {
        return Err(ParseError::file("needs at least two data points"));
    };
    if first.minutes != 0.0 {
        return Err(ParseError::line(
            first.line,
            format!("data must start at minute 0, not {}", first.minutes),
        ));
    }

    let unit = unit.unwrap_or(default_unit);
    let ftp_w = ftp_w.filter(|_| unit == Unit::Watts);
    let target_kind = match (unit, ftp_w) {
        (Unit::Watts, None) => TargetKind::Watts,
        _ => TargetKind::PctFtp,
    };
    let to_target = |v: f64| ftp_w.map_or(v, |ftp| tidy(v / ftp * 100.0));

    let mut step_lines = Vec::new();
    let mut size = Size::default();
    for pair in points.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if b.minutes < a.minutes {
            return Err(ParseError::line(
                b.line,
                format!(
                    "time goes backwards: {} min after {} min",
                    b.minutes, a.minutes
                ),
            ));
        }
        let duration_s = seconds(b.minutes) - seconds(a.minutes);
        if duration_s == 0 {
            continue;
        }
        let (start, end) = (to_target(a.value), to_target(b.value));
        let role = inferred_role(target_kind, start, end);
        let step = if start == end {
            Step::steady(role, duration_s, target_kind, start)
        } else {
            Step::ramp(role, duration_s, target_kind, start, end)
        };
        size.add(1, std::slice::from_ref(&step))
            .map_err(|why| ParseError::line(b.line, why))?;
        workout.push(step);
        step_lines.push(a.line);
    }

    workout.validate().map_err(|e| match e {
        WorkoutError::Empty => ParseError::file("data points span no time"),
        WorkoutError::InvalidStep { index, problem } => {
            ParseError::line(step_lines[index], problem)
        }
    })?;
    Ok(workout)
}

/// The unit named by a column line such as `MINUTES WATTS`; `None` for a
/// line that is not a column line.
fn column_unit(line: &str, line_no: u32) -> Result<Option<Unit>, ParseError> {
    let upper = line.to_ascii_uppercase();
    let mut words = upper.split_whitespace();
    if words.next() != Some("MINUTES") {
        return Ok(None);
    }
    match words.next() {
        Some("WATTS") => Ok(Some(Unit::Watts)),
        Some("PERCENT") => Ok(Some(Unit::Percent)),
        _ => Err(ParseError::line(
            line_no,
            format!("unsupported columns `{line}`; expected MINUTES WATTS or MINUTES PERCENT"),
        )),
    }
}

fn point(line: &str, line_no: u32) -> Result<Point, ParseError> {
    let fields: Vec<&str> = line
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|f| !f.is_empty())
        .collect();
    let [minutes, value] = fields[..] else {
        return Err(ParseError::line(
            line_no,
            format!("expected minutes and a value, found `{line}`"),
        ));
    };
    Ok(Point {
        line: line_no,
        minutes: non_negative(minutes, line_no, "minutes")?,
        value: non_negative(value, line_no, "value")?,
    })
}

fn number(text: &str, line_no: u32, what: &str) -> Result<f64, ParseError> {
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| ParseError::line(line_no, format!("{what}: `{text}` is not a number")))
}

fn non_negative(text: &str, line_no: u32, what: &str) -> Result<f64, ParseError> {
    let v = number(text, line_no, what)?;
    if v < 0.0 {
        return Err(ParseError::line(
            line_no,
            format!("{what}: `{text}` is negative"),
        ));
    }
    Ok(v)
}

fn positive(text: &str, line_no: u32, what: &str) -> Result<f64, ParseError> {
    let v = number(text, line_no, what)?;
    if v <= 0.0 {
        return Err(ParseError::line(
            line_no,
            format!("{what}: `{text}` is not positive"),
        ));
    }
    Ok(v)
}

/// Whole seconds from minutes, rounded half away from zero.
fn seconds(minutes: f64) -> u32 {
    (minutes * 60.0).round() as u32
}

/// The last path component without an `.erg` or `.mrc` extension.
fn file_stem(value: &str) -> Option<String> {
    let base = value.rsplit(['/', '\\']).next().unwrap_or(value);
    let stem = match base.rsplit_once('.') {
        Some((stem, ext)) if ["erg", "mrc"].contains(&ext.to_ascii_lowercase().as_str()) => stem,
        _ => base,
    };
    non_empty(stem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Location;
    use takeapull_core::workout::{StepKind, StepRole};

    fn erg(data: &str) -> String {
        format!(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n{data}[END COURSE DATA]\n"
        )
    }

    fn err(result: Result<Workout, ParseError>) -> ParseError {
        result.expect_err("parse should fail")
    }

    #[test]
    fn points_become_steady_ramp_and_jump() {
        let w = parse_erg(&erg("0 100\n5 100\n5 200\n6.5 300\n10 0\n")).unwrap();
        assert_eq!(w.origin, Origin::ImportedErg);
        let steps: Vec<_> = w
            .steps
            .iter()
            .map(|s| {
                (
                    s.kind,
                    s.duration_s,
                    s.target_kind,
                    s.target_start,
                    s.target_end,
                )
            })
            .collect();
        assert_eq!(
            steps,
            [
                (
                    StepKind::Steady,
                    300,
                    TargetKind::Watts,
                    Some(100.0),
                    Some(100.0)
                ),
                (
                    StepKind::Ramp,
                    90,
                    TargetKind::Watts,
                    Some(200.0),
                    Some(300.0)
                ),
                (
                    StepKind::Ramp,
                    210,
                    TargetKind::Watts,
                    Some(300.0),
                    Some(0.0)
                ),
            ]
        );
        assert!(w.steps.iter().all(|s| s.role == StepRole::Work));
    }

    #[test]
    fn times_round_per_point_so_durations_add_up() {
        // 1/3 minute is 20 s; 0.3333 min is 19.998 s and rounds to 20.
        let w = parse_mrc("[COURSE DATA]\n0 50\n0.3333 50\n0.3333 90\n0.6667 90\n1 50\n").unwrap();
        let durations: Vec<_> = w.steps.iter().map(|s| s.duration_s).collect();
        assert_eq!(durations, [20, 20, 20]);
        assert_eq!(w.duration_s(), 60);
        assert_eq!(w.steps[0].role, StepRole::Recovery);
        assert_eq!(w.steps[1].role, StepRole::Work);
    }

    #[test]
    fn header_ftp_turns_watts_into_percent() {
        let text = "[COURSE HEADER]\nFTP = 250\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n0 237\n12 237\n[END COURSE DATA]\n";
        let w = parse_erg(text).unwrap();
        assert_eq!(w.steps[0].target_kind, TargetKind::PctFtp);
        assert_eq!(w.steps[0].target_start, Some(94.8));
    }

    #[test]
    fn column_line_overrides_extension() {
        let text = "[COURSE HEADER]\nMINUTES PERCENT\n[END COURSE HEADER]\n[COURSE DATA]\n0 60\n1 60\n[END COURSE DATA]\n";
        let w = parse_erg(text).unwrap();
        assert_eq!(w.steps[0].target_kind, TargetKind::PctFtp);
        assert_eq!(w.origin, Origin::ImportedErg);
        let text = text.replace("PERCENT", "WATTS");
        assert_eq!(
            parse_mrc(&text).unwrap().steps[0].target_kind,
            TargetKind::Watts
        );
        // FTP has no effect on percent data.
        let text = text.replace("MINUTES WATTS", "FTP = 300\nMINUTES PERCENT");
        assert_eq!(parse_mrc(&text).unwrap().steps[0].target_start, Some(60.0));
    }

    #[test]
    fn name_and_description_from_header() {
        let text = "\u{feff}[COURSE HEADER]\r\nDESCRIPTION = Easy spin \r\nFILE NAME = C:\\rides\\Easy Spin.ERG\r\n[END COURSE HEADER]\r\n[COURSE DATA]\r\n0\t50\r\n30\t50\r\n[END COURSE DATA]\r\n[COURSE TEXT]\r\n0\tHello there\t10\r\n[END COURSE TEXT]\r\n";
        let w = parse_mrc(text).unwrap();
        assert_eq!(w.name.as_deref(), Some("Easy Spin"));
        assert_eq!(w.description.as_deref(), Some("Easy spin"));
        assert_eq!(w.steps.len(), 1);
        assert_eq!(file_stem("a/b/c.erg").as_deref(), Some("c"));
        assert_eq!(file_stem("v1.2 tempo").as_deref(), Some("v1.2 tempo"));
        assert_eq!(file_stem(""), None);
    }

    #[test]
    fn a_course_has_a_day_and_twenty_thousand_steps_at_most() {
        let day = parse_erg(&erg("0 100\n1440 100\n")).unwrap();
        assert_eq!(day.duration_s(), crate::LONGEST_S);
        for more in ["0 100\n1440.02 100\n", "0 100\n1e300 100\n"] {
            let e = err(parse_erg(&erg(more)));
            assert_eq!(
                e.to_string(),
                "line 6: the workout gets longer than 24 hours"
            );
        }

        let every_second = |seconds: u32| {
            let points = (0..=seconds).map(|s| format!("{:.4} 100\n", f64::from(s) / 60.0));
            parse_erg(&erg(&points.collect::<String>()))
        };
        let most = every_second(crate::MOST_STEPS).unwrap();
        assert_eq!(most.steps.len(), crate::MOST_STEPS as usize);
        let e = err(every_second(crate::MOST_STEPS + 1));
        assert_eq!(e.message, "the workout gets more than 20000 steps");
    }

    #[test]
    fn errors_name_the_line() {
        let e = err(parse_erg(&erg("0 100\n5 abc\n")));
        assert_eq!(e.location, Location::Line(6));
        assert_eq!(e.to_string(), "line 6: value: `abc` is not a number");

        let e = err(parse_erg(&erg("0 100\n5 100\n4 100\n")));
        assert_eq!(
            e.to_string(),
            "line 7: time goes backwards: 4 min after 5 min"
        );

        let e = err(parse_erg(&erg("0 100 3\n5 100\n")));
        assert_eq!(
            e.to_string(),
            "line 5: expected minutes and a value, found `0 100 3`"
        );

        let e = err(parse_erg(&erg("1 100\n5 100\n")));
        assert_eq!(e.to_string(), "line 5: data must start at minute 0, not 1");

        let e = err(parse_erg(&erg("0 -5\n5 100\n")));
        assert_eq!(e.to_string(), "line 5: value: `-5` is negative");

        let e = err(parse_erg(&erg("0 100\n")));
        assert_eq!(e.to_string(), "file: needs at least two data points");

        let e = err(parse_erg(&erg("0 100\n0 200\n")));
        assert_eq!(e.to_string(), "file: data points span no time");

        let e = err(parse_erg(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n",
        ));
        assert_eq!(e.to_string(), "file: no [COURSE DATA] section");

        let e = err(parse_erg(
            "[COURSE HEADER]\nMINUTES SLOPE\n[COURSE DATA]\n0 1\n1 1\n",
        ));
        assert_eq!(e.location, Location::Line(2));

        let e = err(parse_erg(
            "[COURSE HEADER]\nFTP = zero\n[COURSE DATA]\n0 1\n1 1\n",
        ));
        assert_eq!(e.to_string(), "line 2: FTP: `zero` is not a number");

        let e = err(parse_erg("[COURSE DATA\n0 1\n1 1\n"));
        assert_eq!(e.to_string(), "line 1: unclosed section tag `[COURSE DATA`");
    }
}
