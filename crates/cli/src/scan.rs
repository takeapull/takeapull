//! `takeapull scan`: list nearby trainers and sensors.

use std::time::Duration;

use clap::Args;
use serde_json::json;
use takeapull_ble::gatt;
use takeapull_ble::probe::ScannedDevice;

use crate::output::{Output, OutputArgs, note};

#[derive(Args)]
pub struct ScanArgs {
    /// How long to scan, in seconds.
    #[arg(long, default_value_t = 5, value_name = "N")]
    seconds: u64,
    /// Also list named devices that advertise none of the fitness services.
    #[arg(long)]
    all: bool,
    #[command(flatten)]
    output: OutputArgs,
}

pub async fn run(args: ScanArgs) -> anyhow::Result<()> {
    let bluetooth = crate::open_bluetooth().await?;
    note(format!("Scanning for {} s...", args.seconds));
    let mut devices = bluetooth
        .scan(Duration::from_secs(args.seconds))
        .await
        .map_err(crate::explain)?;
    devices.retain(|d| d.is_fitness() || (args.all && d.name.is_some()));
    devices.sort_by(|a, b| {
        b.is_fitness()
            .cmp(&a.is_fitness())
            .then(b.rssi.cmp(&a.rssi))
    });

    let mut out = Output::new(args.output.out.as_deref())?;
    if args.output.json {
        for device in &devices {
            out.json(&device_json(device))?;
        }
        note(format!("{} devices", devices.len()));
    } else if devices.is_empty() {
        out.line(if args.all {
            "No named devices or fitness devices found."
        } else {
            "No fitness devices found. Is the trainer awake and not connected to another app? \
             Try --all to list every named device."
        })?;
    } else {
        out.line(format!(
            "{:<38} {:>5}  {:<24} SERVICES",
            "ID", "RSSI", "NAME"
        ))?;
        for device in &devices {
            out.line(device_line(device))?;
        }
    }
    out.finish()
}

fn device_line(device: &ScannedDevice) -> String {
    let rssi = device.rssi.map_or("-".to_string(), |r| r.to_string());
    let name = device.name.as_deref().unwrap_or("(no name)");
    let services = if device.services.is_empty() {
        "-".to_string()
    } else {
        device
            .services
            .iter()
            .map(gatt::describe_service)
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("{:<38} {rssi:>5}  {name:<24} {services}", device.id)
}

fn device_json(device: &ScannedDevice) -> serde_json::Value {
    json!({
        "type": "device",
        "id": device.id,
        "name": device.name,
        "rssi": device.rssi,
        "fitness": device.is_fitness(),
        "services": device.services.iter().map(|uuid| json!({
            "uuid": uuid.to_string(),
            "name": gatt::short(uuid).and_then(gatt::service_name),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trainer() -> ScannedDevice {
        ScannedDevice {
            id: "DEVICE-ID".to_string(),
            name: Some("Trainer".to_string()),
            rssi: Some(-60),
            services: vec![gatt::uuid16(0x1818), gatt::uuid16(0x1826)],
        }
    }

    #[test]
    fn line_names_services() {
        let line = device_line(&trainer());
        assert!(line.starts_with("DEVICE-ID"));
        assert!(line.contains("-60"));
        assert!(line.ends_with("0x1818 Cycling Power, 0x1826 Fitness Machine"));
    }

    #[test]
    fn json_marks_fitness_devices() {
        let value = device_json(&trainer());
        assert_eq!(value["type"], "device");
        assert_eq!(value["fitness"], true);
        assert_eq!(value["services"][1]["name"], "Fitness Machine");
    }
}
