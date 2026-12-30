//! Fitness Machine Service (FTMS 1.0) values.

use serde::Serialize;

use super::{DecodeError, Reader, bit_names};

/// Fitness Machine Features field of the Fitness Machine Feature
/// characteristic, by bit.
const MACHINE_FEATURES: [&str; 17] = [
    "average speed",
    "cadence",
    "total distance",
    "inclination",
    "elevation gain",
    "pace",
    "step count",
    "resistance level",
    "stride count",
    "expended energy",
    "heart rate measurement",
    "metabolic equivalent",
    "elapsed time",
    "remaining time",
    "power measurement",
    "force on belt and power output",
    "user data retention",
];

/// Target Setting Features field of the Fitness Machine Feature
/// characteristic, by bit.
const TARGET_SETTING_FEATURES: [&str; 17] = [
    "speed target setting",
    "inclination target setting",
    "resistance target setting",
    "power target setting",
    "heart rate target setting",
    "targeted expended energy configuration",
    "targeted step number configuration",
    "targeted stride number configuration",
    "targeted distance configuration",
    "targeted training time configuration",
    "targeted time in two heart rate zones configuration",
    "targeted time in three heart rate zones configuration",
    "targeted time in five heart rate zones configuration",
    "indoor bike simulation parameters",
    "wheel circumference configuration",
    "spin down control",
    "targeted cadence configuration",
];

/// Fitness Machine Feature (0x2ACC): what the machine measures and which
/// targets it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FitnessMachineFeature {
    /// Fitness Machine Features bit field.
    pub machine_features: u32,
    /// Target Setting Features bit field.
    pub target_setting_features: u32,
}

impl FitnessMachineFeature {
    const RESISTANCE_TARGET: u32 = 1 << 2;
    const POWER_TARGET: u32 = 1 << 3;
    const SIMULATION: u32 = 1 << 13;

    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Fitness Machine Feature", data);
        Ok(Self {
            machine_features: r.u32()?,
            target_setting_features: r.u32()?,
        })
    }

    /// Names of the set Fitness Machine Features bits.
    pub fn machine_feature_names(&self) -> Vec<String> {
        bit_names(self.machine_features, &MACHINE_FEATURES)
    }

    /// Names of the set Target Setting Features bits.
    pub fn target_setting_names(&self) -> Vec<String> {
        bit_names(self.target_setting_features, &TARGET_SETTING_FEATURES)
    }

    /// The machine accepts a target power: ERG mode.
    pub fn power_target_supported(&self) -> bool {
        self.target_setting_features & Self::POWER_TARGET != 0
    }

    /// The machine accepts a target resistance level.
    pub fn resistance_target_supported(&self) -> bool {
        self.target_setting_features & Self::RESISTANCE_TARGET != 0
    }

    /// The machine accepts indoor bike simulation parameters: grade, wind,
    /// rolling resistance and wind resistance.
    pub fn simulation_supported(&self) -> bool {
        self.target_setting_features & Self::SIMULATION != 0
    }
}

/// Supported Power Range (0x2AD8), in watts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SupportedPowerRange {
    pub minimum_w: i16,
    pub maximum_w: i16,
    pub increment_w: u16,
}

impl SupportedPowerRange {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Supported Power Range", data);
        Ok(Self {
            minimum_w: r.i16()?,
            maximum_w: r.i16()?,
            increment_w: r.u16()?,
        })
    }
}

/// Supported Resistance Level Range (0x2AD6). Unitless; FTMS 1.0 sends each
/// field with a resolution of 0.1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SupportedResistanceLevelRange {
    pub minimum: f64,
    pub maximum: f64,
    pub increment: f64,
}

impl SupportedResistanceLevelRange {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Supported Resistance Level Range", data);
        Ok(Self {
            minimum: f64::from(r.i16()?) / 10.0,
            maximum: f64::from(r.i16()?) / 10.0,
            increment: f64::from(r.u16()?) / 10.0,
        })
    }
}

/// Supported Inclination Range (0x2AD5), in percent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SupportedInclinationRange {
    pub minimum_percent: f64,
    pub maximum_percent: f64,
    pub increment_percent: f64,
}

impl SupportedInclinationRange {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Supported Inclination Range", data);
        Ok(Self {
            minimum_percent: f64::from(r.i16()?) / 10.0,
            maximum_percent: f64::from(r.i16()?) / 10.0,
            increment_percent: f64::from(r.u16()?) / 10.0,
        })
    }
}

