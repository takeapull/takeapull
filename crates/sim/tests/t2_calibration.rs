//! The simulated trainer against a real one: a step test on a Cycplus T2
//! (`fixtures/t2-erg-steps.jsonl`: 100, 150, 200, 150 and 100 W for 30 s
//! each, with the control point writes and Indoor Bike Data at 2 Hz, one
//! JSON line `{t_ms, device, op, uuid, hex}` per value on the air) and the
//! same test on the simulator, judged the same way.

use std::time::Duration;

use takeapull_core::device::{Command, DeviceEvent, Status};
use takeapull_sim::{Output, SimConfig, SimDevice, World};

const CAPTURE: &str = include_str!("fixtures/t2-erg-steps.jsonl");
const CONTROL_POINT: &str = "00002ad9-0000-1000-8000-00805f9b34fb";
const INDOOR_BIKE_DATA: &str = "00002ad2-0000-1000-8000-00805f9b34fb";
const STEPS: [u16; 5] = [100, 150, 200, 150, 100];
const HOLD_S: f64 = 30.0;

/// A power reading and when it came, in seconds.
type Trace = Vec<(f64, f64)>;

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// Power readings and the times of the Set Target Power writes.
fn fixture() -> (Trace, Vec<(f64, u16)>) {
    let mut trace = Vec::new();
    let mut targets = Vec::new();
    for line in CAPTURE.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let t = v["t_ms"].as_f64().unwrap() / 1000.0;
        let bytes = hex(v["hex"].as_str().unwrap());
        match (v["op"].as_str().unwrap(), v["uuid"].as_str().unwrap()) {
            ("write", CONTROL_POINT) if bytes[0] == 0x05 => {
                targets.push((t, u16::from_le_bytes([bytes[1], bytes[2]])));
            }
            ("notify", INDOOR_BIKE_DATA) => {
                // Flags 0x0044: speed, cadence, then power.
                assert_eq!(&bytes[..2], [0x44, 0x00], "{line}");
                let power = i16::from_le_bytes([bytes[6], bytes[7]]);
                trace.push((t, f64::from(power)));
            }
            _ => {}
        }
    }
    (trace, targets)
}

/// The same step test on the simulator: control first, then each target in
/// turn.
fn simulated(seed: u64) -> (Trace, Vec<(f64, u16)>) {
    let mut world = World::new(SimConfig {
        seed,
        ..SimConfig::default()
    });
    world.open(Duration::ZERO, SimDevice::Trainer);
    world.command(Duration::ZERO, SimDevice::Trainer, Command::Start);
    let mut trace = Vec::new();
    let mut targets = Vec::new();
    let mut in_control = None;
    let mut t = 0.0;
    while t < 3.0 + HOLD_S * STEPS.len() as f64 {
        t += 0.1;
        let now = Duration::from_secs_f64(t);
        let mut out = world.advance(now);
        if in_control.is_none()
            && out.contains(&Output::Trainer(DeviceEvent::Status(Status::InControl)))
        {
            in_control = Some(t);
        }
        if let Some(start) = in_control {
            let k = ((t - start) / HOLD_S).floor() as usize;
            if k < STEPS.len() && targets.len() == k {
                targets.push((t, STEPS[k]));
                let watts = STEPS[k];
                out.extend(world.command(
                    now,
                    SimDevice::Trainer,
                    Command::SetTargetPower { watts },
                ));
            }
        }
        for o in out {
            if let Output::Trainer(DeviceEvent::Reading(r)) = o {
                trace.push((t, f64::from(r.power_w.unwrap())));
            }
        }
    }
    (trace, targets)
}

