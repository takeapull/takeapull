//! The rider's own workouts: a file that is opened comes into the library, and out of it again if nobody wants it there.
use super::Diary;
use crate::{
    feed::today::{Offer, is_yours},
    own::why,
};
use std::path::Path;
use takeapull_core::{text, workout::Workout};
use takeapull_formats::ImportError;
use takeapull_store::{AddError, LibraryWorkout, own_workout};

/// What a file was that somebody has opened.
#[derive(Debug)]
pub struct Opened {
    /// As the library has it.
    pub own: LibraryWorkout,
    pub kept: Kept,
}

/// Whether a workout is still there the next time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    New,
    /// It was in the library before, perhaps from another file.
    Before,
    /// Only as long as the app runs, and why.
    Not(&'static str),
}

/// A workout that was taken out of the library, and what was in its file.
pub struct Removed {
    own: LibraryWorkout,
    bytes: Option<Vec<u8>>,
}

impl Diary {
    /// Puts the workout of a file into the library, with a copy of the file, unless the same workout is there. `trouble`: why
    /// nothing can be written now, if that is so. Then it is there as long as the app runs.
    pub fn open(
        &mut self,
        file: &Path,
        trouble: Option<&'static str>,
    ) -> Result<Opened, ImportError> {
        let own = own_workout(file)?;
        if let Some(own) = self.library.by_id(&own.workout.id()) {
            let (own, kept) = (own.clone(), Kept::Before);
            return Ok(Opened { own, kept });
        }
        // rides of it have its name again
        self.seen.clear();
        let kept = match (&self.store, trouble) {
            (_, Some(why)) => Kept::Not(why),
            // a picture has no folder, and shows what is true of a window
            (None, None) => Kept::New,
            (Some(store), None) => match store.import_into(&mut self.library, file) {
                Ok(own) => {
                    let kept = Kept::New;
                    return Ok(Opened { own, kept });
                }
                Err(AddError::Import(error)) => return Err(error),
                Err(AddError::Io { source, .. }) => {
                    text::note(format!("The file of a workout cannot be copied: {source}"));
                    Kept::Not(why(&source))
                }
                Err(AddError::Duplicate { .. }) => unreachable!("it was looked for"),
            },
        };
        let own = self.library.add(own).clone();
        Ok(Opened { own, kept })
    }

    /// Takes a workout of the rider's own out of the library, and its copy out of the folder. The file that it came from
    /// stays. A ride of it has its steps in its own files. The other way round it says why that cannot be done now.
    pub fn take_out(&mut self, offer: &Offer) -> Result<(), &'static str> {
        let is = |own: &&LibraryWorkout| is_yours(own) && own.workout == *offer.workout;
        let Some(own) = self.library.workouts.iter().find(is).cloned() else {
            return Ok(());
        };
        let bytes = self.store.as_ref().map(|store| store.remove_workout(&own));
        let bytes = bytes.transpose().map_err(|error| why(&error))?.flatten();
        self.library.remove(&own.key);
        self.removed = Some(Removed { own, bytes });
        self.seen.clear();
        Ok(())
    }

    /// Puts back what was taken out last. None if there is nothing.
    pub fn put_back(&mut self) -> Option<Result<LibraryWorkout, &'static str>> {
        let Removed { own, bytes } = self.removed.take()?;
        if let (Some(store), Some(bytes)) = (&self.store, &bytes)
            && let Err(error) = store.put_back_workout(&own, bytes)
        {
            let why = why(&error);
            self.removed = Some(Removed {
                own,
                bytes: Some(bytes.clone()),
            });
            return Some(Err(why));
        }
        self.seen.clear();
        Some(Ok(self.library.add(own).clone()))
    }

    /// Whether a workout is put on a day that is still to come.
    pub fn is_to_come(&self, workout: &Workout) -> bool {
        let id = workout.id();
        let mut days = self.schedule.from(self.today);
        days.any(|(_, own)| own.workout_id == id)
    }
}
