//! Parse errors that say what is wrong and where.

use std::fmt;

use takeapull_core::text;

/// The most characters of a message, which may quote the file.
const LONGEST: usize = 300;

/// Where in a file a problem is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A line, counted from 1.
    Line(u32),
    /// An XML element and the line it starts on.
    Element { name: String, line: u32 },
    /// The file as a whole.
    File,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Line(line) => write!(f, "line {line}"),
            Self::Element { name, line } => write!(f, "line {line}, <{name}>"),
            Self::File => f.write_str("file"),
        }
    }
}

/// A workout file that cannot be read as a workout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{location}: {message}")]
pub struct ParseError {
    pub location: Location,
    pub message: String,
}

impl ParseError {
    pub(crate) fn new(location: Location, message: impl Into<String>) -> Self {
        let message = text::plain(&message.into());
        Self {
            location,
            message: message.chars().take(LONGEST).collect(),
        }
    }

    pub(crate) fn line(line: u32, message: impl Into<String>) -> Self {
        Self::new(Location::Line(line), message)
    }

    pub(crate) fn element(name: &str, line: u32, message: impl Into<String>) -> Self {
        Self::new(
            Location::Element {
                name: text::plain(name).chars().take(LONGEST).collect(),
                line,
            },
            message,
        )
    }

    pub(crate) fn file(message: impl Into<String>) -> Self {
        Self::new(Location::File, message)
    }
}
