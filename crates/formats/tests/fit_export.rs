//! FIT export, checked by decoding every file with `fitparser`, an
//! independent decoder that also verifies the header and file CRCs.
//!
//! All rides here are synthetic. `sample_ride.fit` in `tests/fixtures` is
//! written from [`sample_ride`]; run the tests with `TAKEAPULL_BLESS=1`
//! to write it again after a change to the encoder.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use fitparser::de::{FitObject, FitStreamProcessor};
use fitparser::profile::MesgNum;
use fitparser::{ErrorKind, FitDataRecord, Value};
use takeapull_core::session::RrRow;
use takeapull_formats::fit::{
    EncodeError, Lap, PRODUCT_ID, PRODUCT_NAME, Pause, Record, Ride, encode,
};

/// 2026-12-01T17:30:00Z.
const START_UNIX_S: u64 = 1_796_146_200;

// ---- decoding helpers ------------------------------------------------------

fn decode(bytes: &[u8]) -> Vec<FitDataRecord> {
    fitparser::from_bytes(bytes).unwrap_or_else(|e| panic!("fitparser rejects the file: {e}"))
}

fn of_kind(messages: &[FitDataRecord], kind: MesgNum) -> Vec<&FitDataRecord> {
    messages.iter().filter(|m| m.kind() == kind).collect()
}

fn one(messages: &[FitDataRecord], kind: MesgNum) -> &FitDataRecord {
    let found = of_kind(messages, kind);
    assert_eq!(found.len(), 1, "expected one {kind:?}");
    found[0]
}

fn get<'a>(m: &'a FitDataRecord, name: &str) -> Option<&'a Value> {
    m.fields()
        .iter()
        .find(|f| f.name() == name)
        .map(|f| f.value())
}

fn opt_num(m: &FitDataRecord, name: &str) -> Option<f64> {
    get(m, name).map(|v| match v {
        Value::UInt8(v) => f64::from(*v),
        Value::UInt16(v) => f64::from(*v),
        Value::UInt32(v) => f64::from(*v),
        Value::SInt64(v) => *v as f64,
        Value::Float64(v) => *v,
        other => panic!("{name}: not a number: {other:?}"),
    })
}

fn num(m: &FitDataRecord, name: &str) -> f64 {
    opt_num(m, name).unwrap_or_else(|| panic!("{:?} has no {name}", m.kind()))
}

/// Whole units: counts, watts, bpm, rpm, joules.
fn int(m: &FitDataRecord, name: &str) -> u64 {
    let v = num(m, name);
    assert_eq!(v.fract(), 0.0, "{name} = {v}");
    v as u64
}

fn opt_int(m: &FitDataRecord, name: &str) -> Option<u64> {
    opt_num(m, name).map(|v| v as u64)
}

/// Seconds, from FIT's milliseconds.
fn secs(m: &FitDataRecord, name: &str) -> f64 {
    num(m, name)
}

/// Unix seconds.
fn time(m: &FitDataRecord, name: &str) -> u64 {
    match get(m, name) {
        Some(Value::Timestamp(t)) => u64::try_from(t.timestamp()).unwrap(),
        other => panic!("{name}: not a time: {other:?}"),
    }
}

fn text<'a>(m: &'a FitDataRecord, name: &str) -> &'a str {
    match get(m, name) {
        Some(Value::String(s)) => s,
        other => panic!("{name}: not text: {other:?}"),
    }
}

/// Header, number of definition messages and stored CRC, read with
/// fitparser's stream decoder, which checks both CRCs.
fn layout(bytes: &[u8]) -> (fitparser::de::FitFileHeader, usize, u16) {
    let mut decoder = FitStreamProcessor::new();
    let mut rest = bytes;
    let mut header = None;
    let mut definitions = 0;
    let mut crc = None;
    while !rest.is_empty() {
        let (next, object) = decoder.deserialize_next(rest).unwrap();
        match object {
            FitObject::Header(h) => header = Some(h),
            FitObject::DefinitionMessage(_) => definitions += 1,
            FitObject::DataMessage(_) => {}
            FitObject::Crc(c) => crc = Some(c),
        }
        rest = next;
    }
    (header.unwrap(), definitions, crc.unwrap())
}

