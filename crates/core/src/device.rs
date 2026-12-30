//! The device boundary: what a trainer or a sensor sends to the engine, and
//! what the engine asks of it.
//!
//! A device runs as its own task. It receives [`Command`]s on one channel and
//! sends [`DeviceEvent`]s on another. Closing the command channel asks the
//! device to shut down: a trainer stops, gives up control and disconnects,
//! and the device closes its event channel when it is done. The channels
//! themselves belong to the runtime the app uses; this module holds only the
//! data that crosses them, so a real Bluetooth device and a simulated one on
//! a virtual clock look the same to whoever drives them.
//!
//! Readings carry no timestamp. Whoever consumes them stamps them with its
//! own clock.
//!
//! A trainer is only listened to until it is asked for something: the first
//! command takes control, and [`Command::Release`] gives it back while the
//! link stays. So one link serves one ride after another.

use std::io;
use std::time::SystemTime;

use crate::session::{ControlProtocol, PowerSource};

/// What the platform calls a device. Local only: it names the device, so it
/// never goes into a session or a trace. A client keeps it in the settings,
/// to find the device again.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Identity {
    pub id: String,
    /// The full name it advertises, once known.
    pub name: Option<String>,
}

impl Identity {
    /// `name (id)`.
    pub fn label(&self) -> String {
        format!(
            "{} ({})",
            self.name.as_deref().unwrap_or("(no name)"),
            self.id
        )
    }
}

/// Whether the computer's Bluetooth can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdapterState {
    On,
    Off,
    /// The system does not let this app use Bluetooth.
    NotAllowed,
    /// The computer has no Bluetooth adapter.
    Missing,
    /// Not known yet, or on its way from one state to another. On macOS it
    /// stays so while the system asks the rider for permission.
    Unknown,
}

/// A device heard nearby.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub device: Identity,
    /// Signal strength, in dBm, when the platform reported it.
    pub rssi: Option<i16>,
}

/// What a device can be asked for: mostly a value to hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    /// Hold this power, whatever the cadence: ERG mode.
    SetTargetPower { watts: u16 },
    /// Hold this resistance level. Unitless, on the scale of
    /// [`Capabilities::resistance_range`].
    SetResistance { level: f64 },
    /// Start the trainer, or resume it after [`Command::Stop`]. A trainer
    /// starts on its own once it is in control, so this is needed only after
    /// a stop.
    Start,
    /// Stop the trainer: it no longer holds a target until the next
    /// [`Command::Start`].
    Stop,
    /// Stop the trainer, forget its target and give up control, and keep the
    /// link. The device answers with [`DeviceEvent::Released`]. The next
    /// command takes control again.
    Release,
    /// Say your make. The device answers with [`DeviceEvent::Details`] within
    /// some seconds, whatever comes of it, unless its link goes before it has
    /// said anything. Some devices never answer and take their link with them,
    /// so nobody asks while it is needed. The next command cuts the question
    /// short.
    Describe,
}

/// Where the link to a device stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Looking for the device or opening the first link to it.
    Connecting,
    /// Linked and sending readings. A trainer has not granted control: it was
    /// not asked for it, or refused it, or took it back.
    Connected,
    /// Linked, and the trainer has granted control: commands are applied.
    /// Sensors never reach this state.
    InControl,
    /// The link dropped. A reconnect follows.
    Lost,
    /// Trying to link again after a loss.
    Reconnecting,
}

/// Why an attempt to link to a device failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Absence {
    /// It is not on the air: asleep, out of reach, or linked to another app
    /// or computer. Those cannot be told apart, because a device that is
    /// linked elsewhere usually stops advertising.
    NotSeen,
    /// It is on the air and does not let itself be linked, or its services do
    /// not answer.
    NoAnswer,
    /// It is not there under the id it had, and more than one device nearby
    /// has its name.
    Ambiguous,
}

/// A heart-rate reading.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HeartRate {
    /// Beats per minute.
    pub bpm: u16,
    /// Beat-to-beat intervals received with this reading, in 1/1024 s,
    /// oldest first. Often empty: not every reading carries one, and not
    /// every sensor sends them.
    pub rr_1024: Vec<u16>,
}

/// A beat-to-beat interval of 1/1024 s in milliseconds.
pub fn rr_ms(rr_1024: u16) -> f64 {
    f64::from(rr_1024) * 1000.0 / 1024.0
}

