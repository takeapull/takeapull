//! The summary of a ride: its line on the way up from the ride screen, and what is told of it there.
#[cfg(test)]
mod tests;
mod why;

use crate::{
    alert,
    chart::Road,
    feed::past::Past,
    graph::{self, Ridden, Targets},
    ink,
    path::Path,
    places::{Box, Fit, Places},
    rows::{Row, update},
    trace, ui,
    words::{NOTHING, hours, number, time_of, told},
};
use glam::vec2;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{path::MAIN_SEPARATOR, rc::Rc};
use takeapull_core::session::Held;
use takeapull_store::{SurveyPost, file_name};
use why::{Question, WhyPlaces};

/// What a number says of how hard a ride was, from 1 to 10.
const WORDS: [&str; 10] = [
    "Very easy",
    "Easy",
    "Moderate",
    "Somewhat hard",
    "Hard",
    "Harder",
    "Very hard",
    "Very, very hard",
    "Nearly all out",
    "All out",
];
const ASKED: &str = "1 very easy, 10 all out";

/// What `ui/layout.slint` says of the summary, in pixels of the design.
struct SummaryPlaces {
    /// The line at the end of its way. It begins on the ride screen.
    workout: Box,
    percent: f32,
    heart: Box,
    heart_absent: f32,
    /// The first ink of the row of effort, and its distances.
    effort: f32,
    effort_gap: f32,
    efforts_gap: f32,
    beside: f32,
    note: f32,
    small: f32,
    why: WhyPlaces,
    headline_most: f32,
    headline_sizes: [f32; 2],
    /// The edges of the row with the names of the ride and of its file, and what is between them.
    row: [f32; 2],
    file_before: f32,
    file_most: f32,
    /// The gaps in that row, around a point and without one.
    gaps: [f32; 2],
}

impl SummaryPlaces {
    fn read(ui: &ui::App) -> Self {
        let own = ui.global::<ui::SummaryLayout>();
        let (first, tokens) = (ui.global::<ui::FirstLayout>(), ui.global::<ui::Tokens>());
        let layout = ui.global::<ui::Layout>();
        let px = tokens.get_px();
        Self {
            workout: Box::read(first.get_workout(), px),
            percent: first.get_workout_percent() / px,
            heart: Box::read(own.get_heart(), px),
            heart_absent: own.get_heart_absent() / px,
            effort: own.get_effort().x / px,
            effort_gap: own.get_effort_gap() / px,
            efforts_gap: own.get_efforts_gap() / px,
            beside: layout.get_choice_beside() / px,
            note: tokens.get_note() / px,
            small: tokens.get_small() / px,
            why: WhyPlaces {
                right: own.get_file().x / px,
                gap: own.get_efforts_gap() / px,
                question_gap: own.get_effort_gap() / px,
                beside: layout.get_choice_beside() / px,
                size: tokens.get_note() / px,
            },
            headline_most: first.get_name_most() / px,
            headline_sizes: [tokens.get_large(), tokens.get_mid()].map(|size| size / px),
            row: [own.get_label().x / px, own.get_file().x / px],
            file_before: own.get_file_before() / px,
            file_most: own.get_file_most() / px,
            gaps: [layout.get_name_gap() / px, layout.get_time_gap() / px],
        }
    }

    /// How long the name of the ride may be beside that of its file. `ended`, `of`: where a ride was cut short. `length`:
    /// how long it was, where that is said.
    fn name_room(&self, day: &str, file: &str, ended: &str, of: &str, length: &str) -> f32 {
        let [point, gap] = self.gaps;
        let width = |text: &str, bold| ink::width(text, bold) * self.note;
        let after = |text: &str| 2. * point + width("\u{b7}", false) + width(text, false);
        let mut taken = after(day);
        if !ended.is_empty() {
            taken += after("ended at") + 2. * gap + width(ended, true);
            taken += width(&format!("of {of}"), false);
        }
        if !length.is_empty() {
            taken += after(length);
        }
        let file = ink::width(file, false) * self.small;
        self.row[1] - self.row[0] - file - self.file_before - taken
    }
}

/// What there is to say of a ride beside what was ridden.
pub struct About {
    /// `today` or `Thu 10 Dec`.
    pub day: String,
    /// What the rider has said of it.
    pub survey: SurveyPost,
    pub file: File,
    /// So many seconds of it cannot be read any more.
    pub unread_s: usize,
    /// Nobody has ridden it but the simulator.
    pub simulated: bool,
}