// ---- synthetic rides -------------------------------------------------------

/// A small deterministic generator, so rides and the fixture never change.
struct Noise(u64);

impl Noise {
    fn next(&mut self, amplitude: i32) -> i32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let span = (2 * amplitude + 1) as u64;
        ((self.0 >> 33) % span) as i32 - amplitude
    }
}

/// A ride of one lap per step, each step `(duration_s, target_w)`. Power
/// follows the target with noise, heart rate follows power with a lag,
/// cadence wanders around 90 rpm, speed rises with power.
fn steps_ride(steps: &[(u32, u16)], seed: u64) -> Ride {
    let mut noise = Noise(seed);
    let mut laps = Vec::new();
    let mut records = Vec::new();
    let mut t_s = 0;
    let mut hr = 95i32;
    for &(duration_s, target_w) in steps {
        laps.push(Lap {
            start_s: t_s,
            duration_s,
        });
        for _ in 0..duration_s {
            let power = (i32::from(target_w) + noise.next(12)).max(0) as u16;
            let hr_target = 60 + i32::from(power) * 45 / 100;
            hr += (hr_target - hr) / 15 + noise.next(1);
            records.push(Record {
                t_s,
                power_w: Some(power),
                hr_bpm: Some(hr as u8),
                cadence_rpm: Some((90 + noise.next(4)) as u8),
                speed_kph: Some(18.0 + f64::from(power) / 20.0),
            });
            t_s += 1;
        }
    }
    Ride {
        simulated: false,
        start: UNIX_EPOCH + Duration::from_secs(START_UNIX_S),
        records,
        laps,
        pauses: Vec::new(),
        rr: Vec::new(),
    }
}

/// The 60-minute ride: 10 min warm-up, 4 × (7 min hard, 3 min easy),
/// 10 min cool-down. Ten laps.
fn sixty_minutes() -> Ride {
    let mut steps = vec![(600, 150)];
    for _ in 0..4 {
        steps.extend([(420, 280), (180, 140)]);
    }
    steps.push((600, 130));
    steps_ride(&steps, 7)
}

/// What the sample fixture holds: 40 minutes with a ramp warm-up,
/// 3 × (5 min hard, 3 min easy), a cool-down, a 60-second pause in the
/// second recovery, during which the trainer reports zeros, and a
/// 12-second heart-rate dropout in the third effort.
fn sample_ride() -> Ride {
    let mut steps = vec![(240, 120), (240, 170)];
    for _ in 0..3 {
        steps.extend([(300, 260), (180, 140)]);
    }
    steps.push((480, 130));
    let mut ride = steps_ride(&steps, 2026);
    let pause = Pause {
        start_s: 1300,
        duration_s: 60,
    };
    for r in &mut ride.records {
        let t = r.t_s;
        if (pause.start_s..pause.start_s + pause.duration_s).contains(&t) {
            r.power_w = Some(0);
            r.cadence_rpm = Some(0);
            r.speed_kph = Some(0.0);
        }
        if (1600..1612).contains(&t) {
            r.hr_bpm = None;
        }
    }
    ride.pauses.push(pause);
    ride
}

// ---- expected values, from the input ---------------------------------------

fn start() -> u64 {
    START_UNIX_S
}

fn paused(ride: &Ride, t_s: u32) -> bool {
    ride.pauses
        .iter()
        .any(|p| (p.start_s..p.start_s + p.duration_s).contains(&t_s))
}

/// The records the file should hold: every row outside a pause.
fn riding(ride: &Ride) -> Vec<Record> {
    ride.records
        .iter()
        .filter(|r| !paused(ride, r.t_s))
        .copied()
        .collect()
}

fn paused_seconds(ride: &Ride, from: u32, to: u32) -> u32 {
    (from..to).filter(|&t| paused(ride, t)).count() as u32
}

