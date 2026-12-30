//! `takeapull config`: shows and changes the rider's settings.

use anyhow::{Context, bail};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::json;
use takeapull_store::{FTP_RANGE_W, KnownDevice, MAX_HR_RANGE_BPM, Settings, Store};

use crate::data::DataDirArgs;
use crate::output::{Output, OutputArgs, print_line};

#[derive(Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Print the settings and where they are kept.
    Show {
        #[command(flatten)]
        data: DataDirArgs,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Change one setting.
    Set {
        key: Key,
        /// Watts for ftp, bpm for max-hr, a device id as shown by `scan`
        /// for trainer and hr.
        value: String,
        #[command(flatten)]
        data: DataDirArgs,
    },
    /// Clear one setting.
    Unset {
        key: Key,
        #[command(flatten)]
        data: DataDirArgs,
    },
}

/// A setting.
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub enum Key {
    /// Functional threshold power, in watts. `ride` uses it when --ftp is
    /// not given.
    Ftp,
    /// Maximum heart rate, in bpm.
    MaxHr,
    /// The trainer `ride` connects to when --trainer is not given.
    /// Remembered by itself once a trainer connects.
    Trainer,
    /// The heart-rate sensor `ride` reads when --hr is not given.
    /// Remembered by itself once a sensor connects.
    Hr,
}

impl Key {
    fn name(self) -> &'static str {
        match self {
            Self::Ftp => "ftp",
            Self::MaxHr => "max-hr",
            Self::Trainer => "trainer",
            Self::Hr => "hr",
        }
    }
}

pub fn run(args: ConfigArgs) -> anyhow::Result<()> {
    match args.action {
        Action::Show { data, output } => {
            let store = data.open()?;
            let settings = read(&store)?;
            let mut out = Output::new(output.out.as_deref())?;
            show(&mut out, &store, &settings, output.json)?;
            out.finish()
        }
        Action::Set { key, value, data } => {
            let store = data.open()?;
            let mut settings = read(&store)?;
            set(&mut settings, key, &value)?;
            save(&store, &settings)?;
            print_line(format!("{} = {}", key.name(), describe(&settings, key)));
            Ok(())
        }
        Action::Unset { key, data } => {
            let store = data.open()?;
            let mut settings = read(&store)?;
            unset(&mut settings, key);
            save(&store, &settings)?;
            print_line(format!("{} cleared", key.name()));
            Ok(())
        }
    }
}

pub fn read(store: &Store) -> anyhow::Result<Settings> {
    store.settings().context("cannot read the settings")
}

fn save(store: &Store, settings: &Settings) -> anyhow::Result<()> {
    store.save_settings(settings).with_context(|| {
        format!(
            "cannot write the settings to {}",
            store.settings_path().display()
        )
    })
}

/// Changes one setting from its text on the command line.
fn set(settings: &mut Settings, key: Key, value: &str) -> anyhow::Result<()> {
    let value = value.trim();
    let number = |range: &std::ops::RangeInclusive<u32>, unit: &str| -> anyhow::Result<u32> {
        match value.parse::<u32>() {
            Ok(n) if range.contains(&n) => Ok(n),
            _ => bail!(
                "{} must be a whole number from {} to {} {unit}, not {value:?}",
                key.name(),
                range.start(),
                range.end()
            ),
        }
    };
    let device = || -> anyhow::Result<KnownDevice> {
        if value.is_empty() {
            bail!(
                "{} needs a device id, as `takeapull scan` shows it",
                key.name()
            );
        }
        Ok(KnownDevice::new(value.to_owned(), None))
    };
    match key {
        Key::Ftp => settings.set_ftp(number(&FTP_RANGE_W, "W")?),
        Key::MaxHr => settings.max_hr_bpm = Some(number(&MAX_HR_RANGE_BPM, "bpm")?),
        Key::Trainer => settings.trainer = Some(device()?),
        Key::Hr => settings.heart_rate = Some(device()?),
    }
    Ok(())
}

fn unset(settings: &mut Settings, key: Key) {
    match key {
        Key::Ftp => (settings.ftp_w, settings.ftp_source) = (None, None),
        Key::MaxHr => settings.max_hr_bpm = None,
        Key::Trainer => settings.trainer = None,
        Key::Hr => settings.heart_rate = None,
    }
}

/// The value of one setting, for people.
fn describe(settings: &Settings, key: Key) -> String {
    let device = |d: &Option<KnownDevice>| d.as_ref().map(KnownDevice::label);
    match key {
        Key::Ftp => settings.ftp_w.map(|w| format!("{w} W")),
        Key::MaxHr => settings.max_hr_bpm.map(|b| format!("{b} bpm")),
        Key::Trainer => device(&settings.trainer),
        Key::Hr => device(&settings.heart_rate),
    }
    .unwrap_or_else(|| "not set".into())
}

fn show(out: &mut Output, store: &Store, settings: &Settings, json: bool) -> anyhow::Result<()> {
    let path = store.settings_path();
    if json {
        return out.json(&json!({
            "type": "settings",
            "ftp_w": settings.ftp_w,
            "max_hr_bpm": settings.max_hr_bpm,
            "trainer": settings.trainer,
            "heart_rate": settings.heart_rate,
            "file": path,
        }));
    }
    for key in Key::value_variants() {
        out.line(format!("{:<8} {}", key.name(), describe(settings, *key)))?;
    }
    out.line(format!("Kept in {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_checks_the_value() {
        let mut s = Settings::default();
        set(&mut s, Key::Ftp, " 250 ").unwrap();
        assert_eq!(s.ftp_w, Some(250));
        assert!(set(&mut s, Key::Ftp, "0").is_err());
        assert!(set(&mut s, Key::Ftp, "250W").is_err());
        assert!(set(&mut s, Key::MaxHr, "50").is_err());
        set(&mut s, Key::MaxHr, "185").unwrap();
        assert_eq!(s.max_hr_bpm, Some(185));
        assert!(set(&mut s, Key::Trainer, " ").is_err());
        set(&mut s, Key::Hr, "hr-id").unwrap();
        assert_eq!(s.heart_rate.as_ref().unwrap().id, "hr-id");
        // A failed set changes nothing.
        assert_eq!(s.ftp_w, Some(250));
        unset(&mut s, Key::Ftp);
        assert_eq!(s.ftp_w, None);
        assert_eq!(describe(&s, Key::Ftp), "not set");
        assert_eq!(describe(&s, Key::MaxHr), "185 bpm");
    }
}