impl About {
    /// What is said over the keys, and what can be done with the file. That something is missing comes before the name of
    /// the file, but not before the word that there is none.
    fn told(&self) -> (String, &'static str) {
        let (says, key) = self.file.told();
        match (&self.file, self.unread_s) {
            (File::There(_), 1..) => (format!("{} s could not be read", self.unread_s), key),
            _ => (says, key),
        }
    }
}

/// The file of the ride that the rider can find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum File {
    /// Its name in the folder of the rides.
    There(String),
    /// Somebody has moved it away or removed it.
    Gone,
    NotWritten,
    /// It will be there in a moment.
    Writing,
    /// The ride was under a minute.
    Short,
    /// There never was one, because nobody has ridden.
    Demonstration,
}

impl File {
    /// What its name is, and what can be done with it.
    fn told(&self) -> (String, &'static str) {
        match self {
            Self::There(name) => {
                let says = format!("On this computer: Rides{MAIN_SEPARATOR}{name}");
                (says, "Show file")
            }
            Self::Gone => ("File not found".into(), "Write again"),
            Self::NotWritten => ("The file was not written".into(), "Try again"),
            Self::Writing => ("The file is being written".into(), "Show file"),
            Self::Short => ("Under a minute, not kept".into(), "Show file"),
            Self::Demonstration => ("A demonstration, not stored".into(), "Show file"),
        }
    }

    /// That of a ride on a day such as 2026-12-23.
    pub fn of(day: &str, name: &str) -> Self {
        Self::There(file_name(&format!("{day} {name}")) + ".fit")
    }
}

pub struct Summary {
    places: SummaryPlaces,
    past: Rc<Past>,
    about: About,
    /// The trainer may still hold a load of this ride.
    holds: bool,
    /// The maximum heart rate in the settings, and whether there was none when the page was opened.
    max_heart: Option<u32>,
    had_none: bool,
    targets: Targets,
    efforts: Rc<VecModel<ui::Choice>>,
    question: Option<&'static Question>,
    reasons: Rc<VecModel<ui::Choice>>,
    /// How the window was when the line was drawn, and how much of its way was done.
    drawn: Option<(Fit, f32)>,
    /// The words are there as they are to be.
    told: bool,
}

impl Summary {
    /// `max_heart`: the maximum heart rate in the settings.
    pub fn new(ui: &ui::App, past: Rc<Past>, about: About, max_heart: Option<u32>) -> Self {
        let (efforts, reasons): (Rc<VecModel<_>>, Rc<VecModel<_>>) = Default::default();
        let summary = ui.global::<ui::Summary>();
        summary.set_efforts(ModelRc::from(efforts.clone()));
        summary.set_reasons(ModelRc::from(reasons.clone()));
        Self {
            efforts,
            question: Question::of(&past),
            reasons,
            places: SummaryPlaces::read(ui),
            targets: Targets::new(&past.plan, past.ftp_w as f32),
            past,
            about,
            holds: false,
            max_heart,
            had_none: max_heart.is_none(),
            drawn: None,
            told: false,
        }
    }

    /// It was so hard. Said once more, and it no longer counts.
    pub fn choose(&mut self, effort: usize) {
        if self.asks() && (1..=WORDS.len()).contains(&effort) {
            let own = (self.effort() != Some(effort)).then_some(effort as u8);
            self.about.survey.say_rpe(own, &now());
            self.told = false;
        }
    }

    /// The word at this place of the row says why the ride did not go to plan, or no longer does.
    pub fn say_why(&mut self, place: usize) {
        let reason = self.asks_why().and_then(|own| own.answer(place));
        if let Some(reason) = reason {
            let survey = &mut self.about.survey;
            let own = (survey.stop_reason != Some(reason)).then_some(reason);
            survey.say_stop_reason(own, &now());
            self.told = false;
        }
    }