/// Rounded mean, maximum and sum of the values present.
fn stats(values: impl Iterator<Item = Option<u32>>) -> (Option<u64>, Option<u64>, u64) {
    let values: Vec<u64> = values.flatten().map(u64::from).collect();
    if values.is_empty() {
        return (None, None, 0);
    }
    let sum: u64 = values.iter().sum();
    let n = values.len() as u64;
    let avg = (sum as f64 / n as f64).round() as u64;
    (Some(avg), values.iter().max().copied(), sum)
}

/// Checks the averages, maxima and work of a lap or session against the
/// records it covers.
fn check_summary(m: &FitDataRecord, records: &[Record]) {
    let (avg, max, work) = stats(records.iter().map(|r| r.power_w.map(u32::from)));
    assert_eq!(opt_int(m, "avg_power"), avg);
    assert_eq!(opt_int(m, "max_power"), max);
    if avg.is_some() {
        assert_eq!(int(m, "total_work"), work);
    }
    let (avg, max, _) = stats(records.iter().map(|r| r.hr_bpm.map(u32::from)));
    assert_eq!(opt_int(m, "avg_heart_rate"), avg);
    assert_eq!(opt_int(m, "max_heart_rate"), max);
    let (avg, max, _) = stats(records.iter().map(|r| r.cadence_rpm.map(u32::from)));
    assert_eq!(opt_int(m, "avg_cadence"), avg);
    assert_eq!(opt_int(m, "max_cadence"), max);
    let speeds: Vec<f64> = records.iter().filter_map(|r| r.speed_kph).collect();
    if speeds.is_empty() {
        assert_eq!(get(m, "enhanced_avg_speed"), None);
    } else {
        let avg = speeds.iter().sum::<f64>() / speeds.len() as f64 / 3.6;
        let max = speeds.iter().copied().fold(0.0, f64::max) / 3.6;
        assert!((num(m, "enhanced_avg_speed") - avg).abs() < 0.001);
        assert!((num(m, "enhanced_max_speed") - max).abs() < 0.001);
    }
}

#[test]
fn a_simulated_ride_says_so_in_the_file() {
    let own = sixty_minutes();
    let simulated = Ride {
        simulated: true,
        ..own.clone()
    };
    let product = |ride: &Ride| {
        let messages = decode(&encode(ride).unwrap());
        let file_id = one(&messages, MesgNum::FileId);
        let name = text(file_id, "product_name").to_string();
        (int(file_id, "product"), name)
    };
    assert_eq!(product(&own), (0x5450, "Take a Pull".to_string()));
    let marked = (0x5453, "Take a Pull simulator".to_string());
    assert_eq!(product(&simulated), marked);
}

