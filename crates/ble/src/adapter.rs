//! The computer's Bluetooth over the life of an app. It can be off, not
//! allowed or not there, and any of that can change while the app runs.
//!
//! One task, [`keep`], holds the adapter and publishes its state. It ends
//! once nobody looks at the state any more.
//!
//! What the systems tell, and what follows from it:
//!
//! - macOS says at once when Bluetooth is not allowed, but only to somebody
//!   who asks for an adapter. One that was there before the rider answered
//!   the question of the system just stays neither on nor off.
//! - BlueZ calls an adapter that was pulled out "off" for ever.
//!
//! So while the state is in doubt, an adapter is asked for anew.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use btleplug::api::{Central, CentralEvent, CentralState, Manager as _};
use btleplug::platform::{Adapter, Manager};
use futures::{Stream, StreamExt};
use takeapull_core::device::AdapterState;
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, timeout};

use crate::probe::ProbeError;

/// How often the adapter's state is asked for, beside the events that report
/// it: an event can be lost while a scan floods the channel.
const POLL: Duration = Duration::from_secs(1);
/// How long the adapter may take to say its state.
const ANSWER: Duration = Duration::from_secs(5);
/// How often an adapter is asked for while there is none or its state is in
/// doubt.
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// How long that may take while there is one: with the question of the system
/// still open it would wait for the answer.
const ASK_LIMIT: Duration = Duration::from_secs(1);

pub(crate) type States = Pin<Box<dyn Stream<Item = AdapterState> + Send>>;

/// Where adapters come from.
pub(crate) trait Host: Send + Sync + 'static {
    type Adapter: Clone + Send + Sync + 'static;

    fn open(&self) -> impl Future<Output = Result<Self::Adapter, ProbeError>> + Send;
    /// The adapter's state now; `None` when it does not say.
    fn state(&self, adapter: &Self::Adapter) -> impl Future<Output = Option<AdapterState>> + Send;
    /// Its changes, if it reports any.
    fn changes(&self, adapter: &Self::Adapter) -> impl Future<Output = Option<States>> + Send;
    /// Whether an adapter that says this may be one that is not allowed or
    /// not there.
    fn doubts(&self, state: AdapterState) -> bool;
}

/// The adapters of this computer, on btleplug.
pub(crate) struct System;

impl Host for System {
    type Adapter = Adapter;

    async fn open(&self) -> Result<Adapter, ProbeError> {
        let adapters = Manager::new().await?.adapters().await?;
        adapters.into_iter().next().ok_or(ProbeError::NoAdapter)
    }

    async fn state(&self, adapter: &Adapter) -> Option<AdapterState> {
        adapter.adapter_state().await.ok().map(adapter_state)
    }

    async fn changes(&self, adapter: &Adapter) -> Option<States> {
        let events = adapter.events().await.ok()?;
        Some(Box::pin(events.filter_map(|event| async move {
            match event {
                CentralEvent::StateUpdate(state) => Some(adapter_state(state)),
                _ => None,
            }
        })))
    }

    fn doubts(&self, state: AdapterState) -> bool {
        // On macOS off is off.
        state == AdapterState::Unknown || (cfg!(target_os = "linux") && state == AdapterState::Off)
    }
}

fn adapter_state(state: CentralState) -> AdapterState {
    match state {
        CentralState::PoweredOn => AdapterState::On,
        CentralState::PoweredOff => AdapterState::Off,
        CentralState::Unknown => AdapterState::Unknown,
    }
}

/// Lower-case name, for a trace.
pub(crate) fn label(state: AdapterState) -> &'static str {
    match state {
        AdapterState::On => "on",
        AdapterState::Off => "off",
        AdapterState::NotAllowed => "not allowed",
        AdapterState::Missing => "missing",
        AdapterState::Unknown => "unknown",
    }
}

/// An adapter that is kept, as [`keep`] publishes it.
pub(crate) struct Kept<A> {
    /// There is one whenever the state is on.
    pub adapter: watch::Receiver<Option<A>>,
    pub state: watch::Receiver<AdapterState>,
    /// Whether it scans. Cleared whenever it is not on: no scan survives that.
    pub scans: Arc<AtomicBool>,
}

/// Starts keeping an adapter: `opened`, or else the first there is, as soon as
/// there is one.
pub(crate) fn keep<H: Host>(host: H, opened: Option<H::Adapter>) -> Kept<H::Adapter> {
    keep_after(std::future::ready(()), host, opened)
}