/// Indoor Bike Data (0x2AD2). A field is `None` when the flags leave it out.
/// Values are passed through as sent, including the "not available"
/// markers some fields define.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct IndoorBikeData {
    pub flags: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_kmh: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_speed_kmh: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cadence_rpm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_cadence_rpm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_distance_m: Option<u32>,
    /// Unitless, as sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resistance_level: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power_w: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_power_w: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_energy_kcal: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_per_hour_kcal: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_per_minute_kcal: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heart_rate_bpm: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metabolic_equivalent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_time_s: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_time_s: Option<u16>,
}

impl IndoorBikeData {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Indoor Bike Data", data);
        let flags = r.u16()?;
        let has = |bit: u16| flags & (1 << bit) != 0;
        let mut d = Self {
            flags,
            ..Self::default()
        };
        // Bit 0 is "More Data": instantaneous speed is present when it is 0.
        if !has(0) {
            d.speed_kmh = Some(f64::from(r.u16()?) / 100.0);
        }
        if has(1) {
            d.average_speed_kmh = Some(f64::from(r.u16()?) / 100.0);
        }
        if has(2) {
            d.cadence_rpm = Some(f64::from(r.u16()?) / 2.0);
        }
        if has(3) {
            d.average_cadence_rpm = Some(f64::from(r.u16()?) / 2.0);
        }
        if has(4) {
            d.total_distance_m = Some(r.u24()?);
        }
        if has(5) {
            d.resistance_level = Some(r.i16()?);
        }
        if has(6) {
            d.power_w = Some(r.i16()?);
        }
        if has(7) {
            d.average_power_w = Some(r.i16()?);
        }
        if has(8) {
            d.total_energy_kcal = Some(r.u16()?);
            d.energy_per_hour_kcal = Some(r.u16()?);
            d.energy_per_minute_kcal = Some(r.u8()?);
        }
        if has(9) {
            d.heart_rate_bpm = Some(r.u8()?);
        }
        if has(10) {
            d.metabolic_equivalent = Some(f64::from(r.u8()?) / 10.0);
        }
        if has(11) {
            d.elapsed_time_s = Some(r.u16()?);
        }
        if has(12) {
            d.remaining_time_s = Some(r.u16()?);
        }
        Ok(d)
    }
}

/// Fitness Machine Status (0x2ADA): what changed on the machine.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum FitnessMachineStatus {
    Reset,
    /// Stopped (`paused == false`) or paused by the user.
    StoppedOrPausedByUser {
        paused: bool,
    },
    StoppedBySafetyKey,
    StartedOrResumedByUser,
    TargetPowerChanged {
        watts: i16,
    },
    IndoorBikeSimulationParametersChanged {
        wind_speed_mps: f64,
        grade_percent: f64,
        rolling_resistance: f64,
        wind_resistance_kg_per_m: f64,
    },
    ControlPermissionLost,
    /// Any other op code, with its parameter bytes undecoded.
    Other {
        op_code: u8,
        name: &'static str,
        parameter: Vec<u8>,
    },
}

impl FitnessMachineStatus {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Fitness Machine Status", data);
        let op_code = r.u8()?;
        Ok(match op_code {
            0x01 => Self::Reset,
            0x02 => Self::StoppedOrPausedByUser {
                paused: r.u8()? == 0x02,
            },
            0x03 => Self::StoppedBySafetyKey,
            0x04 => Self::StartedOrResumedByUser,
            0x08 => Self::TargetPowerChanged { watts: r.i16()? },
            0x12 => Self::IndoorBikeSimulationParametersChanged {
                wind_speed_mps: f64::from(r.i16()?) / 1000.0,
                grade_percent: f64::from(r.i16()?) / 100.0,
                rolling_resistance: f64::from(r.u8()?) / 10000.0,
                wind_resistance_kg_per_m: f64::from(r.u8()?) / 100.0,
            },
            0xFF => Self::ControlPermissionLost,
            _ => Self::Other {
                op_code,
                name: status_name(op_code),
                parameter: r.rest().to_vec(),
            },
        })
    }
}

/// The name of a Fitness Machine Status op code.
pub fn status_name(op_code: u8) -> &'static str {
    match op_code {
        0x01 => "reset",
        0x02 => "stopped or paused by the user",
        0x03 => "stopped by safety key",
        0x04 => "started or resumed by the user",
        0x05 => "target speed changed",
        0x06 => "target incline changed",
        0x07 => "target resistance level changed",
        0x08 => "target power changed",
        0x09 => "target heart rate changed",
        0x0A => "targeted expended energy changed",
        0x0B => "targeted number of steps changed",
        0x0C => "targeted number of strides changed",
        0x0D => "targeted distance changed",
        0x0E => "targeted training time changed",
        0x0F => "targeted time in two heart rate zones changed",
        0x10 => "targeted time in three heart rate zones changed",
        0x11 => "targeted time in five heart rate zones changed",
        0x12 => "indoor bike simulation parameters changed",
        0x13 => "wheel circumference changed",
        0x14 => "spin down status",
        0x15 => "targeted cadence changed",
        0xFF => "control permission lost",
        _ => "reserved",
    }
}