/// Checks a whole file against its ride: counts, records, laps, session,
/// activity and the consistency of their totals.
fn check_ride(ride: &Ride, bytes: &[u8]) -> Vec<FitDataRecord> {
    let messages = decode(bytes);
    let end_s = ride.laps.last().map(|l| l.start_s + l.duration_s).unwrap();
    let paused_total = paused_seconds(ride, 0, end_s);
    let expected_records = riding(ride);

    // file_id
    let file_id = one(&messages, MesgNum::FileId);
    assert_eq!(text(file_id, "type"), "activity");
    assert_eq!(text(file_id, "manufacturer"), "development");
    assert_eq!(int(file_id, "product"), u64::from(PRODUCT_ID));
    assert_eq!(text(file_id, "product_name"), PRODUCT_NAME);
    assert_eq!(time(file_id, "time_created"), start());
    assert_eq!(get(file_id, "serial_number"), None);
    assert_eq!(messages[0].kind(), MesgNum::FileId);

    // records
    let records = of_kind(&messages, MesgNum::Record);
    assert_eq!(records.len(), expected_records.len());
    let mut distance = 0.0;
    for (m, r) in records.iter().zip(&expected_records) {
        assert_eq!(time(m, "timestamp"), start() + u64::from(r.t_s));
        assert_eq!(opt_int(m, "power"), r.power_w.map(u64::from));
        assert_eq!(opt_int(m, "heart_rate"), r.hr_bpm.map(u64::from));
        assert_eq!(opt_int(m, "cadence"), r.cadence_rpm.map(u64::from));
        match r.speed_kph {
            Some(kph) => assert!((num(m, "enhanced_speed") - kph / 3.6).abs() <= 0.0005),
            None => assert_eq!(get(m, "enhanced_speed"), None),
        }
        if let Some(d) = opt_num(m, "distance") {
            assert!(d >= distance, "distance goes back at {}", r.t_s);
            distance = d;
        }
    }

    // laps
    let laps = of_kind(&messages, MesgNum::Lap);
    let kept: Vec<&Lap> = ride.laps.iter().filter(|l| l.duration_s > 0).collect();
    assert_eq!(laps.len(), kept.len());
    for (index, (m, lap)) in laps.iter().zip(&kept).enumerate() {
        let lap_end = lap.start_s + lap.duration_s;
        assert_eq!(int(m, "message_index"), index as u64);
        assert_eq!(text(m, "event"), "lap");
        assert_eq!(text(m, "event_type"), "stop");
        assert_eq!(time(m, "start_time"), start() + u64::from(lap.start_s));
        assert_eq!(time(m, "timestamp"), start() + u64::from(lap_end));
        assert_eq!(secs(m, "total_elapsed_time"), f64::from(lap.duration_s));
        let paused = paused_seconds(ride, lap.start_s, lap_end);
        assert_eq!(
            secs(m, "total_timer_time"),
            f64::from(lap.duration_s - paused)
        );
        assert_eq!(text(m, "sport"), "cycling");
        assert_eq!(text(m, "sub_sport"), "indoor_cycling");
        let inside: Vec<Record> = expected_records
            .iter()
            .filter(|r| (lap.start_s..lap_end).contains(&r.t_s))
            .copied()
            .collect();
        check_summary(m, &inside);
    }

    // session
    let session = one(&messages, MesgNum::Session);
    assert_eq!(text(session, "sport"), "cycling");
    assert_eq!(text(session, "sub_sport"), "indoor_cycling");
    assert_eq!(time(session, "start_time"), start());
    assert_eq!(time(session, "timestamp"), start() + u64::from(end_s));
    assert_eq!(int(session, "num_laps"), laps.len() as u64);
    assert_eq!(int(session, "first_lap_index"), 0);
    assert_eq!(secs(session, "total_elapsed_time"), f64::from(end_s));
    assert_eq!(
        secs(session, "total_timer_time"),
        f64::from(end_s - paused_total)
    );
    check_summary(session, &expected_records);

    // totals agree between laps, session and records
    let lap_sum = |name: &str| laps.iter().map(|l| num(l, name)).sum::<f64>();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    assert!(close(
        lap_sum("total_elapsed_time"),
        num(session, "total_elapsed_time")
    ));
    assert!(close(
        lap_sum("total_timer_time"),
        num(session, "total_timer_time")
    ));
    if get(session, "total_work").is_some() {
        let record_work: u64 = records.iter().filter_map(|r| opt_int(r, "power")).sum();
        assert!(close(lap_sum("total_work"), num(session, "total_work")));
        assert_eq!(int(session, "total_work"), record_work);
    }
    if get(session, "total_distance").is_some() {
        assert!(close(
            lap_sum("total_distance"),
            num(session, "total_distance")
        ));
        assert!(close(distance, num(session, "total_distance")));
        let exact: f64 = expected_records
            .iter()
            .filter_map(|r| r.speed_kph)
            .sum::<f64>()
            / 3.6;
        assert!((distance - exact).abs() < 0.0005 * records.len() as f64 + 0.01);
    }
    for name in [
        "max_power",
        "max_heart_rate",
        "max_cadence",
        "enhanced_max_speed",
    ] {
        let lap_max = laps
            .iter()
            .filter_map(|l| opt_num(l, name))
            .reduce(f64::max);
        assert_eq!(lap_max, opt_num(session, name), "{name}");
    }

    // activity
    let activity = one(&messages, MesgNum::Activity);
    assert_eq!(time(activity, "timestamp"), start() + u64::from(end_s));
    assert_eq!(
        secs(activity, "total_timer_time"),
        num(session, "total_timer_time")
    );
    assert_eq!(int(activity, "num_sessions"), 1);
    assert_eq!(text(activity, "type"), "manual");
    assert_eq!(text(activity, "event"), "activity");
    assert_eq!(text(activity, "event_type"), "stop");

    // nothing else, and summaries after the records
    let summarised = 1 + records.len() + laps.len() + 2;
    let events = of_kind(&messages, MesgNum::Event).len();
    assert_eq!(messages.len(), summarised + events);
    let last_record = messages
        .iter()
        .rposition(|m| m.kind() == MesgNum::Record)
        .unwrap_or(0);
    let first_lap = messages
        .iter()
        .position(|m| m.kind() == MesgNum::Lap)
        .unwrap();
    assert!(last_record < first_lap);
    assert_eq!(messages.last().unwrap().kind(), MesgNum::Activity);

    messages
}

