//! The way out of the ride: its line goes up into the summary, and from there it is back to the first screen.
use super::{Shown, Stage};
use crate::{
    alert::Answer,
    diary::{Ride as OldRide, Stored},
    feed::{Feed, live::Recorded, past::Past, show_ride, today::first_ride},
    summary::{About, File, Summary},
};
use anyhow::Result;
use std::{path::PathBuf, rc::Rc};
use takeapull_core::{text, workout::Scaling};
use takeapull_store::SurveyPost;

impl Stage {
    /// The rider has had enough. An engine writes the last second down before the ride is over.
    pub(super) fn end(&mut self) {
        match &mut self.feed {
            Feed::Script(_) => self.rise(),
            Feed::Live(own) => own.end(),
        }
    }

    /// The ride is over, and its line goes up into the summary. Where nothing was ridden it is back to the first screen.
    pub(super) fn rise(&mut self) {
        let recorded = match &mut self.feed {
            Feed::Script(own) => {
                let past = Rc::new(own.past(self.now));
                self.last_on = None;
                return self.tell("today".into(), past, File::Demonstration, false);
            }
            Feed::Live(own) => own.recorded(),
        };
        match recorded.and_then(|own| self.settle(own)) {
            Some((ride, file)) => {
                self.tell(self.day_of(&ride), ride.past.clone(), file, ride.simulated);
            }
            None => {
                self.shown = Shown::First;
                self.begin_anew();
            }
        }
    }

    fn tell(&mut self, day: String, past: Rc<Past>, file: File, simulated: bool) {
        let about = About {
            day,
            survey: SurveyPost::default(),
            file,
            unread_s: 0,
            simulated,
        };
        let max_heart = self.own.settings().max_hr_bpm;
        self.summary = Some(Summary::new(&self.ui, past, about, max_heart));
        self.shown = Shown::Rising(0.);
    }

    /// Stores the ride that is over, if somebody has ridden, and says what has become of it.
    pub(super) fn settle(&mut self, own: Recorded) -> Option<(Rc<OldRide>, File)> {
        let ride = Rc::new(self.diary.ride_of(&own, self.own.ftp())?);
        // one that hangs is not asked for anything
        let hangs = own.over.failed && !self.own.answers();
        let stored = if hangs {
            Stored::Not
        } else {
            self.diary.settle(&own)
        };
        let file = match stored {
            Stored::Short => File::Short,
            Stored::Whole => {
                self.diary.copy(&ride);
                self.told = Some(ride.clone());
                File::Writing
            }
            // a picture has no folder, and shows what is true of a window
            Stored::Not if self.own.is_paper() => File::of(&ride.day.to_string(), &ride.past.name),
            Stored::Not => {
                self.unsaved = Some(own);
                File::NotWritten
            }
        };
        // the show ride does not take the place of the workout that was ridden last
        if file != File::Short && !show_ride::is(self.feed.workout()) {
            self.last_on = Some(ride.day);
        }
        Some((ride, file))
    }

    /// Writes a ride once more that could not be stored.
    pub(super) fn save_again(&mut self) {
        if self.unsaved.is_none() || !self.own.answers() {
            return;
        }
        let Some(mut own) = self.unsaved.take() else {
            return;
        };
        match self.diary.save(&mut own) {
            Ok(()) => {
                let survey = self.summary.as_ref().map(|own| own.survey().clone());
                let told = self.settle(own);
                if let (Some((ride, file)), Some(summary)) = (told, &mut self.summary) {
                    summary.set_file(file);
                    if let Some(survey) = survey {
                        self.keep_survey(&ride, &survey);
                    }
                }
            }
            Err(error) => {
                text::note(format!("The ride cannot be stored: {error:#}"));
                self.unsaved = Some(own);
            }
        }
    }

    /// "Done". A ride that is stored nowhere is tried once more, and is not given up without a question.
    pub(super) fn done(&mut self) {
        self.save_again();
        self.asks = self.unsaved.is_some();
        if !self.asks {
            self.go_home();
        }
    }

    /// Whether somebody is to be asked what becomes of the ride on the summary. Said once.
    pub fn asks(&mut self) -> bool {
        std::mem::take(&mut self.asks)
    }

    /// What there is to say of a ride that is stored nowhere, if there is one.
    pub fn unsaved(&mut self) -> Option<String> {
        self.unsaved.as_ref()?;
        self.own.look();
        Some(match self.own.trouble() {
            // the words are made for all rides
            Some(why) => {
                let why = why.replace("their folder", "its folder");
                format!("This ride cannot be saved: {why}.")
            }
            None => "This ride could not be saved.".into(),
        })
    }

    /// What somebody says to that on the summary.
    pub fn answer(&mut self, answer: Answer) {
        if self.shown != Shown::Summary {
            return;
        }
        match answer {
            Answer::TryAgain => self.done(),
            Answer::GiveUp => self.go_home(),
        }
    }

    /// The ride that is stored nowhere is not wanted.
    pub fn give_up(&mut self) {
        self.unsaved = None;
    }

    /// Looks whether the trainer has let go: of the ride on the summary, or of one before the app was opened. The first screen
    /// says it, and so does the one on which the trainer wakes up.
    pub(super) fn look_at_trainer(&mut self) {
        let holds = self.feed.holds();
        self.first.set_holds(holds);
        if let Some(launch) = &mut self.launch {
            launch.set_holds(holds);
        }
        self.says_it_holds |= matches!(self.shown, Shown::First | Shown::Launch);
        if let Some(summary) = self.summary.as_mut().filter(|_| !self.from_calendar) {
            summary.set_holds(holds);
            self.says_it_holds |= self.shown == Shown::Summary;
        }
        self.says_it_holds |= self.check_says_it_holds();
        self.says_it_holds &= holds;
    }

    /// Whether the rider has read on a screen that the trainer may still hold a load.
    pub fn says_it_holds(&self) -> bool {
        self.says_it_holds
    }

    /// Looks whether the file for the rider is there by now.
    pub(super) fn look_for_copy(&mut self) {
        if let Some(summary) = &mut self.summary
            && *summary.file() == File::Writing
            && let Some(ride) = &self.told
            && let Some(copy) = self.diary.copied(ride, self.feed.steps())
        {
            summary.set_file(file(copy));
        }
    }

    /// Back to the first screen, with the workout in front that has just been ridden. After the show ride it is the one that
    /// was there before, or the first of the library.
    pub(super) fn go_home(&mut self) {
        let summary = self.summary.take();
        let short = summary.is_some_and(|own| *own.file() == File::Short);
        self.feed.again();
        // a ride that is not kept changes nothing there
        if !short {
            let own = self.feed.workout();
            let next = match [own, &*self.last].map(show_ride::is) {
                [false, _] => Some(own),
                [true, true] => first_ride(self.diary.library(), Scaling::new(self.own.ftp())),
                [true, false] => None,
            };
            if let Some(next) = next {
                self.last = Rc::new(next.clone());
            }
            self.first.forget_opened();
            self.renew_first();
        }
        (self.told, self.unsaved) = (None, None);
        self.shown = Shown::First;
        self.begin_anew();
    }
}

/// What there is to say of a file that was to be written.
pub(super) fn file(written: Result<PathBuf>) -> File {
    match written {
        Ok(path) => {
            let name = path.file_name().unwrap_or_default();
            File::There(name.to_string_lossy().into_owned())
        }
        Err(error) => {
            text::note(format!("The file of the ride cannot be written: {error:#}"));
            File::NotWritten
        }
    }
}
