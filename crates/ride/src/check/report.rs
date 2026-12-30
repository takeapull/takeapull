//! The report on a trainer: a text that a rider reads before sending it, and
//! that a script turns into a row of the table.
//!
//! Its form is fixed: a first line with the number of the format, then lines
//! of `key: value` in ASCII. Whoever changes a key, or the form of a value
//! that [`Row::parse`] reads, raises [`REPORT_FORMAT`].
//!
//! What may stand in it: numbers, words of our own, and four short texts of
//! the trainer, for make, model, firmware and hardware. These have passed the
//! filter in `takeapull-ble` and pass a second, stricter one here. A rider can
//! type the model instead: [`TypedModel`]. No other text gets in, not even that
//! of an error: it may hold a name or an address.

use std::fmt::{self, Write as _};
use std::time::Duration;

use takeapull_ble::control_point::ControlRequest;
use takeapull_ble::survey::Answer;
use takeapull_ble::unit_number::{has_number, may_be_a_number, number_of, words};

use super::judge::{Judged, SpeedFrom, Verdict, speed_from};
use super::system::os_version;
use super::{AfterStop, Faster, Findings, Halt, LetGo, Relinked, Ridden, TAKES_UP_WITHIN, Target};

/// The number of the format, in the first line.
pub const REPORT_FORMAT: u32 = 1;
/// No report is longer, in characters.
pub const REPORT_LONGEST: usize = 5_000;

const TITLE: &str = "Take a Pull trainer report, format ";
const MEANING: &str = "It shows whether the trainer works with Take a Pull,\n\
    not how exact the trainer is.";
/// Service and feature names at most: far more than a trainer has.
const NAMES_MOST: usize = 24;
/// The longest text of a trainer or a rider, in characters.
const TEXT_LONGEST: usize = 40;

/// What the report says beside the findings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The version of the app and its commit.
    pub app: &'static str,
    /// As in [`std::env::consts::OS`].
    pub os: &'static str,
    /// As the system says it. Only the first two numbers are used.
    pub os_version: Option<String>,
    /// As in [`std::env::consts::ARCH`].
    pub arch: &'static str,
    /// Year, month and day.
    pub date: (i32, u32, u32),
    /// For a trainer that tells no model.
    pub typed_model: Option<TypedModel>,
}

impl About {
    /// On this computer.
    pub fn here(app: &'static str, date: (i32, u32, u32), typed_model: Option<TypedModel>) -> Self {
        Self {
            app,
            os: std::env::consts::OS,
            os_version: os_version(),
            arch: std::env::consts::ARCH,
            date,
            typed_model,
        }
    }
}

/// Make and model as the rider has typed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedModel(String);

impl TypedModel {
    /// `name`: what the trainer calls itself on the air, if it was shown. `None`
    /// for a text that no report takes: see [`as_in_a_report`], and nothing in it
    /// may be the number of this one trainer, which stands in most names.
    pub fn new(typed: &str, name: Option<&str>) -> Option<Self> {
        let own = as_in_a_report(typed)?;
        let is_safe = name.is_none_or(|name| !has_number_of(name, typed));
        is_safe.then_some(Self(own))
    }
}

/// See the module documentation. [`fmt::Display`] gives the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    text: String,
    trainer: String,
}

