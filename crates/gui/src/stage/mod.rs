//! What goes on between two pictures: the ride goes on, the rider moves, and the screen shows it.
mod anew;
#[cfg(test)]
mod anew_tests;
#[cfg(test)]
mod brake_tests;
mod check;
#[cfg(test)]
mod check_pictures;
#[cfg(test)]
mod check_tests;
mod days;
#[cfg(test)]
mod doubt_tests;
mod files;
#[cfg(test)]
mod files_tests;
mod filling;
#[cfg(test)]
mod gone_tests;
mod launch;
#[cfg(test)]
mod max_heart_tests;
mod news;
#[cfg(test)]
mod news_tests;
#[cfg(test)]
mod offer_tests;
mod over;
#[cfg(test)]
mod picture;
#[cfg(test)]
mod question_tests;
#[cfg(test)]
mod ride_tests;
mod rider;
#[cfg(test)]
mod rider_tests;
mod show;
#[cfg(test)]
mod show_ride_tests;
#[cfg(test)]
mod start_tests;
#[cfg(test)]
mod tests;
mod tones;
#[cfg(test)]
mod twice_tests;
#[cfg(test)]
mod why_tests;
mod wishes;

use crate::{
    calendar::Calendar,
    card::Card,
    diary::{Diary, Ride as OldRide},
    feed::{
        Feed, Tick,
        devices::Devices,
        event::Sensor,
        live::{Recorded, beside::Beside},
        posture::Grind,
        today::{Offers, Why},
    },
    first::First,
    ink,
    launch::Launch,
    machine::Machine,
    own::Own,
    places::{Fit, Places},
    progress::Progress,
    rider::{Layer, Loaded, Ride, View, Who},
    screen::Screen,
    settings::Panel,
    summary::Summary,
    title::{Kind, Title},
    tones::{Cue, Cues},
    ui,
};
use anyhow::Result;
use chrono::NaiveDate;
use rider::{Ordered, effort};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, rc::Rc, sync::mpsc::Receiver};
use takeapull_core::workout::{Scaling, Workout, WorkoutId};
use takeapull_core::{device::AdapterState, session::FrontReason, text};
use takeapull_ride::check::words::DOUBT;
use takeapull_store::Figure;
use wishes::Wish;

pub use wishes::Outside;

/// Seconds from one picture to the next. More of them cost more than the app may take of the computer.
const FRAME: f64 = 1. / 30.;
/// The same while the title runs: it is fast, and over soon.
const TITLE_FRAME: f64 = 1. / 60.;
/// The title goes on by no more than this from one picture to the next. Where a picture comes late it waits, and nothing of
/// it is lost.
const TITLE_MOST: f64 = 0.05;
/// Seconds that are ridden before the first picture, so that nothing in it is just beginning.
const BEFORE: f64 = 8.;

/// What is on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    /// The title, for so many seconds.
    Title(f64),
    First,
    /// The trainer is to wake up, and then the ride can begin.
    Launch,
    /// The move from the first screen into the ride, or to where the trainer wakes up, for so many seconds.
    Leaving(f64),
    Ride,
    /// The move out of it, for so many seconds.
    Rising(f64),
    Summary,
    Calendar,
    Progress,
    Settings,
    /// The check of the trainer.
    Check,
}

/// What the app is about: the ride and its sensors, and what belongs to the rider.
pub struct World {
    pub feed: Feed,
    pub devices: Devices,
    pub own: Own,
    pub diary: Diary,
    /// Somebody has asked for the workout of the feed, and what is planned does not matter.
    pub asked: bool,
    /// The day on which that was ridden, if it was the last ride.
    pub last_on: Option<NaiveDate>,
    /// What goes on beside the pictures. Without a window it is nothing.
    pub beside: Beside,
}

