//! The days of the rider: what was ridden on them, read from the rides on this computer, and what is put on those to come.
mod keep;
mod ride;
mod shelf;
#[cfg(test)]
mod tests;

pub use keep::Stored;
pub use ride::Ride;
pub use shelf::{Kept, Opened};

use crate::feed::{live::Notes, today::Offer};
use chrono::{Days, Local, NaiveDate};
use std::{collections::BTreeMap, io, ops::RangeInclusive, path::PathBuf, rc::Rc, thread};
use takeapull_core::{
    session::{Session, SessionSummary},
    text,
    workout::Scaling,
};
use takeapull_store::{
    Library, LibraryWorkout, Schedule, Scheduled, SessionFiles, Store, open_library_workouts,
    read_session_counted, read_stream, summary_of,
};

/// So many threads read rides at once.
const READERS: usize = 4;

/// Where a ride is, its day, and what its file says of it.
type Files = (PathBuf, NaiveDate, Session);

/// One thing on a day.
#[derive(Clone, Debug)]
pub enum Entry {
    Ridden(Rc<Ride>),
    /// Put on the day and not ridden, or not yet.
    Planned(Rc<Offer>),
}

impl Entry {
    pub fn load(&self) -> f64 {
        let load = match self {
            Self::Ridden(ride) => ride.past.load,
            Self::Planned(offer) => offer.load,
        };
        load.unwrap_or(0.)
    }
}

pub struct Diary {
    /// None on a picture without a folder, and on a system without one.
    store: Option<Store>,
    library: Library,
    schedule: Schedule,
    /// A schedule that could not be read is left as it is.
    writes: bool,
    today: NaiveDate,
    /// The day of a picture, which never ends.
    fixed: bool,
    /// The rides of the days that somebody has looked at.
    seen: BTreeMap<NaiveDate, Vec<Rc<Ride>>>,
    /// The day of the first ride.
    first: Option<NaiveDate>,
    /// The workout of the rider's own that was taken out of the library last.
    removed: Option<shelf::Removed>,
    /// Of rides that have just ended.
    copies: Vec<keep::Copying>,
    notes: Notes,
}

impl Diary {
    /// `day`: today, if it is not that of the clock.
    pub fn new(store: Option<Store>, day: Option<NaiveDate>) -> Self {
        let library = store.as_ref().map(Store::library);
        let library = library.unwrap_or_else(|| Ok(open_library()));
        let library = library.unwrap_or_else(|error| {
            text::note(format!("Your own workouts cannot be read: {error}"));
            open_library()
        });
        let schedule = store.as_ref().map(Store::schedule).transpose();
        // one that is not there now may be back with its folder
        let there = store.as_ref().is_some_and(|own| own.root().is_dir());
        let writes = there && schedule.is_ok();
        let schedule = schedule.unwrap_or_else(|error| {
            text::note(format!("What is planned cannot be read: {error}"));
            None
        });
        let first = store.as_ref().and_then(|store| store.first_day().ok()?);
        Self {
            store,
            library,
            schedule: schedule.unwrap_or_default(),
            writes,
            today: day.unwrap_or_else(now),
            fixed: day.is_some(),
            seen: BTreeMap::new(),
            first,
            removed: None,
            copies: Vec::new(),
            notes: Notes::default(),
        }
    }

    /// What goes wrong here without a word on the screen is written down there.
    pub fn tell(&mut self, notes: Notes) {
        self.notes = notes;
    }

    pub fn today(&self) -> NaiveDate {
        self.today
    }

    /// Whether another day has begun.
    pub fn turns(&mut self) -> bool {
        let before = self.today;
        if !self.fixed {
            self.today = now();
        }
        self.today != before
    }

    pub fn library(&self) -> &[LibraryWorkout] {
        &self.library.workouts
    }

    /// The first day on which there is anything.
    pub fn first_day(&self) -> Option<NaiveDate> {
        let planned = self.schedule.first_day();
        [self.first, planned].into_iter().flatten().min()
    }

    /// Reads the rides anew the next time somebody looks at them.
    pub fn refresh(&mut self) {
        self.seen.clear();
        let first = self.store.as_ref().and_then(|own| own.first_day().ok()?);
        self.first = first;
    }

    /// Reads the rides of these days, if that has not been done.
    pub fn look_at(&mut self, days: RangeInclusive<NaiveDate>, ftp: u32) {
        let all = days.start().iter_days().take_while(|day| day <= days.end());
        let new: Vec<_> = all.filter(|day| !self.seen.contains_key(day)).collect();
        let (Some(from), Some(to)) = (new.first(), new.last()) else {
            return;
        };
        self.seen.extend(new.iter().map(|day| (*day, Vec::new())));
        let Some(store) = &self.store else {
            return;
        };
        let sessions = store.sessions_on(*from..=*to).unwrap_or_else(|error| {
            text::note(format!("The rides cannot be read: {error}"));
            Vec::new()
        });
        let sessions: Vec<_> = sessions
            .into_iter()
            .filter(|own| new.contains(&own.1))
            .collect();
        for ((dir, day, _), files) in sessions.iter().zip(read(&sessions)) {
            match files {
                Ok((files, summary, unread_s)) => {
                    let mut ride = Ride::new(files, summary, *day, &self.library, ftp);
                    ride.unread_s = unread_s;
                    self.seen.entry(*day).or_default().push(Rc::new(ride));
                }
                Err(error) => {
                    text::note(format!(
                        "The ride in {} cannot be read: {error}",
                        dir.display()
                    ));
                }
            }
        }
    }