/// Timer events as (event type, seconds from start).
fn timer_events(messages: &[FitDataRecord]) -> Vec<(String, u64)> {
    of_kind(messages, MesgNum::Event)
        .iter()
        .map(|m| {
            assert_eq!(text(m, "event"), "timer");
            (
                text(m, "event_type").to_owned(),
                time(m, "timestamp") - start(),
            )
        })
        .collect()
}

fn ev(kind: &str, t: u64) -> (String, u64) {
    (kind.to_owned(), t)
}

// ---- tests -----------------------------------------------------------------

#[test]
fn sixty_minute_ride_with_laps() {
    let ride = sixty_minutes();
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);

    assert_eq!(of_kind(&messages, MesgNum::Record).len(), 3600);
    assert_eq!(of_kind(&messages, MesgNum::Lap).len(), 10);
    assert_eq!(
        timer_events(&messages),
        [ev("start", 0), ev("stop_all", 3600)]
    );
    let session = one(&messages, MesgNum::Session);
    assert_eq!(secs(session, "total_elapsed_time"), 3600.0);
    assert_eq!(secs(session, "total_timer_time"), 3600.0);
    // Every second carries every reading.
    for m in of_kind(&messages, MesgNum::Record) {
        for name in [
            "power",
            "heart_rate",
            "cadence",
            "enhanced_speed",
            "distance",
        ] {
            assert!(get(m, name).is_some(), "{name}");
        }
    }
}

#[test]
fn file_header_and_crc() {
    let ride = sixty_minutes();
    let bytes = encode(&ride).unwrap();
    let (header, definitions, crc) = layout(&bytes);
    assert_eq!(header.header_size(), 14);
    assert_eq!(header.data_size() as usize, bytes.len() - 16);
    assert_eq!(header.protocol_ver_enc(), 1.0);
    assert!(header.crc().is_some_and(|c| c != 0));
    assert_eq!(&bytes[8..12], b".FIT");
    assert_eq!(crc.to_le_bytes(), bytes[bytes.len() - 2..]);
    // file_id, event, record, lap, session, activity: one layout each.
    assert_eq!(definitions, 6);

    // A changed byte anywhere is caught by a CRC.
    for at in [5, 20, bytes.len() / 2, bytes.len() - 3] {
        let mut broken = bytes.clone();
        broken[at] ^= 0x01;
        let err = fitparser::from_bytes(&broken).unwrap_err();
        assert!(
            matches!(*err, ErrorKind::InvalidCrc(..)),
            "byte {at}: {err}"
        );
    }
}

