//! The check of the trainer on the stage: the way to it and from it, and what the rest of the app does for it.
#[cfg(any(test, debug_assertions))]
use crate::check::made_up::{Pretended, State};
use crate::{
    check::{
        Ask,
        flow::{Does, Flow, Known},
    },
    feed::{Feed, Tick, event::Sensor, posture::Grind},
    own::Own,
    places::{Fit, Places},
    rider::Ride,
    ui,
};
use std::sync::mpsc::{Receiver, TryRecvError};
use takeapull_ride::{awake::Beat, check::CheckPlan};

use super::{Outside, Shown, Stage, effort};

/// What is on the screen of the check.
pub(super) enum OnCheck {
    Real(Box<Flow>),
    /// A state that nobody has ridden, for pictures of the screens. No shipped app has them.
    #[cfg(any(test, debug_assertions))]
    MadeUp(Box<Pretended>),
}

/// Everything of the check that the stage has to know.
#[derive(Default)]
pub(super) struct Checks {
    pub on: Option<OnCheck>,
    /// What is asked of the legs, as it was set last.
    plan: CheckPlan,
    /// The rider came from the settings, and not from the screen on which the trainer wakes up.
    from_settings: bool,
    /// Another window has the keys.
    behind: bool,
    /// The browser is asked to open the form. It says whether it did.
    form: Option<Receiver<bool>>,
}

impl OnCheck {
    fn has_rider(&self) -> bool {
        match self {
            Self::Real(own) => own.has_rider(),
            #[cfg(any(test, debug_assertions))]
            Self::MadeUp(own) => own.has_rider(),
        }
    }

    fn is_ride(&self) -> bool {
        match self {
            Self::Real(own) => own.is_ride(),
            #[cfg(any(test, debug_assertions))]
            Self::MadeUp(own) => own.is_ride(),
        }
    }

    fn pedals(&self) -> bool {
        match self {
            Self::Real(own) => own.pedals(),
            #[cfg(any(test, debug_assertions))]
            Self::MadeUp(own) => own.pedals(),
        }
    }

    fn tick(&self, base: Tick) -> Tick {
        match self {
            Self::Real(own) => own.tick(base),
            #[cfg(any(test, debug_assertions))]
            Self::MadeUp(own) => own.tick(base),
        }
    }

    fn show(&mut self, ui: &ui::App, p: &Places, fit: Fit) {
        match self {
            Self::Real(own) => own.show(ui, p, fit),
            #[cfg(any(test, debug_assertions))]
            Self::MadeUp(own) => own.show(ui, p, fit),
        }
    }
}

impl Stage {
    /// Shows the check in this state.
    #[cfg(any(test, debug_assertions))]
    pub fn pretend(&mut self, state: State) {
        let own = Pretended::new(&self.ui, state);
        self.checks.on = Some(OnCheck::MadeUp(Box::new(own)));
        self.come_to_check();
        self.show();
    }

    /// Whether there is a trainer in use that can be checked.
    pub(super) fn can_check(&self) -> bool {
        matches!(self.feed, Feed::Live(_))
            && !self.feed.rides()
            && self.devices.own(Sensor::Power).is_some()
    }

    /// Whether the screen on which the trainer wakes up has a key to the check. Not for one that has passed it.
    pub(super) fn offers_check(&self) -> bool {
        let is_new = self.is_simulated() || !self.own.has_passed();
        is_new && self.can_check() && self.devices.connected(Sensor::Power)
    }

    pub(super) fn ask_check(&mut self, ask: Ask) {
        if ask == Ask::Begin {
            return self.open_check();
        }
        let Some(OnCheck::Real(own)) = self
            .checks
            .on
            .as_mut()
            .filter(|_| self.shown == Shown::Check)
        else {
            return;
        };
        let does = match ask {
            Ask::Begin => None,
            Ask::Press(place) => own.press_at(place),
            Ask::Key(key) => own.press_by(key),
            Ask::Stop => own.stop(),
            Ask::Copy => own.copy(),
            Ask::TurnBack => {
                own.turn_page(-1);
                None
            }
            Ask::Easier(by) => {
                own.set_easy(by, None);
                None
            }
            Ask::Easy(to) => {
                own.set_easy(0, Some(to));
                None
            }
        };
        self.checks.plan = own.plan();
        if let Some(does) = does {
            self.do_for_check(does);
        }
    }

    /// To the screen before the check.
    fn open_check(&mut self) {
        let from_settings = match self.shown {
            Shown::Launch if self.offers_check() => false,
            Shown::Settings if self.can_check() => true,
            _ => return,
        };
        let Some(trainer) = self.devices.own(Sensor::Power) else {
            return;
        };
        if from_settings {
            self.leave_settings();
        }
        let known = Known {
            trainer,
            plan: self.checks.plan,
            simulated: self.is_simulated(),
            day: self.diary.today(),
        };
        let own = Flow::new(&self.ui, known);
        self.checks.on = Some(OnCheck::Real(Box::new(own)));
        self.checks.from_settings = from_settings;
        self.come_to_check();
    }

