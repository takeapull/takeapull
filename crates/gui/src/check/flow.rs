//! The way through a check of the trainer: before it, on the bike, the questions, the result and the report. What a check
//! finds, what is asked and in which order, and what comes out of it says `takeapull_ride::check`. Here is what the keys do.
use super::{
    Before, Check, Goes, Page, Press,
    outcome::Outcome,
    rhythm::Rhythms,
    says::{Question, Window},
};
use crate::{
    feed::{Tick, live::Checked},
    places::{Fit, Places},
    ui,
};
use chrono::{Datelike, NaiveDate};
use takeapull_ride::{
    VERSION,
    awake::Beat,
    check::{About, Brake, CheckPlan, Findings, Now, Verdict, View, form, judge, words},
};

/// For so many seconds after "Start" nothing stops the check: a double click is no wish to stop. There is no load yet. And
/// for so long a page that has just come takes no press that was meant for the one before it.
const SOON: f64 = 0.5;
/// A key that comes so soon after the computer has woken up has woken it.
const WAKES: f64 = 2.;
/// It is said for so long that a key has done nothing else.
const NOTED: f64 = 10.;

/// What the rest of the app is to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Does {
    Begin(CheckPlan),
    Stop,
    /// Whether the pedals turn freely, as the rider says. None: he is not sure.
    Feel(Option<bool>),
    /// Nobody wants to know more. `works`: a ride can begin.
    Leave {
        works: bool,
    },
    /// The whole report goes to the clipboard.
    Copy(String),
    /// This address goes to the browser. With `copy` that is on the clipboard before.
    Open {
        address: String,
        copy: Option<String>,
    },
}

/// What a check has found, and what has been answered to it.
struct Found {
    own: Box<Findings>,
    last: Option<words::Question>,
    outcome: Outcome,
    /// The way of the report, once somebody has looked at it.
    form: Option<form::Form>,
    /// The browser is being asked to open that.
    opens: bool,
}

/// Whether a key stops this check, or has only woken the computer. It begins anew with every check.
#[derive(Default)]
struct Stopping {
    /// Somebody has stopped it.
    stopped: bool,
    /// Tells when the computer has slept.
    beat: Option<Beat>,
    /// So many seconds ago the computer woke up.
    woke: Option<f64>,
    /// So many seconds ago a key did nothing but wake it.
    noted: Option<f64>,
}

impl Stopping {
    fn go_on(&mut self, seconds: f64) {
        let noted = self.noted.map(|ago| ago + seconds);
        self.noted = noted.filter(|ago| *ago < NOTED);
        self.woke = self.woke.map(|ago| ago + seconds);
        self.feel_beat();
    }

    fn feel_beat(&mut self) {
        if self.beat.as_mut().is_some_and(Beat::has_slept) {
            self.woke = Some(0.);
        }
    }

    /// Whether a key stops the check now. Once is enough, and right after a sleep the rider may only have looked for the light.
    fn stop(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        // the key may be here before the next picture
        self.feel_beat();
        if self.woke.is_some_and(|ago| ago < WAKES) {
            (self.woke, self.noted) = (None, Some(0.));
            return false;
        }
        self.stopped = true;
        true
    }
}

pub struct Flow {
    check: Check,
    before: Before,
    simulated: bool,
    /// The day that the report has.
    day: NaiveDate,
    rhythms: Rhythms,
    /// For so many seconds this page has been there.
    age: f64,
    stopping: Stopping,
    /// The last one was ridden in more than one gear, and this one is to be ridden in one.
    in_one_gear: bool,
    found: Option<Found>,
    /// The report is of something else than the result.
    #[cfg(test)]
    reports: fn(&mut Findings),
}

/// What is known before the check begins.
pub struct Known {
    pub trainer: String,
    pub plan: CheckPlan,
    pub simulated: bool,
    pub day: NaiveDate,
}

