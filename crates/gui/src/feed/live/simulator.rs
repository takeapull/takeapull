//! A rider who is not there: what his trainer and his strap are called, when he pedals, and what goes wrong. There may be a
//! stranger beside him with a trainer and a strap of his own.
use crate::feed::{
    devices::given::{Case, Given},
    event::{Event, Sensor},
};
use anyhow::{Result, bail};
use std::{ops::Range, time::Duration};
use takeapull_core::device::{Absence, AdapterState, Identity};
use takeapull_ride::{Connections, Kept, Known, State};
use takeapull_sim::{Fault, Faults, SimConfig, SimDevice};

/// So many seconds after "Start" he begins to pedal, unless he does so already.
const SITS: f64 = 2.;
/// What has no end lasts for so many seconds.
const DAY: f64 = 86_400.;
/// More than anybody asks of a trainer.
const FOR_EVER: u32 = 1_000_000;
/// The pulse of the stranger.
const OTHER_BPM: f64 = 92.;

pub struct Simulator {
    /// He himself, and the stranger if there is one.
    riders: Vec<SimConfig>,
    script: Script,
    /// The second at which the pedals of his trainer can turn.
    wakes: f64,
    /// Those of the stranger's turn all the time, and his too.
    both: bool,
    /// Where it is written down that his trainer may still brake.
    kept: Kept,
}

/// What happens on every ride of his, by its seconds, and when it begins.
struct Script {
    rpm: f64,
    sits: f64,
    faults: Vec<(f64, Fault)>,
}

fn identity(id: &str, name: &str) -> Identity {
    Identity {
        id: id.into(),
        name: Some(name.into()),
    }
}

/// Whether nobody has such a device.
fn is_made_up(own: &Identity) -> bool {
    own.id.starts_with("sim-")
}

fn after(seconds: f64) -> Duration {
    Duration::from_secs_f64(seconds.min(DAY))
}

