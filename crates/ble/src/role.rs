//! One link to a device for every role that it has.
//!
//! A trainer that passes a heart rate on can be the trainer and the heart-rate
//! sensor of the same ride. Each role is a task of its own, and yet there is
//! one connection: BlueZ has one for the whole computer, and btleplug keeps one
//! per device on macOS and on Windows. Whoever closes it takes it from
//! everybody. A second connect meanwhile fails on Linux and puts the first
//! one's link away on Windows.
//!
//! So the roles take turns to open and to close. One that finds the link up
//! joins it, one that goes only leaves it, and the last one closes it. Only for
//! a device that has to lose its link to let go is it closed for all of them:
//! the others miss it at their next check, and link again.
//!
//! That link has to be gone for real, and not every system says when it is.
//! Windows keeps it for some seconds after it was closed, and btleplug reports
//! its end at once. macOS calls a device disconnected that another program may
//! still have a link to. Whoever links again too early gets the old connection,
//! and the trainer never loses it. So nobody links before the system has called
//! it gone, and for [`REST`] after that, on every system.
//!
//! A program that ends does not take the old link with it. One that is opened
//! right after it would be handed that link too, so it is told of such a trainer
//! and waits in the same way: [`Connections::rest`].

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::{Instant, sleep_until};

use crate::device::LinkError;

/// How long a device is left alone after its link was closed to make it let go.
/// Windows 11 on ARM64 with an emulated radio took 3.0 to 3.1 s to end the
/// connection.
pub(crate) const REST: Duration = Duration::from_secs(10);

/// What becomes of the link when a role leaves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// The last role closes it.
    WithTheLast,
    /// It is closed for all of them.
    ForAll,
    /// The same, and nobody links again before it is gone for certain: only
    /// that makes the trainer let go.
    ToLetGo,
    /// It is cut to see whether the device comes back. That is closed for all of
    /// them too, and nobody links again before the system has given it up, which
    /// takes this long.
    Cut(Duration),
}

impl End {
    /// How long nobody links to the device after that.
    pub fn rest(self) -> Option<Duration> {
        match self {
            End::WithTheLast | End::ForAll => None,
            End::ToLetGo => Some(REST),
            End::Cut(rest) => Some(rest),
        }
    }
}

/// The connection to one device, as its roles share it.
#[derive(Default)]
pub(crate) struct Connection {
    /// Held while the link is opened or closed.
    turn: tokio::sync::Mutex<()>,
    open: Mutex<Open>,
}

/// The link that was opened last.
#[derive(Default)]
struct Open {
    /// Counted from 1.
    number: u64,
    /// How many roles are on it.
    roles: usize,
    /// The characteristics that one of them has subscribed to.
    subscribed: Vec<u16>,
    /// It was closed to make the trainer let go: until when nobody links again.
    rests_until: Option<Instant>,
    /// After that rest it was still up, and was closed once more. The next rest is
    /// that of a new link, which begins with nothing.
    was_still_up: bool,
}

impl Connection {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Nobody links to the device for [`REST`] from the first time this is said:
    /// whoever says it again means the same old link.
    pub fn rest(&self) {
        let mut open = self.open();
        open.rests_until
            .get_or_insert_with(|| Instant::now() + REST);
    }

    /// Until when nobody links to the device, if that is still to come.
    pub fn rests_until(&self) -> Option<Instant> {
        let until = self.open().rests_until;
        until.filter(|at| *at > Instant::now())
    }
}

/// The connections to the devices that had a link. `K`: what the system calls a
/// device.
pub(crate) struct Connections<K> {
    known: HashMap<K, Arc<Connection>>,
    /// Those that a program before this one may have left a link to, by the text
    /// of their ids: what the system calls them is known once it has seen them.
    left: Vec<(String, Arc<Connection>)>,
}

impl<K> Default for Connections<K> {
    fn default() -> Self {
        Self {
            known: HashMap::new(),
            left: Vec::new(),
        }
    }
}

impl<K: Eq + Hash + ToString> Connections<K> {
    /// The connection to a device, the same one for each of its roles.
    pub fn of(&mut self, id: K) -> Arc<Connection> {
        if let Some(own) = self.known.get(&id) {
            return own.clone();
        }
        let own = self.find(&id.to_string()).unwrap_or_default();
        self.known.insert(id, own.clone());
        own
    }

    /// The same by the text of the id. `None`: the device had no link.
    pub fn find(&self, id: &str) -> Option<Arc<Connection>> {
        let is = |own: &str| own.eq_ignore_ascii_case(id.trim());
        let mut known = self.known.iter();
        let known = known.find(|(own, _)| is(&own.to_string()));
        let left = || self.left.iter().find(|(own, _)| is(own));
        let known = known.map(|(_, own)| own);
        known.or_else(|| left().map(|(_, own)| own)).cloned()
    }