#[test]
fn ride_with_pauses() {
    // Three laps of 400 s. One pause inside the second lap, one across
    // the boundary of the second and third.
    let mut ride = steps_ride(&[(400, 180), (400, 240), (400, 160)], 11);
    ride.pauses = vec![
        Pause {
            start_s: 500,
            duration_s: 90,
        },
        Pause {
            start_s: 780,
            duration_s: 40,
        },
    ];
    // The recorder keeps writing rows while paused; zeros here would pull
    // the averages down if they were counted.
    let pauses = ride.clone();
    for r in &mut ride.records {
        if paused(&pauses, r.t_s) {
            *r = Record {
                t_s: r.t_s,
                power_w: Some(0),
                hr_bpm: Some(90),
                cadence_rpm: Some(0),
                speed_kph: Some(0.0),
            };
        }
    }
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);

    assert_eq!(of_kind(&messages, MesgNum::Record).len(), 1200 - 130);
    for m in of_kind(&messages, MesgNum::Record) {
        let t = (time(m, "timestamp") - start()) as u32;
        assert!(!paused(&ride, t), "record at {t} s is inside a pause");
        assert!(int(m, "power") > 0);
    }
    assert_eq!(
        timer_events(&messages),
        [
            ev("start", 0),
            ev("stop_all", 500),
            ev("start", 590),
            ev("stop_all", 780),
            ev("start", 820),
            ev("stop_all", 1200),
        ]
    );
    // The events sit between the records around them.
    let stop = messages
        .iter()
        .position(|m| m.kind() == MesgNum::Event && time(m, "timestamp") == start() + 500)
        .unwrap();
    let around: Vec<(MesgNum, u64)> = messages[stop - 1..stop + 3]
        .iter()
        .map(|m| (m.kind(), time(m, "timestamp") - start()))
        .collect();
    assert_eq!(
        around,
        [
            (MesgNum::Record, 499),
            (MesgNum::Event, 500),
            (MesgNum::Event, 590),
            (MesgNum::Record, 590),
        ]
    );

    let laps = of_kind(&messages, MesgNum::Lap);
    let timer: Vec<f64> = laps.iter().map(|l| secs(l, "total_timer_time")).collect();
    assert_eq!(timer, [400.0, 400.0 - 90.0 - 20.0, 400.0 - 20.0]);
    let elapsed: Vec<f64> = laps.iter().map(|l| secs(l, "total_elapsed_time")).collect();
    assert_eq!(elapsed, [400.0, 400.0, 400.0]);
    let session = one(&messages, MesgNum::Session);
    assert_eq!(secs(session, "total_elapsed_time"), 1200.0);
    assert_eq!(secs(session, "total_timer_time"), 1070.0);
}

#[test]
fn ride_ending_paused() {
    let mut ride = steps_ride(&[(300, 200), (300, 150)], 3);
    ride.pauses = vec![Pause {
        start_s: 540,
        duration_s: 60,
    }];
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    // The timer stops with the pause and does not start again.
    assert_eq!(
        timer_events(&messages),
        [ev("start", 0), ev("stop_all", 540)]
    );
    let session = one(&messages, MesgNum::Session);
    assert_eq!(secs(session, "total_elapsed_time"), 600.0);
    assert_eq!(secs(session, "total_timer_time"), 540.0);
}

#[test]
fn missing_heart_rate() {
    let mut ride = sixty_minutes();
    for r in &mut ride.records {
        r.hr_bpm = None;
    }
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    for m in &messages {
        for name in ["heart_rate", "avg_heart_rate", "max_heart_rate"] {
            assert_eq!(get(m, name), None, "{:?} has {name}", m.kind());
        }
    }
    let session = one(&messages, MesgNum::Session);
    assert!(get(session, "avg_power").is_some());
    assert!(get(session, "avg_cadence").is_some());
}