    fn come_to_check(&mut self) {
        self.shown = Shown::Check;
        self.screen.again();
        self.moved = true;
        self.go_on_with_check(0.);
        let cadence = self.tick.cadence.value.unwrap_or(0.);
        self.ride = Ride::new(self.tick.pose, cadence, effort(&self.tick));
        self.grind = Grind::default();
    }

    fn do_for_check(&mut self, does: Does) {
        match does {
            Does::Begin(plan) => {
                // from here until it is over nothing is
                self.own.write();
                let beside = self.beside();
                let beat = beside.beats.as_ref().map_or_else(Beat::never, |own| own());
                self.feed.check(plan, beside);
                if let Some(OnCheck::Real(own)) = &mut self.checks.on {
                    own.listen(beat);
                }
            }
            Does::Stop => self.feed.stop_check(),
            Does::Feel(free) => self.feed.feel(free),
            Does::Leave { works } => self.leave_check(works),
            Does::Copy(text) => self.ui.invoke_copy(text.into()),
            Does::Open { address, copy } => {
                if let Some(text) = copy {
                    self.ui.invoke_copy(text.into());
                }
                self.outside.push(Outside::Form(address));
            }
        }
    }

    /// To where "Start" is if the trainer works, and else to where the rider came from.
    fn leave_check(&mut self, works: bool) {
        self.checks.on = None;
        self.screen.again();
        self.moved = true;
        match (self.checks.from_settings, works) {
            // there is no way to the settings from there
            (false, _) => self.wait_for_trainer(),
            (true, false) => self.go(ui::Room::Settings),
            (true, true) => {
                self.renew_first();
                self.shown = Shown::First;
                self.begin_anew();
            }
        }
    }

    /// Whether another window has the keys.
    pub fn know_behind(&mut self, behind: bool) {
        self.checks.behind = behind;
    }

    /// The browser is being asked to open the form, and says here whether it did.
    pub fn wait_for_form(&mut self, opened: Receiver<bool>) {
        self.checks.form = Some(opened);
    }

    /// The rhythm goes on, and with it the rider.
    pub(super) fn go_on_with_check(&mut self, seconds: f64) {
        let base = self.devices.tell(self.feed.at(0.));
        let (view, leaves) = (self.feed.view(), self.stays.is_some());
        let found = self.feed.checked();
        let opened = match self.checks.form.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => None,
            Some(own) => {
                self.checks.form = None;
                Some(own.unwrap_or(false))
            }
        };
        let behind = self.checks.behind;
        match &mut self.checks.on {
            Some(OnCheck::Real(own)) => {
                own.doubt(self.feed.holds());
                own.go_on(seconds, view, base.cadence.value, behind, leaves);
                found.into_iter().for_each(|found| own.hear(found));
                opened.into_iter().for_each(|opened| own.opened(opened));
                let passes = own.passes().filter(|_| !self.feed.source().simulated);
                passes.into_iter().for_each(|own| keep(&mut self.own, own));
            }
            #[cfg(any(test, debug_assertions))]
            Some(OnCheck::MadeUp(own)) => own.go_on(seconds),
            None => return,
        }
        let Some(own) = &self.checks.on else { return };
        self.tick = own.tick(base);
        if own.pedals() {
            self.pedal(seconds);
        } else {
            self.rest();
        }
    }

    pub(super) fn show_check(&mut self) {
        if self.check_has_rider() {
            self.screen.show(&self.ui, &self.tick, self.sensors());
        }
        if let Some(check) = &mut self.checks.on {
            check.show(&self.ui, self.screen.places(), self.fit);
        }
        self.ui.set_scene(ui::Scene::Check);
    }

    /// The check, if it is on the screen.
    fn checked(&self) -> Option<&OnCheck> {
        self.checks
            .on
            .as_ref()
            .filter(|_| self.shown == Shown::Check)
    }

    /// Whether the rider is on the bike for it.
    pub(super) fn is_checked(&self) -> bool {
        self.checked().is_some_and(OnCheck::is_ride)
    }

    pub(super) fn check_has_rider(&self) -> bool {
        self.checked().is_some_and(OnCheck::has_rider)
    }

    /// Whether he is there and his pedals stand.
    pub(super) fn check_stands(&self) -> bool {
        let own = self.checked();
        own.is_some_and(|own| own.has_rider() && !own.pedals())
    }

    /// The report will be of something else than the result.
    #[cfg(test)]
    pub fn report_else(&mut self, change: fn(&mut takeapull_ride::check::Findings)) {
        let Some(OnCheck::Real(own)) = &mut self.checks.on else {
            panic!("nobody has ridden a check")
        };
        own.report(change);
    }

    /// Whether its result says now that the trainer may still brake.
    pub(super) fn check_says_it_holds(&self) -> bool {
        matches!(self.checked(), Some(OnCheck::Real(own)) if own.says_it_holds())
    }
}

/// Remembers with the trainer whether it has passed.
fn keep(own: &mut Own, passes: bool) {
    if own.has_passed() != passes {
        own.pass(passes);
    }
}
