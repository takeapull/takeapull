//! Cycling Power Service (CPS 1.1) values.

use serde::Serialize;

use super::{CrankRevolutions, DecodeError, Reader, WheelRevolutions};

/// Cycling Power Measurement (0x2A63). A field is `None` when the flags
/// leave it out.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct CyclingPowerMeasurement {
    pub flags: u16,
    pub power_w: i16,
    /// Share of power from the reference pedal, in percent. Which pedal is
    /// the reference is in [`Self::balance_reference_is_left`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pedal_power_balance_percent: Option<f64>,
    /// Flags bit 1: the balance refers to the left pedal; if clear, the
    /// reference is unknown.
    pub balance_reference_is_left: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accumulated_torque_nm: Option<f64>,
    /// Flags bit 3: the accumulated torque is measured at the crank; if
    /// clear, at the wheel.
    pub torque_source_is_crank: bool,
    /// Wheel event time in 1/2048 s.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel: Option<WheelRevolutions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crank: Option<CrankRevolutions>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum_force_n: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_force_n: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum_torque_nm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_torque_nm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum_angle_deg: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum_angle_deg: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_dead_spot_angle_deg: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_dead_spot_angle_deg: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accumulated_energy_kj: Option<u16>,
    /// Flags bit 12: the sensor asks for an offset compensation (zero
    /// offset calibration).
    pub offset_compensation_indicator: bool,
}

impl CyclingPowerMeasurement {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new("Cycling Power Measurement", data);
        let flags = r.u16()?;
        let has = |bit: u16| flags & (1 << bit) != 0;
        let mut m = Self {
            flags,
            power_w: r.i16()?,
            balance_reference_is_left: has(1),
            torque_source_is_crank: has(3),
            offset_compensation_indicator: has(12),
            ..Self::default()
        };
        if has(0) {
            m.pedal_power_balance_percent = Some(f64::from(r.u8()?) / 2.0);
        }
        if has(2) {
            m.accumulated_torque_nm = Some(f64::from(r.u16()?) / 32.0);
        }
        if has(4) {
            m.wheel = Some(WheelRevolutions {
                revolutions: r.u32()?,
                last_event_time: r.u16()?,
            });
        }
        if has(5) {
            m.crank = Some(CrankRevolutions {
                revolutions: r.u16()?,
                last_event_time: r.u16()?,
            });
        }
        if has(6) {
            m.maximum_force_n = Some(r.i16()?);
            m.minimum_force_n = Some(r.i16()?);
        }
        if has(7) {
            m.maximum_torque_nm = Some(f64::from(r.i16()?) / 32.0);
            m.minimum_torque_nm = Some(f64::from(r.i16()?) / 32.0);
        }
        if has(8) {
            // Two 12-bit angles packed in three bytes, maximum first.
            let packed = r.u24()?;
            m.maximum_angle_deg = Some((packed & 0x0FFF) as u16);
            m.minimum_angle_deg = Some((packed >> 12) as u16);
        }
        if has(9) {
            m.top_dead_spot_angle_deg = Some(r.u16()?);
        }
        if has(10) {
            m.bottom_dead_spot_angle_deg = Some(r.u16()?);
        }
        if has(11) {
            m.accumulated_energy_kj = Some(r.u16()?);
        }
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_only() {
        let m = CyclingPowerMeasurement::decode(&[0x00, 0x00, 0xFA, 0x00]).unwrap();
        assert_eq!(
            m,
            CyclingPowerMeasurement {
                power_w: 250,
                ..CyclingPowerMeasurement::default()
            }
        );
    }

    #[test]
    fn power_with_crank_revolutions() {
        // Flags 0x0020: crank revolution data. 180 W, 1234 revolutions,
        // last event at 5678/1024 s.
        let m = CyclingPowerMeasurement::decode(&[0x20, 0x00, 0xB4, 0x00, 0xD2, 0x04, 0x2E, 0x16])
            .unwrap();
        assert_eq!(m.power_w, 180);
        assert_eq!(
            m.crank,
            Some(CrankRevolutions {
                revolutions: 1234,
                last_event_time: 5678
            })
        );
        assert_eq!(m.wheel, None);
    }

    #[test]
    fn every_field() {
        let data = [
            0xFF, 0x1F, // flags: bits 0 to 12
            0x2C, 0x01, // power 300 W
            0x64, // balance 50 %
            0x40, 0x00, // accumulated torque 2 Nm
            0x10, 0x27, 0x00, 0x00, // wheel revolutions 10000
            0x00, 0x08, // wheel event time 2048/2048 s
            0x0A, 0x00, // crank revolutions 10
            0x00, 0x04, // crank event time 1024/1024 s
            0xF4, 0x01, // maximum force 500 N
            0x9C, 0xFF, // minimum force -100 N
            0x40, 0x01, // maximum torque 10 Nm
            0xE0, 0xFF, // minimum torque -1 Nm
            0x5A, 0x00, 0x0B, // maximum angle 90 deg, minimum angle 176 deg
            0x0C, 0x00, // top dead spot 12 deg
            0xC0, 0x00, // bottom dead spot 192 deg
            0x07, 0x00, // accumulated energy 7 kJ
        ];
        let m = CyclingPowerMeasurement::decode(&data).unwrap();
        assert_eq!(
            m,
            CyclingPowerMeasurement {
                flags: 0x1FFF,
                power_w: 300,
                pedal_power_balance_percent: Some(50.0),
                balance_reference_is_left: true,
                accumulated_torque_nm: Some(2.0),
                torque_source_is_crank: true,
                wheel: Some(WheelRevolutions {
                    revolutions: 10_000,
                    last_event_time: 2048
                }),
                crank: Some(CrankRevolutions {
                    revolutions: 10,
                    last_event_time: 1024
                }),
                maximum_force_n: Some(500),
                minimum_force_n: Some(-100),
                maximum_torque_nm: Some(10.0),
                minimum_torque_nm: Some(-1.0),
                maximum_angle_deg: Some(90),
                minimum_angle_deg: Some(176),
                top_dead_spot_angle_deg: Some(12),
                bottom_dead_spot_angle_deg: Some(192),
                accumulated_energy_kj: Some(7),
                offset_compensation_indicator: true,
            }
        );
    }

    #[test]
    fn truncated_crank_data() {
        let err =
            CyclingPowerMeasurement::decode(&[0x20, 0x00, 0xB4, 0x00, 0xD2, 0x04]).unwrap_err();
        assert_eq!(err.needed, 8);
    }
}
