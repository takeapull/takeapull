//! Workout files of the rider's own: chosen, dropped on the window, and taken out of the library again. Only as long as
//! nobody rides: on a ride a file does nothing.
use super::{Shown, Stage};
use crate::{
    diary::{Kept, Opened},
    feed::today::Offer,
    first::{
        Told,
        said::{Said, beside, no_dialog, not_back, not_removed, one, refused, removed, several},
    },
    ui,
};
use slint::ComponentHandle;
use std::path::PathBuf;
use takeapull_core::{text, workout::Scaling};
use takeapull_formats::{ImportError, WorkoutFormat};
use takeapull_store::LibraryWorkout;

/// Files on their way.
#[derive(Default)]
pub struct Files {
    /// Some are held over the window, and whether one of them is a workout.
    over: Option<bool>,
    /// Somebody wants to choose some.
    chooses: bool,
}

impl Stage {
    /// Files are held over the window, or none are any more.
    pub fn hold_over(&mut self, files: &[PathBuf]) {
        let is_workout = |own: &PathBuf| WorkoutFormat::from_path(own).is_some();
        self.files.over = (!files.is_empty()).then(|| files.iter().any(is_workout));
    }

    /// The screen on which they can be dropped lies under a word that says so.
    pub(super) fn show_files(&self) {
        let own = self.ui.global::<ui::Files>();
        let over = self.files.over.filter(|_| self.is_quiet());
        own.set_over(over.is_some());
        own.set_opens(over == Some(true));
    }

    pub(super) fn wish_for_files(&mut self) {
        self.files.chooses = self.is_quiet();
    }

    /// Whether somebody wants to choose files now. Said once.
    pub fn chooses(&mut self) -> bool {
        std::mem::take(&mut self.files.chooses)
    }

    /// There is nothing on this system in which files could be chosen.
    pub fn cannot_choose(&mut self) {
        if self.is_quiet() {
            self.say_at_foot(no_dialog());
        }
    }

    /// Opens files. The workout of one comes to the front of today, several open the library, and what does not open is said
    /// at the foot. Where a workout is looked for that is to be put on a day, one is in front there.
    pub fn open_files(&mut self, files: &[PathBuf]) {
        self.files.over = None;
        if files.is_empty() || self.stays.is_some() || !self.is_quiet() {
            return;
        }
        self.own.look();
        let trouble = self.own.trouble();
        let (mut opened, mut refusals) = (Vec::new(), Vec::new());
        for file in files {
            match self.diary.open(file, trouble) {
                Ok(own) => opened.push(own),
                Err(error) => {
                    text::note(format!("This file does not open: {error}"));
                    refusals.push(error);
                }
            }
        }
        match (&opened[..], &refusals[..]) {
            ([], [only]) => self.say_at_foot(refused(only)),
            ([], _) => self.say_at_foot(several(&[], &refusals)),
            ([own], _) => self.open_one(own, &refusals),
            _ => self.open_several(&opened, &refusals),
        }
    }

    fn open_one(&mut self, own: &Opened, refusals: &[ImportError]) {
        let offer = self.offer(&own.own);
        if self.is_for_day() {
            self.first.look_at(self.library(true), &offer);
            let said = beside(own, refusals).map(Told::Said);
            return said.into_iter().for_each(|said| self.first.tell(said));
        }
        self.go_to_first();
        self.first.open(offer, one(own, refusals));
    }

    fn open_several(&mut self, opened: &[Opened], refusals: &[ImportError]) {
        let all = self.library(self.is_for_day());
        let is = |own: &&Offer| opened.iter().any(|other| other.own.workout == *own.workout);
        // the first card of them: files of the rider's own stand before all others
        let Some(front) = all.iter().find(is) else {
            return;
        };
        if !self.is_for_day() {
            self.go_to_first();
        }
        self.first.look_at(all.clone(), front);
        let said = several(opened, refusals);
        let well = refusals.is_empty() && opened.iter().all(|own| own.kept == Kept::New);
        self.first.tell(if well {
            Told::Well(said)
        } else {
            Told::Said(said)
        });
    }

    /// Takes the workout in hand out of the library if it is from a file of the rider's own, or puts it back.
    pub(super) fn remove(&mut self) {
        // a folder that hangs is not touched
        let hangs = !self.own.answers();
        let hangs = self.own.trouble().filter(|_| hangs);
        if self.first.can_undo() {
            match hangs.map(Err).or_else(|| self.diary.put_back()) {
                Some(Ok(own)) => self.renew_library(Some(&self.offer(&own))),
                Some(Err(why)) => self.first.tell(Told::Removed(not_back(why))),
                None => {}
            }
            return;
        }
        let Some(own) = self.first.yours().cloned() else {
            return;
        };
        let was_to_come = self.diary.is_to_come(&own.workout);
        match hangs.map_or_else(|| self.diary.take_out(&own), Err) {
            Ok(()) => {
                if self.first.has_opened(own.workout.id()) {
                    self.first.forget_opened();
                }
                self.renew_library(None);
                self.first.tell(Told::Removed(removed(&own, was_to_come)));
            }
            Err(why) => self.first.tell(Told::Said(not_removed(&own, why))),
        }
    }

    /// There is something else in the library, and the search in it goes on.
    fn renew_library(&mut self, front: Option<&Offer>) {
        let search = self.first.take_search();
        self.renew_first();
        if let Some(search) = search {
            self.first.go_on_with(search, self.library(false), front);
        }
    }

    fn offer(&self, own: &LibraryWorkout) -> Offer {
        Offer::of(own, Scaling::new(self.own.ftp()))
    }

    pub(super) fn is_for_day(&self) -> bool {
        self.shown == Shown::First && self.first.is_for_day()
    }

    /// To the first screen, where files open.
    fn go_to_first(&mut self) {
        if self.shown == Shown::Settings {
            self.leave_settings();
        }
        self.renew_first();
        self.shown = Shown::First;
    }

    /// Says something at the foot of the first screen, and goes there if need be.
    fn say_at_foot(&mut self, said: Said) {
        if self.shown != Shown::First {
            self.go_to_first();
        }
        self.first.tell(Told::Said(said));
    }
}
