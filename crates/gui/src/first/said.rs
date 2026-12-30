//! What is said of a file of the rider's own: what the app does not follow of it, and what has come of opening it. A name in
//! it was given by somebody else, so it is cut to the place that there is.
use crate::{
    diary::{Kept, Opened},
    feed::today::{Offer, is_yours},
    ink,
};
use takeapull_core::workout::{StepKind, TargetKind};
use takeapull_formats::{ImportError, LARGEST_FILE, Location};

/// How long the name of a file or a workout may be in a sentence, in sizes of the font.
const NAME: f32 = 14.;
/// What can be opened, after a file that cannot.
const OPENS: &str = "Take a Pull opens .zwo, .erg and .mrc";

/// A sentence, and another one that is left out where both have no room.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub what: String,
    pub more: String,
}

impl Said {
    fn new(what: impl Into<String>, more: impl Into<String>) -> Self {
        let (what, more) = (what.into(), more.into());
        Self { what, more }
    }

    /// As much of it as has room in so many sizes of the font.
    pub fn within(&self, most: f32) -> String {
        let both = format!("{}. {}", self.what, self.more);
        match !self.more.is_empty() && ink::width(&both, false) <= most {
            true => both,
            false => ink::cut(&self.what, false, most),
        }
    }
}

/// What a file asks for and the app does not follow, or follows in its own way, as one line that is no wider than so many
/// sizes of the font: in whole sentences, or in short. Nothing for a workout that asks for no more than its power. `ftp`:
/// the threshold power of the rider.
pub fn left_out(offer: &Offer, ftp: u32, most: f32) -> String {
    let steps = &offer.workout.steps;
    let in_watts = || steps.iter().any(|own| own.target_kind == TargetKind::Watts);
    let watts = match offer.aside.written_for_w {
        Some(own) if own != ftp => [
            format!("Written for a threshold of {own} W, scaled to yours of {ftp} W"),
            format!("From {own} W to your {ftp} W"),
        ],
        None if in_watts() => [
            "Its watts stay as they are, whatever your threshold",
            "Fixed watts",
        ]
        .map(String::from),
        _ => Default::default(),
    };
    let cadence = steps.iter().any(|own| own.cadence_low.is_some());
    let text = match (offer.aside.has_text, cadence) {
        (true, true) => ["Its text and cadence are not shown", "no text, no cadence"],
        (true, false) => ["Its text is not shown", "no text"],
        (false, true) => ["Its cadence is not shown", "no cadence"],
        (false, false) => ["", ""],
    };
    let free = match steps.iter().any(|own| own.kind == StepKind::Free) {
        true => [
            "In free parts the trainer gives the least load",
            "least load in free parts",
        ],
        false => ["", ""],
    };
    let join = |parts: [&str; 2], between: &str| {
        let parts = parts.into_iter().filter(|own| !own.is_empty());
        parts.collect::<Vec<_>>().join(between)
    };
    let line = |i: usize, between: &str| {
        let rest = capital(&join([text[i], free[i]], between));
        join([&watts[i], &rest], ". ")
    };
    let whole = line(0, ". ");
    match ink::width(&whole, false) <= most {
        true => whole,
        false => ink::cut(&line(1, ", "), false, most),
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|own| own.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// Why a file does not open, and which ones do.
pub fn refused(error: &ImportError) -> Said {
    let path = match error {
        ImportError::UnknownFormat(path)
        | ImportError::TooLarge(path)
        | ImportError::Io { path, .. }
        | ImportError::Parse { path, .. } => path,
    };
    let name = path.file_name().unwrap_or(path.as_os_str());
    let name = named(&name.to_string_lossy());
    match error {
        ImportError::UnknownFormat(path) if path.is_dir() => {
            Said::new(format!("{name} is a folder"), "Open the files in it")
        }
        ImportError::UnknownFormat(_) => Said::new(format!("{name} is no workout file"), OPENS),
        ImportError::TooLarge(_) => Said::new(
            format!("{name} is too large for a workout"),
            format!("Files up to {} MB open", LARGEST_FILE >> 20),
        ),
        ImportError::Io { source, .. } => {
            let why = match source.kind() {
                std::io::ErrorKind::NotFound => "is not there any more",
                std::io::ErrorKind::PermissionDenied => "is locked and cannot be read",
                _ => "cannot be read",
            };
            Said::new(format!("{name} {why}"), "")
        }
        ImportError::Parse { source, .. } => {
            let at = match source.location {
                Location::Line(line) | Location::Element { line, .. } => format!(" in line {line}"),
                Location::File => String::new(),
            };
            let why = one_line(&source.message);
            Said::new(format!("{name} has a mistake{at}: {why}"), OPENS)
        }
    }
}

/// The same beside something else, where there is less room.
fn in_short(error: &ImportError) -> String {
    let what = refused(error).what;
    let before = match error {
        // a name may have a colon too
        ImportError::Parse { source, .. } => what.strip_suffix(&one_line(&source.message)),
        _ => None,
    };
    let before = before.map(|own| own.trim_end_matches([':', ' ']).to_owned());
    before.unwrap_or(what)
}

/// Why the workout of one file is in front, and what else there is to say of what was opened with it.
pub fn one(opened: &Opened, refusals: &[ImportError]) -> [String; 2] {
    let reason = match opened.kept {
        Kept::Before if is_yours(&opened.own) => "You have this one already",
        Kept::Before => "This one is in the library already",
        Kept::New | Kept::Not(_) => "From your file",
    };
    [reason.into(), but(&[opened.kept], refusals)]
}

/// The same without a word on what went well. None if that is all of it.
pub fn beside(opened: &Opened, refusals: &[ImportError]) -> Option<Said> {
    let but = but(&[opened.kept], refusals);
    (!but.is_empty()).then(|| Said::new(capital(&but), ""))
}

/// What has come of several files.
pub fn several(opened: &[Opened], refusals: &[ImportError]) -> Said {
    let kept: Vec<_> = opened.iter().map(|own| own.kept).collect();
    let (count, before) = (
        kept.len(),
        kept.iter().filter(|own| **own == Kept::Before).count(),
    );
    let what = match before {
        _ if count == 0 => {
            return Said::new(
                format!("None of these {} files opens", refusals.len()),
                OPENS,
            );
        }
        0 => format!("{count} workouts opened"),
        _ if before == count => format!("You have all {count} of them already"),
        _ => format!("{count} workouts opened, you had {before} of them already"),
    };
    match but(&kept, refusals) {
        but if but.is_empty() => Said::new(what, ""),
        but => Said::new(format!("{what}, but {but}"), ""),
    }
}

/// What did not go well.
fn but(kept: &[Kept], refusals: &[ImportError]) -> String {
    let not = kept.iter().find_map(|own| match own {
        Kept::Not(why) => Some(gone(why)),
        _ => None,
    });
    match (not, refusals) {
        (Some(why), _) => why,
        (None, []) => String::new(),
        (None, [one]) => in_short(one),
        (None, all) => format!("{} other files do not open", all.len()),
    }
}

/// `why`: as it is said of rides.
fn gone(why: &str) -> String {
    let why = why.replace("their folder", "its folder");
    format!("only until you close the app: {why}")
}

pub fn removed(offer: &Offer, was_to_come: bool) -> Said {
    let name = named(&offer.name.to_string());
    let more = if was_to_come {
        "It is no longer in the calendar either"
    } else {
        ""
    };
    Said::new(format!("{name} is removed"), more)
}

pub fn not_removed(offer: &Offer, why: &str) -> Said {
    let name = named(&offer.name.to_string());
    let why = why.replace("their folder", "its folder");
    Said::new(format!("{name} cannot be removed: {why}"), "")
}

pub fn not_back(why: &str) -> Said {
    let why = why.replace("their folder", "its folder");
    Said::new(format!("It cannot be put back: {why}"), "")
}

/// The same in every system that has no dialog of its own.
pub fn no_dialog() -> Said {
    Said::new(
        "There is no dialog for files here",
        "Install zenity or kdialog for it",
    )
}

fn named(name: &str) -> String {
    ink::short(&one_line(name), false, NAME)
}

/// What somebody else has written, on one line.
fn one_line(text: &str) -> String {
    let letters = text.chars().take(400);
    let letters = letters.map(|own| if own.is_control() { ' ' } else { own });
    let letters: String = letters.collect();
    letters.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use takeapull_core::workout::Scaling;
    use takeapull_formats::{WorkoutFormat, aside, parse_workout};

    const WIDE: f32 = 54.;

    fn offer(text: &str, format: WorkoutFormat) -> Offer {
        let workout = parse_workout(text, format).unwrap();
        let offer = Offer::new(&workout, Scaling::new(270), "");
        Offer {
            yours: true,
            aside: aside(text, format),
            ..offer
        }
    }

    #[test]
    fn a_file_with_no_more_than_its_power_needs_no_word() {
        let own = "<workout_file><workout><SteadyState Duration=\"600\" Power=\"0.7\"/></workout></workout_file>";
        assert_eq!(left_out(&offer(own, WorkoutFormat::Zwo), 270, WIDE), "");
    }

    #[test]
    fn watts_say_how_they_came_to_the_rider() {
        let erg = |head: &str| {
            let own = format!(
                "[COURSE HEADER]\n{head}MINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n0 150\n10 150\n[END COURSE DATA]\n"
            );
            left_out(&offer(&own, WorkoutFormat::Erg), 270, WIDE)
        };
        assert_eq!(
            erg("FTP = 250\n"),
            "Written for a threshold of 250 W, scaled to yours of 270 W"
        );
        assert_eq!(erg("FTP = 270\n"), "");
        assert_eq!(
            erg(""),
            "Its watts stay as they are, whatever your threshold"
        );
    }

    #[test]
    fn only_what_is_true_of_a_file_is_said() {
        let said = |step: &str| {
            let own = format!("<workout_file><workout>{step}</workout></workout_file>");
            left_out(&offer(&own, WorkoutFormat::Zwo), 270, WIDE)
        };
        let cadence = r#"<SteadyState Duration="600" Power="0.7" Cadence="90"/>"#;
        let free = r#"<FreeRide Duration="600"/>"#;
        let sentences = [
            "Its cadence is not shown",
            "In free parts the trainer gives the least load",
        ];
        assert_eq!([said(cadence), said(free)], sentences);
        assert_eq!(said(&format!("{cadence}{free}")), sentences.join(". "));
    }

    #[test]
    fn where_there_is_less_room_the_same_is_said_in_short() {
        let own = "<workout_file><workout><SteadyState Duration=\"600\" Power=\"0.7\" Cadence=\"90\"><textevent timeoffset=\"1\" message=\"Go\"/></SteadyState><FreeRide Duration=\"60\"/></workout></workout_file>";
        let own = offer(own, WorkoutFormat::Zwo);
        assert_eq!(
            left_out(&own, 270, 26.),
            "No text, no cadence, least load in free parts"
        );
        let short = left_out(&own, 270, 12.);
        assert!(short.ends_with('\u{2026}') && ink::width(&short, false) <= 12.);
    }

    #[test]
    fn a_name_of_somebody_else_stays_on_its_line() {
        let long = format!("{}\n\u{7}.fit", "A very long name ".repeat(40));
        let own = refused(&ImportError::UnknownFormat(PathBuf::from(long)));
        assert!(
            own.what.ends_with("is no workout file") && own.what.len() < 80,
            "{own:?}"
        );
        assert!(!own.what.chars().any(char::is_control));
        assert!(ink::width(&own.within(20.), false) <= 20.);
    }
}