impl Flow {
    pub fn new(ui: &ui::App, own: Known) -> Self {
        let Known {
            trainer,
            plan,
            simulated,
            day,
        } = own;
        let before = Before {
            trainer,
            plan,
            in_doubt: false,
        };
        Self {
            check: Check::new(ui, Page::Before(before.clone())),
            before,
            simulated,
            day,
            rhythms: Rhythms::default(),
            age: 0.,
            stopping: Stopping::default(),
            in_one_gear: false,
            found: None,
            #[cfg(test)]
            reports: |_| (),
        }
    }

    pub fn has_rider(&self) -> bool {
        self.check.has_rider()
    }

    /// Whether the rider is on the bike for it.
    pub fn is_ride(&self) -> bool {
        self.check.is_ride()
    }

    /// Whether the pedals turn.
    pub fn pedals(&self) -> bool {
        self.rhythms.turns()
    }

    /// What is asked of the legs, for the next time.
    pub fn plan(&self) -> CheckPlan {
        self.before.plan
    }

    /// Whether the rider reads now that the trainer may still brake.
    pub fn says_it_holds(&self) -> bool {
        match self.check.page() {
            Page::Before(own) => own.in_doubt,
            Page::Result(own) => !own.doubt().is_empty(),
            _ => false,
        }
    }

    fn judged(&self) -> Option<Verdict> {
        match self.check.page() {
            Page::Result(own) => Some(own.own.verdict),
            _ => None,
        }
    }

    /// Whether the trainer has passed, at least in part. None: nobody knows, and what was known of it before is still true.
    pub fn passes(&self) -> Option<bool> {
        match self.judged()? {
            Verdict::Works | Verdict::WorksInPart => Some(true),
            Verdict::DoesNotWork => Some(false),
            Verdict::Unclear | Verdict::NotFinished => None,
        }
    }

