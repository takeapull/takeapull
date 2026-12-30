//! Writes a ride down, second by second, and keeps all of it. What cannot be written is not lost: while the ride goes on it is
//! tried again now and then, and the window says that it is not being saved.
use crate::{FileSink, Store};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};
use takeapull_core::{
    session::{Event, RrRow, Sample, Session, SessionSink, SessionSummary},
    text,
};

/// Seconds of the ride after which it is tried once more.
pub const AGAIN_S: u32 = 30;

/// Where the files of a ride are, for somebody who outlives its recorder.
#[derive(Clone, Default)]
pub struct Dir(Arc<Mutex<Option<PathBuf>>>);

impl Dir {
    pub fn get(&self) -> Option<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, dir: Option<PathBuf>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = dir;
    }
}

/// Is told when a ride is no longer saved, and when it is again.
pub type Tells = Box<dyn Fn(bool) + Send>;

pub struct Recorder {
    /// None if there is no folder for it.
    store: Option<Store>,
    file: Option<FileSink>,
    dir: Dir,
    tells: Tells,
    /// The ride gets a copy that the rider can find, and owes it until then.
    owes_copy: bool,
    session: Option<Session>,
    rows: Vec<Sample>,
    events: Vec<Event>,
    rr: Vec<RrRow>,
    /// Once it is over.
    summary: Option<SessionSummary>,
    /// Something of it could not be written, and so many seconds ago that was tried.
    fails: Option<u32>,
}

impl Recorder {
    pub fn new(store: Option<Store>, dir: Dir, tells: Tells) -> Self {
        Self {
            store,
            file: None,
            dir,
            tells,
            owes_copy: false,
            session: None,
            rows: Vec::new(),
            events: Vec::new(),
            rr: Vec::new(),
            summary: None,
            fails: None,
        }
    }

    /// Whoever writes a copy of the ride once it is over says so here. If that never comes about, the next start finds it.
    pub fn owing_copy(self) -> Self {
        Self {
            owes_copy: true,
            ..self
        }
    }

    /// The ride has its folder.
    fn settle_in(&self, dir: Option<PathBuf>) {
        if let (true, Some(store), Some(dir)) = (self.owes_copy, &self.store, &dir)
            && let Err(error) = store.owe_copy(dir)
        {
            text::note(format!(
                "Nobody will know that this ride has no file yet: {error}"
            ));
        }
        self.dir.set(dir);
    }

    /// Where its files are, whether something is missing in them, and the times between the beats of the heart.
    pub fn into_parts(self) -> (Option<PathBuf>, bool, Vec<RrRow>) {
        (self.dir.get(), self.fails.is_some(), self.rr)
    }

    /// Writes something, unless the file is broken already: then it comes with all the rest.
    fn write(&mut self, write: impl FnOnce(&mut FileSink) -> io::Result<()>) -> io::Result<()> {
        let Some(file) = self.file.as_mut().filter(|_| self.fails.is_none()) else {
            return Ok(());
        };
        let written = write(file);
        if written.is_err() {
            self.fails = Some(0);
            (self.tells)(false);
        }
        written
    }

    /// Writes all of it into a folder of its own, if there is room for it now, and goes on there.
    fn again(&mut self) {
        self.fails = Some(0);
        let (Some(store), Some(session)) = (&self.store, &self.session) else {
            return;
        };
        if store.check().is_err() {
            return;
        }
        let mut file = store.session_sink();
        let written = file.start(session);
        let written = written.and_then(|()| file.catch_up(&self.rows, &self.events, &self.rr));
        let summary = self.summary.as_ref();
        let written = written.and_then(|()| summary.map_or(Ok(()), |own| file.summary(own)));
        let dir = |own: &FileSink| own.dir().map(PathBuf::from);
        // one of the two is no longer needed
        let part = if written.is_ok() {
            self.settle_in(dir(&file));
            self.file.replace(file)
        } else {
            Some(file)
        };
        let part = part.and_then(|own| dir(&own));
        if let Some(Err(error)) = part.map(|own| store.remove_session(&own)) {
            text::note(format!("What is left of a ride cannot be removed: {error}"));
        }
        if written.is_ok() {
            self.fails = None;
            (self.tells)(true);
        }
    }
}

impl SessionSink for Recorder {
    fn start(&mut self, session: &Session) -> io::Result<()> {
        self.session = Some(session.clone());
        self.file = self.store.as_ref().map(Store::session_sink);
        if self.file.is_none() {
            (self.tells)(false);
        }
        let started = self.write(|own| own.start(session));
        let dir = self.file.as_ref().and_then(FileSink::dir);
        self.settle_in(dir.map(Into::into));
        started
    }

    fn sample(&mut self, sample: &Sample) -> io::Result<()> {
        self.rows.push(sample.clone());
        if let Some(ago) = &mut self.fails {
            *ago += 1;
            if *ago >= AGAIN_S {
                self.again();
            }
            return Ok(());
        }
        self.write(|own| own.sample(sample))
    }

    fn event(&mut self, event: &Event) -> io::Result<()> {
        self.events.push(event.clone());
        self.write(|own| own.event(event))
    }

    fn rr(&mut self, row: &RrRow) -> io::Result<()> {
        self.rr.push(row.clone());
        self.write(|own| own.rr(row))
    }

    fn summary(&mut self, summary: &SessionSummary) -> io::Result<()> {
        self.summary = Some(summary.clone());
        self.write(|own| own.summary(summary))
    }

    fn finish(&mut self, session: &Session) -> io::Result<()> {
        // it is over, and this is the last time
        if self.fails.is_some() {
            self.again();
        }
        self.write(|own| own.finish(session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{new_session_id, read_session};
    use std::fs;
    use takeapull_core::{
        session::{EndReason, Setup, Source},
        workout::{Origin, Scaling, Workout},
    };

    #[test]
    fn a_file_that_breaks_is_replaced_by_a_whole_one() {
        let parent = std::env::temp_dir().join(format!("takeapull-breaks-{}", new_session_id()));
        let store = Store::open(&parent).unwrap();
        let mut session = Session::starting(
            new_session_id(),
            &Workout::new(Origin::UserCreated),
            Scaling::new(200),
            Source::Simulator,
            Setup::default(),
        );
        let rows = (0..80).map(|t_s| Sample {
            t_s,
            power_w: Some(200),
            ..Sample::default()
        });
        let rows = rows.collect::<Vec<_>>();
        let told = Arc::new(Mutex::new(Vec::new()));
        let tells = told.clone();
        let tells = Box::new(move |own| tells.lock().unwrap().push(own));
        let dir = Dir::default();
        let mut recorder = Recorder::new(Some(store), dir.clone(), tells);
        recorder.start(&session).unwrap();
        let first = dir.get().unwrap();
        for (t_s, row) in rows.iter().enumerate() {
            if t_s == 20 {
                let full = io::Error::from(io::ErrorKind::StorageFull);
                assert!(recorder.write(|_| Err(full)).is_err());
            }
            // the engine is told once, and nothing stops
            recorder.sample(row).unwrap();
        }
        let second = dir.get().unwrap();
        assert!(second != first && !first.exists() && second.exists());
        session.end_reason = Some(EndReason::StoppedEarly);
        recorder.finish(&session).unwrap();
        assert_eq!(read_session(&second).unwrap().samples, rows);
        assert_eq!(told.lock().unwrap()[..], [false, true]);
        let (dir, failed, _) = recorder.into_parts();
        assert!(!failed && dir == Some(second));
        fs::remove_dir_all(&parent).unwrap();
    }
}
