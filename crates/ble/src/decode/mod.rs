//! Decoders for characteristic values: pure functions over bytes.
//!
//! Each decoder follows the Bluetooth SIG specification of its service
//! (FTMS 1.0, CPS 1.1, CSCS 1.0, HRS 1.0) and the field definitions in the
//! GATT Specification Supplement. Multi-byte fields are little-endian.
//! Bytes after the last field a decoder knows are ignored.

pub mod csc;
pub mod cycling_power;
pub mod ftms;
pub mod heart_rate;

use serde::Serialize;

use crate::gatt::characteristic as ch;

pub use csc::CscMeasurement;
pub use cycling_power::CyclingPowerMeasurement;
pub use ftms::{
    FitnessMachineFeature, FitnessMachineStatus, IndoorBikeData, SupportedInclinationRange,
    SupportedPowerRange, SupportedResistanceLevelRange, TrainingStatus,
};
pub use heart_rate::HeartRateMeasurement;

/// A value was shorter than its flags say it must be.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{what}: value too short, needs at least {needed} bytes, got {got}")]
pub struct DecodeError {
    /// The characteristic being decoded.
    pub what: &'static str,
    /// Bytes needed to read the field that did not fit.
    pub needed: usize,
    /// Bytes in the value.
    pub got: usize,
}

/// Cumulative crank revolutions, from Cycling Power or CSC Measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CrankRevolutions {
    /// Cumulative crank revolutions; wraps at 65536.
    pub revolutions: u16,
    /// Time of the last crank event in 1/1024 s; wraps at 64 s.
    pub last_event_time: u16,
}

/// Cumulative wheel revolutions, from Cycling Power or CSC Measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WheelRevolutions {
    /// Cumulative wheel revolutions.
    pub revolutions: u32,
    /// Time of the last wheel event: in 1/2048 s in Cycling Power
    /// Measurement, in 1/1024 s in CSC Measurement. Wraps at 65536 ticks.
    pub last_event_time: u16,
}

/// Cadence between two crank readings, in rpm. `None` when no new crank
/// event happened between them, which is the case when the rider stops or
/// when the sensor repeats its last reading.
pub fn cadence_rpm(previous: CrankRevolutions, current: CrankRevolutions) -> Option<f64> {
    let ticks = current
        .last_event_time
        .wrapping_sub(previous.last_event_time);
    let revolutions = current.revolutions.wrapping_sub(previous.revolutions);
    if ticks == 0 || revolutions == 0 {
        return None;
    }
    Some(f64::from(revolutions) * 60.0 * 1024.0 / f64::from(ticks))
}

/// A decoded value of a characteristic that is read once.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Reading {
    FitnessMachineFeature(FitnessMachineFeature),
    SupportedPowerRange(SupportedPowerRange),
    SupportedResistanceLevelRange(SupportedResistanceLevelRange),
    SupportedInclinationRange(SupportedInclinationRange),
    /// A UTF-8 string characteristic, such as those of Device Information.
    Text(String),
}

/// Decodes a read value by its 16-bit characteristic UUID. `None` if this
/// crate has no decoder for the characteristic.
pub fn decode_reading(characteristic: u16, data: &[u8]) -> Option<Result<Reading, DecodeError>> {
    let reading = match characteristic {
        ch::FITNESS_MACHINE_FEATURE => {
            FitnessMachineFeature::decode(data).map(Reading::FitnessMachineFeature)
        }
        ch::SUPPORTED_POWER_RANGE => {
            SupportedPowerRange::decode(data).map(Reading::SupportedPowerRange)
        }
        ch::SUPPORTED_RESISTANCE_LEVEL_RANGE => {
            SupportedResistanceLevelRange::decode(data).map(Reading::SupportedResistanceLevelRange)
        }
        ch::SUPPORTED_INCLINATION_RANGE => {
            SupportedInclinationRange::decode(data).map(Reading::SupportedInclinationRange)
        }
        ch::MANUFACTURER_NAME
        | ch::MODEL_NUMBER
        | ch::HARDWARE_REVISION
        | ch::FIRMWARE_REVISION
        | ch::SOFTWARE_REVISION => Ok(Reading::Text(decode_text(data))),
        _ => return None,
    };
    Some(reading)
}

/// A decoded notification or indication.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Notification {
    IndoorBikeData(IndoorBikeData),
    FitnessMachineStatus(FitnessMachineStatus),
    TrainingStatus(TrainingStatus),
    CyclingPowerMeasurement(CyclingPowerMeasurement),
    CscMeasurement(CscMeasurement),
    HeartRateMeasurement(HeartRateMeasurement),
}

/// Decodes a notified value by its 16-bit characteristic UUID. `None` if
/// this crate has no decoder for the characteristic.
pub fn decode_notification(
    characteristic: u16,
    data: &[u8],
) -> Option<Result<Notification, DecodeError>> {
    let notification = match characteristic {
        ch::INDOOR_BIKE_DATA => IndoorBikeData::decode(data).map(Notification::IndoorBikeData),
        ch::FITNESS_MACHINE_STATUS => {
            FitnessMachineStatus::decode(data).map(Notification::FitnessMachineStatus)
        }
        ch::TRAINING_STATUS => TrainingStatus::decode(data).map(Notification::TrainingStatus),
        ch::CYCLING_POWER_MEASUREMENT => {
            CyclingPowerMeasurement::decode(data).map(Notification::CyclingPowerMeasurement)
        }
        ch::CSC_MEASUREMENT => CscMeasurement::decode(data).map(Notification::CscMeasurement),
        ch::HEART_RATE_MEASUREMENT => {
            HeartRateMeasurement::decode(data).map(Notification::HeartRateMeasurement)
        }
        _ => return None,
    };
    Some(notification)
}

