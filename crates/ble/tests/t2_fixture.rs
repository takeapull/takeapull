//! Decoders against a real capture: 60 s of notifications from a Cycplus T2
//! while pedalling, without control (`fixtures/t2-pedal-60s.jsonl`, one
//! JSON line `{t_ms, uuid, hex}` per notification).

use std::collections::BTreeMap;

use takeapull_ble::decode::{self, Notification};
use takeapull_ble::gatt::{self, characteristic as ch};
use takeapull_ble::readings::{PowerSource, TrainerReadings};
use uuid::Uuid;

const CAPTURE: &str = include_str!("fixtures/t2-pedal-60s.jsonl");

struct Packet {
    t_ms: u64,
    characteristic: u16,
    data: Vec<u8>,
}

fn packets() -> Vec<Packet> {
    CAPTURE
        .lines()
        .map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).expect(line);
            let uuid = Uuid::parse_str(value["uuid"].as_str().expect(line)).expect(line);
            Packet {
                t_ms: value["t_ms"].as_u64().expect(line),
                characteristic: gatt::short(&uuid).expect(line),
                data: hex(value["hex"].as_str().expect(line)),
            }
        })
        .collect()
}

fn hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "{text}");
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect(text))
        .collect()
}

fn decoded(packet: &Packet) -> Notification {
    decode::decode_notification(packet.characteristic, &packet.data)
        .unwrap_or_else(|| panic!("no decoder for {:#06X}", packet.characteristic))
        .unwrap_or_else(|err| panic!("t_ms {}: {err}", packet.t_ms))
}

#[test]
fn capture_has_only_timing_uuid_and_bytes() {
    for line in CAPTURE.lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["hex", "t_ms", "uuid"], "{line}");
    }
}

#[test]
fn every_packet_decodes() {
    let packets = packets();
    assert_eq!(packets.len(), 360);
    let mut count: BTreeMap<u16, usize> = BTreeMap::new();
    for packet in &packets {
        decoded(packet);
        *count.entry(packet.characteristic).or_default() += 1;
    }
    // About 2 Hz each, for 60 s.
    assert_eq!(
        count,
        BTreeMap::from([
            (ch::CSC_MEASUREMENT, 120),
            (ch::CYCLING_POWER_MEASUREMENT, 120),
            (ch::INDOOR_BIKE_DATA, 120),
        ])
    );
}

#[test]
fn values_are_plausible() {
    for packet in packets() {
        match decoded(&packet) {
            Notification::IndoorBikeData(d) => {
                let power = d.power_w.expect("power");
                assert!((0..=500).contains(&power), "power {power}");
                let cadence = d.cadence_rpm.expect("cadence");
                assert!((0.0..=150.0).contains(&cadence), "cadence {cadence}");
                let speed = d.speed_kmh.expect("speed");
                assert!((0.0..=60.0).contains(&speed), "speed {speed}");
            }
            Notification::CyclingPowerMeasurement(m) => {
                assert!((0..=500).contains(&m.power_w), "power {}", m.power_w);
                assert_eq!(m.crank, None, "the T2 sends no crank data here");
            }
            Notification::CscMeasurement(m) => {
                assert!(m.wheel.is_some() && m.crank.is_some());
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn csc_counters_only_move_forward() {
    let mut last: Option<(decode::WheelRevolutions, decode::CrankRevolutions)> = None;
    for packet in packets() {
        let Notification::CscMeasurement(m) = decoded(&packet) else {
            continue;
        };
        let (wheel, crank) = (m.wheel.unwrap(), m.crank.unwrap());
        if let Some((w0, c0)) = last {
            // At most a few revolutions per half second.
            assert!(wheel.revolutions.wrapping_sub(w0.revolutions) <= 20);
            assert!(crank.revolutions.wrapping_sub(c0.revolutions) <= 3);
        }
        last = Some((wheel, crank));
    }
}

/// The T2 sends Indoor Bike Data, then Cycling Power Measurement a few
/// milliseconds later, at each update.
#[test]
fn ftms_and_cycling_power_report_the_same_power() {
    let mut last_ftms: Option<(u64, i16)> = None;
    let mut pairs = 0;
    for packet in packets() {
        match decoded(&packet) {
            Notification::IndoorBikeData(d) => last_ftms = Some((packet.t_ms, d.power_w.unwrap())),
            Notification::CyclingPowerMeasurement(m) => {
                let (t_ms, ftms) = last_ftms.take().expect("Indoor Bike Data first");
                assert!(packet.t_ms - t_ms <= 100, "t_ms {t_ms} and {}", packet.t_ms);
                assert_eq!(ftms, m.power_w, "t_ms {t_ms}");
                pairs += 1;
            }
            _ => {}
        }
    }
    assert_eq!(pairs, 120);
}

#[test]
fn readings_from_either_source_agree_on_power() {
    let mut ftms = TrainerReadings::new(PowerSource::IndoorBikeData);
    let mut cycling_power = TrainerReadings::new(PowerSource::CyclingPower);
    let mut from_ftms = Vec::new();
    let mut from_cycling_power = Vec::new();
    let mut csc_cadence = Vec::new();
    for packet in packets() {
        if let Some(r) = ftms.reading(packet.characteristic, &packet.data) {
            assert!(r.cadence_rpm.is_some() && r.speed_kph.is_some());
            from_ftms.push(r.power_w.unwrap());
        }
        if let Some(r) = cycling_power.reading(packet.characteristic, &packet.data) {
            match r.power_w {
                Some(power) => from_cycling_power.push(power),
                None => csc_cadence.push(r.cadence_rpm.unwrap()),
            }
        }
    }
    assert_eq!(from_ftms.len(), 120);
    assert_eq!(from_ftms, from_cycling_power);
    // Without crank data in Cycling Power, cadence comes from CSC.
    assert!(csc_cadence.len() > 60, "{}", csc_cadence.len());
    for rpm in csc_cadence {
        assert!((0.0..=150.0).contains(&rpm), "cadence {rpm}");
    }
}
