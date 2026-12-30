//! The way through the calendar: into a ride of it, into the library for a day, and back.
use super::{Outside, Shown, Stage, over::file};
use crate::{
    calendar::{Ask, Door},
    diary::{Entry, Ride},
    feed::today::{Offer, Offers, Why, all},
    summary::{About, File, Summary},
    ui,
    words::{day_name, day_near},
};
use chrono::NaiveDate;
use std::rc::Rc;
use takeapull_core::{text, workout::Scaling};
use takeapull_store::{Copy, SurveyPost};

impl Stage {
    /// Opens the calendar on the day that comes next.
    pub(super) fn open_calendar(&mut self) {
        self.calendar.open(&mut self.diary, self.own.ftp());
        self.shown = Shown::Calendar;
    }

    /// Back to the calendar as it was left.
    pub(super) fn back_to_calendar(&mut self) {
        self.renew_first();
        self.calendar.renew();
        self.shown = Shown::Calendar;
    }

    pub(super) fn ask_calendar(&mut self, ask: Ask) {
        let ftp = self.own.ftp();
        match self.calendar.ask(ask, &mut self.diary, ftp, self.fit) {
            Some(Door::Ride(ride)) => self.open_ride(ride),
            Some(Door::Library(day)) => self.look_for(day),
            None => {}
        }
    }

    /// Looks for a workout for this day.
    fn look_for(&mut self, day: NaiveDate) {
        let entries = self.diary.on(day, self.own.ftp());
        let planned = entries.iter().find_map(|own| match own {
            Entry::Planned(offer) => Some(offer.as_ref()),
            Entry::Ridden(_) => None,
        });
        let word = day_near(day, self.diary.today());
        self.first.look_for(&word, planned, self.library(true));
        self.put_on = Some(day);
        self.shown = Shown::First;
    }

    /// The workout in front is put on the day for which one was looked for.
    pub(super) fn put(&mut self) {
        if let Some(day) = self.put_on.take() {
            self.diary.put_offer(day, self.first.front());
        }
        self.back_to_calendar();
    }

    /// The summary of a ride in the calendar.
    pub(super) fn open_ride(&mut self, ride: Rc<Ride>) {
        self.diary.finish_copies();
        let about = About {
            day: self.day_of(&ride),
            survey: ride.survey(),
            file: self.file_of(&ride, false),
            unread_s: ride.unread_s,
            simulated: ride.simulated,
        };
        let max_heart = self.own.settings().max_hr_bpm;
        self.summary = Some(Summary::new(&self.ui, ride.past.clone(), about, max_heart));
        (self.told, self.from_calendar) = (Some(ride), true);
        self.shown = Shown::Summary;
    }

    /// What the day of a ride is called.
    pub(super) fn day_of(&self, ride: &Ride) -> String {
        match ride.day == self.diary.today() {
            true => "today".into(),
            false => day_name(ride.day),
        }
    }

    /// The file of a ride. One that there never was is written now, and one that has gone only if it is `asked` for.
    fn file_of(&self, ride: &Ride, asked: bool) -> File {
        let Some(store) = self.diary.store() else {
            return File::Gone;
        };
        let path = match ride.copy(store) {
            Copy::There(path) => Ok(path),
            Copy::Gone(_) if !asked => return File::Gone,
            _ => ride.write_copy(store),
        };
        file(path)
    }

    /// Shows the file of the ride on the summary, or writes it if it is not there.
    pub(super) fn show_file(&mut self) {
        if self.unsaved.is_some() {
            return self.save_again();
        }
        let (Some(ride), Some(store)) = (&self.told, self.diary.store()) else {
            return;
        };
        let there = match ride.copy(store) {
            Copy::There(path) => Some(path),
            _ => None,
        };
        let file = self.file_of(ride, true);
        if let Some(path) = there {
            self.outside.push(Outside::File(path));
        }
        self.summary
            .iter_mut()
            .for_each(|own| own.set_file(file.clone()));
    }

    /// The rider says something of the ride on the summary. That is kept with the ride.
    pub(super) fn say(&mut self, says: impl FnOnce(&mut Summary)) {
        let Some(summary) = &mut self.summary else {
            return;
        };
        says(summary);
        let survey = summary.survey().clone();
        if let Some(ride) = &self.told {
            self.keep_survey(ride, &survey);
        }
    }

    /// Writes down with a ride what was said of it.
    pub(super) fn keep_survey(&self, ride: &Ride, survey: &SurveyPost) {
        if let Err(error) = ride.keep_survey(survey) {
            text::note(format!(
                "What was said of the ride cannot be written: {error}"
            ));
            let kind = error.kind();
            self.feed
                .notes()
                .say("summary", format!("an answer is not saved: {kind}"));
        }
    }

    /// The first screen shows what comes next: what is planned and not ridden, or what was ridden last.
    pub(super) fn renew_first(&mut self) {
        let ftp = self.own.ftp();
        let next = self.diary.next(ftp).filter(|_| self.asked.is_none());
        let day = next.as_ref().map(|own| own.0);
        let front = next.map_or_else(|| self.last.clone(), |own| own.1.workout.clone());
        if *front != *self.feed.workout() {
            self.feed.take(&front);
        }
        let today = self.diary.today();
        let ridden = |own: &Entry| matches!(own, Entry::Ridden(_));
        let done = self.diary.on(today, ftp).iter().any(ridden);
        let mut why = Why::new(today, day, done, self.last_on);
        why.front = why.front.filter(|_| self.asked.is_none());
        self.put_on = None;
        self.first.renew(Offers::new(
            &front,
            why,
            self.diary.library(),
            self.is_simulated(),
            Scaling::new(ftp),
        ));
    }

    /// Everything that there is to look through. `for_day`: to put it on a day, and nobody plans the show ride.
    pub(super) fn library(&self, for_day: bool) -> Rc<[Offer]> {
        let shows = self.is_simulated() && !for_day;
        all(self.diary.library(), shows, Scaling::new(self.own.ftp()))
    }

    /// Another day may have begun.
    pub(super) fn turn_day(&mut self) {
        let looks = matches!(self.shown, Shown::First | Shown::Calendar | Shown::Progress);
        if looks && self.diary.turns() {
            self.calendar.renew();
            self.progress.renew();
            if self.shown != Shown::First || !self.first.is_looking() {
                self.renew_first();
            }
        }
    }

    pub(super) fn show_calendar(&mut self) {
        let (p, ftp) = (self.screen.places(), self.own.ftp());
        self.calendar
            .show(&self.ui, p, self.fit, &mut self.diary, ftp);
        self.ui.set_scene(ui::Scene::Calendar);
    }
}
