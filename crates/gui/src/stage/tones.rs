//! What is to be heard. A window plays it at once, and without one it goes into a file.
use super::{Shown, Stage};
use crate::{
    feed::{Feed, live::beside::Beside},
    launch::Launch,
    tones::Cue,
};
use takeapull_core::session::{Background, Choice};

impl Stage {
    /// What there has been to hear since this was asked the last time, where nobody hears it at once.
    pub fn cues(&mut self) -> Vec<Cue> {
        std::mem::take(&mut self.heard)
    }

    /// What goes on beside the pictures of the next ride. Whoever has switched the tones off hears none.
    pub(super) fn beside(&self) -> Beside {
        let mut own = self.beside.clone();
        own.hears = own.hears.filter(|_| self.own.has_tones());
        own.background = self.background();
        own
    }

    /// What the session is to say of the rider, and of how he came to this workout.
    fn background(&self) -> Background {
        let ridden = self.feed.workout();
        let rider = self.own.settings().background();
        // one that was named on the command line was not offered
        if self.asked == Some(ridden.id()) {
            let choice = Some(Choice::named(ridden.origin));
            return Background { choice, ..rider };
        }
        let mut own = self.first.offered(ridden.id(), rider);
        // the first launch shows one workout and no other
        if self.launch.as_ref().is_some_and(Launch::is_first) {
            let offers = own.candidate_workout_ids.iter_mut();
            offers.for_each(|offers| offers.truncate(1));
        }
        own
    }

    pub(super) fn listen_to_ride(&mut self) {
        let step = self.tick.step.filter(|_| !self.tick.over);
        let cue = self.cues.hear(step, self.tick.paused);
        // an engine tells them by itself
        let told = matches!(self.feed, Feed::Live(_)) && self.beside.hears.is_some();
        if let Some(cue) = cue.filter(|_| self.own.has_tones() && !told) {
            self.tell_cue(cue);
        }
    }

    /// Whoever switches the tones on hears one.
    pub(super) fn try_tones(&mut self, had_them: bool) {
        if !had_them && self.own.has_tones() {
            self.tell_cue(Cue::Change);
        }
    }

    pub(super) fn tell_cue(&mut self, cue: Cue) {
        match &self.beside.hears {
            Some(hears) => hears(cue),
            None => self.heard.push(cue),
        }
    }

    /// Whether somebody rides, or is about to.
    pub fn rides(&self) -> bool {
        matches!(self.shown, Shown::Leaving(_) | Shown::Ride)
    }
}
