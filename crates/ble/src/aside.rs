//! A link on a thread of its own, away from everything that must not wait for
//! it.
//!
//! Some calls into the system look asynchronous and are not: they keep their
//! thread until they are done, and no time limit can end them. The worst one
//! is the end of a link on Windows. btleplug 0.13 closes the services and the
//! device where it drops them, and that takes as long as a request the device
//! owes an answer to: 30 s. Whatever shares the thread stands still for that
//! long, the ride and the other devices included.
//!
//! So nobody but this thread calls a link, and what a call leaves behind is
//! dropped here too, also when nobody waits for the call any more. The calls to
//! one link then wait for its end, and those to another one do not.

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use takeapull_core::device::{AdapterState, Identity};
use tokio::runtime::{Builder, Handle};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use uuid::Uuid;

use crate::device::{CharInfo, Link, LinkError, NotificationStream};
use crate::role::End;
use crate::search::{Candidate, Sightings};

/// Whether a link can be ended while the device owes an answer on it.
///
/// On Windows it cannot. That was tried there with two links and a write that
/// got no answer: neither cancelling it nor closing the device or its session
/// ends the link before the system does so itself, 30 s after the write, and
/// each of them stops the readings of the device at once. As long as nothing is
/// closed, they go on. BlueZ ends such a link in about two seconds;
/// CoreBluetooth, by the code of btleplug, is only told to and holds up nobody.
pub(crate) const ENDS_AT_ONCE: bool = cfg!(not(windows));

/// A thread that works through what it is given. It ends with the last piece
/// of work once this handle is gone, and nobody has to wait for that.
pub(crate) struct Thread {
    runtime: Handle,
    in_use: mpsc::UnboundedSender<()>,
}

impl Thread {
    pub fn new() -> Self {
        let runtime = Builder::new_current_thread().enable_all().build();
        let runtime = runtime.expect("a runtime for Bluetooth");
        let handle = runtime.handle().clone();
        let (in_use, mut unused) = mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || runtime.block_on(unused.recv()))
            .expect("a thread for Bluetooth");
        Self {
            runtime: handle,
            in_use,
        }
    }

    /// Does `work` to its end, whether anybody waits for that or not.
    pub fn start<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> oneshot::Receiver<T> {
        let (tell, told) = oneshot::channel();
        let in_use = self.in_use.clone();
        self.runtime.spawn(async move {
            let _ = tell.send(work.await);
            drop(in_use);
        });
        told
    }

    /// Does `work` as long as somebody waits for it, and drops it on the thread
    /// after that. `None` if it failed for good.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Option<T> {
        let (_waits, given_up) = oneshot::channel::<()>();
        let work = async move {
            tokio::select! {
                done = work => Some(done),
                _ = given_up => None,
            }
        };
        self.start(work).await.ok().flatten()
    }
}

/// A [`Link`] whose calls keep nobody waiting but whoever waits for them.
///
/// What only looks at a link that is up, and what the whole adapter does for
/// it, is called directly.
pub(crate) struct Aside<L> {
    link: L,
    thread: Thread,
}

impl<L: Link + Clone> Aside<L> {
    pub fn new(link: L) -> Self {
        Self {
            link,
            thread: Thread::new(),
        }
    }

    async fn call<T, F>(&self, work: impl FnOnce(L) -> F) -> Result<T, LinkError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, LinkError>> + Send + 'static,
    {
        let done = self.thread.run(work(self.link.clone())).await;
        done.unwrap_or_else(|| Err(LinkError::new("the call into the system failed")))
    }
}

impl<L: Link + Clone> Link for Aside<L> {
    type Handle = L::Handle;

    fn has_handle(&self) -> bool {
        self.link.has_handle()
    }

    fn rests_until(&self) -> Option<Instant> {
        self.link.rests_until()
    }

    async fn connect(&self) -> Result<(), LinkError> {
        self.call(|link| async move { link.connect().await }).await
    }

    async fn discover(&self) -> Result<(), LinkError> {
        self.call(|link| async move { link.discover().await }).await
    }

    /// Goes on to its end when nobody waits for it any more.
    async fn disconnect(&self, end: End) {
        let link = self.link.clone();
        let _ = self
            .thread
            .start(async move { link.disconnect(end).await })
            .await;
    }

    fn ends_at_once(&self) -> bool {
        self.link.ends_at_once()
    }

    async fn is_connected(&self) -> bool {
        let up = self.call(|link| async move { Ok(link.is_connected().await) });
        up.await.unwrap_or(false)
    }

    fn characteristics(&self) -> Vec<CharInfo> {
        self.link.characteristics()
    }

    fn services(&self) -> Vec<Uuid> {
        self.link.services()
    }

    async fn read(&self, short: u16) -> Result<Vec<u8>, LinkError> {
        self.call(move |link| async move { link.read(short).await })
            .await
    }

    async fn subscribe(&self, short: u16) -> Result<(), LinkError> {
        self.call(move |link| async move { link.subscribe(short).await })
            .await
    }

    async fn notifications(&self) -> Result<NotificationStream, LinkError> {
        self.call(|link| async move { link.notifications().await })
            .await
    }

    async fn write_control_point(&self, value: &[u8]) -> Result<(), LinkError> {
        let value = value.to_vec();
        self.call(move |link| async move { link.write_control_point(&value).await })
            .await
    }

    async fn retrieve(&mut self) -> Result<(), LinkError> {
        self.link.retrieve().await
    }

    async fn scan(
        &self,
        limit: Duration,
        seen: &Mutex<Sightings<Self::Handle>>,
    ) -> Result<(), LinkError> {
        self.link.scan(limit, seen).await
    }

    fn adopt(&mut self, found: Candidate<Self::Handle>) {
        self.link.adopt(found);
        // The connect that was given up for it may still keep the old one.
        self.thread = Thread::new();
    }

    async fn identity(&mut self) -> Option<Identity> {
        self.link.identity().await
    }

    fn power(&self) -> watch::Receiver<AdapterState> {
        self.link.power()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::Instant;

    use tokio::time::{sleep, timeout};

    use super::*;

    const BLOCKS: Duration = Duration::from_secs(30);
    const SHORT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn what_blocks_its_thread_blocks_no_other() {
        let begun = Instant::now();
        let own = Thread::new();
        let blocks = async { thread::sleep(BLOCKS) };
        assert!(timeout(SHORT, own.run(blocks)).await.is_err());
        // The next piece of work for it waits, and that for another does not.
        assert!(timeout(SHORT, own.run(async {})).await.is_err());
        assert_eq!(Thread::new().run(async { 1 }).await, Some(1));
        assert!(begun.elapsed() < BLOCKS / 10);
    }

    /// Tells the name of the thread it is dropped on.
    struct Dropped(std::sync::mpsc::Sender<Option<String>>);

    impl Drop for Dropped {
        fn drop(&mut self) {
            let _ = self.0.send(thread::current().name().map(String::from));
        }
    }

    #[tokio::test]
    async fn what_is_given_up_is_dropped_on_the_thread() {
        let (tell, told) = channel();
        let own = Thread::new();
        let held = Dropped(tell);
        let work = async move {
            let _held = held;
            std::future::pending::<()>().await;
        };
        assert!(timeout(SHORT, own.run(work)).await.is_err());
        let name = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(name.as_deref(), Some("bluetooth"));
    }

    #[tokio::test]
    async fn what_was_started_comes_to_its_end_without_its_owner() {
        let (tell, told) = channel();
        let own = Thread::new();
        let work = async move {
            sleep(SHORT).await;
            tell.send(()).unwrap();
        };
        drop(own.start(work));
        drop(own);
        told.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
