//! A trainer with a rider and a heart-rate sensor in memory, for the tests of
//! whoever carries a ride: closing a link to either of them keeps its thread
//! for as long as the test says, as it does on Windows.
//!
//! They live on a thread of their own and by the clock of the computer. So
//! they go on sending when the ride stands still, and that is noticed. When the
//! whole computer stands still it looks the same, and then [`by_the_clock`]
//! begins the test again.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use takeapull_ble::gatt::{characteristic as ch, service, uuid16};
use takeapull_ble::memory::{Memory, Notify, Offered, Said};
use takeapull_core::device::Identity;
use takeapull_core::session::Sensor;
use tokio::runtime::{Builder, Handle};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::interval;

use crate::check::{Emulated, Habit, LogHandle, Texts};
use crate::connections::{Connections, LinkState, State};

/// How often the sensor sends.
const EVERY: Duration = Duration::from_millis(500);
/// The longest there may be between two readings of a device that sends every
/// [`EVERY`].
const GAP: Duration = Duration::from_millis(1200);
/// How long a test waits for what has to come.
const PATIENCE: Duration = Duration::from_secs(15);

/// A thread that sleeps for so much longer than it asked for says that the computer
/// stood still: half the time between two readings.
const STOOD_STILL: Duration = Duration::from_millis(250);
/// How often a test begins for that.
const TIMES: u32 = 4;

/// Runs a test on these devices. If it fails and the computer stood still
/// meanwhile, that says nothing about the ride, and it begins again. A machine
/// that others use too does so now and then, for seconds.
pub fn by_the_clock(test: impl Fn()) {
    for left in (0..TIMES).rev() {
        let (ends, end) = std::sync::mpsc::channel::<()>();
        let watch = std::thread::spawn(move || {
            let mut most = Duration::ZERO;
            let mut begun = Instant::now();
            while end
                .recv_timeout(EVERY / 50)
                .is_err_and(|own| own == RecvTimeoutError::Timeout)
            {
                most = most.max(begun.elapsed());
                begun = Instant::now();
            }
            most
        });
        let ended = catch_unwind(AssertUnwindSafe(&test));
        drop(ends);
        let most = watch.join().unwrap();
        match ended {
            Ok(()) => return,
            Err(_) if left > 0 && most > STOOD_STILL => {}
            Err(why) => resume_unwind(why),
        }
    }
}

/// See the module documentation. It ends when this is dropped.
pub struct InMemory {
    trainer: LogHandle,
    memories: [Memory; 2],
    strap: Arc<Strap>,
    silent: watch::Sender<bool>,
    /// When readings came out of the connections, by sensor.
    came: [Arc<Mutex<Vec<Instant>>>; 2],
    runtime: Handle,
    /// The thread goes with it.
    _ends: oneshot::Sender<()>,
}

/// A heart-rate sensor, always at the same pulse.
pub(crate) struct Strap {
    on_air: watch::Sender<bool>,
    link: Mutex<Option<Notify>>,
    sent: Mutex<u32>,
}

impl InMemory {
    /// `blocks`: how long the end of a link keeps its thread.
    pub fn start(blocks: Duration) -> Self {
        let runtime = Builder::new_current_thread().enable_time().build();
        let runtime = runtime.expect("a runtime for the devices");
        let handle = runtime.handle().clone();
        let (ends, end) = oneshot::channel::<()>();
        let (trainer, mut memory, strap, strap_memory) = {
            let _here = runtime.enter();
            let trainer = Emulated::start(Habit::Good, Texts::default(), 1);
            trainer.pedal(85.0);
            let memory = trainer.memory();
            let (strap, strap_memory) = Strap::start(blocks);
            (trainer, memory, strap, strap_memory)
        };
        memory.blocks = Some(blocks);
        let log = trainer.log_handle();
        std::thread::spawn(move || {
            // Its rider goes with it.
            let _trainer = trainer;
            let _ = runtime.block_on(end);
        });
        Self {
            trainer: log,
            silent: memory.silent.clone(),
            memories: [memory, strap_memory],
            strap,
            came: Default::default(),
            runtime: handle,
            _ends: ends,
        }
    }

    /// The connections to both. Call it inside the runtime of the ride.
    pub fn connections(&self) -> Connections {
        let connections = Connections::in_memory(self.memories.clone(), None);
        for (sensor, came) in [Sensor::Trainer, Sensor::HeartRate]
            .into_iter()
            .zip(&self.came)
        {
            let (mut state, came) = (connections.state(), came.clone());
            self.runtime.spawn(async move {
                let mut last = None;
                while state.changed().await.is_ok() {
                    let live = state.borrow_and_update().sensor(sensor).live;
                    let now = match sensor {
                        Sensor::Trainer => live.power_w.map(|own| own.0),
                        Sensor::HeartRate => live.heart_rate_bpm.map(|own| own.0),
                    };
                    if now.is_some() && now != last {
                        came.lock().unwrap().push(Instant::now());
                    }
                    last = now.or(last);
                }
            });
        }
        connections
    }

