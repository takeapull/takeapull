//! The trainer and the strap as the start screen and the settings see them, on the simulator.
use super::*;
use crate::{
    feed::{
        devices::{Away, Devices, given::Given},
        script,
    },
    launch::Launch,
    own::Own,
};
use std::time::Duration;
use takeapull_core::device::{AdapterState, Identity};
use takeapull_ride::Connections;
use takeapull_sim::{Fault, SimConfig, SimDevice};

/// An app without its pictures, on the screen that asks for the pedals.
struct App {
    live: Live,
    devices: Devices,
    launch: Launch,
}

impl App {
    fn new(given: &[&str], known: bool, bluetooth: AdapterState) -> Self {
        let given: Vec<Given> = given.iter().map(|own| own.parse().unwrap()).collect();
        let simulator = Simulator::new(270, &[]).unwrap();
        let own = if known {
            simulator.known()
        } else {
            Known::default()
        };
        let (simulator, known) = simulator.surround(&given, own, bluetooth, OPENS);
        let workout = script::workout("th-delta-60-3x9").unwrap();
        Self::on(Live::simulated(workout, 270, simulator, known, false, None).unwrap())
    }

    fn on(live: Live) -> Self {
        Self {
            devices: Devices::Live(Box::new(live.sensors(true))),
            live,
            launch: Launch::new(true, &Own::on_paper()),
        }
    }

    /// `asks`: somebody is asked to turn the pedals.
    fn go_on(&mut self, seconds: f64, asks: bool) {
        for _ in 0..(seconds * 10.).round() as u32 {
            self.live.ask_to_pedal(asks);
            self.live.go_on(0.1);
            self.devices.go_on(0.1);
            self.launch.go_on(0.1, &mut self.devices);
        }
    }

    fn found(&self, sensor: Sensor) -> Vec<(String, bool, bool)> {
        let found = self.devices.found(sensor, 0.).into_iter();
        found
            .map(|own| (own.name, own.own, own.value.is_some_and(|own| own > 0.)))
            .collect()
    }
}

#[test]
fn nobody_waits_a_second_for_the_first_word_of_a_sensor() {
    let given = ["trainer:here@2.2", "heart:here"];
    let mut app = App::new(&given, true, AdapterState::On);
    let mut said = Vec::new();
    for _ in 0..60 {
        app.go_on(0.1, true);
        said.push(app.devices.reading(Sensor::Power).value);
    }
    // it connects at 3.2, and its first word comes at 3.5
    let first = said.iter().position(Option::is_some).unwrap() + 1;
    assert!((33..=37).contains(&first), "after {first} tenths");
    // from then on it is heard once a second
    let changes = said.windows(2).filter(|own| own[0] != own[1]).count();
    assert!((2..=4).contains(&changes), "{said:?}");
}

#[test]
fn a_first_trainer_wakes_up_with_its_pedals_and_is_kept() {
    let mut app = App::new(&["trainer:new@4", "heart:alone"], false, AdapterState::On);
    app.devices.wait(true);
    app.go_on(3.5, true);
    assert!(!app.launch.is_awake() && app.devices.away() == Away::Asleep);
    // the strap needs no pedals
    assert!(app.devices.connected(Sensor::Heart));
    app.go_on(8., true);
    assert!(app.launch.is_awake());
    assert!(app.devices.reading(Sensor::Power).value.unwrap() > 0.);
    let [trainer, strap] = app.devices.in_use().unwrap();
    assert_eq!(trainer.unwrap().id, "sim-trainer");
    assert_eq!(strap.unwrap().id, "sim-heart-rate");
    // whoever goes elsewhere stops pedalling, and the trainer stays connected
    app.go_on(15., false);
    assert!(app.devices.connected(Sensor::Power));
    assert_eq!(app.devices.reading(Sensor::Power).value, Some(0.));
}

#[test]
fn where_two_turn_the_pedals_the_rider_chooses_and_rides_on_his_own() {
    let mut app = App::new(&["trainer:two", "heart:new"], false, AdapterState::On);
    app.devices.wait(true);
    app.go_on(8., true);
    assert!(!app.launch.is_awake() && app.devices.away() == Away::Unchosen);
    app.devices.look(Some(Sensor::Power));
    app.go_on(8., true);
    let both = [
        ("Simulated trainer".to_owned(), false, true),
        ("Another trainer".to_owned(), false, true),
    ];
    assert_eq!(app.found(Sensor::Power), both);
    let other = app.devices.found(Sensor::Power, 0.).remove(1);
    app.devices.take(Sensor::Power, &other);
    app.devices.look(None);
    app.go_on(4., true);
    assert!(app.devices.connected(Sensor::Power));
    assert_eq!(app.devices.own(Sensor::Power).unwrap(), "Another trainer");
    // two straps: none is taken, and one is optional
    assert!(app.devices.own(Sensor::Heart).is_none());
    app.live.begin(None, Beside::default()).unwrap();
    app.go_on(12., false);
    let tick = app.live.at();
    assert!(!tick.waits && tick.power.value.unwrap() > 50., "{tick:?}");
    assert_eq!(tick.heart.lost, Some(f64::INFINITY));
}