pub struct Stage {
    ui: ui::App,
    feed: Feed,
    devices: Devices,
    own: Own,
    diary: Diary,
    /// The workout that was named on the command line.
    asked: Option<WorkoutId>,
    /// The workout that was ridden last, or that is to be the first one.
    last: Rc<Workout>,
    last_on: Option<NaiveDate>,
    shown: Shown,
    wishes: Rc<RefCell<Vec<Wish>>>,
    /// While it runs.
    title: Option<Title>,
    first: First,
    calendar: Calendar,
    progress: Progress,
    /// The day for which a workout is looked for.
    put_on: Option<NaiveDate>,
    screen: Screen,
    /// While the trainer is waited for, and on the way there.
    launch: Option<Launch>,
    checks: check::Checks,
    /// Of the ride that is over.
    summary: Option<Summary>,
    /// The ride on the summary, if it is stored.
    told: Option<Rc<OldRide>>,
    /// The summary was opened from the calendar.
    from_calendar: bool,
    /// The ride on the summary, if it could not be stored.
    unsaved: Option<Recorded>,
    /// Somebody wants to leave it there.
    asks: bool,
    /// The summary has said that the trainer may still hold a load, and that is still so.
    says_it_holds: bool,
    panel: Panel,
    machine: Machine,
    /// Workouts of the rider's own on their way here.
    files: files::Files,
    /// What other programs are to show.
    outside: Vec<Outside>,
    /// Another window of the app, to the simulator or back.
    anew: anew::Anew,
    filling: filling::Filling,
    beside: Beside,
    /// What there is to hear, and what of it nobody has heard yet.
    cues: Cues,
    heard: Vec<Cue>,
    /// Second of the ride, and what there is to say about it.
    now: f64,
    tick: Tick,
    fit: Fit,
    /// Where the rider is on the ride.
    view: View,
    card: Option<Card>,
    who: Option<Who>,
    rider: Option<Loaded>,
    /// A rider who is still being read.
    coming: Option<Receiver<Result<Loaded>>>,
    ride: Ride,
    grind: Grind,
    /// The last cadence that was measured.
    cadence: f64,
    layer: Layer,
    fetch: Option<Ordered>,
    /// The rider has moved since he was drawn.
    moved: bool,
    /// He sits still, whatever is set, because the window is drawn by the processor.
    still: bool,
    /// The window is about to go, and has waited for the trainer for so many seconds.
    stays: Option<f64>,
}

impl Stage {
    /// Begins on the first screen, or at a second of the ride. Whoever has never ridden begins where the trainer wakes up.
    pub fn new(ui: ui::App, world: World, at: Option<f64>) -> Self {
        let World {
            mut feed,
            devices,
            own,
            mut diary,
            asked,
            last_on,
            beside,
        } = world;
        ink::tell(&ui);
        diary.tell(feed.notes());
        ui.global::<ui::Tokens>()
            .set_less(own.settings().less_motion);
        let pause = ui.global::<ui::Pause>();
        pause.set_feels(feed.source().feels);
        let doubt: VecModel<SharedString> = DOUBT.lines().map(SharedString::from).collect();
        pause.set_doubt(ModelRc::new(doubt));
        feed.measure_by(own.ftp());
        let last = Rc::new(feed.workout().clone());
        let places = Places::read(&ui);
        let began = at.map(|_| feed.begin(own.store().cloned(), beside.clone()));
        if let Some(Err(error)) = &began {
            text::note(format!("This workout cannot be ridden: {error}"));
        }
        let at = at.filter(|_| matches!(began, Some(Ok(()))));
        let now = at.map_or(0., |at| (at - BEFORE).max(0.));
        if at.is_some() {
            feed.go_to(now);
        }
        let tick = feed.at(now);
        // whoever has never ridden sees one workout, and why it is that one
        let front = own.is_new().then_some(FrontReason::FirstRide);
        let why = Why {
            front,
            ..Why::default()
        };
        let asked = asked.then(|| last.id());
        let offers = Offers::new(
            &last,
            why,
            diary.library(),
            feed.source().simulated,
            Scaling::new(own.ftp()),
        );
        let mut screen = Screen::new(places);
        screen.set_highest_heart(own.settings().max_hr_bpm);
        let mut stage = Self {
            shown: if at.is_some() {
                Shown::Ride
            } else {
                Shown::First
            },
            wishes: Rc::default(),
            title: None,
            first: First::new(&ui, offers),
            calendar: Calendar::new(&ui),
            progress: Progress::new(&ui),
            put_on: None,
            screen,
            launch: None,
            checks: check::Checks::default(),
            summary: None,
            told: None,
            from_calendar: false,
            unsaved: None,
            asks: false,
            says_it_holds: false,
            panel: Panel::new(&ui),
            machine: Machine::default(),
            files: files::Files::default(),
            outside: Vec::new(),
            anew: anew::Anew::default(),
            filling: filling::Filling::default(),
            beside,
            cues: Cues::default(),
            heard: Vec::new(),
            ride: Ride::new(tick.pose, tick.cadence.value.unwrap_or(0.), effort(&tick)),
            grind: Grind::default(),
            cadence: tick.cadence.value.unwrap_or(0.),
            ui,
            feed,
            devices,
            own,
            diary,
            asked,
            last,
            last_on,
            now,
            tick,
            fit: Fit::default(),
            view: View::default(),
            card: None,
            who: None,
            rider: None,
            coming: None,
            layer: Layer::default(),
            fetch: None,
            moved: true,
            still: false,
            stays: None,
        };
        if at.is_some() {
            stage.leave_out_silent();
        } else if stage.own.is_new() {
            stage.launch = Some(Launch::new(true, &stage.own));
            stage.wait_for_trainer();
        } else {
            stage.renew_first();
            stage.begin_anew();
        }
        stage.refit();
        stage.show();
        stage
    }