/// What a device measured, as one message. A field is `None` when the
/// device did not report it in this message.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reading {
    /// Instantaneous power, in watts.
    pub power_w: Option<i32>,
    /// Cadence, in revolutions per minute.
    pub cadence_rpm: Option<f64>,
    /// Speed, in km/h.
    pub speed_kph: Option<f64>,
    pub heart_rate: Option<HeartRate>,
}

impl Reading {
    /// The pedals turn. `cadence_rpm`: the last one of this device, if that is
    /// only some seconds old. It may come in messages of its own, and what the
    /// others say of a wheel that runs on is then no pedalling.
    pub fn pedalling(&self, cadence_rpm: Option<f64>) -> bool {
        let cadence_rpm = self.cadence_rpm.or(cadence_rpm);
        pedalling(cadence_rpm, self.power_w, self.speed_kph)
    }
}

/// Where no cadence says so, the pedals turn from this power on: a trainer
/// may report a few watts while its wheel runs down or stands still.
pub const PEDALLING_W: i32 = 10;
/// Or from this speed on: a trainer that is asked for 0 W may report just that
/// under turning pedals. A slow rider in the lowest gear is faster.
pub const PEDALLING_KPH: f64 = 8.0;

/// The pedals turn: by the cadence, or where there is none by the power and the
/// speed.
pub fn pedalling(cadence_rpm: Option<f64>, power_w: Option<i32>, speed_kph: Option<f64>) -> bool {
    match cadence_rpm {
        Some(rpm) => rpm > 0.0,
        None => {
            power_w.is_some_and(|w| w >= PEDALLING_W)
                || speed_kph.is_some_and(|kph| kph >= PEDALLING_KPH)
        }
    }
}

/// So many readings in a row with power and a cadence of 0 are more than a
/// wheel that runs down: a minute at the usual 2 Hz.
const NO_WHEEL_RUNS_ON: u8 = 120;

/// Takes out of the readings of a trainer the cadence of 0 that nobody
/// measured: some send it for want of a sensor.
#[derive(Debug, Default)]
pub struct CadenceCheck {
    /// It has sent a cadence above 0.
    measures: bool,
    /// The last power and the last speed, which may come in readings of their
    /// own.
    power_w: i32,
    speed_kph: f64,
    /// Readings in a row with power and a cadence of 0.
    doubtful: u8,
}

impl CadenceCheck {
    pub fn check(&mut self, mut reading: Reading) -> Reading {
        self.power_w = reading.power_w.unwrap_or(self.power_w);
        self.speed_kph = reading.speed_kph.unwrap_or(self.speed_kph);
        let Some(rpm) = reading.cadence_rpm else {
            return reading;
        };
        self.measures |= rpm > 0.0;
        let is_doubtful = rpm <= 0.0 && self.power_w >= PEDALLING_W;
        self.doubtful = if is_doubtful {
            self.doubtful.saturating_add(1)
        } else {
            0
        };
        let turns = pedalling(None, Some(self.power_w), Some(self.speed_kph));
        if !self.measures && turns || self.doubtful > NO_WHEEL_RUNS_ON {
            reading.cadence_rpm = None;
        }
        reading
    }
}

/// The power targets a trainer accepts, in watts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerRange {
    pub min_w: u16,
    pub max_w: u16,
    /// The smallest change the trainer accepts; at least 1.
    pub step_w: u16,
}

impl PowerRange {
    /// The nearest target the trainer accepts: `watts` limited to the range
    /// and rounded to a whole step above the minimum.
    pub fn clamp(&self, watts: u16) -> u16 {
        let max = self.max_w.max(self.min_w);
        let limited = watts.clamp(self.min_w, max);
        let step = u32::from(self.step_w.max(1));
        let above_min = u32::from(limited - self.min_w);
        let rounded = u32::from(self.min_w) + (above_min + step / 2) / step * step;
        // Rounding up may pass the maximum when the range is not a whole
        // number of steps; step back down then.
        let watts = if rounded > u32::from(max) {
            u32::from(limited) - above_min % step
        } else {
            rounded
        };
        u16::try_from(watts).unwrap_or(max)
    }
}

/// The resistance levels a trainer accepts. Unitless: the scale is the
/// trainer's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResistanceRange {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl ResistanceRange {
    /// `level` limited to the range.
    pub fn clamp(&self, level: f64) -> f64 {
        level.clamp(self.min, self.max.max(self.min))
    }
}

