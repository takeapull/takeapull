//! One row of the beat-to-beat intervals, and its CSV form.

use super::CsvError;

/// The intervals in one message of a heart-rate sensor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RrRow {
    /// The second of the session in which the message arrived. The beats
    /// themselves are some time older.
    pub t_s: u32,
    /// As received, in 1/1024 s, oldest first.
    pub rr_1024: Vec<u16>,
}

impl RrRow {
    pub const COLUMNS: [&'static str; 2] = ["t_s", "rr_1024"];

    /// The header line, without a line feed.
    pub fn csv_header() -> String {
        Self::COLUMNS.join(",")
    }

    /// The row as a CSV line, without a line feed: the intervals are one
    /// field, with spaces between them.
    pub fn to_csv(&self) -> String {
        let intervals: Vec<_> = self.rr_1024.iter().map(u16::to_string).collect();
        format!("{},{}", self.t_s, intervals.join(" "))
    }

    /// Reads a CSV line written under `header`. Columns are found by name.
    pub fn from_csv(header: &str, line: &str) -> Result<Self, CsvError> {
        let field = |column: &'static str| {
            let place = header.trim_end().split(',').position(|own| own == column);
            let place = place.ok_or(CsvError::MissingColumn(column))?;
            Ok(line.trim_end().split(',').nth(place).unwrap_or_default())
        };
        let [t_s, rr_1024] = Self::COLUMNS;
        let wrong = |column, value: &str| CsvError::Value {
            column,
            value: value.to_owned(),
        };
        let second = field(t_s)?;
        let intervals = field(rr_1024)?;
        let all: Result<Vec<_>, _> = intervals.split(' ').map(str::parse).collect();
        Ok(Self {
            t_s: second.parse().map_err(|_| wrong(t_s, second))?,
            rr_1024: all.map_err(|_| wrong(rr_1024, intervals))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_reads_back_also_from_a_later_version() {
        let own = RrRow {
            t_s: 12,
            rr_1024: vec![411, 415, 409],
        };
        assert_eq!(RrRow::csv_header(), "t_s,rr_1024");
        assert_eq!(own.to_csv(), "12,411 415 409");
        let read = RrRow::from_csv("t_s,rr_1024", "12,411 415 409");
        assert_eq!(read.as_ref(), Ok(&own));
        let later = RrRow::from_csv("quality,rr_1024,t_s", "1,411 415 409,12");
        assert_eq!(later, Ok(own));
        for bad in ["", "12", "12,", ",411", "12,411 x", "12,70000"] {
            assert!(RrRow::from_csv("t_s,rr_1024", bad).is_err(), "{bad}");
        }
        assert!(RrRow::from_csv("t_s,rr_ms", "12,411").is_err());
    }
}