    /// Shows the title before the first screen.
    pub fn open(&mut self, kind: Kind) {
        if !matches!(self.shown, Shown::First | Shown::Launch) {
            return;
        }
        let p = self.screen.places();
        self.title = Some(Title::new(&self.ui, kind, &self.first.chart(p), p));
        self.shown = Shown::Title(0.);
        self.show();
    }

    /// Whether the title runs.
    pub fn opens(&self) -> bool {
        self.title.is_some()
    }

    /// Seconds from this picture to the next one.
    pub fn frame(&self) -> f64 {
        if self.opens() { TITLE_FRAME } else { FRAME }
    }

    /// Whether somebody rides now, and nothing on the screen waits for a hand.
    pub fn is_hands_free(&self) -> bool {
        match self.shown {
            Shown::Ride => !self.tick.paused && !self.ui.global::<ui::News>().get_unfolded(),
            Shown::Check => self.ui.global::<ui::Check>().get_page() == ui::CheckPage::Ride,
            _ => false,
        }
    }

    /// The ride is at its beginning again.
    fn begin_anew(&mut self) {
        self.now = 0.;
        self.look();
        self.cadence = self.tick.cadence.value.unwrap_or(0.);
        self.ride = Ride::new(self.tick.pose, self.cadence, effort(&self.tick));
        self.grind = Grind::default();
        self.screen.again();
        self.cues = Cues::default();
        self.moved = true;
    }

    /// Nothing moves from now on that need not, whatever is set.
    pub fn keep_still(&mut self) {
        self.still = true;
        self.heed_settings();
        self.refit();
        self.show();
    }

    /// What is set works at once.
    fn heed_settings(&mut self) {
        let own = self.own.settings();
        let (who, less) = (who(own.rider), own.less_motion || self.still);
        let highest_heart = own.max_hr_bpm;
        if let Some(card) = self.card.clone()
            && self.who.is_some_and(|own| own != who)
        {
            self.read_rider(who, card);
        }
        let tokens = self.ui.global::<ui::Tokens>();
        if tokens.get_less() != less {
            tokens.set_less(less);
            self.screen = Screen::new(Places::read(&self.ui));
            self.screen.fit(self.fit);
        }
        self.screen.set_highest_heart(highest_heart);
    }

    /// Goes on with what was set there.
    fn leave_settings(&mut self) {
        self.panel.close(&mut self.devices);
        self.moved = true;
        if self.feed.ftp() != self.own.ftp() {
            self.feed.measure_by(self.own.ftp());
            self.renew_first();
            self.look();
        }
    }

    /// How the ride stands now.
    fn look(&mut self) {
        let waited = self.tick.waits;
        self.tick = self.feed.at(self.now);
        // an engine has a clock of its own, and that of a ride begins with its first second
        if matches!(self.feed, Feed::Live(_)) {
            self.now = self.tick.seconds;
        }
        if self.tick.waits {
            self.tick = self.devices.tell(self.tick.clone());
        }
        // a picture has no folder, and shows what is true of a window
        self.tick.unsaved &= !self.own.is_paper();
        if waited && !self.tick.waits {
            self.screen.again();
        }
    }

    /// What other programs are to show now.
    pub fn outside(&mut self) -> Vec<Outside> {
        std::mem::take(&mut self.outside)
    }

    /// The window is about to go, and waits only for the trainer. It goes on until then and nothing new begins on it: a ride
    /// that has ended by that does not lead to its summary any more. `late`: so long ago was the last picture. The next one
    /// brings that time along, and it is no part of the wait.
    pub fn stay(&mut self, late: f64) {
        self.stays.get_or_insert(-late);
        self.feed.stay();
    }

    /// The trainer is to let go. Says whether it has, and waits only until that is known.
    pub fn lets_go(&mut self) -> bool {
        self.feed.lets_go()
    }

