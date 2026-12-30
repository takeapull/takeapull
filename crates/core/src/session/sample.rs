//! One `stream` row, and its CSV form.

use std::fmt::Write as _;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// One second of a session: a `stream` row with the columns the app records
/// today. A missing value is `None`, never 0.
///
/// A reading column holds the mean of the readings received in that second;
/// when none came, the last reading if it is at most 2 s old; otherwise
/// nothing. Rows continue through pauses, with `paused` set.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Sample {
    /// Seconds from session start: 0 for the first row.
    pub t_s: u32,
    /// The prescription step of this second: the one played, or during a
    /// pause the one the workout stopped in.
    pub step_index: Option<u32>,
    /// The power target the app sent for this second, in watts, after easing
    /// and clamping. `None` when ERG is off.
    pub target_power_w: Option<u16>,
    pub power_w: Option<i32>,
    pub hr_bpm: Option<u16>,
    pub cadence_rpm: Option<f64>,
    pub speed_kph: Option<f64>,
    pub paused: bool,
    /// The trainer was holding a power target from the app.
    pub erg_on: bool,
    /// How many power readings arrived in this second. With 0, `power_w` is
    /// the last one before it, or nothing. `None` in a file from before the
    /// column was there.
    pub power_readings: Option<u32>,
}

/// A CSV line that is not a [`Sample`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CsvError {
    #[error("missing column `{0}`")]
    MissingColumn(&'static str),
    #[error("{expected} fields expected, {found} found")]
    FieldCount { expected: usize, found: usize },
    #[error("column `{column}`: cannot read `{value}`")]
    Value { column: &'static str, value: String },
}

impl Sample {
    /// The columns, in the order they are written, named as in `stream`.
    pub const COLUMNS: [&'static str; 10] = [
        "t_s",
        "step_index",
        "target_power_w",
        "power_w",
        "hr_bpm",
        "cadence_rpm",
        "speed_kph",
        "paused",
        "erg_on",
        "power_readings",
    ];

    /// The header line, without a line feed.
    pub fn csv_header() -> String {
        Self::COLUMNS.join(",")
    }

    /// The row as a CSV line, without a line feed. Missing values are empty
    /// fields; flags are `1` and `0`; numbers are written so that reading
    /// them back gives the same value.
    pub fn to_csv(&self) -> String {
        fn opt<T: std::fmt::Display>(line: &mut String, value: Option<T>) {
            if let Some(v) = value {
                let _ = write!(line, "{v}");
            }
            line.push(',');
        }
        let mut line = String::with_capacity(48);
        let _ = write!(line, "{},", self.t_s);
        opt(&mut line, self.step_index);
        opt(&mut line, self.target_power_w);
        opt(&mut line, self.power_w);
        opt(&mut line, self.hr_bpm);
        opt(&mut line, self.cadence_rpm);
        opt(&mut line, self.speed_kph);
        line.push(if self.paused { '1' } else { '0' });
        line.push(',');
        line.push(if self.erg_on { '1' } else { '0' });
        line.push(',');
        if let Some(count) = self.power_readings {
            let _ = write!(line, "{count}");
        }
        line
    }

    /// Reads a CSV line written under `header`. Columns are found by name,
    /// so a file with more or reordered columns still reads. So does one
    /// without `power_readings`, which came later than the others.
    pub fn from_csv(header: &str, line: &str) -> Result<Self, CsvError> {
        let names: Vec<&str> = header.trim_end_matches('\r').split(',').collect();
        let fields: Vec<&str> = line.trim_end_matches('\r').split(',').collect();
        if fields.len() != names.len() {
            return Err(CsvError::FieldCount {
                expected: names.len(),
                found: fields.len(),
            });
        }
        let field = |column: &'static str| -> Result<&str, CsvError> {
            names
                .iter()
                .position(|n| *n == column)
                .map(|i| fields[i])
                .ok_or(CsvError::MissingColumn(column))
        };
        fn parse<T: FromStr>(column: &'static str, text: &str) -> Result<Option<T>, CsvError> {
            if text.is_empty() {
                return Ok(None);
            }
            text.parse().map(Some).map_err(|_| CsvError::Value {
                column,
                value: text.to_owned(),
            })
        }
        let flag = |column: &'static str| -> Result<bool, CsvError> {
            match field(column)? {
                "1" => Ok(true),
                "0" | "" => Ok(false),
                other => Err(CsvError::Value {
                    column,
                    value: other.to_owned(),
                }),
            }
        };
        let col = |c: &'static str| field(c).map(|text| (c, text));
        let (c, t) = col("t_s")?;
        Ok(Self {
            t_s: parse(c, t)?.ok_or(CsvError::Value {
                column: "t_s",
                value: String::new(),
            })?,
            step_index: col("step_index").and_then(|(c, t)| parse(c, t))?,
            target_power_w: col("target_power_w").and_then(|(c, t)| parse(c, t))?,
            power_w: col("power_w").and_then(|(c, t)| parse(c, t))?,
            hr_bpm: col("hr_bpm").and_then(|(c, t)| parse(c, t))?,
            cadence_rpm: col("cadence_rpm").and_then(|(c, t)| parse(c, t))?,
            speed_kph: col("speed_kph").and_then(|(c, t)| parse(c, t))?,
            paused: flag("paused")?,
            erg_on: flag("erg_on")?,
            power_readings: match col("power_readings") {
                Ok((c, t)) => parse(c, t)?,
                Err(_) => None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_round_trip() {
        let header = Sample::csv_header();
        assert_eq!(
            header,
            "t_s,step_index,target_power_w,power_w,hr_bpm,cadence_rpm,speed_kph,paused,erg_on,power_readings"
        );
        let full = Sample {
            t_s: 3599,
            step_index: Some(7),
            target_power_w: Some(238),
            power_w: Some(241),
            hr_bpm: Some(152),
            cadence_rpm: Some(88.3),
            speed_kph: Some(31.27),
            paused: false,
            erg_on: true,
            power_readings: Some(4),
        };
        assert_eq!(full.to_csv(), "3599,7,238,241,152,88.3,31.27,0,1,4");
        let empty = Sample {
            t_s: 12,
            paused: true,
            ..Sample::default()
        };
        assert_eq!(empty.to_csv(), "12,,,,,,,1,0,");
        // one that still stands is not one that nobody counted
        let stands = Sample {
            power_readings: Some(0),
            ..full.clone()
        };
        for sample in [full, empty, stands] {
            assert_eq!(Sample::from_csv(&header, &sample.to_csv()), Ok(sample));
        }
    }

    #[test]
    fn a_file_from_before_the_readings_were_counted_still_reads() {
        let before =
            "t_s,step_index,target_power_w,power_w,hr_bpm,cadence_rpm,speed_kph,paused,erg_on";
        let own = Sample::from_csv(before, "3599,7,238,241,152,88.3,31.27,0,1").unwrap();
        assert_eq!((own.power_w, own.erg_on), (Some(241), true));
        assert_eq!(own.power_readings, None);
    }

    #[test]
    fn columns_found_by_name() {
        let header = "power_w,t_s,paused,erg_on,step_index,target_power_w,hr_bpm,cadence_rpm,speed_kph,extra";
        let s = Sample::from_csv(header, "150,4,0,1,0,150,,90,30,x\r").unwrap();
        assert_eq!(s.t_s, 4);
        assert_eq!(s.power_w, Some(150));
        assert_eq!(s.hr_bpm, None);
        assert!(s.erg_on);
    }

    #[test]
    fn bad_lines_are_errors() {
        let header = Sample::csv_header();
        assert_eq!(
            Sample::from_csv(&header, "1,2,3"),
            Err(CsvError::FieldCount {
                expected: 10,
                found: 3
            })
        );
        assert!(matches!(
            Sample::from_csv(&header, "1,,,abc,,,,0,0,"),
            Err(CsvError::Value {
                column: "power_w",
                ..
            })
        ));
        assert!(Sample::from_csv(&header, ",,,,,,,0,0,").is_err());
        assert!(Sample::from_csv(&header, "1,,,,,,,2,0,").is_err());
        assert!(Sample::from_csv(&header, "1,,,,,,,0,0,x").is_err());
        assert_eq!(
            Sample::from_csv("t_s,paused", "1,0"),
            Err(CsvError::MissingColumn("step_index"))
        );
    }
}
