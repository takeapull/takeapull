//! What the summary asks after a ride that did not go to plan, and nobody has to answer. After any other there is nothing.
use crate::{feed::past::Past, ink, places::Fit, rows::Row, ui};
use takeapull_core::session::StopReason;

/// A question and its answers. Six short words fit beside the effort, and a ride that was ridden to its end needs five.
#[derive(Debug, PartialEq, Eq)]
pub struct Question {
    pub asks: &'static str,
    answers: &'static [(StopReason, &'static str)],
}

const ENDED: Question = Question {
    asks: "What ended it?",
    answers: &[
        (StopReason::TooHard, "Too hard"),
        (StopReason::OffDay, "Off day"),
        (StopReason::Time, "No time"),
        (StopReason::Unwell, "Unwell"),
        (StopReason::Equipment, "Gear"),
        (StopReason::Other, "Other"),
    ],
};
const HINDERED: Question = Question {
    asks: "What got in the way?",
    answers: &[
        (StopReason::TooHard, "Too hard"),
        (StopReason::OffDay, "Off day"),
        (StopReason::Unwell, "Unwell"),
        (StopReason::Equipment, "Gear"),
        (StopReason::Other, "Other"),
    ],
};

impl Question {
    /// What there is to ask of a ride. One that was ended in its cool-down, with everything held, went well.
    pub fn of(past: &Past) -> Option<&'static Self> {
        if past.ended_s.is_some() && past.sets_held != Some(true) {
            Some(&ENDED)
        } else if past.sets_held == Some(false) || past.turned_down {
            Some(&HINDERED)
        } else {
            None
        }
    }

    pub fn answer(&self, place: usize) -> Option<StopReason> {
        self.answers.get(place).map(|own| own.0)
    }
}

/// Where it stands, in pixels of the design.
pub struct WhyPlaces {
    /// Where the last word ends.
    pub right: f32,
    /// Between two words, and from the question to the plate of the first one.
    pub gap: f32,
    pub question_gap: f32,
    /// How far a plate goes beyond its word.
    pub beside: f32,
    pub size: f32,
}

impl WhyPlaces {
    /// Where the question begins, and its answers. They end at the right margin, and none of them moves when one is chosen.
    pub fn row(
        &self,
        question: &Question,
        chosen: Option<StopReason>,
        fit: Fit,
    ) -> (f32, Vec<ui::Choice>) {
        let words: Vec<_> = question.answers.iter().map(|own| own.1).collect();
        let widths = words.iter().map(|word| ink::width(word, false) * self.size);
        let whole = widths.sum::<f32>() + self.gap * (words.len() as f32 - 1.);
        let row = Row {
            left: self.right - whole,
            gap: self.gap,
            size: self.size,
        };
        let mut choices = row.choices(&words, None, fit);
        for (choice, own) in choices.iter_mut().zip(question.answers) {
            choice.chosen = chosen == Some(own.0);
        }
        let asks = ink::width(question.asks, false) * self.size;
        let left = row.left - self.beside - self.question_gap - asks;
        (left * fit.px, choices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::{
        Command,
        script::{self, Script},
    };

    fn script(key: &str, events: &[&str]) -> Script {
        let events = events.iter().map(|own| own.parse().unwrap()).collect();
        Script::new(script::workout(key).unwrap(), Vec::new(), None, events)
    }

    #[test]
    fn a_ride_that_went_well_is_asked_nothing() {
        let of = |key: &str, seconds: f64| Question::of(&script(key, &[]).past(seconds));
        for key in ["th-delta-60-3x9", "en-hold-60-45", "tp-rise-45-25"] {
            assert_eq!(of(key, 1e9), None, "{key}");
        }
        // in the cool-down, when all three were held
        assert_eq!(of("th-delta-60-3x9", 3400.), None);
    }

    #[test]
    fn what_did_not_go_to_plan_has_the_question_that_fits() {
        let of = |key: &str, seconds: f64| Question::of(&script(key, &[]).past(seconds));
        assert_eq!(of("th-delta-60-3x9", 1700.), Some(&ENDED));
        // one without sets, and one with a single set
        assert_eq!(of("en-hold-60-45", 3000.), Some(&ENDED));
        assert_eq!(of("tp-rise-45-25", 1200.), Some(&ENDED));
        // to its end, with a second set at half its power
        let own = script("th-delta-60-3x9", &["off:1900-2300:0.5"]).past(1e9);
        assert_eq!(Question::of(&own), Some(&HINDERED));
        // made easier on the way, and held like that
        let mut own = script("th-delta-60-3x9", &[]);
        own.command(Command::Scale(-10), 1500.);
        assert_eq!(Question::of(&own.past(1e9)), Some(&HINDERED));
        // back to where it was, and more than was asked
        own.command(Command::Scale(10), 1600.);
        assert_eq!(Question::of(&own.past(1e9)), None);
        own.command(Command::Scale(5), 1700.);
        assert_eq!(Question::of(&own.past(1e9)), None);
    }
}
