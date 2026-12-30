//! Whether the app may look for a newer version of itself, when it does, and where it says that there is one.
use super::{Outside, Shown, Stage};
use crate::{settings::Ask, ui};
use slint::ComponentHandle;

impl Stage {
    /// Looks for a newer version now and then, as long as nobody rides.
    pub(super) fn look_for_newer(&mut self, seconds: f64) {
        let (wanted, is_quiet) = (self.own.looks_for_newer(), self.is_quiet());
        self.own.news.want(wanted);
        self.own.news.go_on(seconds, is_quiet);
    }

    /// Nobody rides, or is on the way to a ride or from it. That begins with "Start" and ends when the summary is closed.
    pub(super) fn is_quiet(&self) -> bool {
        match self.shown {
            Shown::First | Shown::Calendar | Shown::Progress | Shown::Settings => {
                // the list of the trainers is opened from the screen on which one wakes up, too
                self.launch.is_none() && !self.feed.rides()
            }
            Shown::Title(_)
            | Shown::Launch
            | Shown::Leaving(_)
            | Shown::Ride
            | Shown::Rising(_)
            | Shown::Summary
            | Shown::Check => false,
        }
    }

    /// The settings always have a newer version, and what stands over the screen is there until somebody has answered.
    pub(super) fn show_news(&mut self) {
        let news = self.ui.global::<ui::News>();
        news.set_version(self.own.news.version().unwrap_or_default().into());
        let (asks, tells) = (self.asks_for_newer(), self.tells_of_newer());
        // an open panel goes with what it is about
        if !asks && !tells || (asks, tells) != (news.get_asking(), news.get_telling()) {
            news.set_unfolded(false);
        }
        news.set_asking(asks);
        news.set_telling(tells);
    }

    /// Whether the rider is asked here if the app may look. The simulator never looks, and the test of a trainer has questions
    /// of its own.
    fn asks_for_newer(&self) -> bool {
        let has_room = !matches!(self.shown, Shown::Title(_) | Shown::Check);
        has_room && !self.is_simulated() && self.own.asks_for_newer()
    }

    /// Whether the rider is told here of a newer version: where nobody rides, and as long as he has not answered to it.
    fn tells_of_newer(&self) -> bool {
        self.is_quiet() && !self.asks_for_newer() && self.own.news.is_open()
    }

    /// The answer to the question, from any screen.
    pub(super) fn answer_newer(&mut self, yes: bool) {
        if self.asks_for_newer() {
            let ask = Ask::Newer(usize::from(!yes));
            self.panel.ask(ask, &mut self.own, &mut self.devices);
        }
    }

    /// He does not want to read of that version.
    pub(super) fn skip_news(&mut self) {
        if self.tells_of_newer() {
            self.own.news.answer();
        }
    }

    /// Opens the page of the newer version, which is an answer too. The app itself fetches nothing.
    pub(super) fn read_news(&mut self) {
        self.own.news.answer();
        self.outside.push(Outside::Newer);
    }
}