    /// Nobody links to this device for [`REST`]: a link that was closed to make it
    /// let go may still be there.
    pub fn rest(&mut self, id: &str) {
        let own = self.find(id).unwrap_or_else(|| {
            let own = Arc::<Connection>::default();
            self.left.push((id.trim().to_string(), own.clone()));
            own
        });
        own.rest();
    }

    /// Until when the link to one of them is to end, if that is still to come.
    pub fn rest_until(&self) -> Option<Instant> {
        let left = self.left.iter().map(|(_, own)| own);
        let all = self.known.values().chain(left);
        all.filter_map(|own| own.rests_until()).max()
    }
}

/// One role of a device. Clones are the same role.
#[derive(Clone, Default)]
pub(crate) struct Role {
    connection: Arc<Connection>,
    /// The number of the link that this role is on.
    on: Arc<AtomicU64>,
}

impl Role {
    pub fn new(connection: Arc<Connection>) -> Self {
        Self {
            connection,
            on: Arc::default(),
        }
    }

    /// Whether the link that this role is on is still the open one.
    pub fn is_on(&self) -> bool {
        let open = self.connection.open();
        open.roles > 0 && open.number == self.on.load(Ordering::Acquire)
    }

    /// See [`Connection::rests_until`].
    pub fn rests_until(&self) -> Option<Instant> {
        self.connection.rests_until()
    }

    /// Joins the link if it is up, and opens a new one if not.
    pub async fn join(
        &self,
        is_up: impl Future<Output = bool>,
        close: impl Future<Output = ()>,
        connect: impl Future<Output = Result<(), LinkError>>,
    ) -> Result<(), LinkError> {
        let _turn = self.connection.turn.lock().await;
        if let Some(until) = self.rests_until() {
            sleep_until(until).await;
        }
        if is_up.await {
            let mut open = self.connection.open();
            if open.rests_until.is_some() {
                // Whoever fails to join closes it once more. If it is up after that
                // too, somebody else has it.
                return Err(match std::mem::replace(&mut open.was_still_up, true) {
                    false => LinkError::still_up(),
                    true => LinkError::new("the link that was closed is up again"),
                });
            }
        } else {
            // The other role may not have missed the old link yet.
            let left = std::mem::take(&mut self.connection.open().roles);
            if left > 0 {
                close.await;
            }
            connect.await?;
        }
        let mut open = self.connection.open();
        if open.roles == 0 {
            *open = Open {
                number: open.number + 1,
                ..Open::default()
            };
        }
        if self.on.swap(open.number, Ordering::AcqRel) != open.number {
            open.roles += 1;
        }
        Ok(())
    }

    /// Leaves the link, and closes it as `end` says.
    pub async fn leave(&self, end: End, close: impl Future<Output = ()>) {
        let turn = &self.connection.turn;
        let _turn = match self.is_on() {
            true => turn.lock().await,
            // Another role opens a link just now or closes it: not this one's.
            false => match turn.try_lock() {
                Ok(turn) => turn,
                Err(_) => return,
            },
        };
        let was_on = self.is_on();
        self.on.store(0, Ordering::Release);
        {
            let mut open = self.connection.open();
            if was_on {
                open.roles = match end {
                    End::WithTheLast => open.roles - 1,
                    End::ForAll | End::ToLetGo | End::Cut(_) => 0,
                };
            }
            if open.roles > 0 {
                return;
            }
        }
        let rests = || {
            if was_on && let Some(rest) = end.rest() {
                self.connection.open().rests_until = Some(Instant::now() + rest);
            }
        };
        rests();
        close.await;
        // Counted from the word of the system, if it gives one.
        rests();
    }