/// Training Status (0x2AD3).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrainingStatus {
    pub flags: u8,
    pub status: u8,
    pub name: &'static str,
    /// Training Status String, when the flags say one is present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl TrainingStatus {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Training Status", data);
        let flags = r.u8()?;
        let status = r.u8()?;
        let text = (flags & 0x01 != 0).then(|| super::decode_text(r.rest()));
        Ok(Self {
            flags,
            status,
            name: training_status_name(status),
            text,
        })
    }
}

fn training_status_name(status: u8) -> &'static str {
    match status {
        0x00 => "other",
        0x01 => "idle",
        0x02 => "warming up",
        0x03 => "low intensity interval",
        0x04 => "high intensity interval",
        0x05 => "recovery interval",
        0x06 => "isometric",
        0x07 => "heart rate control",
        0x08 => "fitness test",
        0x09 => "speed outside of control region, low",
        0x0A => "speed outside of control region, high",
        0x0B => "cool down",
        0x0C => "watt control",
        0x0D => "manual mode (quick start)",
        0x0E => "pre-workout",
        0x0F => "post-workout",
        _ => "reserved",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_names_and_erg_support() {
        // Machine: cadence, total distance, resistance level, power
        // measurement. Targets: resistance, power, simulation.
        let f = FitnessMachineFeature::decode(&[0x86, 0x40, 0, 0, 0x0C, 0x20, 0, 0]).unwrap();
        assert_eq!(f.machine_features, 0x4086);
        assert_eq!(f.target_setting_features, 0x200C);
        assert_eq!(
            f.machine_feature_names(),
            vec![
                "cadence",
                "total distance",
                "resistance level",
                "power measurement"
            ]
        );
        assert_eq!(
            f.target_setting_names(),
            vec![
                "resistance target setting",
                "power target setting",
                "indoor bike simulation parameters"
            ]
        );
        assert!(f.power_target_supported());
        assert!(f.resistance_target_supported());
        assert!(f.simulation_supported());
    }

    #[test]
    fn feature_without_power_target() {
        // Resistance target only, plus a reserved machine feature bit 20.
        let f = FitnessMachineFeature::decode(&[0x00, 0x00, 0x10, 0x00, 0x04, 0, 0, 0]).unwrap();
        assert!(!f.power_target_supported());
        assert!(f.resistance_target_supported());
        assert_eq!(f.machine_feature_names(), vec!["reserved bit 20"]);
    }

    #[test]
    fn feature_too_short() {
        let err = FitnessMachineFeature::decode(&[0x86, 0x40, 0, 0, 0x0C]).unwrap_err();
        assert_eq!(err.needed, 8);
        assert_eq!(err.got, 5);
    }

    #[test]
    fn power_range() {
        let r = SupportedPowerRange::decode(&[0x00, 0x00, 0xD0, 0x07, 0x01, 0x00]).unwrap();
        assert_eq!(
            r,
            SupportedPowerRange {
                minimum_w: 0,
                maximum_w: 2000,
                increment_w: 1
            }
        );
    }

    #[test]
    fn resistance_range_has_tenths() {
        let r =
            SupportedResistanceLevelRange::decode(&[0x00, 0x00, 0xE8, 0x03, 0x0A, 0x00]).unwrap();
        assert_eq!(r.minimum, 0.0);
        assert_eq!(r.maximum, 100.0);
        assert_eq!(r.increment, 1.0);
    }

    #[test]
    fn inclination_range_can_be_negative() {
        let r = SupportedInclinationRange::decode(&[0x9C, 0xFF, 0xC8, 0x00, 0x05, 0x00]).unwrap();
        assert_eq!(r.minimum_percent, -10.0);
        assert_eq!(r.maximum_percent, 20.0);
        assert_eq!(r.increment_percent, 0.5);
    }

    #[test]
    fn bike_data_speed_cadence_power() {
        // Flags 0x0044: cadence and power present, "More Data" clear so
        // speed is present. 31.20 km/h, 88.5 rpm, 152 W.
        let d = IndoorBikeData::decode(&[0x44, 0x00, 0x30, 0x0C, 0xB1, 0x00, 0x98, 0x00]).unwrap();
        assert_eq!(
            d,
            IndoorBikeData {
                flags: 0x0044,
                speed_kmh: Some(31.2),
                cadence_rpm: Some(88.5),
                power_w: Some(152),
                ..IndoorBikeData::default()
            }
        );
    }

    #[test]
    fn bike_data_every_field() {
        // Flags 0x1FFF: "More Data" set, so no instantaneous speed; every
        // other field present, in order.
        let data = [
            0xFF, 0x1F, // flags
            0xC4, 0x09, // average speed 25.00 km/h
            0xB4, 0x00, // cadence 90.0 rpm
            0xA0, 0x00, // average cadence 80.0 rpm
            0x40, 0x42, 0x0F, // total distance 1_000_000 m
            0xFE, 0xFF, // resistance level -2
            0xFB, 0xFF, // power -5 W
            0xC8, 0x00, // average power 200 W
            0x2C, 0x01, // total energy 300 kcal
            0x58, 0x02, // energy per hour 600 kcal
            0x0A, // energy per minute 10 kcal
            0x8C, // heart rate 140 bpm
            0x4B, // metabolic equivalent 7.5
            0x10, 0x0E, // elapsed time 3600 s
            0x2C, 0x01, // remaining time 300 s
        ];
        let d = IndoorBikeData::decode(&data).unwrap();
        assert_eq!(
            d,
            IndoorBikeData {
                flags: 0x1FFF,
                speed_kmh: None,
                average_speed_kmh: Some(25.0),
                cadence_rpm: Some(90.0),
                average_cadence_rpm: Some(80.0),
                total_distance_m: Some(1_000_000),
                resistance_level: Some(-2),
                power_w: Some(-5),
                average_power_w: Some(200),
                total_energy_kcal: Some(300),
                energy_per_hour_kcal: Some(600),
                energy_per_minute_kcal: Some(10),
                heart_rate_bpm: Some(140),
                metabolic_equivalent: Some(7.5),
                elapsed_time_s: Some(3600),
                remaining_time_s: Some(300),
            }
        );
    }

    #[test]
    fn bike_data_missing_flagged_field() {
        // Power flagged but the value stops after cadence.
        let err = IndoorBikeData::decode(&[0x44, 0x00, 0x30, 0x0C, 0xB1, 0x00]).unwrap_err();
        assert_eq!(err.needed, 8);
        assert_eq!(err.got, 6);
    }

    #[test]
    fn status_target_power_changed() {
        assert_eq!(
            FitnessMachineStatus::decode(&[0x08, 0xC8, 0x00]).unwrap(),
            FitnessMachineStatus::TargetPowerChanged { watts: 200 }
        );
    }

    #[test]
    fn status_paused_and_permission_lost() {
        assert_eq!(
            FitnessMachineStatus::decode(&[0x02, 0x02]).unwrap(),
            FitnessMachineStatus::StoppedOrPausedByUser { paused: true }
        );
        assert_eq!(
            FitnessMachineStatus::decode(&[0x02, 0x01]).unwrap(),
            FitnessMachineStatus::StoppedOrPausedByUser { paused: false }
        );
        assert_eq!(
            FitnessMachineStatus::decode(&[0xFF]).unwrap(),
            FitnessMachineStatus::ControlPermissionLost
        );
    }

    #[test]
    fn status_simulation_parameters() {
        // Wind 0 m/s, grade 5.00 %, crr 0.0033, cw 0.51 kg/m.
        assert_eq!(
            FitnessMachineStatus::decode(&[0x12, 0x00, 0x00, 0xF4, 0x01, 0x21, 0x33]).unwrap(),
            FitnessMachineStatus::IndoorBikeSimulationParametersChanged {
                wind_speed_mps: 0.0,
                grade_percent: 5.0,
                rolling_resistance: 33.0 / 10000.0,
                wind_resistance_kg_per_m: 0.51,
            }
        );
    }

    #[test]
    fn status_other_keeps_parameter() {
        assert_eq!(
            FitnessMachineStatus::decode(&[0x07, 0x0A]).unwrap(),
            FitnessMachineStatus::Other {
                op_code: 0x07,
                name: "target resistance level changed",
                parameter: vec![0x0A],
            }
        );
    }

    #[test]
    fn training_status_with_and_without_text() {
        assert_eq!(
            TrainingStatus::decode(&[0x00, 0x0C]).unwrap(),
            TrainingStatus {
                flags: 0,
                status: 0x0C,
                name: "watt control",
                text: None
            }
        );
        assert_eq!(
            TrainingStatus::decode(&[0x01, 0x01, b'I', b'd', b'l', b'e']).unwrap(),
            TrainingStatus {
                flags: 1,
                status: 0x01,
                name: "idle",
                text: Some("Idle".to_string())
            }
        );
    }
}