    /// The question beside the effort. A trainer that may still brake comes first, and has the same place.
    fn asks_why(&self) -> Option<&'static Question> {
        self.question.filter(|_| self.asks() && !self.holds)
    }

    /// Whether anybody wants to know how hard it was: not of a ride that is not kept.
    fn asks(&self) -> bool {
        self.about.file != File::Short
    }

    /// Whether the page asks for the maximum heart rate, without which this ride had no zones. What was set here can be put
    /// right until the page is left.
    pub fn asks_max_heart(&self) -> bool {
        let is_kept = !matches!(self.about.file, File::Short | File::Demonstration);
        let has_heart = self.past.heart_mean.is_some();
        self.had_none && has_heart && is_kept && !self.about.simulated
    }

    /// What the settings have by now.
    pub fn set_max_heart(&mut self, own: Option<u32>) {
        self.told &= self.max_heart == own;
        self.max_heart = own;
    }

    pub fn effort(&self) -> Option<usize> {
        let own = self.about.survey.rpe.map(usize::from);
        own.filter(|own| (1..=WORDS.len()).contains(own))
    }

    pub fn survey(&self) -> &SurveyPost {
        &self.about.survey
    }

    pub fn file(&self) -> &File {
        &self.about.file
    }

    /// Something has become of the file.
    pub fn set_file(&mut self, file: File) {
        self.about.file = file;
        self.told = false;
    }

    /// The trainer did not confirm that it let go, or it has by now.
    pub fn set_holds(&mut self, holds: bool) {
        self.told &= self.holds == holds;
        self.holds = holds;
    }

    /// `gone`: how much of the way from the ride is done. `keys`: whether the workout stood over keys there.
    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit, gone: f32, keys: bool) {
        let summary = ui.global::<ui::Summary>();
        if self.drawn != Some((fit, gone)) {
            (self.drawn, self.told) = (Some((fit, gone)), false);
            summary.set_rises(gone < 1.);
            self.show_line(&summary, p, fit, gone, keys);
        }
        if gone >= 1. && !self.told {
            self.told = true;
            self.say(&summary, fit);
            summary.set_asks(self.asks());
            self.show_efforts(&summary, fit);
            self.show_why(&summary, fit);
        }
    }

    fn show_line(&self, summary: &ui::Summary<'_>, p: &Places, fit: Fit, gone: f32, keys: bool) {
        let own = &self.places;
        let mix = |a: f32, b: f32| a + (b - a) * gone;
        let (from, to) = (p.workout, own.workout);
        let area = Box {
            x: mix(from.x, to.x),
            y: mix(from.y, to.y),
            width: mix(from.width, to.width),
            height: mix(from.height, to.height),
        };
        let past = &self.past;
        let percent = mix(p.workout_percent, own.percent);
        let road = Road::new(&past.plan, area, percent, p.ride, p);
        let ground = road.axis.ground;
        let share = if keys { p.over_keys } else { 1. };
        let road = road.lowered(mix(share, 1.));
        let axis = road.axis;
        let ride = Ridden {
            power: &past.ridden,
            pauses: &past.pauses,
            shown: None,
        };
        let levels = graph::ridden(&axis, &self.targets, &road.blocks.runs, ride);
        let line = graph::ridden_line(&levels, &axis, [false; 2]);
        summary.set_blocks(fit.stroke(&road.blocks.others(None), 0.));
        summary.set_ridden(fit.stroke(&line, axis.pen.weight));
        summary.set_minutes(road.marks.written(&p.ruler, ground, fit));
        let heart = trace::whole(&past.heart, &axis, own.heart, p.thin);
        let has_heart = !heart.pieces().is_empty();
        summary.set_has_heart(has_heart);
        let heart = if has_heart {
            heart
        } else {
            let ends = [own.heart.x, own.heart.x + own.heart.width];
            let ends = ends.map(|x| vec2(x, own.heart_absent));
            Path::round(&ends, 0.).dashed(p.long_dash, p.dash[1])
        };
        summary.set_heart_line(fit.stroke(&heart, p.thin.weight));
    }

    fn say(&self, summary: &ui::Summary<'_>, fit: Fit) {
        let (own, past) = (&self.places, &self.past);
        summary.set_heart(past.heart_mean.map_or(NOTHING.into(), number));
        summary.set_weighted(told("Weighted", past.weighted_w, 0, "W"));
        summary.set_intensity(told("Intensity", past.intensity, 2, ""));
        summary.set_work(told("Work", Some(past.work_kj), 0, "kJ"));
        summary.set_load(told("Load", past.load, 0, ""));
        summary.set_asks_max_heart(self.asks_max_heart());
        let max_heart = self.max_heart.map(|own| number(own.into()));
        summary.set_max_heart(max_heart.unwrap_or_default());

        let (text, size) =
            ink::fitted(&headline(past), true, own.headline_most, own.headline_sizes);
        summary.set_headline(text.into());
        summary.set_headline_size(size * fit.px);

        let whole = past.plan.duration_s();
        let [ended, of] = past.ended_s.map_or_else(Default::default, |ended| {
            [ended, whole].map(|own| time_of(own, whole))
        });
        let (file, file_key) = self.about.told();
        let file = ink::cut(&file, false, own.file_most / own.small);
        let day = &self.about.day;
        let length = length(past);
        let room = own.name_room(day, &file, &ended, &of, &length);
        let name = ink::cut(&past.name, false, room / own.note);
        summary.set_name(name.into());
        summary.set_day(day.into());
        summary.set_ended(ended.into());
        summary.set_whole(of.into());
        summary.set_length(length.into());
        summary.set_file(file.into());
        let lost = matches!(self.about.file, File::Gone | File::NotWritten);
        summary.set_file_lost(lost);
        let waits = matches!(
            self.about.file,
            File::Writing | File::Short | File::Demonstration
        );
        summary.set_file_waits(waits);
        summary.set_file_key(file_key.into());
        let trainer = if self.holds {
            alert::HOLDS_IN_SHORT
        } else {
            ""
        };
        summary.set_trainer(trainer.into());
    }

    /// The numbers from 1 to 10 in their row, and what the chosen one means.
    fn show_efforts(&self, summary: &ui::Summary<'_>, fit: Fit) {
        let own = &self.places;
        let word = ink::width("Effort", false) * own.note;
        let row = Row {
            left: own.effort + word + own.effort_gap + own.beside,
            gap: own.efforts_gap,
            size: own.note,
        };
        let numbers: Vec<_> = (1..=WORDS.len()).map(|own| own.to_string()).collect();
        let numbers: Vec<_> = numbers.iter().map(String::as_str).collect();
        let chosen = self.effort().map(|effort| effort - 1);
        let efforts = row.choices(&numbers, chosen, fit);
        let last = efforts.last().map_or(0., |own| own.left + own.width) / fit.px;
        update(&self.efforts, efforts);
        let after = last + own.beside + own.effort_gap;
        summary.set_effort_word_left(after * fit.px);
        let word = self.effort().map_or(ASKED, |effort| WORDS[effort - 1]);
        summary.set_effort_word(word.into());
    }

    fn show_why(&self, summary: &ui::Summary<'_>, fit: Fit) {
        let Some(question) = self.asks_why() else {
            summary.set_question("".into());
            return update(&self.reasons, Vec::new());
        };
        let reason = self.about.survey.stop_reason;
        let (left, reasons) = self.places.why.row(question, reason, fit);
        summary.set_question(question.asks.into());
        summary.set_question_left(left);
        update(&self.reasons, reasons);
    }
}