    /// Subscribes, unless that was done on this link already: not every system
    /// is known to answer when it is asked again.
    pub async fn subscribe<E>(
        &self,
        characteristic: u16,
        ask: impl Future<Output = Result<(), E>>,
    ) -> Result<(), E> {
        if self.connection.open().subscribed.contains(&characteristic) {
            return Ok(());
        }
        ask.await?;
        if self.is_on() {
            self.connection.open().subscribed.push(characteristic);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::sleep;

    use super::*;

    async fn nothing() -> Result<(), LinkError> {
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_is_opened_once_the_old_one_is_closed_however_long_that_takes() {
        let (trainer, strap) = {
            let connection = Arc::<Connection>::default();
            (Role::new(connection.clone()), Role::new(connection))
        };
        let down = || async { false };
        trainer.join(down(), async {}, nothing()).await.unwrap();
        strap
            .join(async { true }, async {}, nothing())
            .await
            .unwrap();
        assert!(trainer.is_on() && strap.is_on());
        // As on Windows with an answer owed.
        let blocks = Duration::from_secs(30);
        let begun = Instant::now();
        let closing = trainer.clone();
        tokio::spawn(async move { closing.leave(End::ForAll, sleep(blocks)).await });
        sleep(Duration::from_secs(1)).await;
        assert!(!trainer.is_on() && !strap.is_on());
        // It has nothing to close, and need not wait.
        let not_its_own = async { panic!("not its own") };
        strap.leave(End::WithTheLast, not_its_own).await;
        assert_eq!(begun.elapsed(), Duration::from_secs(1));
        strap.join(down(), async {}, nothing()).await.unwrap();
        assert_eq!(begun.elapsed(), blocks);
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_that_is_to_end_is_not_joined_again() {
        let role = Role::default();
        let up = || async { true };
        role.join(async { false }, async {}, nothing())
            .await
            .unwrap();
        // The system does not answer in time, and has the link after that.
        let closes = async {
            assert!(role.rests_until().is_some());
            sleep(Duration::from_secs(5)).await;
        };
        role.leave(End::ToLetGo, closes).await;
        let closed = Instant::now();
        let connects = async { panic!("it is still up") };
        assert!(role.join(up(), async {}, connects).await.is_err());
        assert_eq!(closed.elapsed(), REST);
        let mut closes = false;
        role.leave(End::WithTheLast, async { closes = true }).await;
        assert!(closes);
        // That has helped, and nobody waits a second time.
        role.join(async { false }, async {}, nothing())
            .await
            .unwrap();
        role.join(up(), async {}, nothing()).await.unwrap();
        assert_eq!(closed.elapsed(), REST);
    }

    /// Its link was closed by a program that has ended since, and the system may
    /// still have it.
    #[tokio::test(start_paused = true)]
    async fn a_device_that_was_left_by_another_program_rests_too() {
        let begun = Instant::now();
        let mut connections = Connections::<String>::default();
        assert!(connections.find("ab:01").is_none() && connections.rest_until().is_none());
        connections.rest("AB:01");
        assert_eq!(connections.rest_until(), Some(begun + REST));
        // Known by its text first, and by the system once it was seen.
        let named = connections.find("ab:01").unwrap();
        let seen = connections.of("ab:01".into());
        assert!(Arc::ptr_eq(&named, &seen));
        assert!(Arc::ptr_eq(&connections.find(" AB:01").unwrap(), &seen));
        let other = connections.of("ab:02".into());
        assert!(other.rests_until().is_none());

        // What is still up after that is closed, and not joined.
        let role = Role::new(seen);
        let connects = async { panic!("it is still up") };
        let joined = role.join(async { true }, async {}, connects).await;
        assert!(joined.is_err());
        assert_eq!(begun.elapsed(), REST);
        let mut closes = false;
        role.leave(End::WithTheLast, async { closes = true }).await;
        assert!(closes && connections.rest_until().is_none());
        role.join(async { false }, async {}, nothing())
            .await
            .unwrap();
        assert_eq!(begun.elapsed(), REST);
        // A device with a link rests as well once it is told to.
        connections.rest("ab:02");
        assert!(other.rests_until().is_some());
    }

    /// The search before a ride says it, and then the ride: he would sit on the old
    /// load twice as long.
    #[tokio::test(start_paused = true)]
    async fn one_old_link_rests_only_once() {
        let begun = Instant::now();
        let mut connections = Connections::<String>::default();
        connections.rest("ab:01");
        sleep(REST / 2).await;
        connections.rest("ab:01");
        assert_eq!(connections.rest_until(), Some(begun + REST));
        sleep(REST).await;
        connections.rest("ab:01");
        assert!(connections.rest_until().is_none());
        // It is an old link all the same, if it is up now.
        let role = Role::new(connections.of("ab:01".into()));
        let connects = async { panic!("it is still up") };
        let joined = role.join(async { true }, async {}, connects).await;
        assert_eq!(joined, Err(LinkError::still_up()));
        // The next link has a rest of its own.
        role.join(async { false }, async {}, nothing())
            .await
            .unwrap();
        connections.rest("ab:01");
        assert_eq!(connections.rest_until(), Some(Instant::now() + REST));
    }

    #[tokio::test]
    async fn an_old_link_that_one_role_still_counts_on_is_closed_before_a_new_one() {
        let connection = Arc::<Connection>::default();
        let roles = [connection.clone(), connection].map(Role::new);
        for role in &roles {
            role.join(async { false }, async {}, nothing())
                .await
                .unwrap();
        }
        // The second one has found the link of the first one down.
        assert!(!roles[0].is_on() && roles[1].is_on());
        let mut closed = false;
        let close = async { closed = true };
        roles[0]
            .join(async { false }, close, nothing())
            .await
            .unwrap();
        assert!(closed);
        // Giving up the old one leaves the new one alone.
        let not_its_own = async { panic!("not its own") };
        roles[1].leave(End::ForAll, not_its_own).await;
        assert!(roles[0].is_on());
        // What was asked for on the old one was not on the new one.
        roles[1].subscribe(0x2A37, nothing()).await.unwrap();
        for times in [1, 0] {
            let mut asked = 0;
            let ask = async {
                asked += 1;
                nothing().await
            };
            roles[0].subscribe(0x2A37, ask).await.unwrap();
            assert_eq!(asked, times);
        }
    }
}