    /// The app closes. A ride that is under way ends and the trainer lets go, and then the ride is stored and what is not
    /// written yet is written. A folder that hangs is not waited for. Says whether the trainer has confirmed that it let go.
    /// Once more is only one more try to store the ride.
    pub fn close(&mut self) -> bool {
        // the trainer first: it does not wait for any file
        let has_let_go = self.feed.close();
        if let Feed::Live(own) = &mut self.feed
            && let Some(own) = own.recorded()
        {
            self.settle(own);
        }
        self.save_again();
        if self.own.answers() {
            self.own.write();
            self.diary.finish_copies();
        }
        has_let_go
    }

    /// Who rides.
    pub fn who(&self) -> Who {
        who(self.own.settings().rider)
    }

    pub fn bluetooth(&self) -> AdapterState {
        self.devices.bluetooth()
    }

    /// Rides up to a second, in steps of a frame.
    pub fn ride_to(&mut self, at: f64) {
        // by the time that is over and not by that of the ride, which stands still when the ride has ended
        for seconds in frames(at - self.now) {
            self.go_on(seconds);
        }
        // that was before
        self.heard.clear();
    }

    /// The time goes on by so many seconds, and there is a picture of it.
    pub fn go_on(&mut self, seconds: f64) {
        self.go_on_unseen(seconds);
        self.refit();
        self.show();
    }

    /// The same without a picture. What the rider asked for happens, but the screen stays as it is, and Slint has nothing to
    /// draw.
    pub fn go_on_unseen(&mut self, seconds: f64) {
        if let Some(coming) = &self.coming
            && let Ok(rider) = coming.try_recv()
        {
            self.coming = None;
            self.moved = true;
            match rider {
                Ok(rider) => (self.rider, self.layer) = (Some(rider), Layer::default()),
                // the numbers are what matters on a ride
                Err(error) => text::note(format!("There is no picture of the rider: {error:#}")),
            }
        }
        // nothing waits for the disk as long as the trainer may hold a load
        if !self.feed.rides() && !self.feed.checks() {
            self.own.go_on(seconds);
        }
        self.stays.iter_mut().for_each(|own| *own += seconds);
        self.turn_day();
        self.look_for_copy();
        let leave = self.screen.places().leave;
        match &mut self.shown {
            Shown::First
            | Shown::Summary
            | Shown::Calendar
            | Shown::Progress
            | Shown::Launch
            | Shown::Check => {}
            Shown::Settings => self.panel.go_on(seconds),
            Shown::Title(gone) => {
                *gone += seconds.min(TITLE_MOST);
                if self.title.as_ref().is_none_or(|own| *gone >= own.length()) {
                    let leaves = self.launch.is_some();
                    self.shown = if leaves {
                        Shown::Leaving(0.)
                    } else {
                        Shown::First
                    };
                }
            }
            Shown::Leaving(gone) | Shown::Rising(gone) if *gone + seconds < leave => {
                *gone += seconds;
            }
            Shown::Leaving(_) if self.launch.is_some() => self.wait_for_trainer(),
            Shown::Leaving(_) => self.shown = Shown::Ride,
            Shown::Rising(_) => self.shown = Shown::Summary,
            Shown::Ride => self.now += seconds,
        }
        // whoever wants to ride without a trainer turns its pedals, and so does whoever looks for his own
        self.devices
            .wait(self.launch.is_some() && !self.feed.checks());
        let asked = self.shown == Shown::Launch
            || self.panel.looks_for(Sensor::Power)
            || self.check_has_rider() && !self.is_checked();
        self.feed.ask_to_pedal(asked);
        self.feed.go_on(seconds);
        self.devices.go_on(seconds);
        if let Some(own) = self.devices.in_use() {
            self.own.keep(own);
        }
        let mut wishes = self.wishes.take();
        wishes.retain(|_| self.stays.is_none());
        wishes.into_iter().for_each(|wish| self.grant(wish));
        self.look();
        if self.shown == Shown::Ride {
            self.pedal(seconds);
            self.listen_to_ride();
            if self.tick.over {
                self.rise();
            }
        } else if self.shown == Shown::Launch {
            self.listen_to_trainer(seconds);
        } else if self.shown == Shown::Check {
            self.go_on_with_check(seconds);
        } else if self.shown == Shown::Settings {
            self.rest();
        }
        self.look_at_trainer();
        self.look_for_newer(seconds);
    }
}

/// So many seconds as frames, the last one only as long as is left.
fn frames(seconds: f64) -> impl Iterator<Item = f64> {
    let whole = (seconds / FRAME).floor().max(0.);
    let rest = seconds - whole * FRAME;
    let frames = std::iter::repeat_n(FRAME, whole as usize);
    frames.chain((rest > 0.).then_some(rest))
}

const fn who(own: Figure) -> Who {
    match own {
        Figure::Her => Who::Her,
        Figure::Him => Who::Him,
    }
}