#[test]
fn beat_to_beat_intervals_come_after_the_record_of_their_second() {
    let mut ride = steps_ride(&[(10, 200)], 5);
    ride.pauses.push(Pause {
        start_s: 4,
        duration_s: 2,
    });
    let row = |t_s, rr_1024: &[u16]| RrRow {
        t_s,
        rr_1024: rr_1024.to_vec(),
    };
    ride.rr = vec![
        row(1, &[512, 400]),
        // In the pause, and after the end.
        row(4, &[500]),
        row(8, &[1024, 1, 2, 3, 4, 5]),
        row(8, &[300]),
        row(12, &[300]),
    ];
    let messages = decode(&encode(&ride).unwrap());
    let mut found = Vec::new();
    let mut second = 0;
    for m in &messages {
        match m.kind() {
            MesgNum::Record => second = time(m, "timestamp") - start(),
            MesgNum::Hrv => {
                let Some(Value::Array(times)) = get(m, "time") else {
                    panic!("{m:?}")
                };
                // A place without a beat is not a number.
                let ms = times.iter().filter_map(|own| match own {
                    Value::Float64(own) if own.is_finite() => Some((own * 1000.0).round() as u16),
                    _ => None,
                });
                let times: Vec<_> = ms.collect();
                found.push((second, times));
            }
            _ => {}
        }
    }
    let ms: Vec<_> = found.iter().map(|own| (own.0, own.1.as_slice())).collect();
    assert_eq!(
        ms,
        [
            (1, &[500, 391][..]),
            (8, &[1000, 1, 2, 3, 4]),
            (8, &[5]),
            (8, &[293])
        ]
    );
    // And without them there is no such message.
    ride.rr.clear();
    let messages = decode(&encode(&ride).unwrap());
    assert!(of_kind(&messages, MesgNum::Hrv).is_empty());
}

#[test]
fn heart_rate_dropout_is_skipped_not_zero() {
    let mut ride = steps_ride(&[(120, 200)], 5);
    for r in &mut ride.records {
        r.hr_bpm = Some(if r.t_s < 60 { 120 } else { 140 });
        if (60..100).contains(&r.t_s) {
            r.hr_bpm = None;
        }
    }
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    let records = of_kind(&messages, MesgNum::Record);
    assert_eq!(get(records[70], "heart_rate"), None);
    assert!(get(records[70], "power").is_some());
    // 60 s at 120 and 20 s at 140: 125, not 83 as zeros would give.
    let session = one(&messages, MesgNum::Session);
    assert_eq!(int(session, "avg_heart_rate"), 125);
}

