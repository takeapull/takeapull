//! The sensors of the script: those that the rider has, and what else answers nearby. None of them is real, so none is ever
//! written into the settings.
use super::{
    super::{Reading, came::Came, event::Sensor},
    Away, FROM_TRAINER, Found, MOST,
    given::{Case, Given},
};
use std::ops::Range;
use takeapull_core::device::AdapterState;

#[derive(Clone, Debug)]
struct Device {
    name: &'static str,
    value: f64,
    /// Seconds after somebody begins to look at which it answers. None if it never does.
    answers: Option<f64>,
}

/// The rider's own one, and that of a stranger: its name and what it measures. The strongest signal is first. The cadence is
/// that of the trainer.
const DEVICES: [&[(&str, f64)]; 3] = [
    &[("Direct 0417", 86.), ("Smart 1893", 0.)],
    &[(FROM_TRAINER, 64.)],
    &[("Strap 2741", 72.), ("Strap 1180", 94.)],
];
/// What the stranger gives if his pedals turn too.
const OTHER_W: f64 = 118.;
/// A stranger answers so much later than the first one.
const LATER: f64 = 0.8;
/// Whoever listens so long has heard everybody.
const LISTENS: f64 = 3.;
/// By how much a pulse and a wheel are not always the same, one second after the other.
const SWAYS: [f64; 8] = [0., 1., 1., 0., -1., 0., 1., -1.];

#[derive(Clone, Debug)]
pub struct Scripted {
    bluetooth: AdapterState,
    nearby: [Vec<Device>; 3],
    /// The places of those in use.
    own: [Option<usize>; 3],
    /// Between which seconds the rider's own ones are awake, and how many are over.
    awake: [Range<f64>; 3],
    now: f64,
    /// The rider's own trainer is on the air and does not let itself be connected.
    held: bool,
    /// Nobody can say which trainer is his but he himself.
    unchosen: bool,
}

impl Scripted {
    pub fn new(bluetooth: AdapterState, given: &[Given]) -> Self {
        let given = |sensor: Sensor| match sensor {
            Sensor::Cadence => None,
            own => Given::of(given, own),
        };
        let case = |sensor| given(sensor).map_or(Case::Here, |own| own.case);
        let nearby = Sensor::ALL.map(|sensor| {
            let case = case(sensor);
            let devices = DEVICES[sensor as usize].iter().enumerate();
            let devices = devices.map(|(i, &(name, value))| {
                let answers = match i {
                    0 => case.answers(),
                    _ => case.has_stranger(),
                };
                // then he pedals already, and so he is heard with the first one
                let turns = i > 0 && case == Case::Two;
                let later = if turns { 0. } else { i as f64 * LATER };
                Device {
                    name,
                    value: if turns { OTHER_W } else { value },
                    answers: answers.then_some(later),
                }
            });
            devices.collect()
        });
        let always = || 0. ..f64::INFINITY;
        Self {
            bluetooth,
            nearby,
            own: Sensor::ALL.map(|sensor| case(sensor).is_known().then_some(0)),
            awake: Sensor::ALL.map(|own| given(own).map_or_else(always, |own| own.awake.clone())),
            now: 0.,
            held: case(Sensor::Power) == Case::Held,
            unchosen: false,
        }
    }

    /// The time goes on by so many seconds.
    pub fn go_on(&mut self, seconds: f64) {
        self.now += seconds;
    }

    /// How many seconds are over.
    pub fn now(&self) -> f64 {
        self.now
    }

    pub fn bluetooth(&self) -> AdapterState {
        self.bluetooth
    }

    /// Why nothing comes from a trainer.
    pub fn away(&self) -> Away {
        match self.own(Sensor::Power) {
            None if self.unchosen => Away::Unchosen,
            Some(_) if self.held => Away::Held,
            _ => Away::Asleep,
        }
    }

