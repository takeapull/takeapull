//! The way of a report to the project: the address of the issue form, filled in,
//! and what the rider is told of it. Nothing here sends anything or opens a
//! browser. Whoever does has to know: what is filled in stands in the address,
//! and GitHub has it once that is opened.

use super::words::{outcome, plain};
use super::{About, Findings, Judged, Reason, Report, Then, Verdict};

/// Where the project lives.
const PROJECT: &str = "https://github.com/takeapull/takeapull";
/// The issue form, in `.github/ISSUE_TEMPLATE`.
const FORM: &str = "trainer-report.yml";
/// No address is longer, in characters. The server refuses some 8,000, and on
/// Windows no program is handed more than some 2,000.
const LONGEST: usize = if cfg!(windows) { 2_000 } else { 6_000 };

/// A report and its way to the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    pub report: Report,
    pub form: Form,
    pub goes: Goes,
}

impl Submission {
    /// `judged`: by the same findings.
    pub fn new(found: &Findings, judged: &Judged, about: &About) -> Self {
        let report = Report::new(found, judged, about);
        let form = form(report.trainer(), answer(judged), report.as_str());
        let goes = match outcome(found, judged).can_send {
            true => form.goes(),
            false => Goes::Nowhere,
        };
        Self { report, form, goes }
    }
}

/// The address of the form, with as much of it filled in as goes into one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    pub address: String,
    /// The report is in it.
    pub has_report: bool,
}

/// The address of the form with nothing filled in.
pub fn blank_form() -> String {
    format!("{PROJECT}/issues/new?template={FORM}")
}

/// `answer`: see [`answer`].
pub fn form(trainer: &str, answer: &str, report: &str) -> Form {
    form_within(LONGEST, trainer, answer, report)
}

fn form_within(longest: usize, trainer: &str, answer: &str, report: &str) -> Form {
    let mut address = blank_form();
    let mut add = |key: &str, value: &str| {
        address.push_str(&format!("&{key}={}", encoded(value)));
    };
    add("title", format!("[trainer] {trainer}").trim());
    add("trainer", trainer);
    add("result", answer);
    let filled = format!("{address}&report={}", encoded(report));
    if filled.len() <= longest {
        return Form {
            address: filled,
            has_report: true,
        };
    }
    Form {
        address,
        has_report: false,
    }
}

/// The app did find it again, if its link was cut at all.
const NO_MORE: &str = "The load changed as asked, but then the trainer stopped following the app";

/// The answer to "How did it go?" in the form, word for word.
pub fn answer(judged: &Judged) -> &'static str {
    match (judged.verdict, judged.reason) {
        (_, Reason::Changed { then, .. }) => match then {
            Then::NotFound => {
                "The load changed as asked, but the app did not find the trainer again"
            }
            Then::NoControl => NO_MORE,
            Then::CameBack | Then::NotSeen => {
                "It works: the load changed as asked and went away at the end"
            }
        },
        // It was there.
        (_, Reason::LaterNoControl(_) | Reason::LaterNoTarget(_)) => NO_MORE,
        (Verdict::Works | Verdict::WorksInPart, _) => {
            "I saw my power, but the app could not set the load"
        }
        (Verdict::Unclear, _) => "I rode it to the end, but the app could not tell",
        (_, Reason::NoLink | Reason::NoPower | Reason::NothingCame | Reason::PowerEnded) => {
            "It was found, but nothing came, or no more after a while"
        }
        // Whatever else is wrong with the app: a trainer that did not let go
        // counts more, and then the verdict says so.
        (Verdict::NotFinished, _) => "The app itself failed",
        (Verdict::DoesNotWork, _) => "It braked too hard, did not let go, or its link broke off",
    }
}

/// The way of a report to the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goes {
    InTheAddress,
    /// It is too long for that, as on Windows, and the rider pastes it.
    ByTheClipboard,
    /// It is of a simulated trainer.
    Nowhere,
}

impl Form {
    pub fn goes(&self) -> Goes {
        match self.has_report {
            true => Goes::InTheAddress,
            false => Goes::ByTheClipboard,
        }
    }
}

/// Whether make and model stand in a report, as in [`Report::trainer`]: the
/// address has as much of them as that.
///
/// [`Report::trainer`]: super::Report::trainer
fn says(report: &str) -> [bool; 2] {
    ["make: ", "model: "].map(|key| {
        let mut own = report.lines().filter_map(|own| own.strip_prefix(key));
        own.next().is_some_and(|own| own != "-")
    })
}

/// If neither is known. The trainer may not have been asked.
pub const UNNAMED: &str = "Make and model are not known yet: the form will ask you";
/// If only the maker is.
pub const NO_MODEL: &str = "The model is not known yet: the form will ask you";

