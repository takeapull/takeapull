//! Assigned numbers: 16-bit UUIDs of the services and characteristics this
//! crate knows, their names, and conversion to and from 128-bit UUIDs.
//!
//! Source: Bluetooth SIG Assigned Numbers and the GATT Specification
//! Supplement.

use uuid::Uuid;

/// The Bluetooth Base UUID, `00000000-0000-1000-8000-00805F9B34FB`. A 16-bit
/// UUID `xxxx` stands for `0000xxxx-0000-1000-8000-00805F9B34FB`.
const BASE_UUID: u128 = 0x0000_0000_0000_1000_8000_0080_5f9b_34fb;

/// The 128-bit form of a 16-bit SIG-assigned UUID.
pub const fn uuid16(short: u16) -> Uuid {
    Uuid::from_u128(BASE_UUID | ((short as u128) << 96))
}

/// The 16-bit form of a UUID, if it is built on the Bluetooth Base UUID and
/// fits in 16 bits.
pub fn short(uuid: &Uuid) -> Option<u16> {
    let value = uuid.as_u128();
    let low = value & ((1u128 << 96) - 1);
    let high = value >> 96;
    if low == BASE_UUID && high <= u128::from(u16::MAX) {
        Some(high as u16)
    } else {
        None
    }
}

/// 16-bit service UUIDs.
pub mod service {
    pub const GENERIC_ACCESS: u16 = 0x1800;
    pub const GENERIC_ATTRIBUTE: u16 = 0x1801;
    pub const DEVICE_INFORMATION: u16 = 0x180A;
    pub const HEART_RATE: u16 = 0x180D;
    pub const BATTERY: u16 = 0x180F;
    pub const CYCLING_SPEED_AND_CADENCE: u16 = 0x1816;
    pub const CYCLING_POWER: u16 = 0x1818;
    pub const USER_DATA: u16 = 0x181C;
    pub const FITNESS_MACHINE: u16 = 0x1826;
    /// Allocated to Nordic Semiconductor ASA, used for its Secure DFU service.
    pub const NORDIC_SECURE_DFU: u16 = 0xFE59;
}

/// 16-bit characteristic UUIDs.
pub mod characteristic {
    pub const DEVICE_NAME: u16 = 0x2A00;
    pub const APPEARANCE: u16 = 0x2A01;
    pub const PERIPHERAL_PREFERRED_CONNECTION_PARAMETERS: u16 = 0x2A04;
    pub const SERVICE_CHANGED: u16 = 0x2A05;
    pub const BATTERY_LEVEL: u16 = 0x2A19;
    pub const SYSTEM_ID: u16 = 0x2A23;
    pub const MODEL_NUMBER: u16 = 0x2A24;
    pub const SERIAL_NUMBER: u16 = 0x2A25;
    pub const FIRMWARE_REVISION: u16 = 0x2A26;
    pub const HARDWARE_REVISION: u16 = 0x2A27;
    pub const SOFTWARE_REVISION: u16 = 0x2A28;
    pub const MANUFACTURER_NAME: u16 = 0x2A29;
    pub const REGULATORY_CERTIFICATION_DATA: u16 = 0x2A2A;
    pub const HEART_RATE_MEASUREMENT: u16 = 0x2A37;
    pub const BODY_SENSOR_LOCATION: u16 = 0x2A38;
    pub const HEART_RATE_CONTROL_POINT: u16 = 0x2A39;
    pub const PNP_ID: u16 = 0x2A50;
    pub const SC_CONTROL_POINT: u16 = 0x2A55;
    pub const CSC_MEASUREMENT: u16 = 0x2A5B;
    pub const CSC_FEATURE: u16 = 0x2A5C;
    pub const SENSOR_LOCATION: u16 = 0x2A5D;
    pub const CYCLING_POWER_MEASUREMENT: u16 = 0x2A63;
    pub const CYCLING_POWER_VECTOR: u16 = 0x2A64;
    pub const CYCLING_POWER_FEATURE: u16 = 0x2A65;
    pub const CYCLING_POWER_CONTROL_POINT: u16 = 0x2A66;
    pub const CENTRAL_ADDRESS_RESOLUTION: u16 = 0x2AA6;
    pub const FITNESS_MACHINE_FEATURE: u16 = 0x2ACC;
    pub const TREADMILL_DATA: u16 = 0x2ACD;
    pub const CROSS_TRAINER_DATA: u16 = 0x2ACE;
    pub const STEP_CLIMBER_DATA: u16 = 0x2ACF;
    pub const STAIR_CLIMBER_DATA: u16 = 0x2AD0;
    pub const ROWER_DATA: u16 = 0x2AD1;
    pub const INDOOR_BIKE_DATA: u16 = 0x2AD2;
    pub const TRAINING_STATUS: u16 = 0x2AD3;
    pub const SUPPORTED_SPEED_RANGE: u16 = 0x2AD4;
    pub const SUPPORTED_INCLINATION_RANGE: u16 = 0x2AD5;
    pub const SUPPORTED_RESISTANCE_LEVEL_RANGE: u16 = 0x2AD6;
    pub const SUPPORTED_HEART_RATE_RANGE: u16 = 0x2AD7;
    pub const SUPPORTED_POWER_RANGE: u16 = 0x2AD8;
    pub const FITNESS_MACHINE_CONTROL_POINT: u16 = 0x2AD9;
    pub const FITNESS_MACHINE_STATUS: u16 = 0x2ADA;
}

/// The services a trainer or a sensor for riding advertises: Fitness Machine,
/// Cycling Power, Heart Rate, and Cycling Speed and Cadence.
pub const FITNESS_SERVICES: [u16; 4] = [
    service::FITNESS_MACHINE,
    service::CYCLING_POWER,
    service::HEART_RATE,
    service::CYCLING_SPEED_AND_CADENCE,
];