impl Simulator {
    /// For somebody with this threshold power. The `events` are those of a script, by the seconds of the ride. A pause is
    /// one that the pedals make, and one from the beginning on is the wait for the first stroke.
    pub fn new(ftp_w: u32, events: &[Event]) -> Result<Self> {
        let usual = SimConfig::default();
        let rpm = usual.cadence_rpm;
        let mut sits = SITS;
        let mut faults = Vec::new();
        for event in events {
            let (span, device) = match event {
                Event::Pause(span) if span.start <= 0. => {
                    sits = span.end;
                    continue;
                }
                Event::Pause(span) => {
                    faults.push((span.start, Fault::Cadence { rpm: 0. }));
                    faults.push((span.end, Fault::Cadence { rpm }));
                    continue;
                }
                Event::ErgOff(span) => {
                    faults.push((span.start, Fault::RefuseControl { refuse: true }));
                    faults.push((span.end, Fault::RefuseControl { refuse: false }));
                    continue;
                }
                Event::Deaf(from) => {
                    faults.push((*from, Fault::IgnoreCommands { count: FOR_EVER }));
                    continue;
                }
                Event::Lost(Sensor::Heart, span) => (span, SimDevice::HeartRate),
                // the cadence comes from the trainer
                Event::Lost(_, span) => (span, SimDevice::Trainer),
                Event::Off(..) => bail!("the simulated trainer always holds the target"),
            };
            let duration = after(span.end - span.start);
            faults.push((span.start, Fault::Disconnect { device, duration }));
        }
        faults.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Self {
            riders: vec![SimConfig {
                ftp_w,
                // nobody pedals before there is a ride
                cadence_rpm: 0.,
                rr_intervals: true,
                ..usual
            }],
            script: Script { rpm, sits, faults },
            wakes: 0.,
            both: false,
            kept: None,
        })
    }

    /// His own devices.
    pub fn known(&self) -> Known {
        Known {
            trainer: Some(self.riders[0].trainer_identity.clone()),
            heart_rate: Some(self.riders[0].heart_rate_identity.clone()),
        }
    }

    /// Puts him where these are nearby. What nobody has `given` is as at home: what is `known` is there, together with that
    /// of a stranger, and otherwise his own ones are the only ones. By the seconds of a clock that begins `early`. Returns
    /// what is known then.
    pub fn surround(
        mut self,
        given: &[Given],
        known: Known,
        bluetooth: AdapterState,
        early: f64,
    ) -> (Self, Known) {
        let his = self.known();
        let mut other = SimConfig {
            seed: 2,
            cadence_rpm: 0.,
            hr_rest_bpm: OTHER_BPM,
            trainer_identity: identity("sim-trainer-2", "Another trainer"),
            heart_rate_identity: identity("sim-heart-rate-2", "Another strap"),
            ..SimConfig::default()
        };
        let mut own = self.riders.remove(0);
        let mut place = |sensor, device, his, known: Option<Identity>| {
            let usual = match known {
                Some(_) => Case::Here,
                None => Case::Alone,
            };
            let given = Given::of(given, sensor);
            let (case, awake) = given.map_or((usual, 0. ..f64::INFINITY), |own| {
                (own.case, own.awake.clone())
            });
            let absent = |why| Fault::Absent { device, why };
            for (seconds, fault) in absences(case, &awake, absent, Fault::Present { device }) {
                let at = if seconds > 0. { early + seconds } else { 0. };
                own.script.push(takeapull_sim::Scripted {
                    at: after(at),
                    fault,
                });
            }
            if !case.has_stranger() {
                let away = absent(Absence::NotSeen);
                other = other.clone().with(Duration::ZERO, away);
            }
            if sensor == Sensor::Power {
                self.wakes = if awake.start > 0. {
                    early + awake.start
                } else {
                    0.
                };
                self.both = case == Case::Two;
            }
            let own = known.filter(|_| given.is_none());
            own.or(case.is_known().then_some(his)?)
        };
        let known = Known {
            trainer: place(
                Sensor::Power,
                SimDevice::Trainer,
                his.trainer,
                known.trainer,
            ),
            heart_rate: place(
                Sensor::Heart,
                SimDevice::HeartRate,
                his.heart_rate,
                known.heart_rate,
            ),
        };
        if self.both {
            (own.cadence_rpm, other.cadence_rpm) = (self.script.rpm, self.script.rpm - 9.);
        }
        if bluetooth != AdapterState::On {
            own = own.with(Duration::ZERO, Fault::Adapter(bluetooth));
        }
        self.riders = vec![own, other];
        (self, known)
    }

    /// Whether these are his or the stranger's, as far as there are any. Real ones never answer here.
    pub fn owns(devices: &Known) -> bool {
        let is = |own: &Option<Identity>| own.as_ref().is_none_or(is_made_up);
        is(&devices.trainer) && is(&devices.heart_rate)
    }

    /// Those of them that are real.
    pub fn none_of(devices: Known) -> Known {
        let real = |own: Option<Identity>| own.filter(|own| !is_made_up(own));
        Known {
            trainer: real(devices.trainer),
            heart_rate: real(devices.heart_rate),
        }
    }

    /// An app before this one may have left his trainer with a load.
    pub fn keeping(self, kept: Kept) -> Self {
        Self { kept, ..self }
    }

    /// The connections to him. Nothing of this comes near Bluetooth.
    pub fn open(self, known: Known) -> (Connections, Legs) {
        let ids = self.riders.iter().map(|own| {
            let [trainer, strap] = [&own.trainer_identity, &own.heart_rate_identity];
            [trainer.id.clone(), strap.id.clone()]
        });
        let ids = ids.collect();
        let (connections, faults) = Connections::simulator_after(self.riders, known, self.kept);
        let legs = Legs {
            faults,
            ids,
            script: self.script,
            wakes: self.wakes,
            next: 0,
            waits: None,
            turn: self.both.then_some(0),
        };
        (connections, legs)
    }
}

