//! `survey_post.json`: what the rider says of a session after it, in the
//! shape of `survey_post` in `docs/dataset.md`.
//!
//! It is the rider's own answer and is derived from nothing, so it has a
//! file of its own: `session.json` is what the recorder wrote. Only the make
//! of the devices is added there after the ride, by [`write_details`].
//!
//! [`write_details`]: crate::write_details

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};
use takeapull_core::session::StopReason;

use crate::rewrite::rewrite;

/// The survey file in a session directory.
pub const SURVEY_FILE: &str = "survey_post.json";

/// The answers. Every one is optional, and each has the time when it was
/// given: UTC, RFC 3339, to the second.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SurveyPost {
    /// How hard the whole session was, from 1 to 10: Borg CR10.
    pub rpe: Option<u8>,
    pub rpe_answered_at: Option<String>,
    /// What ended the session early, or got in the way of it.
    #[serde(deserialize_with = "known")]
    pub stop_reason: Option<StopReason>,
    pub stop_reason_answered_at: Option<String>,
}

impl SurveyPost {
    /// `at`: when the rider said so. An answer that stays as it was keeps
    /// its time, and one that is taken back has none.
    pub fn say_rpe(&mut self, rpe: Option<u8>, at: &str) {
        if self.rpe != rpe {
            self.rpe_answered_at = rpe.map(|_| at.to_owned());
            self.rpe = rpe;
        }
    }

    /// The same for the reason.
    pub fn say_stop_reason(&mut self, reason: Option<StopReason>, at: &str) {
        if self.stop_reason != reason {
            self.stop_reason_answered_at = reason.map(|_| at.to_owned());
            self.stop_reason = reason;
        }
    }
}

/// A reason that only a later version of the app knows is none here, and
/// stays in the file until the rider gives another one.
fn known<'de, D: Deserializer<'de>>(from: D) -> Result<Option<StopReason>, D::Error> {
    let own = Option::<String>::deserialize(from)?;
    Ok(own.and_then(|own| own.parse().ok()))
}

/// The survey of the session in `dir`. One that is missing or cannot be
/// read has no answers.
pub fn read_survey(dir: &Path) -> SurveyPost {
    let bytes = fs::read(dir.join(SURVEY_FILE)).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Writes the survey of the session in `dir`, in one step. An answer that
/// only a later version of the app knows stays in it.
pub fn write_survey(dir: &Path, survey: &SurveyPost) -> io::Result<()> {
    rewrite(&dir.join(SURVEY_FILE), survey, 1)
}
