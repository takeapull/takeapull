//! What a trainer offers and how it answers, gathered from its [`Traffic`]
//! for a report that strangers read.
//!
//! Everything a [`Survey`] hands out is a number or a word of this crate's own
//! lists. No text of the trainer passes through it, and neither does a heart
//! rate, which some trainers repeat.

use std::time::Duration;

use tokio::time::Instant;
use uuid::Uuid;

use crate::control_point::{ControlRequest, ControlResponse, ResultCode};
use crate::decode::{
    CscMeasurement, CyclingPowerMeasurement, FitnessMachineFeature, IndoorBikeData,
    SupportedPowerRange, SupportedResistanceLevelRange,
};
use crate::device::{Traffic, TrafficKind};
use crate::gatt::{self, characteristic as ch};

/// Readings further apart than this belong to two links, or to a pause of the
/// trainer, and say nothing of how often it sends.
const ONE_AFTER_ANOTHER: Duration = Duration::from_secs(5);
/// From this power on somebody turns the pedals, or the wheel still runs.
const POWER_W: i32 = takeapull_core::device::PEDALLING_W;

/// Services that makers have added and that are known by name, because
/// another way to steer a trainer may hide behind them.
const MAKERS: [(Uuid, &str); 2] = [
    (
        Uuid::from_u128(0x6e40_0001_b5a3_f393_e0a9_e50e_24dc_ca9e),
        "Nordic UART",
    ),
    (
        Uuid::from_u128(0x6e40_fec1_b5a3_f393_e0a9_e50e_24dc_ca9e),
        "FE-C over Bluetooth",
    ),
];

/// A request to the trainer and what became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub request: ControlRequest,
    /// `None`: no answer, or it could not be sent.
    pub code: Option<ResultCode>,
    /// From the request to the answer.
    pub after: Duration,
}

/// The readings of one characteristic.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    characteristic: u16,
    fields: Vec<&'static str>,
    last: Instant,
    intervals: u32,
    between: Duration,
}

impl Source {
    pub fn name(&self) -> &'static str {
        gatt::characteristic_name(self.characteristic).unwrap_or("unknown")
    }

    /// The values it has carried, in the order they were first seen.
    pub fn fields(&self) -> &[&'static str] {
        &self.fields
    }

    /// `None` until there were two in a row.
    pub fn per_second(&self) -> Option<f64> {
        (self.intervals > 0 && !self.between.is_zero())
            .then(|| f64::from(self.intervals) / self.between.as_secs_f64())
    }
}

/// How the cadence comes, over the readings with power in them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CadenceSeen {
    /// Readings with power and a cadence.
    pub under_power: u32,
    /// Those of them with a cadence of 0.
    pub at_zero: u32,
}

/// See the module documentation.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Survey {
    services: Vec<Uuid>,
    feature: Option<FitnessMachineFeature>,
    power_range: Option<SupportedPowerRange>,
    resistance_range: Option<SupportedResistanceLevelRange>,
    sources: Vec<Source>,
    cadence: CadenceSeen,
    answers: Vec<Answer>,
    target_was_sent: bool,
    /// The request that is still to be answered.
    asked: Option<(Instant, ControlRequest)>,
}

impl Survey {
    pub fn hear(&mut self, traffic: &Traffic) {
        let value = &traffic.value;
        let short = gatt::short(&traffic.characteristic);
        match (&traffic.kind, short) {
            (TrafficKind::Service, _) => {
                if !self.services.contains(&traffic.characteristic) {
                    self.services.push(traffic.characteristic);
                }
            }
            (TrafficKind::Read, Some(ch::FITNESS_MACHINE_FEATURE)) => {
                self.feature = FitnessMachineFeature::decode(value).ok();
            }
            (TrafficKind::Read, Some(ch::SUPPORTED_POWER_RANGE)) => {
                self.power_range = SupportedPowerRange::decode(value).ok();
            }
            (TrafficKind::Read, Some(ch::SUPPORTED_RESISTANCE_LEVEL_RANGE)) => {
                self.resistance_range = SupportedResistanceLevelRange::decode(value).ok();
            }
            (TrafficKind::Write, Some(ch::FITNESS_MACHINE_CONTROL_POINT)) => {
                self.unanswered(traffic.at);
                self.asked = ControlRequest::decode(value).map(|own| (traffic.at, own));
                let request = self.asked.map(|(_, own)| own);
                self.target_was_sent |=
                    matches!(request, Some(ControlRequest::SetTargetPower { .. }));
            }
            (TrafficKind::WriteFailed(_), _) => self.unanswered(traffic.at),
            (TrafficKind::Notification, Some(ch::FITNESS_MACHINE_CONTROL_POINT)) => {
                self.answered(traffic.at, value);
            }
            (TrafficKind::Notification, Some(short)) => self.reading(traffic.at, short, value),
            _ => {}
        }
    }

