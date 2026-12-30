//! Cycling Speed and Cadence Service (CSCS 1.0) values.

use serde::Serialize;

use super::{CrankRevolutions, DecodeError, Reader, WheelRevolutions};

/// CSC Measurement (0x2A5B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct CscMeasurement {
    pub flags: u8,
    /// Wheel event time in 1/1024 s.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel: Option<WheelRevolutions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crank: Option<CrankRevolutions>,
}

impl CscMeasurement {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("CSC Measurement", data);
        let flags = r.u8()?;
        let mut m = Self {
            flags,
            ..Self::default()
        };
        if flags & 0x01 != 0 {
            m.wheel = Some(WheelRevolutions {
                revolutions: r.u32()?,
                last_event_time: r.u16()?,
            });
        }
        if flags & 0x02 != 0 {
            m.crank = Some(CrankRevolutions {
                revolutions: r.u16()?,
                last_event_time: r.u16()?,
            });
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crank_only() {
        let m = CscMeasurement::decode(&[0x02, 0x05, 0x00, 0x00, 0x10]).unwrap();
        assert_eq!(m.wheel, None);
        assert_eq!(
            m.crank,
            Some(CrankRevolutions {
                revolutions: 5,
                last_event_time: 4096
            })
        );
    }

    #[test]
    fn wheel_and_crank() {
        let data = [
            0x03, // flags
            0x01, 0x02, 0x03, 0x04, // wheel revolutions 0x04030201
            0x00, 0x04, // wheel event time 1024/1024 s
            0xFF, 0xFF, // crank revolutions 65535
            0x00, 0x02, // crank event time 512/1024 s
        ];
        assert_eq!(
            CscMeasurement::decode(&data).unwrap(),
            CscMeasurement {
                flags: 0x03,
                wheel: Some(WheelRevolutions {
                    revolutions: 0x0403_0201,
                    last_event_time: 1024
                }),
                crank: Some(CrankRevolutions {
                    revolutions: 65535,
                    last_event_time: 512
                }),
            }
        );
    }

    #[test]
    fn truncated_wheel_data() {
        assert!(CscMeasurement::decode(&[0x01, 0x01, 0x02, 0x03, 0x04]).is_err());
    }
}