#[derive(Debug)]
struct StepStats {
    target: f64,
    /// From 10 s into the step to its end.
    late_mean: f64,
    late_sd: f64,
    /// Of the 3-second average, over the same span.
    late_sd_3s: f64,
    /// When the 3-second average first crossed half way from the previous
    /// target, in seconds from the write.
    half_s: Option<f64>,
    /// When the 3-second average first came within ±5 % (at least ±5 W).
    in_band_s: Option<f64>,
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

fn sd(v: &[f64]) -> f64 {
    let m = mean(v);
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}

fn analyse(trace: &Trace, targets: &[(f64, u16)]) -> Vec<StepStats> {
    let avg_3s = |t: f64| {
        let w: Vec<f64> = trace
            .iter()
            .filter(|(u, _)| *u > t - 3.0 && *u <= t)
            .map(|(_, p)| *p)
            .collect();
        mean(&w)
    };
    targets
        .iter()
        .enumerate()
        .map(|(i, &(start, target))| {
            let end = targets.get(i + 1).map_or(start + HOLD_S, |(t, _)| *t);
            let target = f64::from(target);
            let step: Vec<(f64, f64)> = trace
                .iter()
                .copied()
                .filter(|(t, _)| *t >= start && *t < end)
                .collect();
            let late: Vec<f64> = step
                .iter()
                .filter(|(t, _)| *t >= start + 10.0)
                .map(|(_, p)| *p)
                .collect();
            let late_3s: Vec<f64> = step
                .iter()
                .filter(|(t, _)| *t >= start + 10.0)
                .map(|(t, _)| avg_3s(*t))
                .collect();
            let band = (target * 0.05).max(5.0);
            let previous = i.checked_sub(1).map(|j| f64::from(targets[j].1));
            let mut half_s = None;
            let mut in_band_s = None;
            for &(t, _) in &step {
                let a = avg_3s(t);
                if in_band_s.is_none() && (a - target).abs() <= band {
                    in_band_s = Some(t - start);
                }
                if let Some(prev) = previous
                    && half_s.is_none()
                    && (a - prev) * (target - prev) > 0.0
                    && (a - prev).abs() >= (target - prev).abs() / 2.0
                {
                    half_s = Some(t - start);
                }
            }
            StepStats {
                target,
                late_mean: mean(&late),
                late_sd: sd(&late),
                late_sd_3s: sd(&late_3s),
                half_s,
                in_band_s,
            }
        })
        .collect()
}

/// Root mean square of one statistic over the steps.
fn pooled(stats: &[StepStats], f: impl Fn(&StepStats) -> f64) -> f64 {
    (stats.iter().map(|s| f(s).powi(2)).sum::<f64>() / stats.len() as f64).sqrt()
}

#[test]
fn simulator_steps_like_the_t2() {
    let (trace, targets) = fixture();
    assert_eq!(
        targets.iter().map(|(_, w)| *w).collect::<Vec<_>>(),
        STEPS,
        "the capture is the step test"
    );
    let real = analyse(&trace, &targets);
    for seed in [1, 2, 3] {
        let (trace, targets) = simulated(seed);
        let sim = analyse(&trace, &targets);
        assert_eq!(sim.len(), real.len());
        for (s, r) in sim.iter().zip(&real) {
            assert!((s.late_mean - s.target).abs() <= 5.0, "seed {seed}: {s:?}");
            assert!(
                (s.late_mean - r.late_mean).abs() <= 12.0,
                "seed {seed}: {s:?} against {r:?}"
            );
        }
        // Scatter of raw power and of the 3-second average, over all steps.
        let raw = pooled(&sim, |s| s.late_sd) / pooled(&real, |s| s.late_sd);
        assert!(
            (0.75..=1.33).contains(&raw),
            "seed {seed}: raw sd ratio {raw}"
        );
        let smooth = pooled(&sim, |s| s.late_sd_3s) / pooled(&real, |s| s.late_sd_3s);
        assert!(
            (0.5..=2.0).contains(&smooth),
            "seed {seed}: 3 s sd ratio {smooth}"
        );
        // Response to each change of target. The first step is left out:
        // in the capture the rider was still spinning up.
        for (s, r) in sim.iter().zip(&real).skip(1) {
            let (sh, rh) = (s.half_s.unwrap(), r.half_s.unwrap());
            assert!(
                (sh - rh).abs() <= 1.5,
                "seed {seed}: half way {sh} s, T2 {rh} s"
            );
            let (sb, rb) = (s.in_band_s.unwrap(), r.in_band_s.unwrap());
            assert!(
                (sb - rb).abs() <= 2.0,
                "seed {seed}: in band {sb} s, T2 {rb} s"
            );
        }
    }
}

#[test]
fn capture_has_only_timing_and_bytes() {
    for line in CAPTURE.lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        let mut keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["device", "hex", "op", "t_ms", "uuid"], "{line}");
        // Nothing of the rider's body: the strap of that day was left out.
        assert_eq!(value["device"], "trainer", "{line}");
    }
}