#[test]
fn a_trainer_that_was_forgotten_is_not_taken_again() {
    let mut app = App::new(&[], true, AdapterState::On);
    app.go_on(1., true);
    assert!(app.launch.is_awake());
    app.devices.look(Some(Sensor::Power));
    app.go_on(8., true);
    assert_eq!(
        app.found(Sensor::Power),
        [
            ("Simulated trainer".to_owned(), true, true),
            ("Another trainer".to_owned(), false, false),
        ]
    );
    app.devices.forget(Sensor::Power);
    app.devices.look(None);
    app.devices.wait(true);
    app.go_on(20., true);
    assert!(!app.launch.is_awake() && app.devices.away() == Away::Unchosen);
    let [trainer, strap] = app.devices.in_use().unwrap();
    assert!(trainer.is_none() && strap.is_some());
}

#[test]
fn a_trainer_that_is_away_is_asleep_or_held() {
    for (given, away) in [("silent", Away::Asleep), ("held", Away::Held)] {
        let given = format!("trainer:{given}");
        let mut app = App::new(&[&given], true, AdapterState::On);
        app.devices.wait(true);
        app.go_on(15., true);
        assert!(!app.launch.is_awake() && app.devices.away() == away);
        assert!(app.devices.own(Sensor::Power).is_some());
    }
}

#[test]
fn nothing_is_heard_without_bluetooth() {
    for own in [
        AdapterState::Off,
        AdapterState::NotAllowed,
        AdapterState::Missing,
    ] {
        let mut app = App::new(&[], true, own);
        app.devices.wait(true);
        app.go_on(5., true);
        assert!(app.devices.bluetooth() == own && !app.devices.hears());
        assert!(!app.launch.is_awake() && !app.devices.connected(Sensor::Heart));
        // and what is known stays known
        assert!(app.devices.in_use().unwrap().iter().all(Option::is_some));
    }
}

#[test]
fn whoever_comes_back_after_a_rest_finds_what_is_there_now() {
    let mut open = None;
    let crew = Crew::new(
        |_| {
            let away = Fault::Absent {
                device: SimDevice::Trainer,
                why: takeapull_core::device::Absence::NotSeen,
            };
            let rider = SimConfig {
                heart_rate: false,
                ..SimConfig::default()
            };
            let rider = rider.with(Duration::ZERO, away);
            let (connections, faults) = Connections::simulator(vec![rider], Known::default());
            open = Some(faults);
            connections
        },
        false,
        None,
    );
    let faults = open.unwrap();
    let workout = script::workout("th-delta-60-3x9").unwrap();
    let mut app = App::on(Live::new(workout, 270, crew.unwrap(), None));
    let present = Fault::Present {
        device: SimDevice::Trainer,
    };
    app.go_on(200., false);
    // whatever keeps Bluetooth away while the radio rests, it comes back without a new start of the app
    for own in [
        AdapterState::Off,
        AdapterState::NotAllowed,
        AdapterState::Missing,
    ] {
        faults.put(0, Fault::Adapter(own));
        app.go_on(1., false);
        assert!(app.devices.bluetooth() == own && !app.devices.hears());
        faults.put(0, Fault::Adapter(AdapterState::On));
        app.go_on(1., false);
        assert!(app.devices.hears());
    }
    app.go_on(200., false);
    faults.put(0, present);
    app.go_on(30., false);
    assert!(app.devices.hears() && !app.launch.is_awake());
    // somebody opens the settings
    app.devices.hurry();
    app.go_on(8., false);
    assert!(app.launch.is_awake());
}

#[test]
fn as_long_as_somebody_waits_there_is_no_rest() {
    let mut app = App::new(
        &["trainer:new@400", "heart:nobody"],
        false,
        AdapterState::On,
    );
    app.devices.wait(true);
    app.go_on(399., true);
    assert!(app.devices.away() == Away::Asleep && !app.launch.is_awake());
    app.go_on(9., true);
    assert!(app.launch.is_awake());
}

#[test]
fn nobody_waits_for_a_made_up_trainer_on_a_real_ride() {
    let made_up = Simulator::new(270, &[]).unwrap().known();
    let real = made_up.heart_rate.clone().map(|own| Identity {
        id: "7d1f".into(),
        ..own
    });
    let mixed = Known {
        heart_rate: real.clone(),
        ..made_up.clone()
    };
    assert!(Simulator::owns(&made_up) && !Simulator::owns(&mixed));
    assert_eq!(Simulator::none_of(made_up), Known::default());
    let left = Simulator::none_of(mixed);
    assert!(left.trainer.is_none() && left.heart_rate == real);
}