    /// Waits until both are linked and have sent something.
    pub fn wait_for_both(&self) {
        let begun = Instant::now();
        while self.came.iter().any(|came| came.lock().unwrap().len() < 3) {
            assert!(begun.elapsed() < PATIENCE, "the devices are not linked");
            std::thread::sleep(EVERY / 10);
        }
    }

    /// The link to this one drops, and now has to be closed. It is not on the
    /// air again. Fails if the ride does not hear of it at once.
    pub fn lose(&self, sensor: Sensor, state: &watch::Receiver<State>) {
        match sensor {
            Sensor::Trainer => self.trainer.lose(None),
            Sensor::HeartRate => {
                self.strap.on_air.send_replace(false);
                *self.strap.link.lock().unwrap() = None;
            }
        }
        let begun = Instant::now();
        while state.borrow().sensor(sensor).link != LinkState::Lost {
            assert!(
                begun.elapsed() < EVERY,
                "nobody says that {sensor:?} is lost"
            );
            std::thread::sleep(EVERY / 50);
        }
    }

    /// Fails if a reading of this one does not come, or comes late, within the
    /// next `lasts`.
    pub fn loses_nothing(&self, sensor: Sensor, lasts: Duration) {
        let came = &self.came[sensor as usize];
        let begun = Instant::now();
        loop {
            let before = came.lock().unwrap().len();
            // Just after one of them there is none on its way.
            while came.lock().unwrap().len() == before {
                let last = *came.lock().unwrap().last().unwrap();
                assert!(last.elapsed() < GAP, "{sensor:?} went silent");
                std::thread::sleep(EVERY / 50);
            }
            let came = came.lock().unwrap().len();
            assert_eq!(came, self.sent(sensor), "readings of {sensor:?}");
            if begun.elapsed() >= lasts {
                return;
            }
        }
    }

    /// The trainer sends its readings and does what it is asked, but answers
    /// nothing any more, until its link is gone.
    pub fn fall_silent(&self) {
        self.silent.send_replace(true);
    }

    fn sent(&self, sensor: Sensor) -> usize {
        let sent = match sensor {
            Sensor::Trainer => self.trainer.read().sent,
            Sensor::HeartRate => *self.strap.sent.lock().unwrap(),
        };
        sent as usize
    }

    /// Whether the trainer brakes for a target.
    pub fn holds(&self) -> bool {
        self.load_w().is_some()
    }

    /// The target it brakes for.
    pub fn load_w(&self) -> Option<u16> {
        self.trainer.read().load_w
    }
}

impl Strap {
    pub(crate) fn start(blocks: Duration) -> (Arc<Self>, Memory) {
        let (said, mut heard) = mpsc::unbounded_channel();
        let (on_air, is_on_air) = watch::channel(true);
        let own = Arc::new(Self {
            on_air,
            link: Mutex::default(),
            sent: Mutex::default(),
        });
        let memory = Memory {
            identity: Identity {
                id: "simulated-strap".into(),
                name: None,
            },
            services: vec![uuid16(service::HEART_RATE)],
            characteristics: vec![Offered {
                short: ch::HEART_RATE_MEASUREMENT,
                notify: true,
                ..Offered::default()
            }],
            on_air: is_on_air,
            said,
            blocks: Some(blocks),
            silent: watch::Sender::new(false),
            mute_over: None,
            rests_until: watch::Sender::default(),
        };
        let strap = own.clone();
        tokio::spawn(async move {
            let mut beat = interval(EVERY);
            loop {
                tokio::select! {
                    said = heard.recv() => match said {
                        Some(Said::Linked(link)) => *strap.link.lock().unwrap() = Some(link),
                        Some(Said::Unlinked) => *strap.link.lock().unwrap() = None,
                        Some(_) => {}
                        None => return,
                    },
                    _ = beat.tick() => {
                        let link = strap.link.lock().unwrap();
                        let value = (ch::HEART_RATE_MEASUREMENT, vec![0, 140]);
                        if let Some(link) = &*link
                            && link.send(value).is_ok()
                        {
                            *strap.sent.lock().unwrap() += 1;
                        }
                    }
                }
            }
        });
        (own, memory)
    }
}