/// When a device goes and comes back.
fn absences(
    case: Case,
    awake: &Range<f64>,
    absent: impl Fn(Absence) -> Fault,
    present: Fault,
) -> Vec<(f64, Fault)> {
    let asleep = |at| (at, absent(Absence::NotSeen));
    if case == Case::Held {
        return vec![(0., absent(Absence::NoAnswer))];
    }
    if !case.answers() {
        return vec![asleep(0.)];
    }
    let mut own = Vec::new();
    if awake.start > 0. {
        own.extend([asleep(0.), (awake.start, present)]);
    }
    own.extend(awake.end.is_finite().then(|| asleep(awake.end)));
    own
}

/// What he does: on a ride, and wherever somebody is asked to turn the pedals.
pub struct Legs {
    faults: Faults,
    /// The trainer and the strap of every rider in the room.
    ids: Vec<[String; 2]>,
    script: Script,
    wakes: f64,
    next: usize,
    /// Since when a ride waits for him, or goes on.
    waits: Option<f64>,
    /// The trainer whose pedals he turns.
    turn: Option<usize>,
}

impl Legs {
    /// Somebody has pressed "Start".
    pub fn begin(&mut self, now: f64, state: &State) {
        (self.next, self.waits) = (0, Some(now));
        // what is wrong from the beginning on is so before the trainer is asked for anything
        self.play(0., state);
    }

    /// The link of his trainer goes for so many seconds.
    #[cfg(test)]
    pub fn unlink(&mut self, seconds: f64) {
        let (device, duration) = (SimDevice::Trainer, after(seconds));
        self.faults.put(0, Fault::Disconnect { device, duration });
    }

    /// His trainer keeps its link and sends nothing for so many seconds.
    #[cfg(test)]
    pub fn mute(&mut self, seconds: f64) {
        let (device, duration) = (SimDevice::Trainer, after(seconds));
        self.faults.put(0, Fault::Dropout { device, duration });
    }

    /// Nothing that his trainer is asked for is done any more.
    #[cfg(test)]
    pub fn deafen(&mut self) {
        self.faults
            .put(0, Fault::IgnoreCommands { count: FOR_EVER });
    }

    /// The ride is over.
    pub fn rest(&mut self) {
        self.waits = None;
    }

    /// Turns the pedals of this trainer, and no others.
    fn pedal(&mut self, on: Option<usize>) {
        if self.turn == on {
            return;
        }
        let rpm = self.script.rpm;
        for (rider, rpm) in [(self.turn, 0.), (on, rpm)] {
            if let Some(rider) = rider {
                self.faults.put(rider, Fault::Cadence { rpm });
            }
        }
        self.turn = on;
    }

    /// `second`: that of the ride, if there is one. `asked`: somebody is asked for the pedals. `state`: which devices are
    /// in use.
    pub fn go_on(&mut self, now: f64, second: Option<f64>, asked: bool, state: &State) {
        let [trainer, _] = self.whose(state);
        let on = match self.waits {
            // he sits for a moment first, but nobody stops only because a ride begins
            Some(own) if now - own < self.script.sits => self.turn,
            Some(_) => Some(trainer),
            None => (asked && now >= self.wakes).then_some(trainer),
        };
        self.pedal(on);
        second.iter().for_each(|own| self.play(*own, state));
    }

    /// Whose trainer and strap are in use. His own ones, if there are none.
    fn whose(&self, state: &State) -> [usize; 2] {
        let devices = [&state.trainer.device, &state.heart_rate.device];
        [0, 1].map(|i| {
            let own = devices[i].as_ref();
            let own = own.and_then(|own| self.ids.iter().position(|ids| ids[i] == own.id));
            own.unwrap_or(0)
        })
    }

    /// What goes wrong up to this second of the ride.
    fn play(&mut self, second: f64, state: &State) {
        let [trainer, strap] = self.whose(state);
        while let Some((at, fault)) = self.script.faults.get(self.next)
            && *at <= second
        {
            let rider = match fault {
                Fault::Disconnect {
                    device: SimDevice::HeartRate,
                    ..
                } => strap,
                _ => trainer,
            };
            self.faults.put(rider, *fault);
            self.next += 1;
        }
    }
}