/// The same, and nothing is asked before `ready` is over. Until then the state
/// is unknown.
pub(crate) fn keep_after<H: Host>(
    ready: impl Future<Output = ()> + Send + 'static,
    host: H,
    opened: Option<H::Adapter>,
) -> Kept<H::Adapter> {
    let (adapter_tx, adapter) = watch::channel(None);
    let (state_tx, state) = watch::channel(AdapterState::Unknown);
    let scans = Arc::new(AtomicBool::new(false));
    let keeper = Keeper {
        host,
        adapter: adapter_tx,
        state: state_tx,
        scans: scans.clone(),
    };
    tokio::spawn(async move {
        tokio::select! {
            _ = keeper.state.closed() => {}
            _ = async {
                ready.await;
                keeper.run(opened).await;
            } => {}
        }
    });
    Kept {
        adapter,
        state,
        scans,
    }
}

struct Keeper<H: Host> {
    host: H,
    adapter: watch::Sender<Option<H::Adapter>>,
    state: watch::Sender<AdapterState>,
    scans: Arc<AtomicBool>,
}

impl<H: Host> Keeper<H> {
    async fn run(&self, mut opened: Option<H::Adapter>) {
        loop {
            let adapter = match opened.take() {
                Some(adapter) => Ok(adapter),
                None => self.host.open().await,
            };
            let why = match adapter {
                Ok(adapter) => {
                    self.adapter.send_replace(Some(adapter.clone()));
                    let next = self.follow(&adapter).await;
                    self.adapter.send_replace(None);
                    match next {
                        Ok(another) => {
                            opened = Some(another);
                            continue;
                        }
                        Err(why) => why,
                    }
                }
                Err(why) => why,
            };
            self.say(match why {
                ProbeError::PermissionDenied => AdapterState::NotAllowed,
                _ => AdapterState::Missing,
            });
            sleep(ASK_AGAIN).await;
        }
    }

    /// Follows the state of `adapter` until another one has to take its place,
    /// or until there is none.
    async fn follow(&self, adapter: &H::Adapter) -> Result<H::Adapter, ProbeError> {
        let mut changes = self.host.changes(adapter).await;
        let mut poll = interval(POLL);
        poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut asked = Instant::now();
        loop {
            let state = tokio::select! {
                change = next(&mut changes) => Some(change),
                _ = poll.tick() => {
                    timeout(ANSWER, self.host.state(adapter)).await.ok().flatten()
                }
            };
            if let Some(state) = state {
                self.say(state);
            }
            let state = *self.state.borrow();
            if !self.host.doubts(state) || asked.elapsed() < ASK_AGAIN {
                continue;
            }
            if let Ok(another) = timeout(ASK_LIMIT, self.host.open()).await {
                let another = another?;
                if self.host.state(&another).await == Some(AdapterState::On) {
                    return Ok(another);
                }
            }
            asked = Instant::now();
        }
    }

    fn say(&self, state: AdapterState) {
        if state != AdapterState::On {
            self.scans.store(false, Ordering::Release);
        }
        self.state.send_if_modified(|current| {
            let changed = *current != state;
            *current = state;
            changed
        });
    }
}

