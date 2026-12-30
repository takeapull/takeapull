//! Whether there is a newer version of the app. Once the rider has said that it may, the app asks GitHub, once a day at most,
//! and says what it found at the top of the screen until somebody has answered. It is the only call that the app makes by
//! itself, and it never happens on a ride.
//!
//! [`ask`] is the request, and nothing else in the app comes near a network. Only an open window on the rider's own trainer
//! gets there: see [`News::ask_by`].
mod ask;
mod number;

use crate::window::Open;
use ask::Stop;
use chrono::{DateTime, TimeDelta, Utc};
use number::Version;
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread::{self, JoinHandle},
};
use takeapull_core::text;
use takeapull_store::{Newer, Store};

pub use ask::RELEASES;

/// So many seconds somebody has been on a quiet screen before the app looks.
const AFTER: f64 = 10.;
/// From one look to the next.
const EVERY: TimeDelta = TimeDelta::days(1);

/// Who is asked for the newest version. None if nothing is known of it.
type Asks = Arc<dyn Fn(&Stop) -> Option<Version> + Send + Sync>;

/// What is known of newer versions, and when somebody is asked for more.
#[derive(Default)]
pub struct News {
    /// None where nobody is asked: on a picture, in a test and on the simulator.
    asks: Option<Asks>,
    /// Where it is kept. Where nothing can be, nobody is asked either: the next start would ask again.
    store: Option<Store>,
    known: Newer,
    /// Whether somebody wants to hear of it. None as long as he has not said so, and then nobody is asked.
    wanted: Option<bool>,
    /// What is known is made up, and is there for whoever has not said no.
    pretends: bool,
    /// How long it has been quiet.
    quiet: f64,
    under_way: Option<(Stop, Receiver<Option<Version>>)>,
    /// What is known has changed since it was written.
    unkept: bool,
    /// The thread that asks or writes. There is never more than one.
    busy: Option<JoinHandle<()>>,
}

impl News {
    /// What the last look has found. Nobody is asked for more yet.
    pub fn new(store: Option<&Store>) -> Self {
        Self {
            known: store.and_then(|own| own.newer().ok()).unwrap_or_default(),
            store: store.cloned(),
            ..Self::default()
        }
    }

    /// Whether anything can be noted, without which nobody is asked.
    #[cfg(test)]
    pub fn is_kept(&self) -> bool {
        self.store.is_some()
    }

    /// From now on GitHub is asked. Only a window can say so, and no test has one.
    pub fn ask_by(&mut self, _: &Open) {
        #[cfg(not(test))]
        {
            self.asks = Some(Arc::new(ask::github));
        }
    }

    /// As if this version were there. Nothing of that is written.
    pub fn pretend(&mut self, version: &str) {
        (self.store, self.asks, self.pretends) = (None, None, true);
        self.known = Newer {
            version: Some(version.into()),
            ..Newer::default()
        };
    }

    /// Whether somebody wants to hear of a newer version. If he has not said yes, nobody is asked, and a request that is under
    /// way ends.
    pub fn want(&mut self, wanted: Option<bool>) {
        self.wanted = wanted;
        if !self.may_ask() {
            self.stop();
        }
    }

    /// Whether that somebody has said yes.
    pub fn may_ask(&self) -> bool {
        self.wanted == Some(true)
    }

    /// The newer version, if there is one and somebody wants to hear of it.
    pub fn version(&self) -> Option<String> {
        let own = self.known.version.as_ref()?.parse::<Version>().ok()?;
        let tells = self.wanted.unwrap_or(self.pretends);
        (tells && own.is_news()).then(|| own.to_string())
    }

    /// Whether there is one that nobody has answered to.
    pub fn is_open(&self) -> bool {
        let version = self.version();
        version.is_some() && version != self.known.told
    }

    /// Somebody has read of it or wants to hear no more. The next one is told of again.
    pub fn answer(&mut self) {
        if self.is_open() {
            self.known.told = self.version();
            self.unkept = true;
        }
    }

    /// The time goes on by so many seconds. `quiet`: nobody rides, and nobody is on the way to a ride or on its summary.
    pub fn go_on(&mut self, seconds: f64, quiet: bool) {
        self.go_on_at(seconds, quiet, Utc::now);
    }

    fn go_on_at(&mut self, seconds: f64, quiet: bool, now: impl FnOnce() -> DateTime<Utc>) {
        if !quiet || !self.may_ask() {
            self.quiet = 0.;
            self.stop();
        }
        self.hear();
        self.keep();
        if !quiet || !self.may_ask() || self.asks.is_none() {
            return;
        }
        self.quiet += seconds;
        if self.quiet >= AFTER && self.busy.is_none() {
            self.quiet = 0.;
            self.look(now());
        }
    }

    /// Asks, if it is time for that.
    fn look(&mut self, now: DateTime<Utc>) {
        let last = self.known.looked_at;
        if last.is_some_and(|last| (last..last + EVERY).contains(&now)) {
            return;
        }
        let (Some(asks), Some(store)) = (self.asks.clone(), self.store.clone()) else {
            return;
        };
        // every try counts, also one of which nothing comes
        self.known.looked_at = Some(now);
        // The last one was tomorrow: a clock is wrong or was. So it begins anew, and nobody is asked twice for that.
        let was_later = last.is_some_and(|last| now < last);
        if was_later {
            self.unkept = true;
            return;
        }
        let (stop, known) = (Stop::default(), self.known.clone());
        let (tell, found) = channel();
        self.under_way = Some((stop.clone(), found));
        self.busy = Some(thread::spawn(move || {
            let noted = store.save_newer(&known);
            let _ = tell.send(noted.ok().and_then(|()| asks(&stop)));
        }));
    }

    fn stop(&mut self) {
        if let Some((stop, _)) = self.under_way.take() {
            stop.stop();
        }
    }

    /// Hears what came of the request.
    fn hear(&mut self) {
        let Some((_, found)) = &self.under_way else {
            return;
        };
        let found = match found.try_recv() {
            Err(TryRecvError::Empty) => return,
            found => found.ok().flatten(),
        };
        self.under_way = None;
        if let Some(found) = found {
            let found = Some(found.to_string());
            self.unkept |= self.known.version != found;
            self.known.version = found;
        }
    }

    /// Writes what is known, if that has changed. Nobody waits for the disk.
    fn keep(&mut self) {
        self.busy.take_if(|own| own.is_finished());
        if self.unkept
            && self.busy.is_none()
            && let Some(store) = self.store.clone()
        {
            self.unkept = false;
            let known = self.known.clone();
            self.busy = Some(thread::spawn(move || {
                if let Err(error) = store.save_newer(&known) {
                    text::note(format!(
                        "What is known of newer versions cannot be written: {error}"
                    ));
                }
            }));
        }
    }
}

#[cfg(test)]
mod tests;