    /// The rides of these days, the oldest first.
    pub fn rides(&mut self, days: RangeInclusive<NaiveDate>, ftp: u32) -> Vec<Rc<Ride>> {
        self.look_at(days.clone(), ftp);
        let rides = self.seen.range(days).flat_map(|own| own.1);
        rides.cloned().collect()
    }

    /// Whether anything was ever ridden.
    pub fn has_rides(&self) -> bool {
        self.first.is_some()
    }

    /// What is on a day, in the order in which it was ridden. A ride takes the place of what was planned; only on the same
    /// day something else that is planned is still there after it. `ftp`: whom the plan is for.
    pub fn on(&mut self, day: NaiveDate, ftp: u32) -> Vec<Entry> {
        self.look_at(day..=day, ftp);
        let rides = self.seen.get(&day).map_or(&[][..], Vec::as_slice);
        let mut entries: Vec<_> = rides.iter().cloned().map(Entry::Ridden).collect();
        if let Some(own) = self.planned(day) {
            let id = own.workout.id();
            let ridden = || rides.iter().any(|ride| ride.workout == Some(id));
            if rides.is_empty() || day >= self.today && !ridden() {
                let offer = Offer::of(own, Scaling::new(ftp));
                entries.push(Entry::Planned(Rc::new(offer)));
            }
        }
        entries
    }

    /// The workout that is put on a day. One that is no longer in the library is not there.
    fn planned(&self, day: NaiveDate) -> Option<&LibraryWorkout> {
        self.schedule.get(day)?.find(&self.library)
    }

    /// The next workout that is planned and not ridden, today's included.
    pub fn next(&mut self, ftp: u32) -> Option<(NaiveDate, Rc<Offer>)> {
        let days: Vec<_> = self.schedule.from(self.today).map(|own| own.0).collect();
        days.into_iter().find_map(|day| {
            self.on(day, ftp).into_iter().find_map(|own| match own {
                Entry::Planned(offer) => Some((day, offer)),
                Entry::Ridden(_) => None,
            })
        })
    }

    /// Puts a workout on a day in the place of what was there, or only takes that away. Returns what was there.
    pub fn put(&mut self, day: NaiveDate, own: Option<Scheduled>) -> Option<Scheduled> {
        let before = self.schedule.set(day, own);
        let why = match &self.store {
            Some(store) if self.writes => {
                let written = store.save_schedule(&self.schedule);
                written.err().map(|error| error.kind().to_string())
            }
            Some(_) => Some("the calendar there cannot be read".into()),
            None => None,
        };
        if let Some(why) = why {
            text::note(format!("What is planned cannot be written: {why}"));
            self.notes
                .say("calendar", format!("a day is not saved: {why}"));
        }
        before
    }

    /// The same for a workout of the library.
    pub fn put_offer(&mut self, day: NaiveDate, offer: &Offer) {
        let is = |own: &&LibraryWorkout| own.workout == *offer.workout;
        let own = self.library.workouts.iter().find(is).map(Scheduled::new);
        if own.is_some() {
            self.put(day, own);
        }
    }

    pub fn store(&self) -> Option<&Store> {
        self.store.as_ref()
    }
}

/// The files of a ride, what they add up to, and how many seconds of it cannot be read.
type Read = (SessionFiles, SessionSummary, usize);

fn read_one((dir, _, session): &Files) -> io::Result<Read> {
    let (files, lines) = read_session_counted(dir)?;
    // that counts the lines of the events too, and those are no seconds
    let unread_s = match lines {
        0 => 0,
        _ => read_stream(dir, session)?.1,
    };
    Ok((files, summary_of(dir, session)?, unread_s))
}

/// The files of many rides, read by a few threads at once.
fn read(sessions: &[Files]) -> Vec<io::Result<Read>> {
    let part = sessions.len().div_ceil(READERS).max(1);
    thread::scope(|scope| {
        let readers = sessions
            .chunks(part)
            .map(|part| scope.spawn(move || part.iter().map(read_one).collect::<Vec<_>>()));
        let readers: Vec<_> = readers.collect();
        let read = readers.into_iter().map(|own| own.join());
        // a ride that cannot be read is an error and no panic
        read.flat_map(Result::unwrap).collect()
    })
}

fn now() -> NaiveDate {
    Local::now().date_naive()
}

fn open_library() -> Library {
    Library {
        workouts: open_library_workouts(),
        failed: Vec::new(),
    }
}

/// The Monday of the week of a day.
pub fn monday(day: NaiveDate) -> NaiveDate {
    use chrono::Datelike;
    day - Days::new(day.weekday().num_days_from_monday().into())
}