#[test]
fn power_only_ride_has_no_speed_or_distance() {
    let mut ride = steps_ride(&[(180, 200), (180, 220)], 9);
    for r in &mut ride.records {
        r.hr_bpm = None;
        r.cadence_rpm = None;
        r.speed_kph = None;
    }
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    for m in &messages {
        for name in [
            "enhanced_speed",
            "distance",
            "total_distance",
            "enhanced_avg_speed",
            "avg_cadence",
        ] {
            assert_eq!(get(m, name), None, "{:?} has {name}", m.kind());
        }
    }
    let record = of_kind(&messages, MesgNum::Record)[0];
    let names: Vec<&str> = record.fields().iter().map(|f| f.name()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn no_value_markers_are_read_as_missing() {
    let mut ride = steps_ride(&[(60, 200)], 1);
    ride.records[10].hr_bpm = Some(255);
    ride.records[11].cadence_rpm = Some(255);
    ride.records[12].power_w = Some(u16::MAX);
    ride.records[13].speed_kph = Some(f64::NAN);
    ride.records[14].speed_kph = Some(-3.0);
    ride.records[15].speed_kph = Some(300.0);
    let bytes = encode(&ride).unwrap();
    let messages = decode(&bytes);
    let records = of_kind(&messages, MesgNum::Record);
    assert_eq!(get(records[10], "heart_rate"), None);
    assert_eq!(get(records[11], "cadence"), None);
    assert_eq!(get(records[12], "power"), None);
    for record in &records[13..16] {
        assert_eq!(get(record, "enhanced_speed"), None);
    }
    let session = one(&messages, MesgNum::Session);
    assert!(int(session, "max_heart_rate") < 255);
    assert!(int(session, "max_power") < 1000);
}

#[test]
fn empty_laps_and_pauses_are_dropped_and_touching_pauses_joined() {
    let mut ride = steps_ride(&[(100, 200), (0, 300), (100, 150)], 4);
    ride.pauses = vec![
        Pause {
            start_s: 20,
            duration_s: 0,
        },
        Pause {
            start_s: 40,
            duration_s: 10,
        },
        Pause {
            start_s: 50,
            duration_s: 5,
        },
    ];
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    assert_eq!(of_kind(&messages, MesgNum::Lap).len(), 2);
    assert_eq!(
        timer_events(&messages),
        [
            ev("start", 0),
            ev("stop_all", 40),
            ev("start", 55),
            ev("stop_all", 200)
        ]
    );
}

#[test]
fn rows_may_be_missing() {
    // A clock gap: no row for seconds 30 to 39.
    let mut ride = steps_ride(&[(120, 200)], 6);
    ride.records.retain(|r| !(30..40).contains(&r.t_s));
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    assert_eq!(of_kind(&messages, MesgNum::Record).len(), 110);
    let session = one(&messages, MesgNum::Session);
    assert_eq!(secs(session, "total_timer_time"), 120.0);
}

#[test]
fn rides_that_cannot_be_written() {
    let base = steps_ride(&[(100, 200), (100, 200)], 8);
    let check = |change: &dyn Fn(&mut Ride), expected: EncodeError| {
        let mut ride = base.clone();
        change(&mut ride);
        assert_eq!(encode(&ride), Err(expected));
    };

    check(&|r| r.laps.clear(), EncodeError::NoLaps);
    check(
        &|r| {
            r.laps = vec![Lap {
                start_s: 0,
                duration_s: 0,
            }]
        },
        EncodeError::NoLaps,
    );
    check(
        &|r| r.laps[1].start_s = 101,
        EncodeError::LapGap {
            index: 1,
            start_s: 101,
            expected_s: 100,
        },
    );
    check(
        &|r| r.laps[0].start_s = 5,
        EncodeError::LapGap {
            index: 0,
            start_s: 5,
            expected_s: 0,
        },
    );
    check(
        &|r| r.records.swap(3, 4),
        EncodeError::RecordOrder { index: 4, t_s: 3 },
    );
    check(
        &|r| r.records[5].t_s = 4,
        EncodeError::RecordOrder { index: 5, t_s: 4 },
    );
    check(
        &|r| {
            r.records.push(Record {
                t_s: 200,
                ..Record::default()
            })
        },
        EncodeError::RecordAfterEnd {
            index: 200,
            t_s: 200,
            ride_end_s: 200,
        },
    );
    check(
        &|r| {
            r.pauses = vec![
                Pause {
                    start_s: 50,
                    duration_s: 20,
                },
                Pause {
                    start_s: 60,
                    duration_s: 20,
                },
            ]
        },
        EncodeError::PauseOrder {
            index: 1,
            start_s: 60,
        },
    );
    check(
        &|r| {
            r.pauses = vec![Pause {
                start_s: 190,
                duration_s: 20,
            }]
        },
        EncodeError::PauseAfterEnd {
            index: 0,
            end_s: 210,
            ride_end_s: 200,
        },
    );
    check(&|r| r.start = UNIX_EPOCH, EncodeError::TimeOutOfRange);
    check(
        &|r| r.start = UNIX_EPOCH + Duration::from_secs(5_000_000_000),
        EncodeError::TimeOutOfRange,
    );
    check(
        &|r| {
            r.laps = vec![Lap {
                start_s: 0,
                duration_s: 5_000_000,
            }]
        },
        EncodeError::TooLarge,
    );
}

#[test]
fn encoding_is_deterministic() {
    let ride = sample_ride();
    assert_eq!(encode(&ride).unwrap(), encode(&ride).unwrap());
}

#[test]
fn sample_fixture_is_current() {
    let ride = sample_ride();
    let bytes = encode(&ride).unwrap();
    let messages = check_ride(&ride, &bytes);
    assert_eq!(
        timer_events(&messages),
        [
            ev("start", 0),
            ev("stop_all", 1300),
            ev("start", 1360),
            ev("stop_all", 2400)
        ]
    );
    assert_eq!(of_kind(&messages, MesgNum::Lap).len(), 9);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample_ride.fit");
    if std::env::var_os("TAKEAPULL_BLESS").is_some() {
        std::fs::write(&path, &bytes).unwrap();
    }
    let stored = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; run with TAKEAPULL_BLESS=1", path.display()));
    assert!(
        stored == bytes,
        "{} is out of date; run with TAKEAPULL_BLESS=1",
        path.display()
    );
}
