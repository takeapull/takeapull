//! From characteristic values to the device boundary: readings and
//! capabilities. Pure functions over bytes, like [`crate::decode`].

use takeapull_core::device::{Capabilities, HeartRate, PowerRange, Reading, ResistanceRange};

use crate::decode::{
    self, CrankRevolutions, CscMeasurement, CyclingPowerMeasurement, FitnessMachineFeature,
    HeartRateMeasurement, IndoorBikeData, SupportedPowerRange, SupportedResistanceLevelRange,
};
use crate::gatt::characteristic as ch;

/// After this many crank readings in a row without a new crank revolution,
/// cadence is reported as 0. About 3 s at the usual 2 Hz.
const IDLE_CRANK_READINGS: u8 = 6;

/// Where a trainer's power comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    /// FTMS Indoor Bike Data: power, cadence and speed in one notification.
    IndoorBikeData,
    /// Cycling Power Measurement, with cadence from its crank data or from
    /// CSC Measurement. Used only when the trainer has no Fitness Machine
    /// service.
    CyclingPower,
}

/// Turns a trainer's notifications into readings, from one power source.
/// Notifications from the other characteristics give no reading, so the
/// same power is not reported twice.
#[derive(Debug)]
pub struct TrainerReadings {
    source: PowerSource,
    power_cranks: CrankCadence,
    csc_cranks: CrankCadence,
    /// Cycling Power Measurement has carried crank data, so CSC is not
    /// needed for cadence.
    power_has_cranks: bool,
}

impl TrainerReadings {
    pub fn new(source: PowerSource) -> Self {
        Self {
            source,
            power_cranks: CrankCadence::default(),
            csc_cranks: CrankCadence::default(),
            power_has_cranks: false,
        }
    }

    pub fn source(&self) -> PowerSource {
        self.source
    }

    /// The reading in a notification, if it carries one from the chosen
    /// source. Values that do not decode give no reading.
    pub fn reading(&mut self, characteristic: u16, data: &[u8]) -> Option<Reading> {
        match (self.source, characteristic) {
            (PowerSource::IndoorBikeData, ch::INDOOR_BIKE_DATA) => {
                bike_data_reading(&IndoorBikeData::decode(data).ok()?)
            }
            (PowerSource::CyclingPower, ch::CYCLING_POWER_MEASUREMENT) => {
                let m = CyclingPowerMeasurement::decode(data).ok()?;
                let cadence_rpm = m.crank.and_then(|crank| {
                    self.power_has_cranks = true;
                    self.power_cranks.update(crank)
                });
                Some(Reading {
                    power_w: Some(i32::from(m.power_w)),
                    cadence_rpm,
                    ..Reading::default()
                })
            }
            (PowerSource::CyclingPower, ch::CSC_MEASUREMENT) if !self.power_has_cranks => {
                let crank = CscMeasurement::decode(data).ok()?.crank?;
                let cadence_rpm = Some(self.csc_cranks.update(crank)?);
                Some(Reading {
                    cadence_rpm,
                    ..Reading::default()
                })
            }
            _ => None,
        }
    }
}

fn bike_data_reading(d: &IndoorBikeData) -> Option<Reading> {
    let reading = Reading {
        power_w: d.power_w.map(i32::from),
        cadence_rpm: d.cadence_rpm,
        speed_kph: d.speed_kmh,
        heart_rate: None,
    };
    (reading != Reading::default()).then_some(reading)
}

/// Cadence from cumulative crank revolutions.
#[derive(Debug, Default)]
struct CrankCadence {
    last: Option<CrankRevolutions>,
    idle: u8,
}

impl CrankCadence {
    /// Cadence since the last crank reading. `None` on the first reading and
    /// while waiting for the next revolution; 0 once none came for
    /// [`IDLE_CRANK_READINGS`] readings.
    fn update(&mut self, crank: CrankRevolutions) -> Option<f64> {
        let previous = self.last.replace(crank)?;
        match decode::cadence_rpm(previous, crank) {
            Some(rpm) => {
                self.idle = 0;
                Some(rpm)
            }
            None => {
                // Keep the time of the last revolution, so the next one is
                // measured from it.
                self.last = Some(previous);
                self.idle = self.idle.saturating_add(1);
                (self.idle >= IDLE_CRANK_READINGS).then_some(0.0)
            }
        }
    }
}

/// The reading in a Heart Rate Measurement. `None` also for 0 bpm, which a
/// sensor sends that finds no pulse, and nobody has.
pub fn heart_rate_reading(data: &[u8]) -> Option<Reading> {
    let m = HeartRateMeasurement::decode(data).ok()?;
    (m.bpm > 0).then(|| Reading {
        heart_rate: Some(HeartRate {
            bpm: m.bpm,
            rr_1024: m.rr_intervals,
        }),
        ..Reading::default()
    })
}

