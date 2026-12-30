//! What the commands that open devices share: how the search is shown, how
//! its errors are explained and where its trace goes. Finding, opening and
//! shutting the devices down is the ride runner's, `takeapull-ride`.

use std::path::Path;

use anyhow::{Context, anyhow};
use takeapull_ble::device::TraceSender;
use takeapull_ble::probe::ProbeError;
use takeapull_core::session::Sensor;
use takeapull_ride::check::words::{DOUBT, plain};
use takeapull_ride::{OpenError, OpenProgress, TraceFile, TraceWriter, Wanted};

use crate::output::note;

/// The file of `--trace`, if there is to be one, and what the links write to.
pub fn trace(path: Option<&Path>) -> anyhow::Result<(Option<TraceWriter>, Option<TraceSender>)> {
    let Some(path) = path else {
        return Ok((None, None));
    };
    let file = TraceFile::create(path)
        .with_context(|| format!("cannot create the trace file {}", path.display()))?;
    let (writer, links) = file.start();
    Ok((Some(writer), Some(links)))
}

/// Prints one step of the search, on stderr.
pub fn show(progress: OpenProgress) {
    note(progress_text(&progress));
}

fn progress_text(progress: &OpenProgress) -> String {
    match progress {
        OpenProgress::Looking { sensor, wanted } => {
            format!("Looking for {} {}...", sensor_text(*sensor), asked(wanted))
        }
        OpenProgress::Found { sensor, device } => {
            let name = match sensor {
                Sensor::Trainer => "Trainer",
                Sensor::HeartRate => "Heart-rate sensor",
            };
            format!("{name}: {}", device.label())
        }
        OpenProgress::Later { sensor } => format!(
            "The {} is not around yet: the ride starts without it, and it joins when it \
             appears. Wear it, and disconnect it from other apps; pass --no-hr to ride without \
             one.",
            sensor_text(*sensor)
        ),
    }
}

pub fn sensor_text(sensor: Sensor) -> &'static str {
    match sensor {
        Sensor::Trainer => "trainer",
        Sensor::HeartRate => "heart-rate sensor",
    }
}

fn asked(wanted: &Wanted) -> String {
    match &wanted.name {
        Some(name) if wanted.remembered => format!("{name} ({}, remembered)", wanted.query),
        _ if wanted.remembered => format!("{} (remembered)", wanted.query),
        _ => format!("\"{}\"", wanted.query),
    }
}

/// Adds what to do next to an error a user can fix. A heart-rate sensor
/// that is not around is no error: it joins when it appears.
pub fn explain(err: OpenError) -> anyhow::Error {
    match (err.sensor, err.source) {
        (Some(Sensor::HeartRate), source @ ProbeError::Ambiguous { .. }) => anyhow!(
            "{source}\nName the heart-rate sensor by its id, as `takeapull scan` shows it. The \
             trainer was not touched."
        ),
        (_, source) => crate::explain(source),
    }
}

/// An error after which this command does not reach the trainer. If the one
/// before it may have left a load there, that is the last thing to be read: the
/// rider may be sitting on it.
pub fn last_words(error: anyhow::Error, is_in_doubt: bool) -> anyhow::Error {
    match is_in_doubt {
        true => anyhow!("{error:#}\n{}", plain(DOUBT)),
        false => error,
    }
}

#[cfg(test)]
mod tests {
    use takeapull_core::device::Identity;

    use super::*;

    #[test]
    fn the_search_reads_the_same_in_every_command() {
        let text = |p| progress_text(&p);
        assert_eq!(
            text(OpenProgress::Looking {
                sensor: Sensor::Trainer,
                wanted: Wanted::named("T2"),
            }),
            "Looking for trainer \"T2\"..."
        );
        assert_eq!(
            text(OpenProgress::Looking {
                sensor: Sensor::HeartRate,
                wanted: Wanted::remembered("hr-id", None),
            }),
            "Looking for heart-rate sensor hr-id (remembered)..."
        );
        assert_eq!(
            text(OpenProgress::Looking {
                sensor: Sensor::HeartRate,
                wanted: Wanted::remembered("hr-id", Some("HRM".into())),
            }),
            "Looking for heart-rate sensor HRM (hr-id, remembered)..."
        );
        assert_eq!(
            text(OpenProgress::Found {
                sensor: Sensor::HeartRate,
                device: Identity {
                    id: "hr-id".into(),
                    name: Some("HRM".into()),
                },
            }),
            "Heart-rate sensor: HRM (hr-id)"
        );
        assert!(
            text(OpenProgress::Later {
                sensor: Sensor::HeartRate
            })
            .contains("joins when it appears")
        );
    }

    #[test]
    fn a_missing_sensor_is_explained_as_a_sensor() {
        let missing = |sensor| OpenError {
            sensor: Some(sensor),
            source: ProbeError::NotFound("H1".into()),
        };
        let strap = explain(OpenError {
            sensor: Some(Sensor::HeartRate),
            source: ProbeError::Ambiguous {
                query: "H".into(),
                candidates: vec!["H1 (a)".into(), "H2 (b)".into()],
            },
        })
        .to_string();
        assert!(strap.contains("by its id"), "{strap}");
        assert!(strap.contains("The trainer was not touched"), "{strap}");
        let trainer = explain(missing(Sensor::Trainer)).to_string();
        assert!(trainer.contains("Wake the trainer"), "{trainer}");
        let off = explain(OpenError {
            sensor: None,
            source: ProbeError::PoweredOff,
        })
        .to_string();
        assert!(off.contains("Turn Bluetooth on"), "{off}");
    }

    #[test]
    fn the_brake_comes_last_when_no_trainer_is_found() {
        let missing = || {
            explain(OpenError {
                sensor: Some(Sensor::Trainer),
                source: ProbeError::NotFound("T2".into()),
            })
        };
        let usual = missing().to_string();
        assert_eq!(last_words(missing(), false).to_string(), usual);
        let doubtful = last_words(missing(), true).to_string();
        assert!(doubtful.starts_with(&usual), "{doubtful}");
        assert_eq!(doubtful.lines().last(), Some(plain(DOUBT).as_str()));
    }
}