/// A UTF-8 string value, with trailing NUL bytes and whitespace removed.
/// Invalid UTF-8 is replaced, not rejected.
pub fn decode_text(data: &[u8]) -> String {
    String::from_utf8_lossy(data)
        .trim_end_matches(['\0', ' ', '\t', '\r', '\n'])
        .to_string()
}

/// The names of the bits set in `value`, from a table indexed by bit. Set bits
/// beyond the table are named `reserved bit N`.
pub(crate) fn bit_names(value: u32, names: &[&'static str]) -> Vec<String> {
    (0..32)
        .filter(|bit| value & (1 << bit) != 0)
        .map(|bit| match names.get(bit) {
            Some(name) => (*name).to_string(),
            None => format!("reserved bit {bit}"),
        })
        .collect()
}

/// Reads little-endian fields from a value, in order.
pub(crate) struct Reader<'a> {
    what: &'static str,
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(what: &'static str, data: &'a [u8]) -> Self {
        Self { what, data, pos: 0 }
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let end = self.pos + N;
        let bytes = self.data.get(self.pos..end).ok_or(DecodeError {
            what: self.what,
            needed: end,
            got: self.data.len(),
        })?;
        self.pos = end;
        let mut out = [0; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take::<1>()?[0])
    }

    pub(crate) fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.take()?))
    }

    pub(crate) fn i16(&mut self) -> Result<i16, DecodeError> {
        Ok(i16::from_le_bytes(self.take()?))
    }

    pub(crate) fn u24(&mut self) -> Result<u32, DecodeError> {
        let [a, b, c] = self.take()?;
        Ok(u32::from_le_bytes([a, b, c, 0]))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.take()?))
    }

    /// Everything not read yet.
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        let rest = self.data.get(self.pos..).unwrap_or_default();
        self.pos = self.data.len();
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_reads_little_endian_in_order() {
        let mut r = Reader::new("test", &[0x01, 0x34, 0x12, 0xFE, 0xFF, 0x01, 0x02, 0x03]);
        assert_eq!(r.u8(), Ok(0x01));
        assert_eq!(r.u16(), Ok(0x1234));
        assert_eq!(r.i16(), Ok(-2));
        assert_eq!(r.u24(), Ok(0x030201));
        assert_eq!(r.rest(), &[] as &[u8]);
    }

    #[test]
    fn reader_reports_short_value() {
        let mut r = Reader::new("test", &[0x01, 0x02, 0x03]);
        assert_eq!(r.u16(), Ok(0x0201));
        assert_eq!(
            r.u32(),
            Err(DecodeError {
                what: "test",
                needed: 6,
                got: 3
            })
        );
    }

    #[test]
    fn bit_names_marks_reserved_bits() {
        assert_eq!(
            bit_names(0b1000_0101, &["a", "b", "c"]),
            vec!["a", "c", "reserved bit 7"]
        );
    }

    #[test]
    fn cadence_from_crank_revolutions() {
        let a = CrankRevolutions {
            revolutions: 10,
            last_event_time: 1024,
        };
        // One revolution in 0.75 s is 80 rpm.
        let b = CrankRevolutions {
            revolutions: 11,
            last_event_time: 1024 + 768,
        };
        assert_eq!(cadence_rpm(a, b), Some(80.0));
        assert_eq!(cadence_rpm(b, b), None);
        // A turn in no time has no cadence.
        let c = CrankRevolutions {
            revolutions: 12,
            ..b
        };
        assert_eq!(cadence_rpm(b, c), None);
    }

    #[test]
    fn cadence_survives_wraparound() {
        let a = CrankRevolutions {
            revolutions: u16::MAX,
            last_event_time: u16::MAX - 255,
        };
        // Two revolutions in 1.5 s across both counters wrapping is 80 rpm.
        let b = CrankRevolutions {
            revolutions: 1,
            last_event_time: 1536 - 256,
        };
        assert_eq!(cadence_rpm(a, b), Some(80.0));
    }

    #[test]
    fn text_strips_trailing_nul_and_space() {
        assert_eq!(decode_text(b"CYC 1.0\0\0 "), "CYC 1.0");
    }

    #[test]
    fn dispatch_by_characteristic() {
        assert!(decode_reading(ch::SERIAL_NUMBER, b"123").is_none());
        assert_eq!(
            decode_reading(ch::MODEL_NUMBER, b"T2"),
            Some(Ok(Reading::Text("T2".to_string())))
        );
        assert!(decode_notification(ch::FITNESS_MACHINE_CONTROL_POINT, &[0x80]).is_none());
        assert!(matches!(
            decode_notification(ch::HEART_RATE_MEASUREMENT, &[0x00, 60]),
            Some(Ok(Notification::HeartRateMeasurement(_)))
        ));
    }
}