/// A trainer's capabilities from the values of Fitness Machine Feature,
/// Supported Power Range and Supported Resistance Level Range, each `None`
/// when it could not be read.
///
/// What makes no sense counts as not stated: a range without room in it, and
/// features that name no target at all. A trainer that states no features is
/// assumed to take both kinds of target: it refuses on the control point if it
/// does not. One that states the range of a target takes it, whatever its
/// features say.
pub fn trainer_capabilities(
    feature: Option<&[u8]>,
    power_range: Option<&[u8]>,
    resistance_range: Option<&[u8]>,
) -> Capabilities {
    let feature = feature
        .and_then(|data| FitnessMachineFeature::decode(data).ok())
        .filter(|f| f.target_setting_features != 0);
    let power_range = power_range
        .and_then(|data| SupportedPowerRange::decode(data).ok())
        .and_then(power_range_of);
    let resistance_range = resistance_range
        .and_then(|data| SupportedResistanceLevelRange::decode(data).ok())
        .and_then(|r| {
            (r.maximum > r.minimum).then_some(ResistanceRange {
                min: r.minimum,
                max: r.maximum,
                step: r.increment,
            })
        });
    Capabilities {
        target_power: power_range.is_some() || feature.is_none_or(|f| f.power_target_supported()),
        target_resistance: resistance_range.is_some()
            || feature.is_none_or(|f| f.resistance_target_supported()),
        power_range,
        resistance_range,
        ..Capabilities::default()
    }
}

