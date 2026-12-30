//! The number of a version, such as 0.2.0.
use std::{fmt, str::FromStr};

/// The version of this app, as it was built.
const OWN: &str = env!("CARGO_PKG_VERSION");

/// Three numbers. What was only tried out, such as 0.2.0-rc.1, is no version that anybody is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

pub struct NoVersion;

impl FromStr for Version {
    type Err = NoVersion;

    /// The name of a release, with a "v" before it or without.
    fn from_str(text: &str) -> Result<Self, NoVersion> {
        let numbers = text.strip_prefix('v').unwrap_or(text).split('.');
        let numbers: Option<Vec<u32>> = numbers.map(number).collect();
        let numbers = numbers.ok_or(NoVersion)?;
        Ok(Self(numbers.try_into().map_err(|_| NoVersion)?))
    }
}

/// Digits and nothing else, not too many, and no zero before them.
fn number(text: &str) -> Option<u32> {
    let is_digits = text.bytes().all(|own| own.is_ascii_digit());
    let is_plain = text == "0" || !text.starts_with('0');
    (is_digits && is_plain && text.len() <= 6)
        .then(|| text.parse().ok())
        .flatten()
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

impl Version {
    /// Whether it is newer than this app.
    pub fn is_news(self) -> bool {
        self.is_newer_than(OWN)
    }

    /// The version itself is newer than what was tried out before it.
    fn is_newer_than(self, own: &str) -> bool {
        let number = own.split(['-', '+']).next().unwrap_or(own);
        let was_tried = own[number.len()..].starts_with('-');
        let than = |than| self > than || self == than && was_tried;
        number.parse().is_ok_and(than)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        let newer = |found: &str, own: &str| {
            found
                .parse()
                .map(|own: Version| own)
                .ok()
                .map(|found| found.is_newer_than(own))
        };
        for (found, own) in [
            ("v0.2.0", "0.1.0"),
            ("0.1.1", "0.1.0"),
            ("v0.10.0", "0.9.12"),
            ("v1.0.0", "0.99.99"),
            ("v0.2.0", "0.2.0-rc.1"),
        ] {
            assert_eq!(newer(found, own), Some(true), "{found} after {own}");
        }
        for (found, own) in [
            ("v0.1.0", "0.1.0"),
            ("v0.1.0", "0.1.0+abc"),
            ("v0.9.12", "0.10.0"),
            ("v0.1.9", "0.2.0-rc.1"),
            ("v0.0.9", "0.1.0"),
        ] {
            assert_eq!(newer(found, own), Some(false), "{found} after {own}");
        }
        // this app has a version that can be compared
        assert!(OWN.parse::<Version>().is_ok_and(|own| !own.is_news()));
        assert!(Version([u32::MAX; 3]).is_news());
    }

    #[test]
    fn what_is_no_version_is_none() {
        for text in [
            "",
            "v",
            "0.2",
            "0.2.0.1",
            "v0.2.0-rc.1",
            "0.2.0+7",
            "vv0.2.0",
            "V0.2.0",
            "0.2.x",
            "0..2",
            "+0.2.0",
            "0.-2.0",
            "0.02.0",
            "0.2.0 ",
            "0.2.9999999",
            "nightly",
            "٠.٢.٠",
        ] {
            assert!(text.parse::<Version>().is_err(), "{text:?}");
        }
        let own: Option<Version> = "v0.2.0".parse().ok();
        assert_eq!(own.unwrap().to_string(), "0.2.0");
    }
}