    fn unanswered(&mut self, now: Instant) {
        if let Some((at, request)) = self.asked.take() {
            self.answers.push(Answer {
                request,
                code: None,
                after: now.saturating_duration_since(at),
            });
        }
    }

    fn answered(&mut self, now: Instant, value: &[u8]) {
        let Some(response) = ControlResponse::decode(value) else {
            return;
        };
        if let Some((at, request)) = self
            .asked
            .take_if(|(_, own)| own.op_code() == response.request_op_code)
        {
            self.answers.push(Answer {
                request,
                code: Some(response.result),
                after: now.saturating_duration_since(at),
            });
        }
    }

    fn reading(&mut self, now: Instant, short: u16, value: &[u8]) {
        let present = |fields: &[(bool, &'static str)]| -> Vec<&'static str> {
            let there = fields.iter().filter(|(there, _)| *there);
            there.map(|(_, name)| *name).collect()
        };
        let fields = match short {
            ch::INDOOR_BIKE_DATA => {
                let Ok(own) = IndoorBikeData::decode(value) else {
                    return;
                };
                let power = own.power_w.is_some_and(|w| i32::from(w) >= POWER_W);
                if let Some(rpm) = own.cadence_rpm.filter(|_| power) {
                    self.cadence.under_power += 1;
                    self.cadence.at_zero += u32::from(rpm <= 0.0);
                }
                present(&[
                    (own.power_w.is_some(), "power"),
                    (own.cadence_rpm.is_some(), "cadence"),
                    (own.speed_kmh.is_some(), "speed"),
                    (own.resistance_level.is_some(), "resistance"),
                ])
            }
            ch::CYCLING_POWER_MEASUREMENT => {
                let Ok(own) = CyclingPowerMeasurement::decode(value) else {
                    return;
                };
                present(&[
                    (true, "power"),
                    (own.crank.is_some(), "crank turns"),
                    (own.wheel.is_some(), "wheel turns"),
                ])
            }
            ch::CSC_MEASUREMENT => {
                let Ok(own) = CscMeasurement::decode(value) else {
                    return;
                };
                present(&[
                    (own.crank.is_some(), "crank turns"),
                    (own.wheel.is_some(), "wheel turns"),
                ])
            }
            _ => return,
        };
        let known = self.sources.iter_mut().find(|s| s.characteristic == short);
        let Some(source) = known else {
            self.sources.push(Source {
                characteristic: short,
                fields,
                last: now,
                intervals: 0,
                between: Duration::ZERO,
            });
            return;
        };
        let between = now.saturating_duration_since(source.last);
        if between <= ONE_AFTER_ANOTHER {
            source.intervals += 1;
            source.between += between;
        }
        source.last = now;
        for field in fields {
            if !source.fields.contains(&field) {
                source.fields.push(field);
            }
        }
    }

    /// The services by their names in the standard, and how many more there
    /// are of the maker's own.
    pub fn services(&self) -> (Vec<String>, usize) {
        let mut own = 0;
        let mut names = Vec::new();
        for uuid in &self.services {
            let maker = MAKERS.iter().find(|(known, _)| known == uuid);
            match (gatt::short(uuid), maker) {
                (Some(short), _) => names.push(match gatt::service_name(short) {
                    Some(name) => name.to_string(),
                    None => format!("0x{short:04X}"),
                }),
                (None, Some((_, name))) => names.push((*name).to_string()),
                (None, None) => own += 1,
            }
        }
        (names, own)
    }

    /// What it says it measures and which targets it says it takes.
    pub fn features(&self) -> Option<FitnessMachineFeature> {
        self.feature
    }

    /// As the trainer states it, sense or nonsense.
    pub fn power_range(&self) -> Option<SupportedPowerRange> {
        self.power_range
    }

    /// As the trainer states it, sense or nonsense.
    pub fn resistance_range(&self) -> Option<SupportedResistanceLevelRange> {
        self.resistance_range
    }

    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// How the cadence has come so far.
    pub fn cadence(&self) -> CadenceSeen {
        self.cadence
    }

    /// Every request so far and what became of it, in order; one that still
    /// waits for its answer is left out.
    pub fn answers(&self) -> &[Answer] {
        &self.answers
    }

    /// Whether the trainer was ever told a target power, answered or not.
    pub fn target_was_sent(&self) -> bool {
        self.target_was_sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceKind;
    use crate::gatt::service;

    fn heard(records: Vec<(u64, TrafficKind, Uuid, Vec<u8>)>) -> Survey {
        let start = Instant::now();
        let mut survey = Survey::default();
        for (ms, kind, characteristic, value) in records {
            survey.hear(&Traffic {
                at: start + Duration::from_millis(ms),
                device: DeviceKind::Trainer,
                kind,
                characteristic,
                value,
            });
        }
        survey
    }

    #[tokio::test]
    async fn services_are_named_from_our_own_lists() {
        // Six bytes of an address in the UUID of a service.
        let secret = Uuid::from_u128(0x1234_5678_0000_1000_8000_c0ff_ee12_3456);
        let services = [
            gatt::uuid16(service::FITNESS_MACHINE),
            gatt::uuid16(0xFEED),
            MAKERS[1].0,
            secret,
            gatt::uuid16(service::FITNESS_MACHINE),
        ];
        let survey = heard(
            services
                .map(|own| (0, TrafficKind::Service, own, Vec::new()))
                .to_vec(),
        );
        let (names, own) = survey.services();
        assert_eq!(names, ["Fitness Machine", "0xFEED", "FE-C over Bluetooth"]);
        assert_eq!(own, 1);
    }

    #[tokio::test]
    async fn requests_are_paired_with_their_answers() {
        let point = gatt::uuid16(ch::FITNESS_MACHINE_CONTROL_POINT);
        let write = |ms, bytes: &[u8]| (ms, TrafficKind::Write, point, bytes.to_vec());
        let answer = |ms, bytes: &[u8]| (ms, TrafficKind::Notification, point, bytes.to_vec());
        let survey = heard(vec![
            write(0, &[0x00]),
            answer(60, &[0x80, 0x00, 0x01]),
            write(100, &[0x05, 100, 0]),
            // Late, and to another request.
            answer(110, &[0x80, 0x00, 0x01]),
            // Never answered, and sent again.
            write(3_100, &[0x05, 100, 0]),
            answer(3_200, &[0x80, 0x05, 0x02]),
            write(4_000, &[0x01]),
            (
                4_010,
                TrafficKind::WriteFailed("C0:FF:EE".into()),
                point,
                vec![0x01],
            ),
            write(5_000, &[0x01]),
        ]);
        let target = ControlRequest::SetTargetPower { watts: 100 };
        let answers = [
            (
                ControlRequest::RequestControl,
                Some(ResultCode::Success),
                60,
            ),
            (target, None, 3_000),
            (target, Some(ResultCode::OpCodeNotSupported), 100),
            (ControlRequest::Reset, None, 10),
        ];
        let answers = answers.map(|(request, code, ms)| Answer {
            request,
            code,
            after: Duration::from_millis(ms),
        });
        assert_eq!(survey.answers(), answers);
        assert!(survey.target_was_sent());
        assert!(!heard(vec![write(0, &[0x00])]).target_was_sent());
    }

    /// A clock that stands still, so that two surveys can be compared.
    #[tokio::test(start_paused = true)]
    async fn readings_are_counted_and_their_fields_named() {
        let data = gatt::uuid16(ch::INDOOR_BIKE_DATA);
        let ridden = |heart_rate: u8| {
            let bike = |cadence: u8, power: u8| {
                let flags = 0x0244_u16.to_le_bytes();
                let mut value = flags.to_vec();
                value.extend([0x30, 0x0C, cadence, 0, power, 0, heart_rate]);
                value
            };
            let mut records: Vec<_> = (0..20)
                .map(|i| (i * 500, TrafficKind::Notification, data, bike(170, 100)))
                .collect();
            // Another link, 10 s later: the wheel stands still, then turns with
            // a cadence of 0.
            records.push((20_000, TrafficKind::Notification, data, bike(0, 0)));
            records.push((20_500, TrafficKind::Notification, data, bike(0, 90)));
            heard(records)
        };
        let survey = ridden(143);
        let [source] = survey.sources() else {
            panic!("{:?}", survey.sources());
        };
        assert_eq!(source.name(), "Indoor Bike Data");
        assert_eq!(source.fields(), ["power", "cadence", "speed"]);
        assert_eq!(source.per_second(), Some(2.0));
        let cadence = survey.cadence();
        assert_eq!((cadence.under_power, cadence.at_zero), (21, 1));
        // Nothing in it tells the heart rate.
        assert_eq!(survey, ridden(61));
    }

    #[tokio::test]
    async fn ranges_are_kept_as_they_are_stated() {
        let read = |short, value: &[u8]| (0, TrafficKind::Read, gatt::uuid16(short), value.into());
        let survey = heard(vec![
            read(ch::SUPPORTED_POWER_RANGE, &[0; 6]),
            read(ch::FITNESS_MACHINE_FEATURE, &[2, 0, 0, 0, 8, 0, 0, 0]),
            // Too short to be one.
            read(ch::SUPPORTED_RESISTANCE_LEVEL_RANGE, &[1]),
        ]);
        let range = survey.power_range().unwrap();
        assert_eq!((range.minimum_w, range.maximum_w), (0, 0));
        assert!(survey.features().unwrap().power_target_supported());
        assert_eq!(survey.resistance_range(), None);
    }
}
