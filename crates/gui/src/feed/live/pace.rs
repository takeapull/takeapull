//! How time goes by for the task: on a thread of its own by the clock of the computer, or, for pictures and tests, only as
//! far as somebody asks for. Then the same is the same every time, and an hour takes a second or two.
use super::{
    heard,
    task::{News, Order, work},
};
use crate::feed::came::Came;
use anyhow::{Context, Result};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, OnceLock,
        mpsc::{Receiver, channel},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use takeapull_core::text;
use takeapull_ride::{Connections, State, TraceFile, TraceSender};
use tokio::{
    runtime::{Builder, Runtime},
    sync::{
        mpsc::{UnboundedSender, WeakUnboundedSender, unbounded_channel},
        watch,
    },
    task,
    time::{Instant, sleep, sleep_until},
};

/// How often somebody who can do nothing else asks whether the trainer has let go.
const ASKS: Duration = Duration::from_millis(5);

/// The clock of the task, as the window reads it.
#[derive(Clone)]
pub struct Clock {
    begins: Instant,
    /// How many seconds have been asked for, where it does not go by itself.
    asked: Option<Rc<Cell<f64>>>,
}

impl Clock {
    /// Seconds since the task began.
    pub fn now(&self) -> f64 {
        let own = self.asked.as_ref();
        own.map_or_else(|| self.begins.elapsed().as_secs_f64(), |own| own.get())
    }

    /// The same for something that has happened.
    pub fn of(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.begins).as_secs_f64()
    }
}

enum Pace {
    Thread(JoinHandle<bool>),
    /// The clock of this runtime stands still.
    Steps(Runtime, task::JoinHandle<bool>),
}

/// A way into the trace for what nobody has to read on a screen. Without an engine, or without a trace, it leads nowhere.
#[derive(Clone, Default)]
pub struct Notes(Option<WeakUnboundedSender<Order>>);

impl Notes {
    /// `source`: where it comes from. No name of a file or of a device belongs in here.
    pub fn say(&self, source: &'static str, text: String) {
        let orders = self.0.as_ref().and_then(WeakUnboundedSender::upgrade);
        let _ = orders.map(|own| own.send(Order::Note(source, text)));
    }
}

/// Whether the trainer has confirmed that it let go, once that is known. Then the links are still being closed.
pub type LetsGo = Arc<OnceLock<bool>>;

/// The end of the ride, from any thread and without waiting for anything. The window may be busy with its pictures then, for
/// however long. Without an engine there is nothing to end.
#[derive(Clone, Default)]
pub struct WayOut(Option<(WeakUnboundedSender<Order>, LetsGo)>);

impl WayOut {
    /// A ride that is under way ends, and the trainer lets go. There is no other one after it.
    pub fn take(&self) {
        let orders = self.0.as_ref().and_then(|own| own.0.upgrade());
        let _ = orders.map(|own| own.send(Order::Leave));
    }

    /// Whether the trainer has let go, once that is known. It has not if nobody is left who could say so.
    pub fn has_let_go(&self) -> Option<bool> {
        let Some((orders, known)) = &self.0 else {
            return Some(true);
        };
        // it is said before the task is over
        let is_over = orders.upgrade().is_none_or(|own| own.is_closed());
        known.get().copied().or(is_over.then_some(false))
    }
}

/// The task and the way to it.
pub struct Crew {
    /// None once it is to end.
    orders: Option<UnboundedSender<Order>>,
    news: Receiver<News>,
    pub state: watch::Receiver<State>,
    pub clock: Clock,
    /// When the last readings came.
    pub came: Rc<RefCell<Came>>,
    lets_go: LetsGo,
    pace: Option<Pace>,
}

