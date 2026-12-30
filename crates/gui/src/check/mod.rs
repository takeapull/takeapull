//! The check of a trainer: what `ui/check.slint` shows of how it stands. [`flow`] goes through it from one [`Page`] to the
//! next.
pub mod flow;
mod fold;
#[cfg(any(test, debug_assertions))]
pub mod made_up;
mod outcome;
mod plan;
mod report;
mod rhythm;
mod says;
#[cfg(test)]
pub mod tests;

use crate::{
    graph::Axis,
    ink,
    path::Path,
    places::{Box, Fit, Places},
    ui,
};
pub use says::Calls;

use fold::{fold, fold_last, fold_sentences};
use glam::{Vec2, vec2};
use outcome::Outcome;
use plan::Planned;
use report::Room;
use says::{Question, Shows, Window};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::ops::Range;
use takeapull_ride::check::{
    Brake, CheckPlan, HOLD_UP, PARTS, View, form,
    words::{self, Advice},
};

/// What there is to say before it begins.
#[derive(Clone, Debug)]
pub struct Before {
    /// What the trainer is called.
    pub trainer: String,
    /// What is asked of the legs.
    pub plan: CheckPlan,
    /// The trainer may still hold a load from before.
    pub in_doubt: bool,
}

/// What is on the screen.
#[derive(Clone, Debug)]
pub enum Page {
    Before(Before),
    /// How it stands.
    Ride {
        view: View,
        window: Window,
    },
    /// What only the rider can say, after the ride.
    Question(Question),
    Result(Outcome),
    Report {
        text: String,
        goes: Goes,
        /// Which page of it, from 0 on.
        page: usize,
        /// The form was opened once already.
        sent: bool,
    },
}

/// The way of a report to the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    To(form::Goes),
    /// The form could not be opened: the rider has to open it.
    ByHand,
}

/// What `ui/layout.slint` says of the check, in pixels of the design.
struct CheckPlaces {
    word: f32,
    note: f32,
    small: f32,
    /// The whole plan.
    plan: Box,
    /// How long the lines are that say what to do, on the plate and under it.
    doubt_most: f32,
    said_most: f32,
    under_plate: usize,
    /// The same before the ride.
    before_most: f32,
    /// Without a plate beside it, and with one.
    why_most: [f32; 2],
    last_most: f32,
    /// The plan on the result.
    result_plan: Box,
    report: Columns,
    /// Where the lines begin that say what is sent, and how long they are if the keys are far enough away.
    sends_left: f32,
    sends_most: f32,
    /// The left edges of the keys on a row of three, and the width of one.
    keys: [f32; 3],
    key_width: f32,
    /// A key with a longer word is wider, by its own corners.
    key_most: f32,
    key_corner: f32,
    keys_right: f32,
    keys_gap: f32,
}

/// The columns of the report.
#[derive(Clone, Copy)]
struct Columns {
    left: f32,
    base: f32,
    /// From one column to the next, and how wide it is.
    column: f32,
    most: f32,
    pitch: f32,
    lines: usize,
    count: usize,
    indent: f32,
}

impl CheckPlaces {
    fn read(ui: &ui::App) -> Self {
        let (own, layout) = (ui.global::<ui::CheckLayout>(), ui.global::<ui::Layout>());
        let tokens = ui.global::<ui::Tokens>();
        let px = tokens.get_px();
        let read = |length: f32| length / px;
        Self {
            word: read(tokens.get_word()),
            note: read(tokens.get_note()),
            small: read(tokens.get_small()),
            plan: Box::read(own.get_plan(), px),
            doubt_most: read(own.get_plate().width - 2. * own.get_plate_beside()),
            said_most: read(own.get_said_most()),
            under_plate: own.get_said_under_plate_lines().max(1) as usize,
            before_most: read(own.get_before_most()),
            why_most: [own.get_why_most(), own.get_why_most_beside()].map(read),
            last_most: read(own.get_last_most()),
            result_plan: Box::read(own.get_result_plan(), px),
            report: Columns {
                left: read(own.get_report().x),
                base: read(own.get_report().y),
                column: read(own.get_report_column()),
                most: read(own.get_report_most()),
                pitch: read(own.get_report_pitch()),
                lines: own.get_report_lines().max(1) as usize,
                count: own.get_report_columns().max(1) as usize,
                indent: read(own.get_report_indent()),
            },
            sends_left: read(own.get_sends().x),
            sends_most: read(own.get_sends_most()),
            keys: [
                layout.get_end_key(),
                layout.get_skip_key(),
                layout.get_go_on_key(),
            ]
            .map(read),
            key_width: read(layout.get_key_width()),
            key_most: read(layout.get_key_most()),
            key_corner: read(tokens.get_key()),
            keys_right: read(own.get_keys_right()),
            keys_gap: read(ui.global::<ui::FirstLayout>().get_keys_gap()),
        }
    }