/// The next change; pending for ever once no more are reported: the polling
/// goes on.
async fn next(changes: &mut Option<States>) -> AdapterState {
    if let Some(stream) = changes
        && let Some(state) = stream.next().await
    {
        return state;
    }
    *changes = None;
    std::future::pending().await
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A computer whose adapters are numbered. Every call reads the script.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Script>>);

    #[derive(Default)]
    struct Script {
        /// The adapter there is, and its state; or why there is none.
        now: Option<(u32, AdapterState)>,
        denied: bool,
        /// Asking for an adapter gets no answer.
        silent: bool,
        opened: u32,
    }

    impl Fake {
        fn set(&self, change: impl FnOnce(&mut Script)) {
            change(&mut self.0.lock().unwrap());
        }
    }

    impl Host for Fake {
        type Adapter = u32;

        async fn open(&self) -> Result<u32, ProbeError> {
            if self.0.lock().unwrap().silent {
                std::future::pending::<()>().await;
            }
            let mut script = self.0.lock().unwrap();
            script.opened += 1;
            match script.now {
                _ if script.denied => Err(ProbeError::PermissionDenied),
                Some((adapter, _)) => Ok(adapter),
                None => Err(ProbeError::NoAdapter),
            }
        }

        async fn state(&self, adapter: &u32) -> Option<AdapterState> {
            match self.0.lock().unwrap().now {
                Some((own, state)) if own == *adapter => Some(state),
                // As BlueZ says of one that was pulled out.
                _ => Some(AdapterState::Off),
            }
        }

        async fn changes(&self, _: &u32) -> Option<States> {
            None
        }

        fn doubts(&self, state: AdapterState) -> bool {
            matches!(state, AdapterState::Unknown | AdapterState::Off)
        }
    }

    async fn until(kept: &mut Kept<u32>, state: AdapterState) {
        let waited = timeout(
            Duration::from_secs(20),
            kept.state.wait_for(|s| *s == state),
        );
        waited.await.expect("in time").unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn an_adapter_is_there_before_it_is_said_to_be_on() {
        let fake = Fake::default();
        fake.set(|s| s.now = Some((1, AdapterState::On)));
        let mut kept = keep(fake.clone(), None);
        assert_eq!(*kept.state.borrow(), AdapterState::Unknown);
        until(&mut kept, AdapterState::On).await;
        assert_eq!(*kept.adapter.borrow(), Some(1));
        // Off and on again, by the rider. A scan does not survive it.
        kept.scans.store(true, Ordering::Release);
        fake.set(|s| s.now = Some((1, AdapterState::Off)));
        until(&mut kept, AdapterState::Off).await;
        assert!(!kept.scans.load(Ordering::Acquire));
        fake.set(|s| s.now = Some((1, AdapterState::On)));
        until(&mut kept, AdapterState::On).await;
    }

    #[tokio::test(start_paused = true)]
    async fn not_allowed_is_said_and_noticed_when_it_ends() {
        // The question of the system is open: neither on nor off.
        let fake = Fake::default();
        fake.set(|s| s.now = Some((1, AdapterState::Unknown)));
        let mut kept = keep(fake.clone(), None);
        sleep(Duration::from_secs(1)).await;
        fake.set(|s| s.silent = true);
        sleep(Duration::from_secs(60)).await;
        assert_eq!(*kept.state.borrow(), AdapterState::Unknown);
        fake.set(|s| (s.silent, s.denied) = (false, true));
        until(&mut kept, AdapterState::NotAllowed).await;
        assert_eq!(*kept.adapter.borrow(), None);
        fake.set(|s| (s.denied, s.now) = (false, Some((1, AdapterState::On))));
        until(&mut kept, AdapterState::On).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_adapter_pulled_out_is_missing_and_another_one_taken() {
        let fake = Fake::default();
        let mut kept = keep(fake.clone(), None);
        until(&mut kept, AdapterState::Missing).await;
        for (adapter, pulled) in [(1, true), (2, false), (3, false)] {
            fake.set(|s| s.now = Some((adapter, AdapterState::On)));
            until(&mut kept, AdapterState::On).await;
            // Straight from one to the next it was off for a moment.
            let mut own = kept.adapter.clone();
            let own = timeout(
                Duration::from_secs(20),
                own.wait_for(|a| *a == Some(adapter)),
            );
            own.await.expect("in time").unwrap();
            if pulled {
                fake.set(|s| s.now = None);
                until(&mut kept, AdapterState::Missing).await;
            }
        }
    }

    /// Every other handle would take the links of the first with it.
    #[tokio::test(start_paused = true)]
    async fn an_adapter_that_is_on_is_kept_and_one_that_is_gone_replaced_at_any_time() {
        let fake = Fake::default();
        fake.set(|s| s.now = Some((1, AdapterState::On)));
        let mut kept = keep(fake.clone(), None);
        sleep(Duration::from_secs(60)).await;
        assert_eq!(fake.0.lock().unwrap().opened, 1);
        fake.set(|s| s.now = Some((1, AdapterState::Off)));
        sleep(Duration::from_secs(60)).await;
        let asked = fake.0.lock().unwrap().opened;
        assert!((10..=21).contains(&asked), "{asked}");
        fake.set(|s| s.now = Some((2, AdapterState::On)));
        until(&mut kept, AdapterState::On).await;
        assert_eq!(*kept.adapter.borrow(), Some(2));
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_is_asked_before_it_is_time() {
        let fake = Fake::default();
        fake.set(|s| s.now = Some((1, AdapterState::On)));
        let opened = || fake.0.lock().unwrap().opened;
        let (go, ready) = tokio::sync::oneshot::channel::<()>();
        let ready = async { drop(ready.await) };
        let mut kept = keep_after(ready, fake.clone(), None);
        sleep(Duration::from_secs(60)).await;
        assert_eq!((opened(), *kept.state.borrow()), (0, AdapterState::Unknown));
        go.send(()).unwrap();
        until(&mut kept, AdapterState::On).await;
        assert_eq!(opened(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_is_asked_once_nobody_looks() {
        let fake = Fake::default();
        let kept = keep(fake.clone(), None);
        sleep(Duration::from_secs(10)).await;
        drop(kept);
        sleep(Duration::from_secs(1)).await;
        let opened = fake.0.lock().unwrap().opened;
        assert!(opened > 1);
        sleep(Duration::from_secs(60)).await;
        assert_eq!(fake.0.lock().unwrap().opened, opened);
    }
}