/// What reaches GitHub, and when: an address is sent as soon as it is opened.
/// To be read before that. `by` is the key that opens it.
pub fn sends(goes: Goes, by: &str, report: &str) -> String {
    let [has_make, has_model] = says(report);
    let own = match goes {
        Goes::InTheAddress => format!(
            "{by} opens our form in your browser, with this report in the address: GitHub has it \
             from that moment on. Everybody can read it once you have submitted the form, which \
             takes a GitHub account."
        ),
        Goes::ByTheClipboard => {
            // All that goes along, and nothing that is not known.
            let along = match (has_make, has_model) {
                (true, true) => "make, model and result in the address: GitHub has them",
                (true, false) => "make and result in the address: GitHub has them",
                (false, true) => "model and result in the address: GitHub has them",
                (false, false) => "the result in the address: GitHub has it",
            };
            format!(
                "{by} copies this report and opens our form on GitHub in your browser, with \
                 {along} from that moment on. Paste the report into the field “The report”. \
                 Everybody can read it once you have submitted the form, which takes a GitHub \
                 account."
            )
        }
        Goes::Nowhere => {
            return "This is the report of a simulated trainer, so it cannot be sent".into();
        }
    };
    let asks = match (has_make, has_model) {
        (_, true) => return own,
        (true, false) => NO_MODEL,
        (false, false) => UNNAMED,
    };
    // First, and on a line of its own: nobody types it here, and the rider
    // should know before the form is open.
    format!("{}\n{own}", plain(asks))
}

/// Where the forms of the project are listed: short enough for somebody who
/// types it from the screen.
pub const FORMS: &str = "github.com/takeapull/takeapull/issues/new/choose";

/// No browser could be opened, and the rider has to do it. The address has a
/// line of its own.
pub fn by_hand(address: &str) -> String {
    format!(
        "No browser could be opened. Copy the report, then open this address yourself\n{address}\n\
         and paste it into the form “I tested my trainer”"
    )
}

/// The browser has the address.
pub const OPENED: &str = "The form was opened in your browser. Thank you";
/// For [`Goes::ByTheClipboard`], where a file has the report as well: it is on
/// the clipboard.
pub const PASTE_IT: &str = "The report is on your clipboard: paste it into the field “The report”";
/// The same if it could not be put there.
pub const COPY_IT: &str = "The report could not be copied: open the file, copy all of it and paste \
                           it into the field “The report”";
/// The rider did not want to send it.
pub const NOT_SENT: &str = "Thank you for the ride. Nothing was sent";

fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::Refusal;

    use super::super::{PARTS, Showed};
    use super::*;

    #[test]
    fn the_form_is_filled_in_as_far_as_it_goes() {
        let report = "verdict: works\ntarget 1: asked 100 W, average 99.0 W\n";
        let answer = "The app itself failed";
        let own = form_within(6_000, "Elite & Co Suito", answer, report);
        assert!(own.has_report);
        assert_eq!(
            own.address,
            "https://github.com/takeapull/takeapull/issues/new?template=trainer-report.yml\
             &title=%5Btrainer%5D+Elite+%26+Co+Suito&trainer=Elite+%26+Co+Suito\
             &result=The+app+itself+failed\
             &report=verdict%3A+works%0Atarget+1%3A+asked+100+W%2C+average+99.0+W%0A"
        );
        let less = own.address.len() - 1;
        let short = form_within(less, "Elite & Co Suito", answer, report);
        assert!(!short.has_report && !short.address.contains("report="));
        assert!(own.address.starts_with(&short.address));
        // The rider is told what each of them takes along.
        let named = "make: Elite & Co\nmodel: Suito";
        let told = |form: &Form| sends(form.goes(), "Enter", named);
        assert!(
            told(&own).starts_with("Enter opens our form in your browser, with this report in")
        );
        assert!(told(&short).contains("with make, model and result in the address"));
    }

    #[test]
    fn a_trainer_that_does_not_say_what_it_is_leaves_that_to_the_rider() {
        // It is said first, where the key is that opens the form.
        let asks = |goes, report| sends(goes, "Enter", report).starts_with(UNNAMED);
        for goes in [Goes::InTheAddress, Goes::ByTheClipboard] {
            assert!(asks(goes, "make: -\nmodel: -\n") && asks(goes, "firmware: 1.0"));
            assert!(!asks(goes, "model: D100\n"));
        }
        assert!(!asks(Goes::Nowhere, ""));
    }

    /// What is said of the address before the key is pressed is what is in it.
    #[test]
    fn what_goes_along_is_said_word_for_word() {
        for (make, model, along, first) in [
            ("Elite", "Suito", "with make, model and result", None),
            ("Elite", "-", "with make and result", Some(NO_MODEL)),
            ("-", "Suito", "with model and result", None),
            ("-", "-", "with the result", Some(UNNAMED)),
        ] {
            let report = format!("make: {make}\nmodel: {model}\n");
            let trainer = [make, model].into_iter().filter(|own| *own != "-");
            let trainer = trainer.collect::<Vec<_>>().join(" ");
            let form = form_within(0, &trainer, "It works", &report);
            for own in ["Elite", "Suito"] {
                let is_there = form.address.contains(own);
                assert_eq!(is_there, trainer.contains(own), "{make} {model}");
            }
            let told = sends(form.goes(), "Enter", &report);
            assert!(told.contains(&format!("{along} in the address")), "{told}");
            let asks = told.contains("the form will ask you");
            assert_eq!(asks, first.is_some(), "{told}");
            assert!(told.starts_with(first.unwrap_or_default()), "{told}");
        }
    }

    #[test]
    fn without_a_browser_the_rider_is_told_where_the_form_is() {
        let own = by_hand(FORMS);
        // The form is called as GitHub lists it.
        let form = include_str!("../../../../.github/ISSUE_TEMPLATE/trainer-report.yml");
        let name = form.lines().find_map(|own| own.strip_prefix("name: "));
        assert!(own.contains(&format!("“{}”", name.unwrap())), "{own}");
        assert_eq!(own.lines().nth(1), Some(FORMS));
        assert_eq!(own.lines().count(), 3);
    }

    /// Of an ordinary report, the one in the docs.
    #[test]
    fn a_whole_report_goes_into_the_address() {
        let page = include_str!("../../../../docs/how-the-check-decides.md");
        let report = page.split("```text\n").nth(1).unwrap();
        let report = report.split("```").next().unwrap();
        let answer = "It works: the load changed as asked and went away at the end";
        assert!(form_within(6_000, "Cycplus T2", answer, report).has_report);
        // On Windows it has to be pasted.
        assert!(!form_within(2_000, "Cycplus T2", answer, report).has_report);
    }

    /// The answers have to be those of the form, or the browser leaves the
    /// field empty.
    #[test]
    fn the_answers_and_fields_are_those_of_the_form() {
        let form = include_str!("../../../../.github/ISSUE_TEMPLATE/trainer-report.yml");
        let options: Vec<&str> = form
            .lines()
            .filter_map(|line| line.trim().strip_prefix("- "))
            .map(|own| match own.strip_prefix('"') {
                Some(own) => own.strip_suffix('"').unwrap(),
                // YAML would make a key and a value of it.
                None => own.split_once(": ").map_or(own, |_| ""),
            })
            .collect();
        let works = "It works: the load changed as asked and went away at the end";
        let no_load = "I saw my power, but the app could not set the load";
        let gone = "The load changed as asked, but the app did not find the trainer again";
        let no_more = "The load changed as asked, but then the trainer stopped following the app";
        let nothing = "It was found, but nothing came, or no more after a while";
        let went_wrong = "It braked too hard, did not let go, or its link broke off";
        let changed = |then| Reason::Changed {
            says_so: true,
            then,
        };
        let (in_part, broken) = (Verdict::WorksInPart, Verdict::DoesNotWork);
        for (verdict, reason, expected) in [
            (Verdict::Works, changed(Then::CameBack), works),
            (in_part, changed(Then::NotFound), gone),
            (in_part, changed(Then::NoControl), no_more),
            // Its link was never dropped, because it did not confirm that it
            // let go. The rider says that it did.
            (in_part, changed(Then::NotSeen), works),
            (in_part, Reason::FarOff, no_load),
            (in_part, Reason::NoTargets, no_load),
            (broken, Reason::NoPower, nothing),
            (broken, Reason::NothingCame, nothing),
            (broken, Reason::PowerEnded, nothing),
            (in_part, Reason::NoTarget(Refusal::Failed), no_load),
            (in_part, Reason::LaterNoTarget(Refusal::Failed), no_more),
            (in_part, Reason::LaterNoControl(Refusal::Failed), no_more),
            (broken, Reason::DidNotLetGo, went_wrong),
            (broken, Reason::TooHard, went_wrong),
            // A fault of ours is not put down to the trainer.
            (
                Verdict::NotFinished,
                Reason::Failed,
                "The app itself failed",
            ),
            (
                Verdict::Unclear,
                Reason::NotFaster,
                "I rode it to the end, but the app could not tell",
            ),
        ] {
            let answer = answer(&Judged {
                verdict,
                parts: [Showed::NotTried; PARTS],
                reason,
                repeat: false,
                asks_for_gear: false,
            });
            assert_eq!(answer, expected, "{reason:?}");
            assert!(options.contains(&answer), "{answer}");
        }
        // What stands on the screen beside the report may name the rider.
        assert!(!form.contains("Everything that"), "{form}");
        // Where the report is, from the window and from the terminal.
        for place in ["clipboard", "`trainer-report.txt`"] {
            assert!(form.contains(place), "{form}");
        }
        for field in ["trainer", "result", "report"] {
            assert!(form.contains(&format!("id: {field}\n")), "{field}");
        }
    }

    /// Who comes to them has a window, and need not know the terminal.
    #[test]
    fn the_other_forms_name_the_key_that_starts_the_test() {
        let window = include_str!("../../../gui/ui/launch.slint");
        assert!(window.contains("\"Test my trainer\""));
        for form in [
            include_str!("../../../../.github/ISSUE_TEMPLATE/my-trainer.yml"),
            include_str!("../../../../.github/ISSUE_TEMPLATE/first-rider.yml"),
        ] {
            assert!(form.contains("\"Test my trainer\""), "{form}");
            assert!(!form.contains("takeapull check"), "{form}");
        }
    }
}