    /// Behind the keys from this one of the row to the last.
    fn behind(&self, first: usize) -> Range<f32> {
        self.keys[first]..self.keys[2] + self.key_width
    }

    /// As wide as `KeyPad` in `ui/keys.slint` makes itself for this word.
    fn width_of(&self, word: &str) -> f32 {
        let own = ink::width(word, true) * self.word;
        if own <= self.key_most {
            self.key_width
        } else {
            own + 2. * self.key_corner
        }
    }
}

/// A key at the foot of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Key {
    text: &'static str,
    shortcut: &'static str,
    kind: ui::Kind,
    press: Press,
}

/// What can be asked for on the way to the check and on its screens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    /// The screen before it.
    Begin,
    /// The key at this place of the row, or the one with this key on the keyboard.
    Press(usize),
    Key(ui::CheckShortcut),
    /// Some key or a click on the ride.
    Stop,
    Copy,
    /// To the page of the report before this one.
    TurnBack,
    /// The easy target by so many watts, and to so many.
    Easier(i32),
    Easy(i32),
}

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// To where the rider came from.
    Back,
    Start,
    /// To the question on the screen. None: the rider is not sure.
    Answer(Option<bool>),
    /// The rider has read what is on the screen.
    Done,
    Again,
    Report,
    NextPage,
    /// Opens the form with the report. Nothing else does.
    Send,
}

const fn key(text: &'static str, shortcut: &'static str, kind: ui::Kind, press: Press) -> Key {
    Key {
        text,
        shortcut,
        kind,
        press,
    }
}

pub struct Check {
    places: CheckPlaces,
    page: Page,
    /// How the window was when this was shown the last time.
    told: Option<Fit>,
    /// What was shown of the ride then.
    shows: Option<(Fit, Shows, u32, bool)>,
    /// The keys that are on the screen.
    keys: Vec<Key>,
    /// What is asked of the legs. It is also behind the pages that do not say it.
    plan: CheckPlan,
    /// Another page is to be shown.
    comes: bool,
    /// Whoever clicks on it without having moved may still mean the page before.
    careful: bool,
}

impl Check {
    pub fn new(ui: &ui::App, page: Page) -> Self {
        let mut own = Self {
            places: CheckPlaces::read(ui),
            page: page.clone(),
            told: None,
            shows: None,
            keys: Vec::new(),
            plan: CheckPlan::default(),
            comes: true,
            careful: false,
        };
        own.turn_to(page);
        own
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    /// Something else is to be on the screen. The keys of before do nothing any more.
    pub fn turn_to(&mut self, page: Page) {
        if !matches!(page, Page::Ride { .. }) {
            self.shows = None;
        }
        if let Page::Before(Before { plan, .. }) = &page {
            self.plan = *plan;
        }
        self.page = page;
        self.told = None;
        self.keys.clear();
    }

    /// The page is another one than before. `careful`: a click is no answer there before the pointer has moved. One that
    /// sends never is.
    pub fn comes(&mut self, careful: bool) {
        (self.comes, self.careful) = (true, careful);
    }

    /// What the key at this place on the screen does.
    pub fn key(&self, place: usize) -> Option<Press> {
        self.keys.get(place).map(|own| own.press)
    }

    /// What the key does that has this one on the keyboard.
    pub fn by_shortcut(&self, own: ui::CheckShortcut) -> Option<Press> {
        let name = match own {
            ui::CheckShortcut::Enter => "Enter",
            ui::CheckShortcut::Escape => "Esc",
            ui::CheckShortcut::Y => "Y",
            ui::CheckShortcut::N => "N",
            ui::CheckShortcut::R => "R",
        };
        // like the first screen this one does not write them on its keys
        let unsaid = match own {
            ui::CheckShortcut::Enter => Some(Press::Start),
            ui::CheckShortcut::Escape => Some(Press::Back),
            _ => None,
        };
        let is = |key: &&Key| key.shortcut == name || Some(key.press) == unsaid;
        self.keys.iter().find(is).map(|own| own.press)
    }

    /// Whether the rider and his machine are on the screen.
    pub fn has_rider(&self) -> bool {
        matches!(
            self.page,
            Page::Before(_) | Page::Ride { .. } | Page::Question(_)
        )
    }

    /// Whether he rides, or has just done so.
    pub fn is_ride(&self) -> bool {
        matches!(self.page, Page::Ride { .. } | Page::Question(_))
    }

    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit) {
        if self.told == Some(fit) {
            return;
        }
        self.told = Some(fit);
        if self.comes {
            ui.invoke_rest();
        }
        let own = ui.global::<ui::Check>();
        let before = own.get_keys();
        self.keys = self.fill(ui, p, fit);
        self.comes = false;
        // with a key that is gone the keyboard would be nowhere
        if own.get_keys() != before {
            ui.invoke_listen();
        }
    }