/// What a device can do. Sent after every connect, because a reconnect may
/// find the device changed, for example after a firmware update.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Capabilities {
    /// Takes [`Command::SetTargetPower`].
    pub target_power: bool,
    /// Takes [`Command::SetResistance`].
    pub target_resistance: bool,
    /// `None` when the device does not say.
    pub power_range: Option<PowerRange>,
    /// `None` when the device does not say.
    pub resistance_range: Option<ResistanceRange>,
    /// What it takes targets by. `None` when that is not known.
    pub control_protocol: Option<ControlProtocol>,
    /// Where its power comes from. `None` when that is not known.
    pub power_source: Option<PowerSource>,
}

/// What a device says of its make. Never its name, its address or a serial
/// number: these are for a session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Details {
    pub make: Option<String>,
    pub model: Option<String>,
    pub firmware: Option<String>,
    pub hardware: Option<String>,
}

/// Something asked of a device that it can refuse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request {
    /// Taking control of a trainer, which happens before the first command,
    /// on every reconnect after it, and when control was lost.
    TakeControl,
    Command(Command),
    /// Giving control back: on [`Command::Release`] and when shutting down.
    Release,
}

/// Why a device did not do what it was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The device does not support it.
    NotSupported,
    /// The device rejected the value.
    InvalidParameter,
    /// The device tried and failed.
    Failed,
    /// The device has given control to someone else.
    NotPermitted,
    /// The device did not answer, even after retries.
    NoResponse,
}

/// A change the device reports that the commands sent to it do not explain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The trainer took control away, for example because another app took
    /// it. It is taken back on the next command.
    ControlLost,
    /// The trainer reports a target power other than the one sent, for
    /// example because another app set it.
    TargetPowerChanged { watts: i32 },
    /// The trainer was reset and dropped its targets and control.
    Reset,
    /// Stopped on the trainer itself.
    StoppedOnDevice,
    /// Paused on the trainer itself.
    PausedOnDevice,
    /// Started or resumed on the trainer itself.
    StartedOnDevice,
}

/// What a trainer holds of ours, as far as it says so itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hold {
    /// Nothing: it was never asked, or has confirmed that it stopped or was
    /// reset, or says so itself.
    #[default]
    Nothing,
    /// Its first target is under way: it may be on the brake before there is an
    /// answer, and that is no reason to worry.
    Coming,
    /// The power target it has confirmed, in watts.
    Power(u16),
    /// It has put a load of ours aside by itself: it has paused, or somebody
    /// else has given it other watts. It may take that load up again without a
    /// word, when the pedals turn or a key is pressed on it.
    Aside,
    /// Nobody knows. It refused the last target or never answered, and may
    /// still hold the one before. Or it was told to stop and never answered. Or
    /// its link went.
    Unsure,
}

impl Hold {
    /// The power target that is certainly held.
    pub fn watts(self) -> Option<u16> {
        match self {
            Self::Power(watts) => Some(watts),
            Self::Nothing | Self::Coming | Self::Aside | Self::Unsure => None,
        }
    }
}

/// A trainer that has not confirmed that it let go: it may still brake for a
/// target of ours. Or one that has a load right now, and nobody doubts it: a
/// program that is killed cannot say so any more. Local only, like the id in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doubt {
    /// Its [`Identity::id`].
    pub trainer: String,
    /// Since when nobody knows.
    pub since: SystemTime,
    /// The end of the ride or check that it comes from.
    pub ridden: SystemTime,
    /// The program that wrote it has a load on it, since then. Whoever reads that
    /// comes after a program that was killed, and when that was nobody knows.
    pub is_held: bool,
}

/// Where a [`Doubt`] outlives the program that had it, for the next one that
/// links to the trainer.
pub trait Doubts: Send {
    /// Those that were left, in any order, and nothing that a program holds which
    /// still runs.
    fn read(&mut self) -> io::Result<Vec<Doubt>>;
    /// Keeps this one, in place of an earlier one about the same trainer.
    fn keep(&mut self, doubt: &Doubt) -> io::Result<()>;
    /// The trainer has confirmed that it let go, or nobody has to know any more.
    fn end(&mut self, trainer: &str) -> io::Result<()>;
}

