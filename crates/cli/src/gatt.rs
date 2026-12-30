//! `takeapull gatt`: connect to one device, print what it offers, and
//! optionally listen to its notifications. Read-only.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use clap::Args;
use serde_json::{Value, json};
use takeapull_ble::decode::{
    self, CrankRevolutions, CscMeasurement, CyclingPowerMeasurement, FitnessMachineStatus,
    HeartRateMeasurement, IndoorBikeData, Notification, Reading,
};
use takeapull_ble::gatt::{self, characteristic as ch, service};
use takeapull_ble::probe::{Device, GattTable, Notified, ReadValue};
use tokio::time::Instant;
use uuid::Uuid;

use crate::output::{Output, OutputArgs, hex, note};

#[derive(Args)]
pub struct GattArgs {
    /// Device id as shown by `scan`, or part of the name of a fitness device.
    device: String,
    /// How long to look for the device, in seconds.
    #[arg(long, default_value_t = 10, value_name = "N")]
    scan_seconds: u64,
    /// After the report, print notifications for this many seconds.
    #[arg(long, value_name = "SECONDS")]
    listen: Option<u64>,
    /// Write every raw notification to FILE, one JSON line {t_ms, uuid, hex}
    /// each.
    #[arg(long, value_name = "FILE", requires = "listen")]
    capture: Option<PathBuf>,
    #[command(flatten)]
    output: OutputArgs,
}

pub async fn run(args: GattArgs) -> anyhow::Result<()> {
    let bluetooth = crate::open_bluetooth().await?;
    note(format!("Looking for \"{}\"...", args.device));
    let device = bluetooth
        .find(&args.device, Duration::from_secs(args.scan_seconds))
        .await
        .map_err(crate::explain)?;
    note(format!("Connecting to {}...", label(&device)));
    device.connect().await.map_err(crate::explain)?;
    let result = session(&device, &args).await;
    if let Err(err) = device.disconnect().await {
        note(format!("warning: disconnect failed: {err}"));
    }
    result
}

async fn session(device: &Device, args: &GattArgs) -> anyhow::Result<()> {
    let table = device.inspect().await.map_err(crate::explain)?;
    let mut out = Output::new(args.output.out.as_deref())?;
    if args.output.json {
        out.json(&report_json(device, &table))?;
    } else {
        print_report(&mut out, device, &table)?;
    }
    if let Some(seconds) = args.listen {
        listen(
            device,
            Duration::from_secs(seconds),
            args.capture.as_deref(),
            args.output.json,
            &mut out,
        )
        .await?;
    }
    out.finish()
}

fn label(device: &Device) -> String {
    format!(
        "{} ({})",
        device.name.as_deref().unwrap_or("(no name)"),
        device.id
    )
}

fn characteristic_label(short: u16) -> String {
    gatt::describe_characteristic(&gatt::uuid16(short))
}

// ---- report -------------------------------------------------------------

fn print_report(out: &mut Output, device: &Device, table: &GattTable) -> anyhow::Result<()> {
    out.line(format!("Device  {}", label(device)))?;
    out.line("")?;
    out.line("Services and characteristics")?;
    for s in &table.services {
        let secondary = if s.primary { "" } else { "  (secondary)" };
        out.line(format!("  {}{secondary}", gatt::describe_service(&s.uuid)))?;
        for c in &s.characteristics {
            out.line(format!(
                "    {:<52} {}",
                gatt::describe_characteristic(&c.uuid),
                c.properties.join(", ")
            ))?;
        }
    }

    out.line("")?;
    out.line("Values read")?;
    if table.reads.is_empty() {
        out.line("  none: the device has none of the characteristics this tool reads")?;
    }
    for read in &table.reads {
        for line in read_lines(read) {
            out.line(line)?;
        }
    }

    out.line("")?;
    out.line("Summary")?;
    for line in summary_lines(table) {
        out.line(format!("  {line}"))?;
    }
    Ok(())
}