impl Crew {
    /// `open`: makes the connections, which begin to look for the devices at once and write what they do into the `trace`.
    /// `paced`: by the clock of the computer, and not only as far as somebody asks for.
    pub fn new(
        open: impl FnOnce(Option<TraceSender>) -> Connections,
        paced: bool,
        trace: Option<TraceFile>,
    ) -> Result<Self> {
        let (orders, for_it) = unbounded_channel();
        let (tell, news) = channel();
        let runtime = if paced {
            Builder::new_current_thread().enable_all().build()?
        } else {
            let mut own = Builder::new_current_thread();
            own.enable_time().start_paused(true).build()?
        };
        let (begins, trace, connections) = {
            let _here = runtime.enter();
            let (trace, sender) = trace.map(TraceFile::start).unzip();
            (Instant::now(), trace, open(sender))
        };
        let state = connections.state();
        let lets_go = LetsGo::default();
        let task = work(connections, begins, for_it, tell, trace, lets_go.clone());
        let pace = if paced {
            let thread = thread::Builder::new().name("ride".into());
            let thread = thread.spawn(move || {
                let has_let_go = runtime.block_on(task);
                // a folder that hangs does not hold the window open
                runtime.shutdown_background();
                has_let_go
            });
            Pace::Thread(thread.context("there is no thread for the ride")?)
        } else {
            let task = runtime.spawn(task);
            Pace::Steps(runtime, task)
        };
        Ok(Self {
            orders: Some(orders),
            news,
            state,
            clock: Clock {
                begins,
                asked: (!paced).then(Rc::default),
            },
            came: Rc::default(),
            lets_go,
            pace: Some(pace),
        })
    }

    /// The time goes on by so many seconds, if it does not do so by itself, and what has come until then is noticed.
    pub fn go_on(&mut self, seconds: f64) {
        if let (Some(Pace::Steps(runtime, _)), Some(asked)) = (&self.pace, &self.clock.asked) {
            asked.set(asked.get() + seconds.max(0.));
            // by the sum of them: a runtime knows only whole milliseconds
            let until = self.clock.begins + Duration::from_secs_f64(asked.get());
            runtime.block_on(async { sleep_until(until).await });
        }
        let last = heard::came(&self.state.borrow(), &self.clock);
        self.came.borrow_mut().hear(self.clock.now(), last);
    }

    /// Whether the seconds have to be asked for.
    pub fn steps(&self) -> bool {
        self.clock.asked.is_some()
    }

    /// A way to ask for something. Dropping it is not the end of anything.
    pub fn orders(&self) -> Option<WeakUnboundedSender<Order>> {
        self.orders.as_ref().map(UnboundedSender::downgrade)
    }

    /// The way into its trace.
    pub fn notes(&self) -> Notes {
        Notes(self.orders())
    }

    pub fn way_out(&self) -> WayOut {
        WayOut(self.orders().map(|own| (own, self.lets_go.clone())))
    }

    pub fn ask(&self, order: Order) {
        if let Some(orders) = &self.orders {
            // the task lives as long as somebody can ask it for something
            let _ = orders.send(order);
        }
    }

    /// Whether nobody is left who could do anything, or say it.
    pub fn is_over(&self) -> bool {
        self.orders.as_ref().is_none_or(UnboundedSender::is_closed)
    }

    /// The task goes in the middle of what it does, as after a fault in it.
    #[cfg(test)]
    pub fn breaks_off(&self) {
        if let Some(Pace::Steps(_, task)) = &self.pace {
            task.abort();
        }
    }

    /// The next thing that nobody has heard yet.
    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }

    /// Ends the ride that is under way, and waits until it is known whether the trainer has let go, and no longer.
    pub fn lets_go(&self) -> bool {
        let way_out = self.way_out();
        way_out.take();
        match &self.pace {
            Some(Pace::Thread(_)) => loop {
                match way_out.has_let_go() {
                    Some(own) => break own,
                    None => thread::sleep(ASKS),
                }
            },
            Some(Pace::Steps(runtime, _)) => runtime.block_on(async {
                loop {
                    match way_out.has_let_go() {
                        Some(own) => break own,
                        None => sleep(ASKS).await,
                    }
                }
            }),
            // it was closed, and that has said it
            None => true,
        }
    }

    /// Ends the ride that is under way, and waits until the trainer has let go and the ride is stored, or its folder has not
    /// answered for some seconds. Says whether the trainer has confirmed it.
    pub fn close(&mut self) -> bool {
        self.orders = None;
        let has_let_go = match self.pace.take() {
            Some(Pace::Thread(thread)) => thread.join().ok(),
            Some(Pace::Steps(runtime, task)) => runtime.block_on(task).ok(),
            None => Some(true),
        };
        if has_let_go.is_none() {
            text::note("The ride was cut off. It is stored as far as it went.");
        }
        has_let_go.unwrap_or(false)
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        self.close();
    }
}
