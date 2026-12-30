//! `--trace FILE`: what the device tasks do with their links, one line
//! each, for a hardware test. Every status change, link attempt, failed
//! step with its cause, adapter state change and finding a device again;
//! for a ride also the events of the ride, with their session second, so
//! that the two line up.
//!
//! Of the trainer it has as well what was asked and what came back, in that
//! order: every write to the control point, a target with its watts, and the
//! how manieth try it was; every answer, its result and after how many
//! milliseconds, or that none came in time; and every message with which the
//! trainer says by itself what has changed on it. The time of a line is that at
//! which it went out or came in, not that of writing the file.
//!
//! The file is local and written only when asked for. It names a device's
//! role, never its name, id or serial, and has no reading of a sensor, so it
//! can be shared as it is. The watts in it are the targets of the ride. It is
//! not part of a session.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use takeapull_ble::device::{DeviceKind, Trace, TraceSender};
use takeapull_engine::{EngineEvent, EventKind};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{Instant, timeout};

/// How long the last lines may take to be written at the end.
const FINISH_TIMEOUT: Duration = Duration::from_secs(5);

/// A trace file, created and not yet written to.
pub struct TraceFile {
    file: BufWriter<File>,
    path: PathBuf,
    start: Instant,
}

impl TraceFile {
    /// Creates the file, so that a path that cannot be written fails
    /// before any device is touched. Times in it count from now.
    pub fn create(path: &Path) -> io::Result<Self> {
        Ok(Self {
            file: BufWriter::new(File::create(path)?),
            path: path.to_path_buf(),
            start: Instant::now(),
        })
    }

    /// Writes what comes from the devices that get the sender, and from
    /// [`TraceWriter::ride_event`], as it comes. Call it inside a tokio
    /// runtime.
    pub fn start(self) -> (TraceWriter, TraceSender) {
        let (links, links_rx) = mpsc::unbounded_channel();
        let (ride, ride_rx) = mpsc::unbounded_channel();
        let path = self.path.clone();
        let task = tokio::spawn(write_lines(self, links_rx, ride_rx));
        (TraceWriter { ride, task, path }, links)
    }

    fn line(&mut self, at: Instant, source: &str, text: &str) -> io::Result<()> {
        let seconds = at.saturating_duration_since(self.start).as_secs_f64();
        writeln!(self.file, "{seconds:>9.3}  {source:<10}  {text}")?;
        // A line at a time: a crash or Ctrl-C keeps what came before.
        self.file.flush()?;
        Ok(())
    }
}

/// A trace file being written.
pub struct TraceWriter {
    ride: mpsc::UnboundedSender<(Instant, &'static str, String)>,
    task: JoinHandle<io::Result<()>>,
    path: PathBuf,
}

impl TraceWriter {
    /// Adds a ride event that tells what the ride made of the devices.
    pub fn ride_event(&self, event: &EngineEvent) {
        if let Some(text) = ride_text(event) {
            self.note("ride", text);
        }
    }

    /// Adds a line of the client's own, such as how late a second came, with
    /// the time of this call. `source` says what it is about. No name, id or
    /// serial goes into it either.
    pub fn note(&self, source: &'static str, text: String) {
        let _ = self.ride.send((Instant::now(), source, text));
    }

    /// Writes what is left, once the devices are gone, and returns the
    /// path.
    pub async fn finish(self) -> io::Result<PathBuf> {
        drop(self.ride);
        match timeout(FINISH_TIMEOUT, self.task).await {
            Ok(Ok(written)) => written.map(|()| self.path),
            Ok(Err(_)) => Err(io::Error::other("the trace writer failed")),
            Err(_) => Err(io::Error::other(format!(
                "the trace was still being written after {} s",
                FINISH_TIMEOUT.as_secs()
            ))),
        }
    }
}

async fn write_lines(
    mut file: TraceFile,
    mut links: mpsc::UnboundedReceiver<Trace>,
    mut ride: mpsc::UnboundedReceiver<(Instant, &'static str, String)>,
) -> io::Result<()> {
    loop {
        let (at, source, text) = tokio::select! {
            Some(own) = links.recv() => (own.at, device_label(own.device), own.kind.to_string()),
            Some(own) = ride.recv() => own,
            else => return Ok(()),
        };
        // The links must not wait for the disk.
        let line = spawn_blocking(move || file.line(at, source, &text).map(|()| file));
        file = line.await??;
    }
}

fn device_label(device: DeviceKind) -> &'static str {
    match device {
        DeviceKind::Trainer => "trainer",
        DeviceKind::HeartRate => "heart_rate",
    }
}

/// The line for a ride event that tells what the ride made of the
/// devices, with its session second.
fn ride_text(event: &EngineEvent) -> Option<String> {
    let what = match &event.kind {
        EventKind::Started => "started".to_string(),
        EventKind::Paused { cause } => format!("pause {}", cause.as_str()),
        EventKind::Resumed { cause, paused_s } => {
            format!("resume {} after {paused_s} s", cause.as_str())
        }
        EventKind::SensorDropped { sensor } => format!("sensor_drop {}", sensor.as_str()),
        EventKind::SensorReconnected { sensor, dropped_s } => {
            format!("sensor_reconnect {} after {dropped_s} s", sensor.as_str())
        }
        EventKind::StepSkipped { from, .. } => format!("step_skip from {from}"),
        EventKind::Finished { .. } => "finished".to_string(),
        _ => return None,
    };
    Some(match event.t_s {
        Some(t_s) => format!("t_s {t_s}: {what}"),
        None => what,
    })
}

#[cfg(test)]
mod tests {
    use takeapull_ble::device::TraceKind;
    use takeapull_core::device::Status;
    use takeapull_core::session::{PauseCause, Sensor};

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn lines_from_the_devices_and_the_ride() {
        let dir = std::env::temp_dir().join(format!("takeapull-trace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("trace.txt");
        let file = TraceFile::create(&path).unwrap();
        let (writer, tx) = file.start();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        tx.send(Trace {
            at: Instant::now(),
            device: DeviceKind::Trainer,
            kind: TraceKind::Status(Status::Lost),
        })
        .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        writer.ride_event(&EngineEvent {
            t_s: Some(101),
            kind: EventKind::Paused {
                cause: PauseCause::TrainerLost,
            },
        });
        writer.ride_event(&EngineEvent {
            t_s: Some(102),
            kind: EventKind::DeviceStatus {
                sensor: Sensor::HeartRate,
                status: Status::Lost,
            },
        });
        drop(tx);
        assert_eq!(writer.finish().await.unwrap(), path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "    1.500  trainer     status lost\n    1.510  ride        t_s 101: pause trainer_lost\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