    /// Fills the screen, and says which keys are on it.
    fn fill(&mut self, ui: &ui::App, p: &Places, fit: Fit) -> Vec<Key> {
        let own = ui.global::<ui::Check>();
        let simulated = ui.global::<ui::Anew>().get_simulated();
        // the simulator says what it is at the top
        let named = |trainer: &str| match simulated {
            true => SharedString::new(),
            false => trainer.into(),
        };
        let places = &self.places;
        match &self.page {
            Page::Before(Before {
                trainer,
                plan,
                in_doubt,
            }) => {
                own.set_page(ui::CheckPage::Before);
                let most = ui.global::<ui::LaunchLayout>().get_name_most() / places.word;
                own.set_trainer(ink::short(&named(trainer), true, most).into());
                own.set_easy(slint::format!("{}", plan.easy_w()));
                own.set_highest(slint::format!("{} W", plan.up_w()));
                own.set_highest_for(slint::format!(", for {} seconds", HOLD_UP.as_secs()));
                self.advise(
                    &own,
                    &words::before(says::BY, simulated, *in_doubt),
                    places.before_most,
                );
                self.name_parts(&own, fit, None);
                self.draw_plan(&own, p, fit, places.plan, places.behind(1));
                let keys = [
                    key("Back", "", ui::Kind::Waiting, Press::Back),
                    key("Start", "", ui::Kind::Start, Press::Start),
                ];
                self.show_keys(&own, fit, &keys)
            }
            Page::Ride { view, window } => {
                let shows = says::shows(view, *window, simulated);
                let is_free = view.brake == Brake::Free;
                // it goes on five times a second, and what is seen of it once
                let now = (fit, shows, view.second, is_free);
                if self.shows.as_ref() == Some(&now) {
                    return Vec::new();
                }
                let shows = self.shows.insert(now).1.clone();
                own.set_page(ui::CheckPage::Ride);
                own.set_part(shows.part.into());
                own.set_left(shows.left.into());
                own.set_aim(shows.aim.into());
                own.set_rhythm(shows.rhythm.into());
                own.set_rhythm_unit(shows.unit.into());
                own.set_way(shows.way.into());
                self.advise(&own, &shows.advice, places.said_most);
                self.name_parts(&own, fit, view.part.checked_sub(1));
                let axis = self.draw_plan(&own, p, fit, places.plan, 0. ..0.);
                let now = plan::place_of(self.plan, view.second, is_free, &axis);
                let high = plan::upright_from(self.plan, view.second, &axis);
                draw_now(&own, p, fit, &axis, high, now);
                self.show_keys(&own, fit, &[])
            }
            Page::Question(question) => {
                own.set_page(ui::CheckPage::Question);
                for clear in [ui::Check::set_part, ui::Check::set_left, ui::Check::set_aim] {
                    clear(&own, SharedString::new());
                }
                self.advise(&own, &question.asks(), places.said_most);
                self.name_parts(&own, fit, None);
                let keys = question.keys();
                let first = places.keys.len() - keys.len();
                self.draw_plan(&own, p, fit, places.plan, places.behind(first));
                self.show_keys(&own, fit, keys)
            }
            Page::Result(outcome) => {
                own.set_page(ui::CheckPage::Result);
                own.set_trainer(named(&outcome.trainer));
                own.set_note(outcome.note(simulated).into());
                self.show_outcome(&own, p, fit, outcome)
            }
            Page::Report {
                text,
                goes,
                page,
                sent,
            } => {
                own.set_page(ui::CheckPage::Report);
                own.set_note(match sent {
                    true => "The form was opened in your browser".into(),
                    false => "Nothing has been sent".into(),
                });
                self.show_report(&own, fit, text, *goes, *page)
            }
        }
    }

    /// `most`: how long the lines are that are not on the plate.
    fn advise(&self, own: &ui::Check<'_>, advice: &Advice, most: f32) {
        let p = &self.places;
        let [over, under] = says::headline(advice);
        own.set_over(over.into());
        own.set_under(under.into());
        let lines_most = match advice.doubt {
            "" => usize::MAX,
            _ => p.under_plate,
        };
        let said = fold_last(&advice.said, false, most / p.word, lines_most);
        own.set_said(lines(said));
        own.set_more(lines(fold_sentences(&advice.more, false, most / p.note)));
        own.set_doubt(self.doubt(advice.doubt));
    }