fn read_lines(read: &ReadValue) -> Vec<String> {
    let name = characteristic_label(read.characteristic);
    let bytes = match &read.value {
        Ok(bytes) => bytes,
        Err(err) => return vec![format!("  {name:<44} read failed: {err}")],
    };
    let Some(decoded) = decode::decode_reading(read.characteristic, bytes) else {
        return vec![format!("  {name:<44} raw {}", hex(bytes))];
    };
    match decoded {
        Err(err) => vec![format!("  {name:<44} raw {}  ({err})", hex(bytes))],
        Ok(Reading::Text(text)) => vec![format!("  {name:<44} {text}")],
        Ok(Reading::FitnessMachineFeature(f)) => vec![
            format!("  {name:<44} raw {}", hex(bytes)),
            format!("    machine features: {}", list(f.machine_feature_names())),
            format!("    target settings:  {}", list(f.target_setting_names())),
        ],
        Ok(Reading::SupportedPowerRange(r)) => vec![format!(
            "  {name:<44} {} to {} W, step {} W  (raw {})",
            r.minimum_w,
            r.maximum_w,
            r.increment_w,
            hex(bytes)
        )],
        Ok(Reading::SupportedResistanceLevelRange(r)) => vec![format!(
            "  {name:<44} {} to {}, step {}  (raw {})",
            r.minimum,
            r.maximum,
            r.increment,
            hex(bytes)
        )],
        Ok(Reading::SupportedInclinationRange(r)) => vec![format!(
            "  {name:<44} {} to {} %, step {} %  (raw {})",
            r.minimum_percent,
            r.maximum_percent,
            r.increment_percent,
            hex(bytes)
        )],
    }
}

fn list(names: Vec<String>) -> String {
    if names.is_empty() {
        "none".to_string()
    } else {
        names.join(", ")
    }
}