impl Report {
    pub fn new(found: &Findings, judged: &Judged, about: &About) -> Self {
        let mut lines = Lines(format!("{TITLE}{REPORT_FORMAT}\n{MEANING}\n"));
        lines.gap();
        lines.add("verdict", judged.verdict);
        lines.add("why", judged.reason);
        lines.add("found again", or_dash(found_again(found)));

        lines.gap();
        let own = |text: &Option<String>| text.as_deref().and_then(as_in_a_report);
        let details = &found.details;
        let told = own(&details.model);
        let typed = about.typed_model.as_ref().map(|own| own.0.clone());
        let make = own(&details.make);
        let model = told.clone().or(typed.clone());
        let trainer = in_one(make.as_deref(), model.as_deref());
        lines.add("make", or_dash(make));
        lines.add("model", or_dash(model));
        lines.add(
            "model from",
            match (told, typed) {
                (Some(_), _) => "the trainer",
                (None, Some(_)) => "the rider",
                (None, None) => "nobody",
            },
        );
        lines.add("firmware", or_dash(own(&details.firmware)));
        lines.add("hardware", or_dash(own(&details.hardware)));

        lines.gap();
        let (year, month, day) = about.date;
        lines.add("date", format!("{year:04}-{month:02}-{day:02}"));
        lines.add("app", about.app);
        let version = about.os_version.as_deref().and_then(two_numbers);
        let version = version.map(|own| format!(" {own}")).unwrap_or_default();
        lines.add("system", format!("{}{version}, {}", about.os, about.arch));
        let on = match found.simulated {
            true => "a simulated trainer",
            false => "a real trainer",
        };
        lines.add("ridden on", on);

        lines.gap();
        offered(found, &mut lines);

        lines.gap();
        for (i, target) in found.targets.iter().enumerate() {
            lines.add(&format!("target {}", i + 1), one_target(target));
        }
        if let Some(Halt::TooHard { asked_w, got_w }) = found.halt {
            let own = format!("asked {asked_w} W, average of the last 3 s {got_w} W");
            lines.add("braked too hard", own);
        }
        lines.add("faster rhythm", faster(found.faster));
        lines.add(
            "speed",
            match speed_from(&found.targets) {
                SpeedFrom::Wheel => "goes with the pedals, as that of a wheel",
                SpeedFrom::Watts => "goes with the watts, so it is computed",
                SpeedFrom::Unknown => "cannot be told where it comes from",
            },
        );
        lines.add(
            "gear",
            match found.changed_gear {
                Some(true) => "changed, says the rider",
                Some(false) => "unchanged, says the rider",
                None if judged.asks_for_gear => "asked, and not sure",
                None => "the rider was not asked",
            },
        );
        lines.add("pedals stopped", after_stop(found.after_stop));
        lines.add("link dropped", relinked(found.relinked));
        lines.add("let go", let_go(found));
        lines.add("link lost by itself", times(found.losses));
        lines.add("changed by itself", times(found.surprises));
        if found.sleeps > 0 {
            lines.add("the computer slept", times(found.sleeps));
        }

        lines.gap();
        let mut left_out = 0;
        for answer in grouped(found.survey.answers()) {
            // Leaves room for the line that says so.
            if lines.0.len() + answer.len() > REPORT_LONGEST - 60 {
                left_out += 1;
                continue;
            }
            lines.add("answer", answer);
        }
        if left_out > 0 {
            lines.add("answers left out", left_out);
        }
        Self {
            text: lines.0,
            trainer,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Make and model as they stand in it. Empty if nobody knows them.
    pub fn trainer(&self) -> &str {
        &self.trainer
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

struct Lines(String);

impl Lines {
    fn add(&mut self, key: &str, value: impl fmt::Display) {
        // Writing to a string cannot fail.
        let _ = writeln!(self.0, "{key}: {value}");
    }

    fn gap(&mut self) {
        self.0.push('\n');
    }
}

fn or_dash(text: Option<String>) -> String {
    text.unwrap_or_else(|| "-".into())
}

fn seconds(own: Duration) -> String {
    format!("{:.1} s", own.as_secs_f64())
}

fn times(own: u32) -> String {
    match own {
        0 => "never".into(),
        1 => "once".into(),
        own => format!("{own} times"),
    }
}

fn found_again(found: &Findings) -> Option<String> {
    match found.relinked? {
        Relinked::Found { in_control, .. } => Some(seconds(in_control)),
        Relinked::NoControl | Relinked::NotFound => Some("no".into()),
    }
}

/// What the trainer has and says of itself.
fn offered(found: &Findings, lines: &mut Lines) {
    let survey = &found.survey;
    let list = |mut names: Vec<String>| {
        names.truncate(NAMES_MOST);
        or_dash((!names.is_empty()).then(|| names.join(", ")))
    };
    let (mut services, own) = survey.services();
    services.truncate(NAMES_MOST);
    if own > 0 {
        services.push(format!("{own} of the maker's own"));
    }
    lines.add("services", list(services));
    let features = survey.features();
    let measures = features.map(|own| own.machine_feature_names());
    lines.add("says it measures", list(measures.unwrap_or_default()));
    let takes = features.map(|own| own.target_setting_names());
    lines.add("says it takes", list(takes.unwrap_or_default()));
    let power = survey.power_range().map(|own| {
        format!(
            "{} to {} W, step {} W",
            own.minimum_w, own.maximum_w, own.increment_w
        )
    });
    lines.add("power range", or_dash(power));
    let resistance = survey
        .resistance_range()
        .map(|own| format!("{} to {}, step {}", own.minimum, own.maximum, own.increment));
    lines.add("resistance range", or_dash(resistance));
    for source in survey.sources() {
        let often = match source.per_second() {
            Some(own) => format!("{own:.1} per second"),
            None => "once".into(),
        };
        let fields = source.fields().join(", ");
        lines.add("readings", format!("{}, {often}: {fields}", source.name()));
    }
    if survey.sources().is_empty() {
        lines.add("readings", "none");
    }
    let cadence = found.cadence;
    lines.add(
        "cadence",
        match (cadence.under_power, cadence.at_zero) {
            (0, _) => "none together with power".into(),
            (_, 0) => "never 0 with power".into(),
            (all, zero) => format!("0 with power in {zero} of {all} readings"),
        },
    );
}

/// What was asked and what was measured, and nothing that reads like a mark: no
/// word of how close the two are, because the legs are in it.
fn one_target(own: &Target) -> String {
    let measured = match own.held {
        Some(held) => format!(
            "average {:.1} W, spread {:.1} W",
            held.mean_w, held.scatter_w
        ),
        None => "no average".into(),
    };
    let ridden = match own.ridden {
        Ridden::Well => "ridden well",
        Ridden::StoodStill => "the pedals stood still",
        Ridden::TooSlow => "ridden too slowly",
        Ridden::Unevenly => "ridden unevenly",
        Ridden::NoCadence => "ridden without a cadence",
        Ridden::WithoutLink => "the link went",
        Ridden::Slept => "the computer slept",
    };
    let pace = own.pace.as_ref();
    let cadence = pace.and_then(|own| own.cadence_rpm);
    let cadence = cadence.map(|rpm| format!(" at {rpm:.0} rpm"));
    let cadence = cadence.unwrap_or_default();
    // What a gear change leaves behind, for whoever doubts the word of a rider.
    let ratio = pace.and_then(|own| own.kph_per_rpm());
    let ratio = ratio.map(|own| format!(", {own:.3} km/h per rpm"));
    let ratio = ratio.unwrap_or_default();
    let asked_w = own.asked_w;
    format!("asked {asked_w} W, {measured}, {ridden}{cadence}{ratio}")
}

/// The last target at the usual rhythm and at the faster one.
fn faster(own: Option<Faster>) -> String {
    let Some(Faster { usual, faster }) = own else {
        return "not tested".into();
    };
    let pair = |was: Option<f64>, is: Option<f64>, digits: usize, unit: &str| {
        let (was, is) = (was?, is?);
        Some(format!("from {was:.digits$} to {is:.digits$} {unit}"))
    };
    let ratios = (usual.kph_per_rpm(), faster.kph_per_rpm());
    let all = [
        pair(usual.cadence_rpm, faster.cadence_rpm, 0, "rpm"),
        pair(usual.speed_kph, faster.speed_kph, 0, "km/h"),
        pair(Some(usual.power_w), Some(faster.power_w), 0, "W"),
        pair(ratios.0, ratios.1, 3, "km/h per rpm"),
    ];
    all.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

fn after_stop(own: Option<AfterStop>) -> String {
    match own {
        None => "not tested".into(),
        Some(AfterStop::NotRidden) => "the pedals were not seen to stop".into(),
        Some(AfterStop::TookUp(after)) => {
            format!("its load was back after {}", seconds(after))
        }
        Some(AfterStop::LetItBe) => {
            format!(
                "its load was not back within {} s",
                TAKES_UP_WITHIN.as_secs()
            )
        }
    }
}

fn relinked(own: Option<Relinked>) -> String {
    match own {
        None => "not tested".into(),
        Some(Relinked::Found { linked, in_control }) => format!(
            "linked again after {}, under control after {}",
            seconds(linked),
            seconds(in_control)
        ),
        Some(Relinked::NoControl) => "linked again, and gave no control".into(),
        Some(Relinked::NotFound) => "not found again".into(),
    }
}

fn let_go(found: &Findings) -> String {
    let told = match found.let_go {
        LetGo::NothingAsked => "it never had a target".into(),
        LetGo::Confirmed(after) => format!("confirmed after {}", seconds(after)),
        LetGo::NotConfirmed => "not confirmed".into(),
        LetGo::LinkGone => "the link was gone".into(),
    };
    let felt = match found.turns_easily {
        Some(true) => ", the pedals turn easily",
        Some(false) => ", the pedals stay hard to turn",
        None => "",
    };
    format!("{told}{felt}")
}

/// Each request with what became of it, in the order they first came. The same
/// answer to the same request is one line.
fn grouped(answers: &[Answer]) -> Vec<String> {
    let mut groups: Vec<(Answer, u32, Duration, Duration)> = Vec::new();
    for own in answers {
        let same = |(first, ..): &&mut (Answer, u32, Duration, Duration)| {
            first.request == own.request && first.code == own.code
        };
        match groups.iter_mut().find(same) {
            Some((_, count, least, most)) => {
                *count += 1;
                *least = (*least).min(own.after);
                *most = (*most).max(own.after);
            }
            None => groups.push((*own, 1, own.after, own.after)),
        }
    }
    let groups = groups.into_iter();
    groups
        .map(|(own, count, least, most)| {
            let request = match own.request {
                ControlRequest::RequestControl => "control".into(),
                ControlRequest::Reset => "reset".into(),
                ControlRequest::SetTargetResistanceLevel { .. } => "resistance".into(),
                ControlRequest::SetTargetPower { watts } => format!("target {watts} W"),
                ControlRequest::StartOrResume => "start".into(),
                ControlRequest::Stop => "stop".into(),
                ControlRequest::Pause => "pause".into(),
            };
            let op_code = own.request.op_code();
            let code = match own.code {
                Some(code) => code.name(),
                None => "no answer",
            };
            let (least, most) = (least.as_millis(), most.as_millis());
            let after = match least == most {
                true => format!("{most} ms"),
                false => format!("{least} to {most} ms"),
            };
            format!(
                "0x{op_code:02X} {request}, {code}, {}, {after}",
                times(count)
            )
        })
        .collect()
}

/// `text` as it may stand in a report, or `None` if there is nothing left of
/// it or it may name one unit or one person.
pub fn as_in_a_report(text: &str) -> Option<String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || " .,+-_/()&".contains(c);
    // A mail or a web address is not to be turned into words.
    if text.contains(['@', ':']) || has_an_address(text) || has_number(text) {
        return None;
    }
    let kept: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| allowed(c))
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    let kept = words.join(" ");
    let has_word = kept.contains(|c: char| c.is_ascii_alphanumeric());
    // What was left out may have stood in the middle of one.
    let names_one = has_an_address(&kept) || has_number(&kept);
    (has_word && kept.len() <= TEXT_LONGEST && !names_one).then_some(kept)
}

/// Whether there is a web address in `text`, also without "https" before it:
/// words with a dot between them. What makers write after their names is none.
fn has_an_address(text: &str) -> bool {
    const OF_A_MAKER: [&str; 6] = ["ltd", "inc", "llc", "corp", "gmbh", "srl"];
    let lower = text.to_lowercase();
    let mut words = lower.split(|c: char| !(c.is_alphanumeric() || "-.".contains(c)));
    words.any(|word| {
        let parts: Vec<&str> = word.trim_matches('.').split('.').collect();
        let is_word = |own: &str| own.len() >= 2 && own.contains(char::is_alphabetic);
        match parts.as_slice() {
            ["www", _, ..] => true,
            [.., name, last] => {
                let is_ending = last.chars().all(char::is_alphabetic);
                is_word(name) && is_word(last) && is_ending && !OF_A_MAKER.contains(last)
            }
            _ => false,
        }
    })
}

/// Whether there is a word of `name` in `typed` that may tell one unit from the
/// next. If the last word of a name may be such a number, the others are the
/// model.
fn has_number_of(name: &str, typed: &str) -> bool {
    let (name, typed) = (name.to_lowercase(), typed.to_lowercase());
    let typed: String = words(&typed).collect();
    match number_of(&name) {
        Some(own) => typed.contains(own),
        None => words(&name).any(|own| may_be_a_number(own) && typed.contains(own)),
    }
}

/// Make and model as one name. Many a model begins with its make, and so does
/// what many a rider types.
fn in_one(make: Option<&str>, model: Option<&str>) -> String {
    let (make, model) = (make.unwrap_or_default(), model.unwrap_or_default());
    let start = model.get(..make.len());
    let has_make = start.is_some_and(|own| own.eq_ignore_ascii_case(make))
        && !model[make.len()..].starts_with(|c: char| c.is_ascii_alphanumeric());
    match has_make {
        true => model.into(),
        false => format!("{make} {model}").trim().into(),
    }
}

/// "15.3" of "15.3.1".
fn two_numbers(version: &str) -> Option<String> {
    let mut parts = version.trim().split('.').map(|own| own.parse::<u32>());
    let major = parts.next()?.ok()?;
    Some(match parts.next() {
        Some(Ok(minor)) => format!("{major}.{minor}"),
        _ => major.to_string(),
    })
}

/// What a report says for the table of trainers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub verdict: Verdict,
    /// Make and model.
    pub trainer: String,
    pub firmware: Option<String>,
    pub system: String,
    pub date: String,
}

/// Why a text makes no row.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RowError {
    #[error("this is no trainer report: the line \"{TITLE}{REPORT_FORMAT}\" is missing")]
    NoReport,
    #[error("this report has format {0}, and this version of the app reads format {REPORT_FORMAT}")]
    Format(u32),
    #[error("the report has no good line for \"{0}\"")]
    Line(&'static str),
    #[error("this report is of a simulated trainer: it makes no row")]
    Simulated,
    #[error("the check was not finished, so there is no verdict and no row")]
    NotFinished,
    #[error("the check did not tell what the trainer does, so there is no verdict and no row")]
    Unclear,
}

impl Row {
    /// Reads a report, alone or with other text around it. Whatever stands in
    /// it was written by a stranger: only what has the right form gets out.
    /// `named`: the trainer as the row is to call it. The report need not know
    /// its model then.
    pub fn parse(text: &str, named: Option<&str>) -> Result<Self, RowError> {
        let mut lines = text.lines().map(str::trim);
        let format = lines
            .find_map(|line| line.strip_prefix(TITLE))
            .ok_or(RowError::NoReport)?;
        match format.parse() {
            Ok(REPORT_FORMAT) => {}
            Ok(other) => return Err(RowError::Format(other)),
            Err(_) => return Err(RowError::NoReport),
        }
        let pairs: Vec<(&str, &str)> = lines.filter_map(|line| line.split_once(": ")).collect();
        let value = |key: &'static str| {
            let mut own = pairs.iter().filter(|(k, _)| *k == key);
            own.next().map(|(_, v)| *v).ok_or(RowError::Line(key))
        };
        let told = |key: &'static str| match value(key)? {
            "-" => Ok(None),
            own => as_in_a_report(own).map(Some).ok_or(RowError::Line(key)),
        };

        match value("ridden on")? {
            "a real trainer" => {}
            "a simulated trainer" => return Err(RowError::Simulated),
            _ => return Err(RowError::Line("ridden on")),
        }
        let verdict = value("verdict")?;
        let mut all = Verdict::ALL.into_iter();
        let verdict = all
            .find(|own| own.name() == verdict)
            .ok_or(RowError::Line("verdict"))?;
        match verdict {
            Verdict::NotFinished => return Err(RowError::NotFinished),
            Verdict::Unclear => return Err(RowError::Unclear),
            _ => {}
        }
        let trainer = match named {
            Some(own) => own.into(),
            None => {
                let model = told("model")?.ok_or(RowError::Line("model"))?;
                in_one(told("make")?.as_deref(), Some(&model))
            }
        };
        let system = match value("system")?.split([' ', ',']).next() {
            Some("macos") => "macOS",
            Some("windows") => "Windows",
            Some("linux") => "Linux",
            _ => return Err(RowError::Line("system")),
        };
        let date = value("date")?;
        let is_date = date.len() == 10 && date.chars().all(|c| c.is_ascii_digit() || c == '-');
        Ok(Self {
            verdict,
            trainer,
            firmware: told("firmware")?,
            system: system.into(),
            date: is_date
                .then(|| date.to_string())
                .ok_or(RowError::Line("date"))?,
        })
    }