    /// The lines on the plate.
    fn doubt(&self, own: &str) -> ModelRc<SharedString> {
        let p = &self.places;
        lines(fold_sentences(own, true, p.doubt_most / p.word))
    }

    /// `in_hand`: the place of the part that is ridden now.
    fn name_parts(&self, own: &ui::Check<'_>, fit: Fit, in_hand: Option<usize>) {
        let parts = (0..PARTS).map(|i| self.part(i, fit, in_hand == Some(i)));
        own.set_parts(rows(parts));
    }

    /// The name of a part, where that begins.
    fn part(&self, i: usize, fit: Fit, bright: bool) -> ui::CheckPart {
        let area = self.places.plan;
        let begins = plan::BORDERS[i] as f32 / plan::LENGTH as f32;
        ui::CheckPart {
            text: words::PART_NAMES[i].into(),
            left: (area.x + area.width * begins) * fit.px,
            bright,
            ..ui::CheckPart::default()
        }
    }

    /// The plan on its ruler. `keys`: what of that is behind keys.
    fn draw_plan(
        &self,
        own: &ui::Check<'_>,
        p: &Places,
        fit: Fit,
        area: Box,
        keys: Range<f32>,
    ) -> Axis {
        let Planned { chart, line, ticks } = Planned::new(self.plan, area, p, keys);
        let weight = chart.axis.pen.weight;
        own.set_weight(weight * fit.px);
        own.set_plan(fit.stroke(&line, weight));
        let [short, long] = ticks.map(|own| fit.stroke(&own, p.tick_weight));
        own.set_short_ticks(short);
        own.set_long_ticks(long);
        chart.axis
    }

    /// Where the ride has its keys. The last of them is at the right end of the row.
    fn show_keys(&self, own: &ui::Check<'_>, fit: Fit, keys: &[Key]) -> Vec<Key> {
        let first = self.places.keys.len() - keys.len();
        let places = keys.iter().zip(&self.places.keys[first..]);
        let places = places.map(|(own, left)| (*own, *left, self.places.width_of(own.text)));
        self.lay(own, placed(places, fit, self.careful));
        keys.to_vec()
    }

    /// Keys that stay as they are keep the keyboard, if it is on one of them.
    fn lay(&self, own: &ui::Check<'_>, keys: Vec<ui::CheckKey>) {
        if self.comes || !own.get_keys().iter().eq(keys.iter().cloned()) {
            own.set_keys(rows(keys.into_iter()));
        }
    }

    /// Keys in a row that ends at the right edge: where each of them begins, and its width, which is `least` or more.
    fn end_row(&self, keys: &[Key], least: f32) -> Vec<(Key, f32, f32)> {
        let mut right = self.places.keys_right;
        let places = keys.iter().rev().map(|own| {
            let width = self.places.width_of(own.text).max(least);
            let left = right - width;
            right = left - self.places.keys_gap;
            (*own, left, width)
        });
        let mut places: Vec<_> = places.collect();
        places.reverse();
        places
    }

    fn show_outcome(
        &self,
        own: &ui::Check<'_>,
        p: &Places,
        fit: Fit,
        outcome: &Outcome,
    ) -> Vec<Key> {
        let places = &self.places;
        let doubt = outcome.doubt();
        own.set_doubt(self.doubt(doubt));
        own.set_verdict(outcome.own.heading.into());
        let why_most = places.why_most[usize::from(!doubt.is_empty())];
        let why = outcome.own.why_in_the_end();
        own.set_why(lines(fold(&why, false, why_most / places.word)));
        let last = fold_sentences(&outcome.last_word(), false, places.last_most / places.note);
        own.set_last(lines(last));
        self.show_parts(own, p, fit, outcome);
        let keys = outcome.keys();
        let places = self.end_row(&keys, 0.).into_iter();
        self.lay(own, placed(places, fit, self.careful));
        keys
    }

    /// The plan in its parts, and what every one of them has shown.
    fn show_parts(&self, own: &ui::Check<'_>, p: &Places, fit: Fit, outcome: &Outcome) {
        let did = outcome.did();
        own.set_parts(rows((0..PARTS).map(|i| {
            let (showed, tells) = outcome.showed(i);
            ui::CheckPart {
                showed: showed.into(),
                tells,
                ..self.part(i, fit, did[i])
            }
        })));
        let axis = self.draw_plan(own, p, fit, self.places.result_plan, 0. ..0.);
        let weight = axis.pen.weight;
        let parts = plan::by_parts(self.plan, did, &axis);
        let [other, done] = parts.map(|own| fit.stroke(&own, weight));
        own.set_plan(other);
        own.set_done(done);
    }