    pub fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit) {
        self.check.show(ui, p, fit);
    }

    /// What the ride screen has in common with the check.
    pub fn tick(&self, base: Tick) -> Tick {
        self.rhythms.tick(base)
    }

    fn turn_to(&mut self, page: Page) {
        // a click ends the ride, and a second one lands where "Start" was. And with a "Yes" that the pedals turn freely nobody
        // is warned of the brake any more
        let careful = matches!(self.check.page(), Page::Ride { .. })
            || matches!(
                page,
                Page::Question(Question::Asks {
                    what: words::Question::TurnsEasily,
                    ..
                })
            );
        self.check.turn_to(page);
        self.check.comes(careful);
        self.age = 0.;
    }

    /// The time goes on. `view`: how the check stands. `now`: the rhythm that the trainer says without one. `behind`: another
    /// window has the keys. `leaves`: the window goes, and nobody is asked anything any more.
    pub fn go_on(
        &mut self,
        seconds: f64,
        view: Option<View>,
        now: Option<f64>,
        behind: bool,
        leaves: bool,
    ) {
        self.age += seconds;
        let is_cut = |own: &View| {
            matches!(
                own.now,
                Now::LinkDropped | Now::LinkLost | Now::LetGoNeedsLink
            )
        };
        let (now, cut) = match &view {
            Some(own) => (own.rhythm.map(|own| own.value()), is_cut(own)),
            None => (now, false),
        };
        self.rhythms.go_on(seconds, now, cut);
        self.stopping.go_on(seconds);
        let Page::Ride {
            view: last,
            window: was,
        } = self.check.page()
        else {
            return;
        };
        let window = match (self.stopping.noted, behind) {
            (Some(_), _) => Window::Woken,
            (None, true) => Window::Behind,
            (None, false) => Window::Listens,
        };
        let view = View {
            simulated: self.simulated || leaves,
            ..view.unwrap_or(*last)
        };
        if (view, window) != (*last, *was) {
            self.check.turn_to(Page::Ride { view, window });
        }
    }

    /// The key at this place on the screen.
    pub fn press_at(&mut self, place: usize) -> Option<Does> {
        self.press(self.check.key(place)?)
    }

    /// The key that has this one on the keyboard.
    pub fn press_by(&mut self, own: ui::CheckShortcut) -> Option<Does> {
        self.press(self.check.by_shortcut(own)?)
    }

    fn press(&mut self, own: Press) -> Option<Does> {
        // the pages of a report can be turned quickly, but nothing is sent by that
        let is_quick = match own {
            Press::Back | Press::NextPage => true,
            Press::Done => matches!(self.check.page(), Page::Report { .. }),
            _ => false,
        };
        if self.age < SOON && !is_quick {
            return None;
        }
        match own {
            Press::Back => return Some(Does::Leave { works: false }),
            Press::Start => {
                self.stopping = Stopping::default();
                self.turn_to(Page::Ride {
                    view: waiting(self.simulated),
                    window: Window::Listens,
                });
                return Some(Does::Begin(self.before.plan));
            }
            Press::Answer(yes) => return self.answer(yes),
            Press::Done => match self.check.page() {
                // that was no question
                Page::Question(_) => self.ask(),
                Page::Report { .. } => self.show_result(),
                _ => {
                    return Some(Does::Leave {
                        works: self.judged() == Some(Verdict::Works),
                    });
                }
            },
            Press::Again => {
                let own = self.found.take();
                self.in_one_gear = own.is_some_and(|own| own.own.changed_gear == Some(true));
                self.turn_to(Page::Before(self.before.clone()));
            }
            Press::Report => self.show_report(),
            Press::NextPage => self.turn_page(1),
            Press::Send => return self.send(),
        }
        None
    }

    /// Some key, or a click on the ride.
    pub fn stop(&mut self) -> Option<Does> {
        let rides = matches!(self.check.page(), Page::Ride { .. });
        let stops = rides && self.age >= SOON && self.stopping.stop();
        stops.then_some(Does::Stop)
    }

    /// It has begun. `beat`: tells when the computer has slept.
    pub fn listen(&mut self, beat: Beat) {
        self.stopping.beat = Some(beat);
    }

    /// The easy target is another one, by so many watts or to so many. It stays in its range.
    pub fn set_easy(&mut self, by: i32, to: Option<i32>) {
        if !matches!(self.check.page(), Page::Before(_)) {
            return;
        }
        let (least, most) = (CheckPlan::EASY_W.start(), CheckPlan::EASY_W.end());
        let own = to.unwrap_or(i32::from(self.before.plan.easy_w()) + by);
        let own = own.clamp(i32::from(*least), i32::from(*most)) as u16;
        let plan = &mut self.before.plan;
        *plan = CheckPlan::new(own).unwrap_or(*plan);
        self.check.turn_to(Page::Before(self.before.clone()));
    }

    /// Whether the trainer may still hold a load that nobody asks for any more.
    pub fn doubt(&mut self, in_doubt: bool) {
        if std::mem::replace(&mut self.before.in_doubt, in_doubt) != in_doubt
            && matches!(self.check.page(), Page::Before(_))
        {
            self.check.turn_to(Page::Before(self.before.clone()));
        }
    }

    /// The check is over. None: it was cut off, and nobody knows what is on the brake.
    pub fn hear(&mut self, found: Checked) {
        self.stopping.beat = None;
        let Some(mut found) = found else {
            let own = Outcome {
                own: words::Outcome::cut_off(),
                trainer: self.before.trainer.clone(),
                sent: false,
            };
            return self.turn_to(Page::Result(own));
        };
        found.in_one_gear = self.in_one_gear;
        let outcome = outcome(&found, &self.before.trainer);
        self.found = Some(Found {
            own: found,
            last: None,
            outcome,
            form: None,
            opens: false,
        });
        self.ask();
    }

    /// Asks what is to be asked next, and shows the result where there is nothing more to ask.
    fn ask(&mut self) {
        let Some(found) = &mut self.found else {
            return;
        };
        let next = words::Question::due(&found.own, found.last);
        found.last = next.or(found.last);
        let Some(next) = next else {
            found.outcome = outcome(&found.own, &self.before.trainer);
            return self.show_result();
        };
        let doubts = !found.outcome.own.let_go.is_sure();
        self.turn_to(Page::Question(Question::Asks { what: next, doubts }));
    }

    fn answer(&mut self, yes: Option<bool>) -> Option<Does> {
        let Found { own, last, .. } = self.found.as_mut()?;
        let asked = (*last)?;
        asked.answer(own, yes);
        match (asked, yes) {
            // that comes before everything else
            (words::Question::TurnsEasily, Some(false)) => {
                self.turn_to(Page::Question(Question::StopPedalling));
            }
            _ => self.ask(),
        }
        (asked == words::Question::TurnsEasily).then_some(Does::Feel(yes))
    }

    fn show_result(&mut self) {
        if let Some(own) = &self.found {
            self.turn_to(Page::Result(own.outcome.clone()));
        }
    }

    fn show_report(&mut self) {
        let Some(found) = &mut self.found else {
            return;
        };
        let own = &found.own;
        let judged = judge(own);
        #[cfg(test)]
        let own = &{
            let mut own = own.clone();
            (self.reports)(&mut own);
            own
        };
        let day = self.day;
        let about = About::here(VERSION, (day.year(), day.month(), day.day()), None);
        let form::Submission { report, form, goes } = form::Submission::new(own, &judged, &about);
        found.form = (goes != form::Goes::Nowhere).then_some(form);
        let sent = found.outcome.sent;
        self.turn_to(Page::Report {
            text: report.as_str().into(),
            goes: Goes::To(goes),
            page: 0,
            sent,
        });
    }

    /// To another page of the report. There is no key where there is none.
    pub fn turn_page(&mut self, by: isize) {
        let mut own = self.check.page().clone();
        if let Page::Report { page, .. } = &mut own {
            *page = page.saturating_add_signed(by);
            self.turn_to(own);
        }
    }

    #[cfg(test)]
    pub fn report(&mut self, change: fn(&mut Findings)) {
        self.reports = change;
    }

    /// The report as it is, for the clipboard.
    pub fn copy(&self) -> Option<Does> {
        match self.check.page() {
            Page::Report { text, .. } => Some(Does::Copy(text.clone())),
            _ => None,
        }
    }

    fn send(&mut self) -> Option<Does> {
        let Page::Report { text, goes, .. } = self.check.page() else {
            return None;
        };
        let found = self.found.as_mut().filter(|own| !own.opens)?;
        let form = found.form.as_ref()?;
        found.opens = true;
        Some(Does::Open {
            address: form.address.clone(),
            copy: (*goes == Goes::To(form::Goes::ByTheClipboard)).then(|| text.clone()),
        })
    }

    /// Whether a browser has taken the address of the form.
    pub fn opened(&mut self, opened: bool) {
        if let Some(own) = &mut self.found {
            own.opens = false;
            own.outcome.sent |= opened;
        }
        let mut own = self.check.page().clone();
        // the rider may have gone on meanwhile
        match &mut own {
            Page::Report { .. } | Page::Result(_) if opened => self.show_result(),
            Page::Report { goes, .. } => {
                *goes = Goes::ByHand;
                self.turn_to(own);
            }
            _ => {}
        }
    }
}

/// Until the thread of the ride has begun it.
fn waiting(simulated: bool) -> View {
    View {
        now: Now::Linking,
        brake: Brake::Free,
        part: 1,
        left: None,
        second: 0,
        asked_w: None,
        power_w: None,
        rhythm: None,
        aim: None,
        simulated,
    }
}

/// What has come out of a check, for the screen.
pub(super) fn outcome(found: &Findings, trainer: &str) -> Outcome {
    Outcome {
        own: words::outcome(found, &judge(found)),
        trainer: trainer.into(),
        sent: false,
    }
}