/// What a device sends.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceEvent {
    Status(Status),
    Capabilities(Capabilities),
    /// The answer to [`Command::Describe`]. Empty if the device says nothing.
    Details(Details),
    Reading(Reading),
    /// A target power outside what the trainer accepts was replaced by the
    /// nearest one it does accept.
    TargetClamped {
        requested_w: u16,
        applied_w: u16,
    },
    /// The device refused a request or did not answer it.
    Refused {
        request: Request,
        reason: Refusal,
    },
    Notice(Notice),
    /// The link stands still: the device owes an answer, and the system does not
    /// end the link over that, as on Windows. Nothing gets to the device before it
    /// has answered or its link has gone, and one of [`DeviceEvent::Capabilities`]
    /// and [`Status::Lost`] says which.
    Blocked,
    /// What the trainer holds of ours, when that changes.
    Holding(Hold),
    /// The answer to [`Command::Release`]: nobody waits for the trainer any
    /// longer. It is no word about the brake: what the trainer holds then is
    /// what [`DeviceEvent::Holding`] said last. One that confirmed holds
    /// nothing of ours. One that does not confirm is let go by dropping its
    /// link, and this follows. One that cannot be asked, because it gave no
    /// control or its link stands still, keeps what it had. It is also the
    /// last word of every device that shuts down, before its link is closed:
    /// nothing after it changes what the trainer holds.
    Released,
    /// The device could not be linked, and why, when that changes. The next
    /// attempt follows.
    Absent(Absence),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cadence_of_0_under_power_is_none_until_one_was_measured() {
        let read = |cadence_rpm, power_w| Reading {
            cadence_rpm,
            power_w,
            ..Reading::default()
        };
        let mut own = CadenceCheck::default();
        let mut sent = |cadence, power| own.check(read(cadence, power)).cadence_rpm;
        assert_eq!(sent(Some(0.0), Some(4)), Some(0.0));
        assert_eq!(sent(Some(0.0), Some(150)), None);
        // From a trainer that sends the two apart.
        assert_eq!(sent(None, Some(150)), None);
        assert_eq!(sent(Some(0.0), None), None);
        assert_eq!(sent(Some(80.0), Some(150)), Some(80.0));
        // Now it is the wheel that runs down, but not for ever.
        for _ in 0..NO_WHEEL_RUNS_ON {
            assert_eq!(sent(Some(0.0), Some(60)), Some(0.0));
        }
        assert_eq!(sent(Some(0.0), Some(60)), None);
        assert_eq!(sent(Some(0.0), Some(0)), Some(0.0));
        assert_eq!(sent(Some(0.0), Some(60)), Some(0.0));

        // One that is asked for 0 W, and sends its speed apart too.
        let mut own = CadenceCheck::default();
        own.check(Reading {
            speed_kph: Some(25.0),
            ..Reading::default()
        });
        assert_eq!(own.check(read(Some(0.0), Some(0))).cadence_rpm, None);
    }

    #[test]
    fn power_clamped_to_range() {
        let range = PowerRange {
            min_w: 0,
            max_w: 2000,
            step_w: 1,
        };
        assert_eq!(range.clamp(150), 150);
        assert_eq!(range.clamp(2500), 2000);
        let range = PowerRange {
            min_w: 50,
            max_w: 1000,
            step_w: 1,
        };
        assert_eq!(range.clamp(10), 50);
    }

    #[test]
    fn power_rounded_to_step() {
        let range = PowerRange {
            min_w: 0,
            max_w: 1000,
            step_w: 5,
        };
        assert_eq!(range.clamp(152), 150);
        assert_eq!(range.clamp(153), 155);
        let range = PowerRange {
            min_w: 10,
            max_w: 98,
            step_w: 10,
        };
        // 98 is not on a step above 10; the nearest step below the maximum.
        assert_eq!(range.clamp(97), 90);
        assert_eq!(range.clamp(94), 90);
        assert_eq!(range.clamp(25), 30);
    }

    #[test]
    fn degenerate_ranges_do_not_panic() {
        let range = PowerRange {
            min_w: 100,
            max_w: 50,
            step_w: 0,
        };
        assert_eq!(range.clamp(0), 100);
        assert_eq!(range.clamp(500), 100);
        assert_eq!(
            PowerRange {
                min_w: 0,
                max_w: u16::MAX,
                step_w: u16::MAX,
            }
            .clamp(40_000),
            u16::MAX
        );
    }

    #[test]
    fn resistance_clamped() {
        let range = ResistanceRange {
            min: 0.1,
            max: 1.0,
            step: 0.1,
        };
        assert_eq!(range.clamp(2.0), 1.0);
        assert_eq!(range.clamp(0.0), 0.1);
    }
}