/// When the rider says something, as a session says when it began.
fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Whether it was what the plan asked, in a few words.
pub fn headline(past: &Past) -> String {
    let minutes = |seconds: u32| (seconds + 30) / 60;
    if let Some(ended) = past.ended_s.filter(|_| past.barely) {
        return format!("Ended at {}", time_of(ended, past.plan.duration_s()));
    }
    match past.held {
        Some(Held::Sets { held, of }) => format!("{held} of {of} sets held"),
        Some(Held::Seconds { held, of }) => {
            format!("{} of {} min held", minutes(held), minutes(of))
        }
        None => format!("{} min", minutes(past.riding_s)),
    }
}

/// How long a ride was that went to its end, unless its name or the headline says that already.
fn length(past: &Past) -> String {
    if past.ended_s.is_some() || past.held.is_none() {
        return String::new();
    }
    let length = format!("{} min", (past.riding_s + 30) / 60);
    let said = [length.clone(), hours(past.riding_s)];
    let said = said.iter().filter_map(|own| past.name.strip_suffix(own));
    // `Endurance 60 min`, but not `Threshold 2 × 20 min`
    let kind = |before: &str| before.ends_with(char::is_alphabetic);
    if said.map(str::trim_end).any(kind) {
        String::new()
    } else {
        length
    }
}