/// Whether the device takes a target power, from Fitness Machine Feature.
/// `None` when the feature could not be read or decoded.
fn power_target(table: &GattTable) -> Option<bool> {
    let read = table
        .reads
        .iter()
        .find(|r| r.characteristic == ch::FITNESS_MACHINE_FEATURE)?;
    let bytes = read.value.as_ref().ok()?;
    let feature = decode::FitnessMachineFeature::decode(bytes).ok()?;
    Some(feature.power_target_supported())
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn summary_lines(table: &GattTable) -> Vec<String> {
    let ftms = table.has_service(service::FITNESS_MACHINE);
    let power_target = match (ftms, power_target(table)) {
        (false, _) => "no (no Fitness Machine service)",
        (true, Some(true)) => "yes",
        (true, Some(false)) => "no (Fitness Machine Feature does not list it)",
        (true, None) => "unknown (Fitness Machine Feature not readable)",
    };
    let control_point = table.services.iter().any(|s| {
        s.characteristics
            .iter()
            .any(|c| gatt::short(&c.uuid) == Some(ch::FITNESS_MACHINE_CONTROL_POINT))
    });
    let vendor = table
        .services
        .iter()
        .filter(|s| gatt::short(&s.uuid).is_none())
        .count();
    vec![
        format!("Fitness Machine service:        {}", yes_no(ftms)),
        format!("  control point present:        {}", yes_no(control_point)),
        format!("  target power (ERG):           {power_target}"),
        format!(
            "Cycling Power service:          {}",
            yes_no(table.has_service(service::CYCLING_POWER))
        ),
        format!(
            "Heart Rate service:             {}",
            yes_no(table.has_service(service::HEART_RATE))
        ),
        format!(
            "Cycling Speed and Cadence:      {}",
            yes_no(table.has_service(service::CYCLING_SPEED_AND_CADENCE))
        ),
        format!("Vendor services (128-bit UUID): {vendor}"),
    ]
}

fn report_json(device: &Device, table: &GattTable) -> Value {
    let services: Vec<Value> = table
        .services
        .iter()
        .map(|s| {
            json!({
                "uuid": s.uuid.to_string(),
                "name": gatt::short(&s.uuid).and_then(gatt::service_name),
                "primary": s.primary,
                "characteristics": s.characteristics.iter().map(|c| json!({
                    "uuid": c.uuid.to_string(),
                    "name": gatt::short(&c.uuid).and_then(gatt::characteristic_name),
                    "properties": c.properties,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let reads: Vec<Value> = table.reads.iter().map(read_json).collect();
    json!({
        "type": "gatt",
        "device": { "id": device.id, "name": device.name },
        "services": services,
        "reads": reads,
        "summary": {
            "fitness_machine": table.has_service(service::FITNESS_MACHINE),
            "power_target": power_target(table),
            "cycling_power": table.has_service(service::CYCLING_POWER),
            "heart_rate": table.has_service(service::HEART_RATE),
            "cycling_speed_and_cadence": table.has_service(service::CYCLING_SPEED_AND_CADENCE),
        },
    })
}

fn read_json(read: &ReadValue) -> Value {
    let mut value = json!({
        "uuid": gatt::uuid16(read.characteristic).to_string(),
        "name": gatt::characteristic_name(read.characteristic),
    });
    match &read.value {
        Err(err) => value["error"] = json!(err),
        Ok(bytes) => {
            value["hex"] = json!(hex(bytes));
            match decode::decode_reading(read.characteristic, bytes) {
                Some(Ok(Reading::FitnessMachineFeature(f))) => {
                    value["decoded"] = json!({
                        "machine_features": f.machine_feature_names(),
                        "target_setting_features": f.target_setting_names(),
                        "power_target_supported": f.power_target_supported(),
                    });
                }
                Some(Ok(reading)) => value["decoded"] = to_value(&reading),
                Some(Err(err)) => value["error"] = json!(err.to_string()),
                None => {}
            }
        }
    }
    value
}

fn to_value(value: &impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

// ---- listening ----------------------------------------------------------

async fn listen(
    device: &Device,
    duration: Duration,
    capture: Option<&Path>,
    json: bool,
    out: &mut Output,
) -> anyhow::Result<()> {
    let mut listener = device.listen().await.map_err(crate::explain)?;
    for (short, err) in &listener.failed {
        note(format!(
            "warning: cannot subscribe to {}: {err}",
            characteristic_label(*short)
        ));
    }
    if listener.subscribed.is_empty() {
        out.line("Nothing to listen to: the device has none of the characteristics this tool subscribes to.")?;
        return Ok(());
    }
    let names: Vec<String> = listener
        .subscribed
        .iter()
        .map(|s| characteristic_label(*s))
        .collect();
    if !json {
        out.line("")?;
        out.line(format!(
            "Listening for {} s to: {}",
            duration.as_secs(),
            names.join(", ")
        ))?;
    }
    note(format!(
        "Listening for {} s. Ctrl-C stops early.",
        duration.as_secs()
    ));

    let mut capture_file = capture
        .map(|p| File::create(p).with_context(|| format!("cannot create {}", p.display())))
        .transpose()?
        .map(BufWriter::new);
    let mut cranks = CrankTracker::default();
    let start = Instant::now();
    let deadline = start + duration;
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    let mut count = 0u64;

    loop {
        let notified = tokio::select! {
            notified = listener.next() => notified,
            _ = tokio::time::sleep_until(deadline) => break,
            _ = &mut ctrl_c => {
                note("Stopped.");
                break;
            }
        };
        let Some(notified) = notified else {
            note("The device disconnected.");
            break;
        };
        let t_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        count += 1;
        if let Some(file) = &mut capture_file {
            writeln!(file, "{}", capture_line(t_ms, &notified))?;
        }
        let line = if json {
            notification_json(t_ms, &notified, &mut cranks).to_string()
        } else {
            notification_text(t_ms, &notified, &mut cranks)
        };
        out.line(line)?;
    }

    if let Some(mut file) = capture_file {
        file.flush()?;
    }
    match capture {
        Some(path) => note(format!(
            "{count} notifications, captured to {}",
            path.display()
        )),
        None => note(format!("{count} notifications")),
    }
    Ok(())
}

/// One capture line: `{"t_ms":…,"uuid":"…","hex":"…"}`.
fn capture_line(t_ms: u64, notified: &Notified) -> Value {
    json!({
        "t_ms": t_ms,
        "uuid": notified.characteristic.to_string(),
        "hex": hex(&notified.value),
    })
}

/// The last crank reading per characteristic, to turn cumulative crank
/// revolutions into cadence.
#[derive(Default)]
struct CrankTracker {
    last: HashMap<Uuid, CrankRevolutions>,
}

impl CrankTracker {
    fn cadence(&mut self, source: Uuid, crank: CrankRevolutions) -> Option<f64> {
        let previous = self.last.insert(source, crank)?;
        decode::cadence_rpm(previous, crank)
    }
}

fn crank_of(notification: &Notification) -> Option<CrankRevolutions> {
    match notification {
        Notification::CyclingPowerMeasurement(m) => m.crank,
        Notification::CscMeasurement(m) => m.crank,
        _ => None,
    }
}

fn notification_json(t_ms: u64, notified: &Notified, cranks: &mut CrankTracker) -> Value {
    let short = gatt::short(&notified.characteristic);
    let mut value = json!({
        "type": "notification",
        "t_ms": t_ms,
        "uuid": notified.characteristic.to_string(),
        "name": short.and_then(gatt::characteristic_name),
        "hex": hex(&notified.value),
    });
    match short.and_then(|s| decode::decode_notification(s, &notified.value)) {
        Some(Ok(decoded)) => {
            if let Some(crank) = crank_of(&decoded) {
                value["cadence_rpm"] = json!(cranks.cadence(notified.characteristic, crank));
            }
            value["decoded"] = to_value(&decoded);
        }
        Some(Err(err)) => value["error"] = json!(err.to_string()),
        None => {}
    }
    value
}

fn notification_text(t_ms: u64, notified: &Notified, cranks: &mut CrankTracker) -> String {
    let short = gatt::short(&notified.characteristic);
    let name = short
        .and_then(gatt::characteristic_name)
        .map_or_else(|| notified.characteristic.to_string(), str::to_string);
    let seconds = t_ms as f64 / 1000.0;
    let body = match short.and_then(|s| decode::decode_notification(s, &notified.value)) {
        None => format!("raw {}", hex(&notified.value)),
        Some(Err(err)) => format!("{err}; raw {}", hex(&notified.value)),
        Some(Ok(decoded)) => {
            let cadence =
                crank_of(&decoded).and_then(|crank| cranks.cadence(notified.characteristic, crank));
            let mut fields = describe(&decoded);
            if let Some(rpm) = cadence {
                fields.push(format!("cadence {rpm:.0} rpm (from crank)"));
            }
            fields.join(", ")
        }
    };
    format!("{seconds:>9.3} s  {name:<26} {body}")
}

fn describe(notification: &Notification) -> Vec<String> {
    match notification {
        Notification::IndoorBikeData(d) => describe_bike_data(d),
        Notification::CyclingPowerMeasurement(m) => describe_power(m),
        Notification::CscMeasurement(m) => describe_csc(m),
        Notification::HeartRateMeasurement(m) => describe_heart_rate(m),
        Notification::FitnessMachineStatus(s) => vec![describe_status(s)],
        Notification::TrainingStatus(s) => {
            let mut fields = vec![s.name.to_string()];
            if let Some(text) = &s.text {
                fields.push(format!("\"{text}\""));
            }
            fields
        }
    }
}

fn describe_bike_data(d: &IndoorBikeData) -> Vec<String> {
    let mut f = Vec::new();
    if d.flags & 0x0001 != 0 {
        f.push("more data follows".to_string());
    }
    if let Some(v) = d.speed_kmh {
        f.push(format!("speed {v:.2} km/h"));
    }
    if let Some(v) = d.average_speed_kmh {
        f.push(format!("average speed {v:.2} km/h"));
    }
    if let Some(v) = d.cadence_rpm {
        f.push(format!("cadence {v:.1} rpm"));
    }
    if let Some(v) = d.average_cadence_rpm {
        f.push(format!("average cadence {v:.1} rpm"));
    }
    if let Some(v) = d.total_distance_m {
        f.push(format!("distance {v} m"));
    }
    if let Some(v) = d.resistance_level {
        f.push(format!("resistance level {v}"));
    }
    if let Some(v) = d.power_w {
        f.push(format!("power {v} W"));
    }
    if let Some(v) = d.average_power_w {
        f.push(format!("average power {v} W"));
    }
    if let (Some(total), Some(hour), Some(minute)) = (
        d.total_energy_kcal,
        d.energy_per_hour_kcal,
        d.energy_per_minute_kcal,
    ) {
        f.push(format!("energy {total} kcal ({hour}/h, {minute}/min)"));
    }
    if let Some(v) = d.heart_rate_bpm {
        f.push(format!("heart rate {v} bpm"));
    }
    if let Some(v) = d.metabolic_equivalent {
        f.push(format!("MET {v:.1}"));
    }
    if let Some(v) = d.elapsed_time_s {
        f.push(format!("elapsed {v} s"));
    }
    if let Some(v) = d.remaining_time_s {
        f.push(format!("remaining {v} s"));
    }
    f
}

fn describe_power(m: &CyclingPowerMeasurement) -> Vec<String> {
    let mut f = vec![format!("power {} W", m.power_w)];
    if let Some(v) = m.pedal_power_balance_percent {
        let reference = if m.balance_reference_is_left {
            "left"
        } else {
            "reference pedal"
        };
        f.push(format!("balance {v:.1} % {reference}"));
    }
    if let Some(v) = m.accumulated_torque_nm {
        let source = if m.torque_source_is_crank {
            "crank"
        } else {
            "wheel"
        };
        f.push(format!("accumulated torque {v:.2} Nm ({source})"));
    }
    if let Some(w) = m.wheel {
        f.push(format!(
            "wheel {} revs @ {}/2048 s",
            w.revolutions, w.last_event_time
        ));
    }
    if let Some(c) = m.crank {
        f.push(format!(
            "crank {} revs @ {}/1024 s",
            c.revolutions, c.last_event_time
        ));
    }
    if let (Some(max), Some(min)) = (m.maximum_force_n, m.minimum_force_n) {
        f.push(format!("force {min} to {max} N"));
    }
    if let (Some(max), Some(min)) = (m.maximum_torque_nm, m.minimum_torque_nm) {
        f.push(format!("torque {min:.2} to {max:.2} Nm"));
    }
    if let (Some(max), Some(min)) = (m.maximum_angle_deg, m.minimum_angle_deg) {
        f.push(format!("angles max {max}°, min {min}°"));
    }
    if let Some(v) = m.top_dead_spot_angle_deg {
        f.push(format!("top dead spot {v}°"));
    }
    if let Some(v) = m.bottom_dead_spot_angle_deg {
        f.push(format!("bottom dead spot {v}°"));
    }
    if let Some(v) = m.accumulated_energy_kj {
        f.push(format!("energy {v} kJ"));
    }
    if m.offset_compensation_indicator {
        f.push("offset compensation requested".to_string());
    }
    f
}

fn describe_csc(m: &CscMeasurement) -> Vec<String> {
    let mut f = Vec::new();
    if let Some(w) = m.wheel {
        f.push(format!(
            "wheel {} revs @ {}/1024 s",
            w.revolutions, w.last_event_time
        ));
    }
    if let Some(c) = m.crank {
        f.push(format!(
            "crank {} revs @ {}/1024 s",
            c.revolutions, c.last_event_time
        ));
    }
    if f.is_empty() {
        f.push("no data".to_string());
    }
    f
}

fn describe_heart_rate(m: &HeartRateMeasurement) -> Vec<String> {
    let mut f = vec![format!("{} bpm", m.bpm)];
    if let Some(contact) = m.sensor_contact {
        f.push(format!("contact {}", yes_no(contact)));
    }
    if let Some(v) = m.energy_expended_kj {
        f.push(format!("energy {v} kJ"));
    }
    if !m.rr_intervals.is_empty() {
        let rr: Vec<String> = m.rr_intervals_ms().map(|ms| format!("{ms:.0}")).collect();
        f.push(format!("RR {} ms", rr.join(" ")));
    }
    f
}

fn describe_status(s: &FitnessMachineStatus) -> String {
    match s {
        FitnessMachineStatus::Reset => "reset".to_string(),
        FitnessMachineStatus::StoppedOrPausedByUser { paused: true } => {
            "paused by the user".to_string()
        }
        FitnessMachineStatus::StoppedOrPausedByUser { paused: false } => {
            "stopped by the user".to_string()
        }
        FitnessMachineStatus::StoppedBySafetyKey => "stopped by safety key".to_string(),
        FitnessMachineStatus::StartedOrResumedByUser => {
            "started or resumed by the user".to_string()
        }
        FitnessMachineStatus::TargetPowerChanged { watts } => {
            format!("target power changed to {watts} W")
        }
        FitnessMachineStatus::IndoorBikeSimulationParametersChanged {
            wind_speed_mps,
            grade_percent,
            rolling_resistance,
            wind_resistance_kg_per_m,
        } => format!(
            "simulation changed: grade {grade_percent:.2} %, wind {wind_speed_mps:.3} m/s, \
             crr {rolling_resistance:.4}, cw {wind_resistance_kg_per_m:.2} kg/m"
        ),
        FitnessMachineStatus::ControlPermissionLost => "control permission lost".to_string(),
        FitnessMachineStatus::Other {
            op_code,
            name,
            parameter,
        } => format!(
            "{name} (op code 0x{op_code:02X}, parameter {})",
            hex(parameter)
        ),
    }
}

#[cfg(test)]
mod tests {
    use takeapull_ble::probe::{CharacteristicInfo, ServiceInfo};

    use super::*;

    fn notified(short: u16, value: &[u8]) -> Notified {
        Notified {
            characteristic: gatt::uuid16(short),
            value: value.to_vec(),
        }
    }

    fn trainer_table(feature: &[u8]) -> GattTable {
        let characteristic = |short: u16, properties: Vec<&'static str>| CharacteristicInfo {
            uuid: gatt::uuid16(short),
            properties,
        };
        GattTable {
            services: vec![
                ServiceInfo {
                    uuid: gatt::uuid16(service::FITNESS_MACHINE),
                    primary: true,
                    characteristics: vec![
                        characteristic(ch::FITNESS_MACHINE_FEATURE, vec!["read"]),
                        characteristic(
                            ch::FITNESS_MACHINE_CONTROL_POINT,
                            vec!["write", "indicate"],
                        ),
                    ],
                },
                ServiceInfo {
                    uuid: gatt::uuid16(service::CYCLING_POWER),
                    primary: true,
                    characteristics: vec![],
                },
            ],
            reads: vec![
                ReadValue {
                    characteristic: ch::FITNESS_MACHINE_FEATURE,
                    value: Ok(feature.to_vec()),
                },
                ReadValue {
                    characteristic: ch::SUPPORTED_POWER_RANGE,
                    value: Ok(vec![0x00, 0x00, 0xD0, 0x07, 0x01, 0x00]),
                },
                ReadValue {
                    characteristic: ch::MODEL_NUMBER,
                    value: Err("not permitted".to_string()),
                },
            ],
        }
    }

    const ERG_FEATURE: [u8; 8] = [0x86, 0x40, 0, 0, 0x0C, 0x20, 0, 0];
    const NO_ERG_FEATURE: [u8; 8] = [0x86, 0x40, 0, 0, 0x04, 0, 0, 0];

    #[test]
    fn summary_reports_power_target() {
        let summary = summary_lines(&trainer_table(&ERG_FEATURE)).join("\n");
        assert!(
            summary.contains("control point present:        yes"),
            "{summary}"
        );
        assert!(
            summary.contains("target power (ERG):           yes"),
            "{summary}"
        );
        assert!(
            summary.contains("Cycling Power service:          yes"),
            "{summary}"
        );
        assert!(
            summary.contains("Heart Rate service:             no"),
            "{summary}"
        );

        let summary = summary_lines(&trainer_table(&NO_ERG_FEATURE)).join("\n");
        assert!(
            summary.contains("target power (ERG):           no ("),
            "{summary}"
        );
    }

    #[test]
    fn read_lines_decode_and_report_failures() {
        let table = trainer_table(&ERG_FEATURE);
        let feature = read_lines(&table.reads[0]).join("\n");
        assert!(feature.contains("raw 864000000c200000"), "{feature}");
        assert!(feature.contains("power target setting"), "{feature}");
        let range = read_lines(&table.reads[1]).join("\n");
        assert!(range.contains("0 to 2000 W, step 1 W"), "{range}");
        let failed = read_lines(&table.reads[2]).join("\n");
        assert!(failed.contains("read failed: not permitted"), "{failed}");
    }

    #[test]
    fn read_json_names_feature_bits() {
        let table = trainer_table(&ERG_FEATURE);
        let value = read_json(&table.reads[0]);
        assert_eq!(value["name"], "Fitness Machine Feature");
        assert_eq!(value["decoded"]["power_target_supported"], true);
        assert_eq!(value["decoded"]["machine_features"][0], "cadence");
        assert_eq!(read_json(&table.reads[2])["error"], "not permitted");
    }

    #[test]
    fn capture_line_shape() {
        let line = capture_line(1234, &notified(ch::INDOOR_BIKE_DATA, &[0x44, 0x00]));
        assert_eq!(
            line.to_string(),
            r#"{"t_ms":1234,"uuid":"00002ad2-0000-1000-8000-00805f9b34fb","hex":"4400"}"#
        );
    }

    #[test]
    fn bike_data_text() {
        let mut cranks = CrankTracker::default();
        let n = notified(
            ch::INDOOR_BIKE_DATA,
            &[0x44, 0x00, 0x30, 0x0C, 0xB1, 0x00, 0x98, 0x00],
        );
        let text = notification_text(1500, &n, &mut cranks);
        assert!(text.contains("1.500 s"), "{text}");
        assert!(text.contains("Indoor Bike Data"), "{text}");
        assert!(
            text.ends_with("speed 31.20 km/h, cadence 88.5 rpm, power 152 W"),
            "{text}"
        );
    }

    #[test]
    fn cadence_from_second_crank_reading() {
        let mut cranks = CrankTracker::default();
        // 180 W, crank 10 revs at 1024/1024 s, then 11 revs at 1792/1024 s.
        let first = notified(
            ch::CYCLING_POWER_MEASUREMENT,
            &[0x20, 0x00, 0xB4, 0x00, 0x0A, 0x00, 0x00, 0x04],
        );
        let second = notified(
            ch::CYCLING_POWER_MEASUREMENT,
            &[0x20, 0x00, 0xB4, 0x00, 0x0B, 0x00, 0x00, 0x07],
        );
        assert!(!notification_text(0, &first, &mut cranks).contains("cadence"));
        let value = notification_json(1000, &second, &mut cranks);
        assert_eq!(value["cadence_rpm"], 80.0);
        assert_eq!(value["decoded"]["kind"], "cycling_power_measurement");
        assert_eq!(value["decoded"]["value"]["power_w"], 180);
    }

    #[test]
    fn decode_error_shows_raw_bytes() {
        let mut cranks = CrankTracker::default();
        let text = notification_text(0, &notified(ch::INDOOR_BIKE_DATA, &[0x44]), &mut cranks);
        assert!(text.contains("raw 44"), "{text}");
    }

    #[test]
    fn unknown_characteristic_is_raw() {
        let mut cranks = CrankTracker::default();
        let vendor = Notified {
            characteristic: Uuid::parse_str("6e40fec2-b5a3-f393-e0a9-e50e24dcca9e").unwrap(),
            value: vec![0x01, 0x02],
        };
        let text = notification_text(0, &vendor, &mut cranks);
        assert!(text.ends_with("raw 0102"), "{text}");
    }
}