    fn show_report(
        &self,
        own: &ui::Check<'_>,
        fit: Fit,
        text: &str,
        goes: Goes,
        page: usize,
    ) -> Vec<Key> {
        let p = &self.places;
        let columns = p.report;
        let room = Room {
            columns: columns.count,
            lines: columns.lines,
            most: [columns.most, columns.most - columns.indent].map(|own| own / p.small),
        };
        let mut pages = report::pages(text, room);
        let count = pages.len();
        let page = page.min(count.saturating_sub(1));
        own.set_which(match count {
            0 | 1 => SharedString::new(),
            _ => slint::format!("Page {} of {count}", page + 1),
        });
        own.set_turns_back(page > 0);
        let shown = if count > 0 {
            pages.swap_remove(page)
        } else {
            Vec::new()
        };
        let shown = shown.into_iter().map(|line| {
            let indent = if line.goes_on { columns.indent } else { 0. };
            let left = columns.left + line.column as f32 * columns.column + indent;
            ui::ReportLine {
                key: line.key.into(),
                text: line.text.into(),
                left: left * fit.px,
                base: (columns.base + line.row as f32 * columns.pitch) * fit.px,
            }
        });
        own.set_report(rows(shown));

        let goes_on = page + 1 < count;
        let next = key("Next page", "Enter", ui::Kind::Tap, Press::NextPage);
        let nothing = key("Send nothing", "Esc", ui::Kind::Tap, Press::Done);
        let sends = |text| key(text, "", ui::Kind::Tap, Press::Send);
        let open = match goes {
            Goes::To(form::Goes::InTheAddress) => sends("Open on GitHub"),
            Goes::To(form::Goes::ByTheClipboard) => sends("Copy and open"),
            Goes::To(form::Goes::Nowhere) | Goes::ByHand => {
                key("Done", "Enter", ui::Kind::Tap, Press::Done)
            }
        };
        let last = if goes_on { next } else { open };
        // both are as wide as the wider one, for neither is the one to take, and no page has them elsewhere
        let keys = if open.press == Press::Send {
            let least = p.width_of(nothing.text).max(p.width_of(open.text));
            self.end_row(&[nothing, last], least)
        } else {
            self.end_row(&[last], 0.)
        };
        let room = keys[0].1 - p.keys_gap - p.sends_left;
        let sends = match goes {
            _ if goes_on => String::new(),
            Goes::To(own) => form::sends(own, &format!("“{}”", open.text), text),
            Goes::ByHand => form::by_hand(form::FORMS),
        };
        let most = p.sends_most.min(room) / p.note;
        let sends = sends.lines().flat_map(|own| fold(own, false, most));
        own.set_sends(lines(sends.collect()));
        let shown = keys.iter().map(|own| own.0).collect();
        self.lay(own, placed(keys.into_iter(), fit, self.careful));
        shown
    }
}

/// "Now" on the plan, with its upright from `high` down.
fn draw_now(own: &ui::Check<'_>, p: &Places, fit: Fit, axis: &Axis, high: f32, now: Vec2) {
    // beside the end of the plan, which goes down itself, there is no other line down
    let on_end = axis.ends().iter().any(|x| (x - now.x).abs() < p.now / 2.);
    let low = if on_end { now.y } else { axis.ground };
    let way = Path::round(&[high, low].map(|y| vec2(0., y)), 0.);
    let [dash, space] = p.dash;
    own.set_now(fit.place(now));
    own.set_dashes(fit.stroke(&way.dashed(dash, space), p.thin.weight));
}

fn placed(
    keys: impl Iterator<Item = (Key, f32, f32)>,
    fit: Fit,
    careful: bool,
) -> Vec<ui::CheckKey> {
    let placed = keys.map(|(own, left, width)| ui::CheckKey {
        text: own.text.into(),
        shortcut: own.shortcut.into(),
        kind: own.kind,
        left: left * fit.px,
        width: width * fit.px,
        careful: careful || own.press == Press::Send,
    });
    placed.collect()
}

fn lines(own: Vec<String>) -> ModelRc<SharedString> {
    rows(own.into_iter().map(SharedString::from))
}

fn rows<T: Clone + 'static>(own: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::from(std::rc::Rc::new(own.collect::<VecModel<T>>()))
}
