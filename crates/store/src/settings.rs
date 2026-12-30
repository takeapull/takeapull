//! The rider's settings: what a ride needs that is set once.
//!
//! One JSON file, `settings.json`, in the data directory. It is local only:
//! it is never donated and nothing in it is copied into a session, except
//! the FTP a ride is scaled from, where it comes from, and the maximum heart
//! rate. The remembered devices are kept by their Bluetooth id,
//! which must never reach a session file.

use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use takeapull_core::session::{Background, FtpSource, Sensor};

use crate::Store;
use crate::rewrite::{rewrite, unread};

/// The settings file in the data directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// FTP values the app accepts, in watts.
pub const FTP_RANGE_W: RangeInclusive<u32> = 1..=2000;
/// The FTP as long as nobody has said it: a guess that is not too hard for
/// most.
pub const FTP_GUESS_W: u32 = 200;
/// Maximum heart rates the app accepts, in bpm.
pub const MAX_HR_RANGE_BPM: RangeInclusive<u32> = 100..=250;

/// What the rider set. Every value is optional; a missing file is the
/// default, with nothing set. Unknown fields in the file are ignored and
/// stay in it, so an older build can use the file of a newer one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Functional threshold power, in watts: what targets in % of FTP are
    /// scaled from.
    pub ftp_w: Option<u32>,
    /// Where that comes from, as far as this file says it: see
    /// [`Settings::background`].
    pub ftp_source: Option<FtpSource>,
    /// Maximum heart rate, in bpm.
    pub max_hr_bpm: Option<u32>,
    /// The trainer to ride when none is named.
    pub trainer: Option<KnownDevice>,
    /// The heart-rate sensor to read when none is named.
    pub heart_rate: Option<KnownDevice>,
    /// Who rides on the screen of the desktop app.
    pub rider: Figure,
    /// Whether tones say that a step ends. They do unless they were
    /// switched off.
    pub step_tones: Option<bool>,
    /// The desktop app moves only what a ride needs.
    pub less_motion: bool,
    /// The desktop app has shown its whole title. It does so once.
    pub title_seen: bool,
    /// Whether the desktop app asks GitHub for a newer version of itself.
    /// None as long as the rider has not decided: it asks the rider, and not
    /// GitHub.
    pub look_for_newer: Option<bool>,
    /// Whether the window of the desktop app fills the screen. It does
    /// unless the rider has left that.
    pub full_screen: Option<bool>,
    /// That window as it was last when it did not fill the screen.
    pub window: Option<WindowFrame>,
}

/// Where a window stood and how large it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowFrame {
    /// Width and height, in the pixels of the design.
    pub size: [u32; 2],
    /// As the system counts places. Not every system tells it.
    #[serde(default)]
    pub place: Option<[i32; 2]>,
}

/// One of the two riders the desktop app can draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Figure {
    Him,
    /// Also for one that only a later version of the app can draw.
    #[default]
    #[serde(other)]
    Her,
}

/// A remembered Bluetooth device. Local only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevice {
    /// The id that `takeapull scan` shows. On macOS it is an identifier the
    /// system gives the device, stable on this computer only; a device that
    /// changes its address shows up under a new one, which then replaces
    /// this.
    pub id: String,
    /// The name it advertised when it last connected: shown to the rider,
    /// and what finds the device again under a new id. Only a device
    /// advertising exactly this name, and the only one nearby that does,
    /// is taken for it.
    pub name: Option<String>,
    /// It is a trainer, and the check of the app has found that it works, at least in part.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub passed_check: bool,
}

impl Settings {
    /// The rider says what his FTP is.
    pub fn set_ftp(&mut self, ftp_w: u32) {
        (self.ftp_w, self.ftp_source) = (Some(ftp_w), Some(FtpSource::Manual));
    }

    /// Whoever starts with the guess of the app takes it. It stays a guess.
    pub fn accept_ftp(&mut self) {
        if self.ftp_w.is_none() {
            (self.ftp_w, self.ftp_source) = (Some(FTP_GUESS_W), Some(FtpSource::AppDefault));
        }
    }

    /// What a session says of the rider. An FTP that is not the guess is his
    /// own, whatever an earlier version has left here. Where that version wrote
    /// the guess, nobody knows.
    pub fn background(&self) -> Background {
        let source = match self.ftp_source {
            None | Some(FtpSource::AppDefault) if self.ftp_w != Some(FTP_GUESS_W) => {
                Some(FtpSource::Manual)
            }
            source => source,
        };
        Background {
            ftp_source: self.ftp_w.and(source),
            max_hr: self.max_hr_bpm,
            ..Background::default()
        }
    }

    /// Puts `device` in as the one to use for `sensor`. Whether that
    /// changed anything.
    pub fn remember(&mut self, sensor: Sensor, device: KnownDevice) -> bool {
        let slot = match sensor {
            Sensor::Trainer => &mut self.trainer,
            Sensor::HeartRate => &mut self.heart_rate,
        };
        let device = device.known_as(slot.as_ref());
        if slot.as_ref() == Some(&device) {
            return false;
        }
        *slot = Some(device);
        true
    }
}

impl KnownDevice {
    /// One that nothing else is known of.
    pub fn new(id: String, name: Option<String>) -> Self {
        Self {
            id,
            name,
            passed_check: false,
        }
    }

    /// This one, with what was known of it before if `before` is the same one. That can have had another id.
    pub fn known_as(self, before: Option<&Self>) -> Self {
        let is_same =
            |own: &&Self| own.id == self.id || self.name.is_some() && own.name == self.name;
        let passed = before.filter(is_same).is_some_and(|own| own.passed_check);
        Self {
            passed_check: self.passed_check || passed,
            ..self
        }
    }

    /// `name (id)`, or the id alone.
    pub fn label(&self) -> String {
        match &self.name {
            Some(name) => format!("{name} ({})", self.id),
            None => self.id.clone(),
        }
    }
}

impl Store {
    pub fn settings_path(&self) -> PathBuf {
        self.root().join(SETTINGS_FILE)
    }

    /// The settings, or the defaults when there is no settings file yet.
    pub fn settings(&self) -> io::Result<Settings> {
        let path = self.settings_path();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| unread(&path, &e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes the settings in one step: a reader sees the old file or the
    /// new one. Only what has changed is written, so that nothing a later
    /// version of the app has put there is lost. A file that cannot be read
    /// is an error and stays as it is.
    pub fn save_settings(&self, settings: &Settings) -> io::Result<()> {
        rewrite(&self.settings_path(), settings, 1)
    }

    /// Remembers `device` as the one to use for `sensor`, so that the next
    /// ride finds it without being told. Only the settings hold it: a
    /// session never names a device. Whether the settings changed; the
    /// file is left alone when they did not.
    pub fn remember_device(&self, sensor: Sensor, device: KnownDevice) -> io::Result<bool> {
        let mut settings = self.settings()?;
        let changed = settings.remember(sensor, device);
        if changed {
            self.save_settings(&settings)?;
        }
        Ok(changed)
    }

    /// Reads the settings, changes them with `change` and writes them back.
    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> io::Result<Settings> {
        let mut settings = self.settings()?;
        change(&mut settings);
        self.save_settings(&settings)?;
        Ok(settings)
    }
}
