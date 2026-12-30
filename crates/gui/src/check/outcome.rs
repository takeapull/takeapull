//! What has come out of a check, as the screen shows it. What it is and what is on the brake says [`words::Outcome`], and the
//! terminal has it from there too: nothing of it is decided here.
use super::{Key, Press, key};
use crate::ui::Kind;
use takeapull_ride::check::{
    PARTS, Showed, form,
    words::{self, DOUBT, OFF_THE_BIKE},
};

#[derive(Clone, Debug)]
pub struct Outcome {
    pub own: words::Outcome,
    /// What the trainer is called.
    pub trainer: String,
    /// The form on GitHub was opened.
    pub sent: bool,
}

impl Outcome {
    /// Which parts the trainer did: their names and their pieces of the plan are bright.
    pub fn did(&self) -> [bool; PARTS] {
        let own = self.own.parts;
        own.map_or([false; PARTS], |own| own.map(|own| own == Showed::Done))
    }

    /// What stands under the name of a part, and whether that is bright: only where there is something to read of it. A
    /// trainer that was not reached has shown nothing at all.
    pub fn showed(&self, part: usize) -> (&'static str, bool) {
        self.own.parts.map_or(("", false), |own| {
            let own = own[part];
            let tells = !matches!(own, Showed::Done | Showed::NotTried);
            (words::showed(part, own), tells)
        })
    }

    /// For the plate.
    pub fn doubt(&self) -> &'static str {
        if self.own.is_free { "" } else { DOUBT }
    }

    /// Whether the rider can get off. The plate says something else.
    pub fn last_word(&self) -> String {
        match self.own.turns_easily {
            _ if !self.own.is_free => String::new(),
            Some(_) => OFF_THE_BIKE.into(),
            None => format!("{}.\n{OFF_THE_BIKE}", words::last_word(self.own.let_go)),
        }
    }

    /// What there is to say of the report, over the key that leads to it.
    pub fn note(&self, simulated: bool) -> &'static str {
        if !self.own.has_report {
            words::NO_REPORT
        } else if self.sent {
            form::OPENED
        } else if simulated {
            "A simulated trainer: its report cannot be sent"
        } else {
            words::WHY_A_REPORT
        }
    }

    /// From the left to the right.
    pub(super) fn keys(&self) -> Vec<Key> {
        let report = key("Report", "R", Kind::Waiting, Press::Report);
        let report = self.own.has_report.then_some(report);
        match self.own.can_repeat {
            true => {
                let done = key("Done", "Esc", Kind::Waiting, Press::Done);
                let again = key("Try again", "Enter", Kind::Tap, Press::Again);
                [Some(done), report, Some(again)]
                    .into_iter()
                    .flatten()
                    .collect()
            }
            false => {
                let done = key("Done", "Enter", Kind::Tap, Press::Done);
                report.into_iter().chain([done]).collect()
            }
        }
    }
}