/// The name of a known 16-bit service UUID.
pub fn service_name(short: u16) -> Option<&'static str> {
    use service::*;
    Some(match short {
        GENERIC_ACCESS => "Generic Access",
        GENERIC_ATTRIBUTE => "Generic Attribute",
        DEVICE_INFORMATION => "Device Information",
        HEART_RATE => "Heart Rate",
        BATTERY => "Battery",
        CYCLING_SPEED_AND_CADENCE => "Cycling Speed and Cadence",
        CYCLING_POWER => "Cycling Power",
        USER_DATA => "User Data",
        FITNESS_MACHINE => "Fitness Machine",
        NORDIC_SECURE_DFU => "Secure DFU (Nordic Semiconductor)",
        _ => return None,
    })
}

/// The name of a known 16-bit characteristic UUID.
pub fn characteristic_name(short: u16) -> Option<&'static str> {
    use characteristic::*;
    Some(match short {
        DEVICE_NAME => "Device Name",
        APPEARANCE => "Appearance",
        PERIPHERAL_PREFERRED_CONNECTION_PARAMETERS => "Peripheral Preferred Connection Parameters",
        SERVICE_CHANGED => "Service Changed",
        BATTERY_LEVEL => "Battery Level",
        SYSTEM_ID => "System ID",
        MODEL_NUMBER => "Model Number String",
        SERIAL_NUMBER => "Serial Number String",
        FIRMWARE_REVISION => "Firmware Revision String",
        HARDWARE_REVISION => "Hardware Revision String",
        SOFTWARE_REVISION => "Software Revision String",
        MANUFACTURER_NAME => "Manufacturer Name String",
        REGULATORY_CERTIFICATION_DATA => "IEEE 11073-20601 Regulatory Certification Data List",
        HEART_RATE_MEASUREMENT => "Heart Rate Measurement",
        BODY_SENSOR_LOCATION => "Body Sensor Location",
        HEART_RATE_CONTROL_POINT => "Heart Rate Control Point",
        PNP_ID => "PnP ID",
        SC_CONTROL_POINT => "SC Control Point",
        CSC_MEASUREMENT => "CSC Measurement",
        CSC_FEATURE => "CSC Feature",
        SENSOR_LOCATION => "Sensor Location",
        CYCLING_POWER_MEASUREMENT => "Cycling Power Measurement",
        CYCLING_POWER_VECTOR => "Cycling Power Vector",
        CYCLING_POWER_FEATURE => "Cycling Power Feature",
        CYCLING_POWER_CONTROL_POINT => "Cycling Power Control Point",
        CENTRAL_ADDRESS_RESOLUTION => "Central Address Resolution",
        FITNESS_MACHINE_FEATURE => "Fitness Machine Feature",
        TREADMILL_DATA => "Treadmill Data",
        CROSS_TRAINER_DATA => "Cross Trainer Data",
        STEP_CLIMBER_DATA => "Step Climber Data",
        STAIR_CLIMBER_DATA => "Stair Climber Data",
        ROWER_DATA => "Rower Data",
        INDOOR_BIKE_DATA => "Indoor Bike Data",
        TRAINING_STATUS => "Training Status",
        SUPPORTED_SPEED_RANGE => "Supported Speed Range",
        SUPPORTED_INCLINATION_RANGE => "Supported Inclination Range",
        SUPPORTED_RESISTANCE_LEVEL_RANGE => "Supported Resistance Level Range",
        SUPPORTED_HEART_RATE_RANGE => "Supported Heart Rate Range",
        SUPPORTED_POWER_RANGE => "Supported Power Range",
        FITNESS_MACHINE_CONTROL_POINT => "Fitness Machine Control Point",
        FITNESS_MACHINE_STATUS => "Fitness Machine Status",
        _ => return None,
    })
}

/// A UUID for display: `0x1826 Fitness Machine` for a known SIG UUID,
/// `0x1234` for an unknown 16-bit one, and the full UUID otherwise.
pub fn describe_service(uuid: &Uuid) -> String {
    describe(uuid, service_name)
}

/// Like [`describe_service`], for characteristics.
pub fn describe_characteristic(uuid: &Uuid) -> String {
    describe(uuid, characteristic_name)
}

fn describe(uuid: &Uuid, name: fn(u16) -> Option<&'static str>) -> String {
    match short(uuid) {
        Some(s) => match name(s) {
            Some(n) => format!("0x{s:04X} {n}"),
            None => format!("0x{s:04X}"),
        },
        None => uuid.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_uuid_round_trip() {
        let fm = uuid16(service::FITNESS_MACHINE);
        assert_eq!(fm.to_string(), "00001826-0000-1000-8000-00805f9b34fb");
        assert_eq!(short(&fm), Some(0x1826));
    }

    #[test]
    fn vendor_uuid_has_no_short_form() {
        let vendor = Uuid::parse_str("6e40fec1-b5a3-f393-e0a9-e50e24dcca9e").unwrap();
        assert_eq!(short(&vendor), None);
        // A 32-bit SIG UUID is not a 16-bit one.
        let wide = Uuid::parse_str("12341826-0000-1000-8000-00805f9b34fb").unwrap();
        assert_eq!(short(&wide), None);
    }

    #[test]
    fn describe_names_known_uuids() {
        assert_eq!(describe_service(&uuid16(0x1826)), "0x1826 Fitness Machine");
        assert_eq!(
            describe_characteristic(&uuid16(0x2AD9)),
            "0x2AD9 Fitness Machine Control Point"
        );
        assert_eq!(describe_service(&uuid16(0xABCD)), "0xABCD");
    }
}
