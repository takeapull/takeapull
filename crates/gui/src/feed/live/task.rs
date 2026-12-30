//! The other side, away from the window: the connections and the engine as tasks of one runtime. It takes [`Order`]s and
//! tells the [`News`].
use super::{
    beat::Beat,
    beside::{Beside, Companion},
    check::{Checked, Checking, Checks, checked},
    pace::LetsGo,
};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc::Sender},
};
use takeapull_core::{
    device::Identity,
    session::{Event, RrRow, Sensor, Session, SessionSummary},
    text,
};
use takeapull_engine::{EngineEvent, EventKind, Snapshot, UserCommand};
use takeapull_ride::{Connections, Looking, Ride, RidePlan, TraceWriter, WRITE_WAIT, check::View};
use takeapull_store::{
    Store, read_rr, read_session,
    recorder::{Dir, Recorder},
    summary_of, write_details,
};
use tokio::{
    sync::{mpsc::UnboundedReceiver, watch},
    task::{JoinHandle, spawn_blocking},
    time::{Instant, sleep_until, timeout},
};

/// What the window asks for.
pub enum Order {
    /// This ride is to begin with the first pedal stroke.
    Begin(Box<Begins>),
    /// Something for the ride that is under way.
    Ride(UserCommand),
    /// Somebody waits for what is not there, or no longer.
    Wait(bool),
    /// Somebody looks at the list of these, or no longer at any.
    Look(Option<Sensor>),
    Choose(Sensor, Identity),
    Forget(Sensor),
    /// The trainer is to be checked. Not while somebody rides.
    Check(Box<Checks>),
    /// Somebody has stopped that.
    StopCheck,
    /// And has said after it whether the pedals turn freely.
    Feel(Option<bool>),
    /// The window goes, or has nothing more to ask for: that is the end of the ride, or of the check,
    /// and of everything else here.
    Leave,
    /// Something for the trace, and where it comes from. It never has the name of a file or of a device in it.
    Note(&'static str, String),
}

/// A ride that is to begin.
pub struct Begins {
    pub plan: RidePlan,
    /// Where it is recorded, if there is a place for it.
    pub store: Option<Store>,
    /// What goes on beside its pictures.
    pub beat: Beat,
    pub beside: Beside,
}

/// What the window is told.
pub enum News {
    /// The ride waits for the first pedal stroke, and from now on this is how it stands.
    Waits(watch::Receiver<Snapshot>),
    /// Something has happened, so many seconds after the clock began.
    Event(EngineEvent, f64),
    /// The ride is no longer written down, or it is again.
    Saves(bool),
    /// The ride is over.
    Over(Box<Over>),
    /// The trainer is being checked, and from now on this is how that stands.
    Checks(watch::Receiver<View>),
    /// The check is over, and the trainer has been let go of.
    Checked(Checked),
}

/// What is left of a ride, beside the rows that have been told.
#[derive(Debug, Default)]
pub struct Over {
    /// None if it was over before its first second.
    pub session: Option<(Session, SessionSummary)>,
    pub events: Vec<Event>,
    /// The times between the beats of the heart, if a sensor has sent them.
    pub rr: Vec<RrRow>,
    /// Where it is recorded, if there is a place for it.
    pub dir: Option<PathBuf>,
    /// Something of it could not be written there.
    pub failed: bool,
}

/// Works until the window has gone, and then until the trainer has let go and the ride is stored. `begins`: where the
/// clock begins. `trace`: writes down how all of it went, if somebody wants to know. Says whether the trainer has confirmed
/// that it let go, and in `lets_go` as soon as that is known.
pub async fn work(
    connections: Connections,
    begins: Instant,
    mut orders: UnboundedReceiver<Order>,
    news: Sender<News>,
    trace: Option<TraceWriter>,
    lets_go: LetsGo,
) -> bool {
    let tell = |own: News| {
        // a window that has gone hears nothing
        let _ = news.send(own);
    };
    let note = |source, text: String| {
        let _ = trace.as_ref().map(|own| own.note(source, text));
    };
    let (mut looks, mut waits) = (None::<Looking>, None::<Looking>);
    let mut ride: Option<Ride<Recorder>> = None;
    let (mut place, mut companion) = (Place::default(), None::<Companion>);
    // the ride that is over, as long as it is being written
    let mut ended: Option<JoinHandle<Over>> = None;
    let mut checking: Option<Checking> = None;
    let mut open = true;
    while open || ride.is_some() {
        tokio::select! {
            biased;
            event = heard(&mut ride) => {
                let ends = event.as_ref().is_none_or(|own| matches!(own.kind, EventKind::Finished { .. }));
                if let Some(event) = event {
                    trace.iter().for_each(|own| own.ride_event(&event));
                    companion.iter_mut().for_each(|own| own.hear(&event.kind, trace.as_ref()));
                    tell(News::Event(event, begins.elapsed().as_secs_f64()));
                }
                if ends && let Some(own) = ride.take() {
                    ended = Some(tokio::spawn(over(own, place.clone(), companion.take())));
                }
            }
            own = written(&mut ended) => tell(News::Over(Box::new(own))),
            own = checked(&mut checking) => tell(News::Checked(own)),
            () = wait(companion.as_ref().and_then(Companion::dims)) => {
                companion.iter_mut().for_each(Companion::dim);
                note("awake", "the display may sleep".into());
            }
            order = orders.recv(), if open => match order {
                Some(Order::Begin(own)) if ride.is_none() => {
                    place = Place { store: own.store, ..Place::default() };
                    ride = begin(&connections, own.plan, &place, news.clone());
                    let (beat, beside) = (own.beat, own.beside);
                    companion = ride.is_some().then(|| Companion::new(beat, beside));
                    match &ride {
                        Some(own) => tell(News::Waits(own.snapshots.clone())),
                        None => tell(News::Over(Box::default())),
                    }
                }
                // there is one already
                Some(Order::Begin(..)) => {}
                Some(Order::Check(own)) if ride.is_none() && checking.is_none() => {
                    checking = Checking::begin(&connections, *own, |view| tell(News::Checks(view)));
                    if checking.is_none() {
                        tell(News::Checked(None));
                    }
                }
                // somebody rides, and the window must not wait for a check that never comes
                Some(Order::Check(..)) if checking.is_none() => tell(News::Checked(None)),
                Some(Order::Check(..)) => {}
                Some(Order::StopCheck) => checking.iter().for_each(Checking::stop),
                Some(Order::Feel(free)) => connections.turns_easily(free),
                Some(Order::Ride(command)) => ask(ride.as_ref(), command),
                Some(Order::Wait(own)) => waits = own.then(|| connections.search()),
                // the list of before is put away with its guard
                Some(Order::Look(sensor)) => looks = sensor.map(|own| connections.look(own)),
                Some(Order::Choose(sensor, device)) => connections.choose(sensor, device),
                Some(Order::Forget(sensor)) => connections.forget(sensor),
                Some(Order::Note(source, text)) => note(source, text),
                Some(Order::Leave) | None => {
                    note("window", "closes".into());
                    open = false;
                    ask(ride.as_ref(), UserCommand::End);
                }
            },
        }
    }
    drop((looks, waits));
    // the trainer first: it does not wait for the disk. A check that is under way ends by this
    let closed = match connections.closing().await {
        Ok(mut closing) => {
            // nobody who waits for this waits for the links, which can take their time
            let has_let_go = closing.has_let_go().await;
            let _ = lets_go.set(has_let_go);
            if has_let_go {
                note("trainer", "let go".into());
            }
            closing.wait().await
        }
        Err(error) => Err(error),
    };
    if let Err(error) = &closed {
        text::note(format!("The trainer may still hold a target: {error}"));
        note("trainer", error.to_string());
    }
    if ended.is_some() {
        tell(News::Over(Box::new(written(&mut ended).await)));
    }
    if let Some(trace) = trace
        && let Err(error) = trace.finish().await
    {
        text::note(format!("The trace is not whole: {error}"));
    }
    closed.is_ok()
}

/// The ride on the devices that are connected.
fn begin(
    connections: &Connections,
    plan: RidePlan,
    place: &Place,
    news: Sender<News>,
) -> Option<Ride<Recorder>> {
    let counts = Arc::downgrade(&place.counts);
    let tells = Box::new(move |saves| {
        // one that was given up may come back in the middle of the next ride
        if counts.strong_count() > 0 {
            let _ = news.send(News::Saves(saves));
        }
    });
    let recorder = Recorder::new(place.store.clone(), place.dir.clone(), tells).owing_copy();
    match connections.ride(plan, recorder) {
        Ok(ride) => {
            ask(Some(&ride), UserCommand::Start);
            Some(ride)
        }
        Err(error) => {
            text::note(format!("This workout cannot be ridden: {error}"));
            None
        }
    }
}

/// What is asked of a ride that is over comes too late.
fn ask(ride: Option<&Ride<Recorder>>, command: UserCommand) {
    let _ = ride.map(|own| own.commands.send(command));
}

/// What happens next on the ride, if there is one. None if its engine has gone.
async fn heard(ride: &mut Option<Ride<Recorder>>) -> Option<EngineEvent> {
    match ride {
        Some(own) => own.events.recv().await,
        None => std::future::pending().await,
    }
}

/// Comes back at this moment. None never comes.
async fn wait(until: Option<Instant>) {
    match until {
        Some(at) => sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// What has become of the ride that is over, once that is known. Without one it never is.
async fn written(ended: &mut Option<JoinHandle<Over>>) -> Over {
    let Some(own) = ended else {
        return std::future::pending().await;
    };
    let over = own.await.unwrap_or_default();
    *ended = None;
    over
}

async fn over(ride: Ride<Recorder>, place: Place, companion: Option<Companion>) -> Over {
    match ride.end().await {
        Ok(own) => {
            // the next ride waits for the trainer by itself, and until that has let go the computer stays awake
            let devices = tokio::spawn(async move {
                let (said, _) = own.devices.told().await;
                drop(companion);
                said
            });
            let written = own.recording.wait().await;
            let parts = written.sink.map(Recorder::into_parts);
            let (dir, failed, rr) = parts.unwrap_or_else(|| (place.dir.get(), true, Vec::new()));
            // what was written once more is whole
            if let Some(error) = written.error.filter(|_| failed) {
                text::note(format!("The ride is not written to its end: {error}"));
            }
            // they say their make once the ride is over, and nobody waits for that
            let stored = dir.clone();
            tokio::spawn(async move {
                let said = devices.await.unwrap_or_default();
                let Some(dir) = stored.filter(|_| !said.is_empty()) else {
                    return;
                };
                let written = spawn_blocking(move || write_details(&dir, &said)).await;
                if let Ok(Err(error)) = written {
                    text::note(format!("The make of the devices is not saved: {error}"));
                }
            });
            Over {
                session: own.summary.map(|own| (own.session, own.session_summary)),
                events: own.events,
                rr,
                dir,
                failed,
            }
        }
        Err(error) => {
            text::note(format!("The ride was cut off: {error}"));
            let closed = timeout(WRITE_WAIT, spawn_blocking(move || place.cut_off())).await;
            closed
                .ok()
                .and_then(Result::ok)
                .flatten()
                .unwrap_or_default()
        }
    }
}

/// Where a ride is recorded.
#[derive(Clone, Default)]
struct Place {
    /// None if there is no folder for it.
    store: Option<Store>,
    /// Its files, once it has some.
    dir: Dir,
    /// As long as what its recorder says is about the ride under way.
    counts: Arc<()>,
}

impl Place {
    /// The ride that an engine has left open, closed from its files as after a crash.
    fn cut_off(&self) -> Option<Over> {
        let store = self.store.as_ref()?;
        let dir = store.recover_session(&self.dir.get()?).ok()??.dir;
        let files = read_session(&dir).ok()?;
        let summary = summary_of(&dir, &files.session).ok()?;
        Some(Over {
            session: Some((files.session, summary)),
            events: files.events,
            rr: read_rr(&dir).unwrap_or_default(),
            dir: Some(dir),
            failed: false,
        })
    }
}
