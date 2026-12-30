//! Guards on what this crate writes to a device, checked in the source.
//!
//! - The probe never writes: it is pointed at trainers whose resistance
//!   must not change.
//! - The device tasks write only to the Fitness Machine Control Point, never
//!   to a descriptor directly, a DFU or vendor service, or another control
//!   point.
//!
//! Subscribing to notifications is allowed in both.

const PROBE_SOURCE: &str = include_str!("../src/probe.rs");
const DEVICE_SOURCE: &str = include_str!("../src/device.rs");

#[test]
fn probe_has_no_write_calls() {
    for forbidden in [".write(", "write_descriptor", "WriteType"] {
        assert!(
            !PROBE_SOURCE.contains(forbidden),
            "src/probe.rs must stay read-only but contains `{forbidden}`"
        );
    }
}

/// What tells one unit from the next is not read, and not even named outside
/// the tests.
#[test]
fn a_device_is_not_asked_for_its_serial_number() {
    for forbidden in ["SERIAL_NUMBER", "SYSTEM_ID"] {
        assert!(!device_source().contains(forbidden), "{forbidden}");
    }
}

/// The source of the device module without its tests, which talk to a fake.
fn device_source() -> &'static str {
    let end = DEVICE_SOURCE
        .find("#[cfg(test)]")
        .expect("device.rs has a test module");
    &DEVICE_SOURCE[..end]
}

#[test]
fn device_writes_only_to_the_control_point() {
    let source = device_source();
    assert_eq!(
        source.matches(".write(").count(),
        1,
        "src/device.rs must write in exactly one place"
    );
    let write = source.find(".write(").unwrap();
    let function = source[..write]
        .rfind("async fn ")
        .map(|start| &source[start..write])
        .unwrap();
    assert!(
        function.starts_with("async fn write_control_point("),
        "the one write must be in write_control_point"
    );
    assert!(
        function.contains("ch::FITNESS_MACHINE_CONTROL_POINT"),
        "write_control_point must look up the Fitness Machine Control Point"
    );
    for forbidden in ["write_descriptor", "WithoutResponse"] {
        assert!(
            !source.contains(forbidden),
            "src/device.rs must not contain `{forbidden}`"
        );
    }
}
