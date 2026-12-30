//! What a workout file holds beside its steps, for an app that has to say
//! what it does not follow.
//!
//! The importers skip the text that a file wants to show during the ride,
//! and give the steps of an `.erg` file with an `FTP` as a share of that.
//! Neither can be seen in the [`Workout`](takeapull_core::workout::Workout)
//! they return. Here it is said that there is such text, never what it says.

use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::{WorkoutFormat, read_file};

/// What a file holds beside the steps of its workout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aside {
    /// It wants to show text during the ride.
    pub has_text: bool,
    /// It is written in watts for somebody with this FTP, and its steps are
    /// read as a share of that.
    pub written_for_w: Option<u32>,
}

/// Looks through the text of a file. One that is no workout has nothing.
pub fn aside(text: &str, format: WorkoutFormat) -> Aside {
    match format {
        WorkoutFormat::Zwo => Aside {
            has_text: shows_text(text),
            written_for_w: None,
        },
        WorkoutFormat::Erg => course(text, true),
        WorkoutFormat::Mrc => course(text, false),
    }
}

/// The same for a file. One that cannot be read has nothing.
pub fn read_aside(path: &Path) -> Aside {
    let format = WorkoutFormat::from_path(path);
    let read = format.and_then(|format| Some((read_file(path).ok()?, format)));
    read.map_or_else(Aside::default, |(bytes, format)| {
        aside(&String::from_utf8_lossy(&bytes), format)
    })
}

/// Whether a `.zwo` file has a text event.
fn shows_text(text: &str) -> bool {
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event() {
            Ok(Event::Start(own) | Event::Empty(own)) => {
                let name = own.name().as_ref().to_ascii_lowercase();
                if matches!(name.as_str(), "textevent" | "textnotification") {
                    return true;
                }
            }
            Ok(Event::Eof) | Err(_) => return false,
            Ok(_) => {}
        }
    }
}

/// An `.erg` or `.mrc` file. `in_watts`: the unit where no line names one.
fn course(text: &str, mut in_watts: bool) -> Aside {
    let mut own = Aside::default();
    let mut ftp_w = None;
    let mut section = String::new();
    let lines = text.lines().map(str::trim).filter(|own| !own.is_empty());
    for line in lines {
        if let Some(tag) = line.strip_prefix('[') {
            section = tag.trim_end_matches(']').trim().to_ascii_uppercase();
        } else if section == "COURSE TEXT" {
            own.has_text = true;
        } else if section == "COURSE HEADER" {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim().eq_ignore_ascii_case("FTP") {
                    ftp_w = value.trim().parse::<f64>().ok();
                }
            } else {
                let upper = line.to_ascii_uppercase();
                let mut words = upper.split_whitespace();
                if words.next() == Some("MINUTES") {
                    in_watts = words.next() == Some("WATTS");
                }
            }
        }
    }
    own.written_for_w = ftp_w
        .filter(|own| in_watts && (0.5..1e6).contains(own))
        .map(|own| own.round() as u32);
    own
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_in_a_zwo_is_noticed_wherever_it_is() {
        let of = |inside: &str| {
            let text = format!("<workout_file><workout>{inside}</workout></workout_file>");
            aside(&text, WorkoutFormat::Zwo)
        };
        let step = r#"<SteadyState Duration="60" Power="0.5"/>"#;
        assert_eq!(of(step), Aside::default());
        for text in [
            r#"<textevent timeoffset="5" message="Hello"/>"#,
            r#"<TextNotification text="Hello"></TextNotification>"#,
            r#"<SteadyState Duration="60" Power="0.5"><textevent message="a"/></SteadyState>"#,
        ] {
            let own = of(&format!("{step}{text}"));
            assert!(own.has_text && own.written_for_w.is_none(), "{text}");
        }
        // in a comment it is not shown by anybody
        assert!(!of("<!-- <textevent/> -->").has_text);
        assert!(!aside("no xml < at all", WorkoutFormat::Zwo).has_text);
    }

    #[test]
    fn a_course_says_for_whom_its_watts_are() {
        let of = |header: &str, format| {
            let text = format!(
                "[COURSE HEADER]\n{header}\n[END COURSE HEADER]\n[COURSE DATA]\n0 100\n9 100\n[END COURSE DATA]"
            );
            aside(&text, format).written_for_w
        };
        use WorkoutFormat::{Erg, Mrc};
        assert_eq!(of("FTP = 250\nMINUTES WATTS", Erg), Some(250));
        assert_eq!(of("ftp=249.6", Erg), Some(250));
        assert_eq!(of("MINUTES WATTS", Erg), None);
        assert_eq!(of("FTP = 250\nMINUTES PERCENT", Erg), None);
        assert_eq!(of("FTP = 250", Mrc), None);
        assert_eq!(of("FTP = 250\nMINUTES WATTS", Mrc), Some(250));
        assert_eq!(of("FTP = none", Erg), None);
    }

    #[test]
    fn a_section_of_text_counts_if_there_is_something_in_it() {
        let of = |text: &str| {
            let text = format!("[COURSE DATA]\n0 50\n9 50\n[END COURSE DATA]\n{text}");
            aside(&text, WorkoutFormat::Mrc).has_text
        };
        assert!(of("[COURSE TEXT]\n60 Hello 10\n[END COURSE TEXT]"));
        assert!(!of("[COURSE TEXT]\n\n[END COURSE TEXT]\n"));
        assert!(!of(""));
    }

    #[test]
    fn what_is_said_agrees_with_what_is_read() {
        let text = "[COURSE HEADER]\nFTP = 200\n[END COURSE HEADER]\n\
                    [COURSE DATA]\n0 100\n10 100\n[END COURSE DATA]\n";
        let workout = crate::parse_workout(text, WorkoutFormat::Erg).unwrap();
        assert_eq!(workout.steps[0].target_start, Some(50.0));
        assert_eq!(aside(text, WorkoutFormat::Erg).written_for_w, Some(200));
        // a file that is not there has nothing to say
        assert_eq!(read_aside(Path::new("no/such.erg")), Aside::default());
    }
}
