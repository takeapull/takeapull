//! `takeapull`: the command-line tool of Take a Pull. It is the hardware test
//! bench and what tests and agents drive without a screen.

mod check;
mod config;
mod data;
mod devices;
mod erg;
mod export;
mod gatt;
mod output;
mod ride;
mod scan;
mod sessions;
mod workout;

use std::process::ExitCode;

use anyhow::anyhow;
use clap::{Parser, Subcommand};
use takeapull_ble::probe::{Bluetooth, ProbeError};
use takeapull_ride::BLUETOOTH_READY_TIMEOUT;

use crate::output::EXIT_CODES;

#[derive(Parser)]
#[command(name = "takeapull", version = takeapull_ride::VERSION, about = "Take a Pull command-line tool")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Does your trainer work with Take a Pull? Three guided minutes show
    /// whether it changes the load when asked, lets go at the end, and comes
    /// back when the link breaks. Writes a report that you may send us. Any
    /// key stops it.
    #[command(after_help = EXIT_CODES)]
    Check(check::CheckArgs),
    /// List nearby trainers and sensors: Fitness Machine, Cycling Power,
    /// Heart Rate, and Cycling Speed and Cadence.
    Scan(scan::ScanArgs),
    /// Connect to one device and print its services, characteristics and
    /// fitness machine features. Read-only: never writes to the device.
    Gatt(gatt::GattArgs),
    /// ERG bench: take control of a trainer, hold a target power or run a
    /// step test, and report how fast and how closely it follows. Stops and
    /// releases the trainer at the end, on Ctrl-C, on errors and when the
    /// terminal is closed.
    #[command(after_help = EXIT_CODES)]
    Erg(erg::ErgArgs),
    /// Ride a workout file on a trainer, or on the simulator with --sim,
    /// and record it as a session. Prints one line a second; type p, s, +,
    /// - or q and Enter to pause, skip, change intensity or end.
    #[command(after_help = EXIT_CODES)]
    Ride(ride::RideArgs),
    /// Show or change the settings: FTP, maximum heart rate and the
    /// remembered trainer and heart-rate sensor.
    Config(config::ConfigArgs),
    /// The workout library: list the open library and the imported
    /// workouts, show one step by step, or import a file of your own.
    Workout(workout::WorkoutArgs),
    /// List the recorded sessions, oldest first: start, workout, duration
    /// and how much of it was done.
    Sessions(sessions::SessionsArgs),
    /// Write a recorded session as a FIT activity file, for apps such as
    /// GoldenCheetah and intervals.icu.
    Export(export::ExportArgs),
}

fn main() -> ExitCode {
    // An error returned from here would be printed as it is, and it may name
    // a device or quote a file.
    run().unwrap_or_else(|error| {
        output::note(format!("Error: {error:?}"));
        ExitCode::FAILURE
    })
}

fn run() -> anyhow::Result<ExitCode> {
    match Cli::parse().command {
        Command::Check(args) => check::run(args),
        Command::Scan(args) => runtime()?.block_on(scan::run(args)),
        Command::Gatt(args) => runtime()?.block_on(gatt::run(args)),
        Command::Erg(args) => return runtime()?.block_on(erg::run(args)),
        // On the simulator, the engine and the simulator share one clock,
        // scaled by --speed, so the ride does not depend on machine load.
        Command::Ride(args) if args.sim() => {
            return takeapull_sim::run_scaled(args.speed(), ride::run(args))?;
        }
        Command::Ride(args) => {
            let runtime = runtime()?;
            let ridden = runtime.block_on(ride::run(args));
            // A folder that hangs does not hold the program open.
            runtime.shutdown_background();
            return ridden;
        }
        Command::Config(args) => config::run(args),
        Command::Workout(args) => workout::run(args),
        Command::Sessions(args) => sessions::run(args),
        Command::Export(args) => export::run(args),
    }
    .map(|()| ExitCode::SUCCESS)
}

/// The runtime for real devices, on the wall clock.
fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?)
}

/// Bluetooth for the read-only commands, `scan` and `gatt`. The commands
/// that drive a trainer open their devices through `takeapull-ride`.
async fn open_bluetooth() -> anyhow::Result<Bluetooth> {
    Bluetooth::open(BLUETOOTH_READY_TIMEOUT)
        .await
        .map_err(explain)
}

/// Adds what to do next to errors a user can fix.
fn explain(err: ProbeError) -> anyhow::Error {
    let hint = match &err {
        ProbeError::PermissionDenied | ProbeError::NotReady(_) => {
            "On macOS, allow Bluetooth for the app that runs this command (Terminal, iTerm, \
             your editor) under System Settings > Privacy & Security > Bluetooth, then run \
             it again."
        }
        ProbeError::PoweredOff => "Turn Bluetooth on and run it again.",
        ProbeError::NotFound(_) => {
            "Wake the trainer by pedalling, disconnect it from other apps, and check that it \
             shows up in `takeapull scan`. A device that advertises no fitness service is \
             found only by the id that `takeapull scan --all` shows."
        }
        ProbeError::Ambiguous { .. } => "Pass the device id instead.",
        _ => return err.into(),
    };
    anyhow!("{err}\n{hint}")
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn capture_requires_listen() {
        assert!(Cli::try_parse_from(["takeapull", "gatt", "T2", "--capture", "x.jsonl"]).is_err());
        assert!(
            Cli::try_parse_from([
                "takeapull",
                "gatt",
                "T2",
                "--listen",
                "30",
                "--capture",
                "x.jsonl"
            ])
            .is_ok()
        );
    }
}