/// A power range for targets: negative bounds become 0, a range without room
/// in it is dropped.
fn power_range_of(r: SupportedPowerRange) -> Option<PowerRange> {
    let min_w = u16::try_from(r.minimum_w.max(0)).ok()?;
    let max_w = u16::try_from(r.maximum_w.max(0)).ok()?;
    (max_w > min_w).then_some(PowerRange {
        min_w,
        max_w,
        step_w: r.increment_w.max(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Cycplus T2's values, from its GATT scan.
    const T2_FEATURE: [u8; 8] = [0x82, 0x40, 0x00, 0x00, 0x0C, 0x60, 0x00, 0x00];
    const T2_POWER_RANGE: [u8; 6] = [0x00, 0x00, 0xD0, 0x07, 0x01, 0x00];
    const T2_RESISTANCE_RANGE: [u8; 6] = [0x01, 0x00, 0x0A, 0x00, 0x01, 0x00];

    #[test]
    fn t2_capabilities() {
        let c = trainer_capabilities(
            Some(&T2_FEATURE),
            Some(&T2_POWER_RANGE),
            Some(&T2_RESISTANCE_RANGE),
        );
        assert!(c.target_power);
        assert!(c.target_resistance);
        assert_eq!(
            c.power_range,
            Some(PowerRange {
                min_w: 0,
                max_w: 2000,
                step_w: 1
            })
        );
        let r = c.resistance_range.unwrap();
        assert_eq!((r.min, r.max, r.step), (0.1, 1.0, 0.1));
    }

    #[test]
    fn unknown_features_are_assumed() {
        let c = trainer_capabilities(None, None, None);
        assert!(c.target_power);
        assert!(c.target_resistance);
        assert_eq!(c.power_range, None);
        // Undecodable values count as unknown.
        let c = trainer_capabilities(Some(&[0x01]), Some(&[0x00]), None);
        assert!(c.target_power);
        assert_eq!(c.power_range, None);
    }

    #[test]
    fn feature_without_power_target() {
        let c = trainer_capabilities(Some(&[0x82, 0x40, 0, 0, 0x04, 0, 0, 0]), None, None);
        assert!(!c.target_power);
        assert!(c.target_resistance);
    }

    #[test]
    fn a_feature_that_the_trainer_forgets_to_state() {
        // Only simulation is stated, but there is a power range.
        let simulation = [0x82, 0x40, 0, 0, 0x00, 0x20, 0, 0];
        let c = trainer_capabilities(Some(&simulation), Some(&T2_POWER_RANGE), None);
        assert!(c.target_power && !c.target_resistance);
        let c = trainer_capabilities(Some(&simulation), None, Some(&T2_RESISTANCE_RANGE));
        assert!(!c.target_power && c.target_resistance);
        // No target at all: then the control point would be for nothing.
        let c = trainer_capabilities(Some(&[0x82, 0x40, 0, 0, 0, 0, 0, 0]), None, None);
        assert!(c.target_power && c.target_resistance);
    }

    #[test]
    fn negative_and_empty_power_ranges() {
        // -100 to 1500 W, step 0: from 0, step 1.
        let c = trainer_capabilities(None, Some(&[0x9C, 0xFF, 0xDC, 0x05, 0x00, 0x00]), None);
        assert_eq!(
            c.power_range,
            Some(PowerRange {
                min_w: 0,
                max_w: 1500,
                step_w: 1
            })
        );
        // 500 to 100 W, and 100 to 100 W: every target would be cut to that.
        for min in [[0xF4, 0x01], [0x64, 0x00]] {
            let range = [min[0], min[1], 0x64, 0x00, 0x01, 0x00];
            let c = trainer_capabilities(None, Some(&range), None);
            assert_eq!(c.power_range, None);
        }
    }

    #[test]
    fn bike_data_gives_power_cadence_speed() {
        let mut r = TrainerReadings::new(PowerSource::IndoorBikeData);
        // 31.20 km/h, 88.5 rpm, 152 W.
        let reading = r
            .reading(
                ch::INDOOR_BIKE_DATA,
                &[0x44, 0x00, 0x30, 0x0C, 0xB1, 0x00, 0x98, 0x00],
            )
            .unwrap();
        assert_eq!(reading.power_w, Some(152));
        assert_eq!(reading.cadence_rpm, Some(88.5));
        assert_eq!(reading.speed_kph, Some(31.2));
        // The same power from Cycling Power is not reported again.
        assert_eq!(
            r.reading(ch::CYCLING_POWER_MEASUREMENT, &[0x00, 0x00, 0x98, 0x00]),
            None
        );
        // Bad bytes give no reading.
        assert_eq!(r.reading(ch::INDOOR_BIKE_DATA, &[0x44]), None);
    }

    #[test]
    fn bike_data_without_fields_is_no_reading() {
        let mut r = TrainerReadings::new(PowerSource::IndoorBikeData);
        // "More data" set and no other field.
        assert_eq!(r.reading(ch::INDOOR_BIKE_DATA, &[0x01, 0x00]), None);
    }

    #[test]
    fn cycling_power_with_crank_cadence() {
        let mut r = TrainerReadings::new(PowerSource::CyclingPower);
        // 180 W, crank 10 revs at 1024/1024 s, then 11 revs at 1792/1024 s.
        let first = r
            .reading(
                ch::CYCLING_POWER_MEASUREMENT,
                &[0x20, 0x00, 0xB4, 0x00, 0x0A, 0x00, 0x00, 0x04],
            )
            .unwrap();
        assert_eq!(first.power_w, Some(180));
        assert_eq!(first.cadence_rpm, None);
        let second = r
            .reading(
                ch::CYCLING_POWER_MEASUREMENT,
                &[0x20, 0x00, 0xB4, 0x00, 0x0B, 0x00, 0x00, 0x07],
            )
            .unwrap();
        assert_eq!(second.cadence_rpm, Some(80.0));
        // CSC is not used when Cycling Power has crank data. The first one
        // would give no cadence in any case.
        for (revs, time) in [(0x0C, 0x0A), (0x0D, 0x0D)] {
            let csc = [0x02, revs, 0x00, 0x00, time];
            assert_eq!(r.reading(ch::CSC_MEASUREMENT, &csc), None);
        }
        // Indoor Bike Data is not the source here.
        assert_eq!(
            r.reading(
                ch::INDOOR_BIKE_DATA,
                &[0x44, 0x00, 0x30, 0x0C, 0xB1, 0x00, 0x98, 0x00]
            ),
            None
        );
    }

    #[test]
    fn cadence_from_csc_and_zero_when_idle() {
        let mut r = TrainerReadings::new(PowerSource::CyclingPower);
        // Power without crank data.
        let power = r
            .reading(ch::CYCLING_POWER_MEASUREMENT, &[0x00, 0x00, 0x64, 0x00])
            .unwrap();
        assert_eq!(power.cadence_rpm, None);
        let csc = |revs: u8, time: u16| {
            let [lo, hi] = time.to_le_bytes();
            vec![0x02, revs, 0x00, lo, hi]
        };
        assert_eq!(r.reading(ch::CSC_MEASUREMENT, &csc(10, 1024)), None);
        let reading = r.reading(ch::CSC_MEASUREMENT, &csc(11, 1792)).unwrap();
        assert_eq!(reading.cadence_rpm, Some(80.0));
        // The rider stops: the same crank reading repeats.
        for _ in 1..IDLE_CRANK_READINGS {
            assert_eq!(r.reading(ch::CSC_MEASUREMENT, &csc(11, 1792)), None);
        }
        let idle = r.reading(ch::CSC_MEASUREMENT, &csc(11, 1792)).unwrap();
        assert_eq!(idle.cadence_rpm, Some(0.0));
        // Pedalling again: measured from the last revolution.
        let again = r
            .reading(ch::CSC_MEASUREMENT, &csc(12, 1792 + 1024))
            .unwrap();
        assert_eq!(again.cadence_rpm, Some(60.0));
    }

    #[test]
    fn heart_rate_with_rr_intervals() {
        // 150 bpm, RR 400/1024 s and 410/1024 s.
        let reading = heart_rate_reading(&[0x10, 0x96, 0x90, 0x01, 0x9A, 0x01]).unwrap();
        assert_eq!(
            reading.heart_rate,
            Some(HeartRate {
                bpm: 150,
                rr_1024: vec![400, 410]
            })
        );
        assert_eq!(reading.power_w, None);
        assert_eq!(heart_rate_reading(&[0x10]), None);
        // Off the skin.
        assert_eq!(heart_rate_reading(&[0x06, 0x00]), None);
        assert_eq!(heart_rate_reading(&[0x10, 0x00, 0x90, 0x01]), None);
    }
}