    /// The row in Markdown: trainer, firmware, result, system, date, and by whom
    /// it was tested, as in "by us".
    pub fn markdown(&self, tested: &str) -> String {
        let firmware = self.firmware.as_deref().unwrap_or("–");
        format!(
            "| {} | {firmware} | {} | {} | {} | {tested} |",
            self.trainer, self.verdict, self.system, self.date
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steps::Held;

    #[test]
    fn texts_that_may_name_a_unit_or_a_person_are_left_out() {
        for text in [
            "Take a Pull",
            "KICKR CORE",
            "NEO 2T",
            "1.2.5",
            "D500",
            "Elite S.r.l.",
            "CDZN Tech Co.,Ltd",
            "CDZN Tech Co.Ltd.",
            "Tacx B.V.",
            "V1.2.5-rc1",
        ] {
            assert_eq!(as_in_a_report(text).as_deref(), Some(text));
        }
        assert_eq!(
            as_in_a_report("Cycplus\u{ae}\tT2 "),
            Some("Cycplus T2".into())
        );
        for text in [
            "T2 12345",
            "SN-20231105",
            "2023-11-05",
            "C0:FF:EE:12:34:56",
            "c0-ff-ee-ab-cd-e1",
            "C0 FF EE 12 34 56",
            "C0FFE1",
            "rider@example.org",
            "https://example.org",
            "www.example.org",
            "Anna www.Example",
            "example.org",
            "Trainer of anna.example.com",
            "(example.org/anna)",
            "T2+12345",
            "12-34-56",
            "T2 12 34 56",
            "1A2B-3C4D",
            "C0.FF.EE.12.34.56",
            // What stands between them is left out.
            "example'.org",
            "T2 123'45",
            "",
            "|",
            "a text that no maker would ever call its model by",
        ] {
            assert_eq!(as_in_a_report(text), None, "{text:?}");
        }
    }

    /// A row is made of a report by the same rule, so it refuses nothing that a
    /// report lets through.
    #[test]
    fn what_a_report_takes_is_taken_again() {
        let texts = [
            "Elite S.r.l.",
            "KICKR CORE 2",
            "NEO 2T Smart",
            "1.2.5",
            "D500",
            "example.org",
            "12345",
            "1A2B3C",
        ];
        for text in texts {
            for at in 0..=text.len() {
                for between in ["", " ", "'", "\u{ae}", "-", ".", "\t"] {
                    let own = format!("{}{between}{}", &text[..at], &text[at..]);
                    if let Some(kept) = as_in_a_report(&own) {
                        assert_eq!(as_in_a_report(&kept), Some(kept.clone()), "{own:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn what_a_rider_types_does_not_have_the_number_of_this_trainer() {
        let kept = |typed, name| TypedModel::new(typed, name).map(|own| own.0);
        for (typed, name) in [
            ("Wahoo KICKR CORE", "KICKR CORE 1A2B"),
            ("Wahoo KICKR V6", "KICKR"),
            ("Elite Suito", "SUITO 0417"),
            ("Van Rysel D500", "Van Rysel D500 1234"),
            ("Tacx NEO 2T", "Tacx Neo 2T 12345"),
            ("Tacx Vortex T2180", "Tacx Vortex 12345"),
            // Nothing in this name tells one from the next.
            ("KICKR CORE", "KICKR CORE"),
            // It has none, and none was shown.
            ("Van Rysel D500", ""),
        ] {
            let name = Some(name).filter(|own| !own.is_empty());
            assert_eq!(kept(typed, name).as_deref(), Some(typed), "{name:?}");
        }
        for (typed, name) in [
            // The name as it was shown, and all but the letters of it.
            ("KICKR CORE 1A2B", "KICKR CORE 1A2B"),
            ("kickr core 1a2b ", "KICKR CORE 1A2B"),
            ("KICKR-1A2B", "KICKR CORE 1A2B"),
            ("Wahoo 1A 2B", "KICKR CORE 1A2B"),
            ("KICKR CORE FACE", "KICKR CORE FACE"),
            ("T2 0417", "T2 0417"),
            ("1A2B KICKR", "1A2B KICKR"),
            // It may be a model, and it may be a number.
            ("Van Rysel D500", "Van Rysel D500"),
            // What no report takes, whatever the name is.
            ("T2 12345", "T2"),
        ] {
            assert_eq!(kept(typed, Some(name)), None, "{typed} of {name}");
        }
    }

    #[test]
    fn a_make_is_not_told_twice() {
        for (make, model, name) in [
            ("Elite", "Suito", "Elite Suito"),
            ("Elite", "Elite Suito", "Elite Suito"),
            ("CYCPLUS", "Cycplus-T2", "Cycplus-T2"),
            ("Elite", "elite", "elite"),
            // It only begins with the same letters.
            ("T", "T2", "T T2"),
            ("Elite", "", "Elite"),
            ("", "Suito", "Suito"),
            ("", "", ""),
        ] {
            let own = |text: &'static str| Some(text).filter(|own| !own.is_empty());
            assert_eq!(in_one(own(make), own(model)), name);
        }
    }

    /// Whoever rides moves the watts more than the trainer does, so a line that
    /// said how close they came would read like a mark for the trainer.
    #[test]
    fn a_line_has_the_plain_numbers_of_a_target() {
        let line = |mean_w: Option<f64>, reached: Option<u64>| {
            one_target(&Target {
                asked_w: 100,
                held: mean_w.map(|mean_w| Held {
                    mean_w,
                    scatter_w: 9.04,
                }),
                reached: reached.map(Duration::from_millis),
                pace: None,
                ridden: Ridden::Well,
            })
        };
        let near = "asked 100 W, average 102.5 W, spread 9.0 W, ridden well";
        let far = "asked 100 W, average 131.0 W, spread 9.0 W, ridden well";
        for reached in [Some(7_500), None] {
            assert_eq!(line(Some(102.5), reached), near);
            assert_eq!(line(Some(131.0), reached), far);
        }
        assert_eq!(line(None, None), "asked 100 W, no average, ridden well");
        for own in [
            Some(AfterStop::TookUp(Duration::from_millis(500))),
            Some(AfterStop::LetItBe),
        ] {
            let own = after_stop(own);
            assert!(!own.contains("band") && !own.contains('%'), "{own}");
        }
    }

    #[test]
    fn a_system_version_has_two_numbers() {
        assert_eq!(two_numbers("15.3.1\n").as_deref(), Some("15.3"));
        assert_eq!(two_numbers("24").as_deref(), Some("24"));
        assert_eq!(two_numbers("Anna's PC"), None);
    }

    /// The first lines of a report, as a rider would paste it.
    fn pasted(change: impl Fn(&str) -> String) -> String {
        change(
            "### The report\n\n```text\nTake a Pull trainer report, format 1\n\nverdict: works\nwhy: \
             x\nmake: Cycplus\nmodel: T2\nfirmware: 1.2.5\ndate: 2026-12-24\nsystem: macos 26.6, \
             aarch64\nridden on: a real trainer\n```\n",
        )
    }

    #[test]
    fn a_report_makes_a_row() {
        for (from, to, row) in [
            (
                "",
                "",
                "| Cycplus T2 | 1.2.5 | works | macOS | 2026-12-24 | by us |",
            ),
            (
                "works",
                "works in part",
                "| Cycplus T2 | 1.2.5 | works in part | macOS | 2026-12-24 | by us |",
            ),
            (
                "firmware: 1.2.5",
                "firmware: -",
                "| Cycplus T2 | – | works | macOS | 2026-12-24 | by us |",
            ),
        ] {
            let own = Row::parse(&pasted(|own| own.replacen(from, to, 1)), None).unwrap();
            assert_eq!(own.markdown("by us"), row);
        }
    }

    #[test]
    fn what_has_not_the_form_of_a_report_makes_no_row() {
        for (from, to, error) in [
            ("format 1", "format 2", RowError::Format(2)),
            ("Take a Pull", "Another", RowError::NoReport),
            (
                "model: T2",
                "model: [T2](http://x)",
                RowError::Line("model"),
            ),
            ("model: T2", "model: -", RowError::Line("model")),
            ("macos", "| x |", RowError::Line("system")),
            ("works", "wonderful", RowError::Line("verdict")),
            ("works", "not finished", RowError::NotFinished),
            ("works", "unclear", RowError::Unclear),
            ("a real trainer", "a simulated trainer", RowError::Simulated),
            ("2026-12-24", "2026-12-24 at 10:15", RowError::Line("date")),
        ] {
            let text = pasted(|own| own.replace(from, to));
            assert_eq!(Row::parse(&text, None), Err(error), "{to}");
        }
    }
}