    /// The name of the one in use.
    pub fn own(&self, sensor: Sensor) -> Option<&'static str> {
        Some(self.nearby[sensor as usize][self.own[sensor as usize]?].name)
    }

    /// Whether something comes from the one in use.
    pub fn connected(&self, sensor: Sensor) -> bool {
        let own = self.own[sensor as usize];
        self.bluetooth == AdapterState::On
            && own.is_some_and(|i| self.answers(sensor, i, f64::INFINITY))
    }

    /// Whether this one can be heard by somebody who has listened for so many seconds.
    fn answers(&self, sensor: Sensor, i: usize, seconds: f64) -> bool {
        let own = &self.nearby[sensor as usize][i];
        let answers = own.answers.is_some_and(|after| after <= seconds);
        // strangers are always awake
        let awake = i > 0 || self.awake[sensor as usize].contains(&self.now);
        answers && awake && (own.name != FROM_TRAINER || self.connected(Sensor::Power))
    }

    /// What one of them measures now.
    fn value(&self, sensor: Sensor, i: usize) -> f64 {
        let own = &self.nearby[sensor as usize][i];
        // the cadence of the trainer begins with the trainer
        let wakes = if own.name == FROM_TRAINER {
            Sensor::Power
        } else {
            sensor
        };
        let second = (self.now - self.awake[wakes as usize].start).max(0.) as usize;
        if own.value > 0. {
            own.value + SWAYS[(second + 3 * i) % SWAYS.len()]
        } else {
            0.
        }
    }

    /// What comes from the one in use, as on a ride.
    pub fn reading(&self, sensor: Sensor) -> Reading {
        let Some(own) = self.own[sensor as usize].filter(|_| self.connected(sensor)) else {
            return Reading::NEVER;
        };
        Reading {
            value: Some(self.value(sensor, own)),
            lost: None,
        }
    }

    /// When the last readings came.
    pub fn came(&self) -> Came {
        Came::made_up(self.now, |sensor, at| {
            let wakes = match sensor {
                Sensor::Cadence => Sensor::Power,
                own => own,
            };
            self.connected(sensor) && self.awake[wakes as usize].contains(&at)
        })
    }

    /// Takes what there is no doubt about: the trainer whose pedals turn, and the only strap that answers after a while.
    pub fn take_known(&mut self, seconds: f64) {
        let turns = |own: &Found| own.value.is_some_and(|value| value > 0.);
        if self.own(Sensor::Power).is_none() && !self.unchosen {
            let mut turning = self.found(Sensor::Power, seconds);
            turning.retain(turns);
            self.unchosen = turning.len() > 1;
            if let [own] = &turning[..] {
                let name = own.name.clone();
                self.take(Sensor::Power, &name);
            }
        }
        if self.own(Sensor::Heart).is_none()
            && seconds >= LISTENS
            && let [own] = &self.found(Sensor::Heart, seconds)[..]
        {
            let name = own.name.clone();
            self.take(Sensor::Heart, &name);
        }
    }

    /// What has answered after so many seconds, and the one in use in any case.
    pub fn found(&self, sensor: Sensor, seconds: f64) -> Vec<Found> {
        let own = self.own[sensor as usize];
        let devices = self.nearby[sensor as usize].iter().enumerate();
        let found = devices.filter_map(|(i, device)| {
            let on = self.bluetooth == AdapterState::On;
            let answers = on && self.answers(sensor, i, seconds);
            let own = own == Some(i);
            (answers || own).then_some(Found {
                id: device.name.into(),
                name: device.name.into(),
                value: answers.then(|| self.value(sensor, i)),
                own,
            })
        });
        found.take(MOST).collect()
    }

    /// This one from now on.
    pub fn take(&mut self, sensor: Sensor, name: &str) {
        let place = self.nearby[sensor as usize]
            .iter()
            .position(|device| device.name == name);
        self.own[sensor as usize] = place.or(self.own[sensor as usize]);
    }

    /// No longer the one in use. After that none is taken by itself.
    pub fn forget(&mut self, sensor: Sensor) {
        self.own[sensor as usize] = None;
        self.unchosen |= sensor == Sensor::Power;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn devices(given: &[&str]) -> Scripted {
        let given: Vec<_> = given.iter().map(|own| own.parse().unwrap()).collect();
        Scripted::new(AdapterState::On, &given)
    }

    #[test]
    fn what_answers_can_be_taken_and_given_up() {
        let mut own = devices(&[]);
        assert_eq!(own.own(Sensor::Heart), Some("Strap 2741"));
        let names = |own: &Scripted, seconds| -> Vec<_> {
            let found = own.found(Sensor::Heart, seconds);
            let found = found.into_iter();
            found.map(|found| (found.name, found.own)).collect()
        };
        assert_eq!(names(&own, 0.), [("Strap 2741".to_owned(), true)]);
        // the row that is there keeps its place
        assert_eq!(
            names(&own, 2.),
            [
                ("Strap 2741".to_owned(), true),
                ("Strap 1180".to_owned(), false)
            ]
        );
        own.take(Sensor::Heart, "Strap 1180");
        assert_eq!(
            names(&own, 2.),
            [
                ("Strap 2741".to_owned(), false),
                ("Strap 1180".to_owned(), true)
            ]
        );
        own.forget(Sensor::Heart);
        assert!(own.own(Sensor::Heart).is_none() && !own.connected(Sensor::Heart));
        assert!(own.own(Sensor::Power).is_some());
    }

    #[test]
    fn the_cadence_comes_from_the_trainer_and_from_nowhere_else() {
        let mut own = devices(&[]);
        assert_eq!(own.own(Sensor::Cadence), Some("From the trainer"));
        assert!(own.connected(Sensor::Cadence));
        own.forget(Sensor::Power);
        assert!(!own.connected(Sensor::Cadence));
        assert_eq!(own.away(), Away::Unchosen);
    }

    #[test]
    fn the_rider_chooses_where_two_turn_the_pedals() {
        let mut own = devices(&["trainer:two"]);
        for second in 0..5 {
            own.take_known(f64::from(second));
            own.go_on(1.);
        }
        assert!(own.own(Sensor::Power).is_none() && own.away() == Away::Unchosen);
        own.take(Sensor::Power, "Smart 1893");
        assert!(own.connected(Sensor::Power));
        let own = devices(&["trainer:held"]);
        assert!(!own.connected(Sensor::Power) && own.away() == Away::Held);
        assert_eq!(devices(&["trainer:silent"]).away(), Away::Asleep);
    }

    #[test]
    fn nothing_is_heard_without_bluetooth_or_where_nobody_is() {
        let own = Scripted::new(AdapterState::Off, &[]);
        assert!(
            [Sensor::Power, Sensor::Cadence, Sensor::Heart].map(|s| own.connected(s)) == [false; 3]
        );
        assert!(
            devices(&["heart:nobody"])
                .found(Sensor::Heart, 60.)
                .is_empty()
        );
        let silent = devices(&["heart:silent"]).found(Sensor::Heart, 60.);
        assert!(silent.len() == 2 && silent[0].own && silent[0].value.is_none());
    }

    #[test]
    fn the_trainer_whose_pedals_turn_is_taken_and_a_strap_only_if_there_is_one() {
        let mut own = devices(&["trainer:new@4-20", "heart:new"]);
        let listen = |own: &mut Scripted, to: usize| {
            for second in 0..to {
                own.take_known(second as f64);
                own.go_on(1.);
            }
        };
        listen(&mut own, 4);
        assert!(own.own(Sensor::Power).is_none() && own.reading(Sensor::Power) == Reading::NEVER);
        listen(&mut own, 1);
        assert_eq!(own.own(Sensor::Power), Some("Direct 0417"));
        assert!(own.reading(Sensor::Cadence).value == Some(65.));
        listen(&mut own, 20);
        // it sleeps again, and is still known
        assert!(!own.connected(Sensor::Power) && !own.connected(Sensor::Cadence));
        assert!(own.own(Sensor::Power).is_some() && own.own(Sensor::Heart).is_none());
        let mut own = devices(&["heart:alone"]);
        listen(&mut own, 5);
        assert_eq!(own.own(Sensor::Heart), Some("Strap 2741"));
    }
}
