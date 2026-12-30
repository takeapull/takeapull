//! Heart Rate Service (HRS 1.0) values.

use serde::Serialize;

use takeapull_core::device::rr_ms;

use super::{DecodeError, Reader};

/// Heart Rate Measurement (0x2A37).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct HeartRateMeasurement {
    pub flags: u8,
    pub bpm: u16,
    /// Whether the sensor has skin contact; `None` if it cannot tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensor_contact: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub energy_expended_kj: Option<u16>,
    /// RR intervals in 1/1024 s, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rr_intervals: Vec<u16>,
}

impl HeartRateMeasurement {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Heart Rate Measurement", data);
        let flags = r.u8()?;
        let bpm = if flags & 0x01 != 0 {
            r.u16()?
        } else {
            u16::from(r.u8()?)
        };
        // Bit 2: contact detection supported; bit 1: contact detected.
        let sensor_contact = (flags & 0x04 != 0).then_some(flags & 0x02 != 0);
        let energy_expended_kj = if flags & 0x08 != 0 {
            Some(r.u16()?)
        } else {
            None
        };
        let mut rr_intervals = Vec::new();
        if flags & 0x10 != 0 {
            let (pairs, odd) = r.rest().as_chunks::<2>();
            if !odd.is_empty() {
                return Err(DecodeError {
                    what: "Heart Rate Measurement",
                    needed: data.len() + 1,
                    got: data.len(),
                });
            }
            rr_intervals = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        }
        Ok(Self {
            flags,
            bpm,
            sensor_contact,
            energy_expended_kj,
            rr_intervals,
        })
    }

    /// RR intervals in milliseconds.
    pub fn rr_intervals_ms(&self) -> impl Iterator<Item = f64> + '_ {
        self.rr_intervals.iter().map(|&rr| rr_ms(rr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_bit_heart_rate() {
        assert_eq!(
            HeartRateMeasurement::decode(&[0x00, 0x48]).unwrap(),
            HeartRateMeasurement {
                bpm: 72,
                ..HeartRateMeasurement::default()
            }
        );
    }

    #[test]
    fn sixteen_bit_heart_rate_with_contact() {
        // Flags: 16-bit value, contact supported and detected.
        let m = HeartRateMeasurement::decode(&[0x07, 0x2C, 0x01]).unwrap();
        assert_eq!(m.bpm, 300);
        assert_eq!(m.sensor_contact, Some(true));
    }

    #[test]
    fn contact_supported_but_lost() {
        let m = HeartRateMeasurement::decode(&[0x04, 0x50]).unwrap();
        assert_eq!(m.sensor_contact, Some(false));
    }

    #[test]
    fn energy_and_rr_intervals() {
        // Flags: energy expended and RR intervals present. 150 bpm, 42 kJ,
        // RR 400/1024 s and 410/1024 s.
        let m = HeartRateMeasurement::decode(&[0x18, 0x96, 0x2A, 0x00, 0x90, 0x01, 0x9A, 0x01])
            .unwrap();
        assert_eq!(m.bpm, 150);
        assert_eq!(m.energy_expended_kj, Some(42));
        assert_eq!(m.rr_intervals, vec![400, 410]);
        let ms: Vec<f64> = m.rr_intervals_ms().collect();
        assert_eq!(ms, vec![390.625, 400.390625]);
    }

    #[test]
    fn rr_flag_without_intervals_is_empty() {
        let m = HeartRateMeasurement::decode(&[0x10, 0x50]).unwrap();
        assert!(m.rr_intervals.is_empty());
    }

    #[test]
    fn odd_rr_bytes_are_an_error() {
        assert!(HeartRateMeasurement::decode(&[0x10, 0x50, 0x90, 0x01, 0x9A]).is_err());
    }
}
