//! What becomes of a ride that is over: its files on this computer, and the copy that the rider can find.
use super::{Diary, Ride};
use crate::feed::live::Recorded;
use anyhow::{Context, Result};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};
use takeapull_core::text;
use takeapull_store::{KEPT_FROM_S, SessionFiles, write_rr};

/// How a ride has gone into its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Whole,
    /// It is under a minute, and so it is not there any more.
    Short,
    /// Something of it is missing there, or all of it.
    Not,
}

/// A copy that is being written, and the folder of its ride.
pub(super) type Copying = (PathBuf, JoinHandle<Result<PathBuf>>);

impl Diary {
    /// The ride that has just been recorded, as it is read from its files later. None if there was none.
    pub fn ride_of(&self, own: &Recorded, ftp: u32) -> Option<Ride> {
        let (session, summary) = own.over.session.clone()?;
        let day = session.date.as_deref().and_then(|own| own.parse().ok());
        let files = SessionFiles {
            dir: own.over.dir.clone().unwrap_or_default(),
            session,
            samples: own.rows.clone(),
            events: own.over.events.clone(),
        };
        let day = day.unwrap_or(self.today);
        Some(Ride::new(files, summary, day, &self.library, ftp))
    }

    /// Looks how a ride has gone into its files. One under a minute is taken out of them again.
    pub fn settle(&mut self, own: &Recorded) -> Stored {
        let ridden = own.over.session.as_ref().map_or(0, |own| own.1.riding_s);
        let there = own.over.dir.as_ref();
        let stored = if is_short(ridden) {
            there.into_iter().for_each(|own| self.remove(own));
            Stored::Short
        } else if there.is_some() && !own.over.failed {
            Stored::Whole
        } else {
            Stored::Not
        };
        self.refresh();
        stored
    }

    /// Writes a ride at once that could not be recorded.
    pub fn save(&mut self, own: &mut Recorded) -> Result<()> {
        let store = self.store.as_ref().context("there is no folder for it")?;
        let over = &mut own.over;
        let session = &over.session.as_ref().context("nobody has ridden")?.0;
        let dir = store.add_session(session, &own.rows, &over.events)?;
        write_rr(&dir, &over.rr)?;
        over.failed = false;
        // what there is of it is no longer needed, unless it has more
        if let Some(part) = over.dir.replace(dir.clone()).filter(|own| *own != dir)
            && let Err(error) = store.remove_part(&part, &dir)
        {
            text::note(format!("What is left of a ride cannot be removed: {error}"));
        }
        self.refresh();
        Ok(())
    }

    fn remove(&self, dir: &Path) {
        if let Some(store) = &self.store
            && let Err(error) = store.remove_session(dir)
        {
            text::note(format!("What is left of a ride cannot be removed: {error}"));
        }
    }

    /// Closes the rides that a crash has left open, and keeps them like any other. One that was closed in time, but whose copy
    /// was not written any more, gets that now: the end of a session may leave an app a moment and no more. Nobody is asked.
    /// Nothing is ever removed here, and what is under a minute stays as it is: only a ride that this window has just recorded
    /// is known to be a trial.
    pub fn recover(&mut self, ftp: u32) {
        let Some(store) = &self.store else { return };
        let closed = match store.recover_from(KEPT_FROM_S) {
            Ok(own) => {
                for (dir, error) in own.failed {
                    text::note(format!(
                        "The ride in {} cannot be closed: {error}",
                        dir.display()
                    ));
                }
                own.closed
            }
            Err(error) => {
                return text::note(format!("Nobody knows whether a ride was cut off: {error}"));
            }
        };
        let closed = closed.into_iter().map(|own| (own.dir, own.session));
        let owed = store.owed_copies().unwrap_or_else(|error| {
            text::note(format!("Nobody knows whether a ride has no file: {error}"));
            Vec::new()
        });
        let all: BTreeMap<_, _> = closed.chain(owed).collect();
        for (dir, session) in all {
            if let Some(day) = session.date.and_then(|own| own.parse().ok()) {
                // a trial is none of them
                let rides = self.rides(day..=day, ftp);
                let own = rides.iter().find(|own| own.dir() == dir);
                own.into_iter().for_each(|own| self.copy(own));
            }
        }
        self.refresh();
    }

    /// Writes the copy of a ride for the rider. The screen does not wait for it.
    pub fn copy(&mut self, ride: &Ride) {
        let Some(copy) = self.store.as_ref().map(|own| ride.to_copy(own)) else {
            return;
        };
        let writes = thread::spawn(move || copy.write());
        self.copies.push((ride.dir().to_owned(), writes));
    }

    /// The copy of a ride once it is written. `waits`: until it is.
    pub fn copied(&mut self, ride: &Ride, waits: bool) -> Option<Result<PathBuf>> {
        let is = |own: &Copying| own.0 == ride.dir() && (waits || own.1.is_finished());
        let own = self.copies.iter().position(is)?;
        let (_, writes) = self.copies.swap_remove(own);
        let failed = |_| Err(anyhow::anyhow!("nobody has written it to its end"));
        Some(writes.join().unwrap_or_else(failed))
    }

    /// Waits until every copy is written.
    pub fn finish_copies(&mut self) {
        for (_, writes) in self.copies.drain(..) {
            if let Ok(Err(error)) = writes.join() {
                text::note(format!("The file of the ride cannot be written: {error:#}"));
            }
        }
    }
}

/// Somebody has only tried something.
fn is_short(riding_s: u64) -> bool {
    riding_s < KEPT_FROM_S.into()
}
