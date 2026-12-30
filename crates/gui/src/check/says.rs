//! What the check shows of the moment and of its questions. The words are those of [`words`], which the terminal has too.
use super::{Key, Press, key};
use crate::{
    ui::Kind,
    words::{clock, number},
};
use takeapull_ride::check::{
    Brake, Now, Rhythm, View,
    words::{self, Advice},
};

/// What stops the test in a window.
pub const BY: &str = "Any key or a click";

/// Where the headline has its two lines. With one the first of them is empty.
pub fn headline(advice: &Advice) -> [&'static str; 2] {
    let two = advice.heading.split_once('\n');
    two.map_or(["", advice.heading], |(over, under)| [over, under])
}

/// What only the rider can say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// `doubts`: the trainer has not said that it let go.
    Asks { what: words::Question, doubts: bool },
    /// They do not turn freely. It is no question, and stands where the questions do.
    StopPedalling,
}

impl Question {
    /// From the left to the right.
    pub(super) fn keys(self) -> &'static [Key] {
        const ANSWERS: [Key; 3] = [
            key("Not sure", "Esc", Kind::Waiting, Press::Answer(None)),
            key("No", "N", Kind::Tap, Press::Answer(Some(false))),
            key("Yes", "Y", Kind::Tap, Press::Answer(Some(true))),
        ];
        const DONE: [Key; 1] = [key("Done", "Enter", Kind::Tap, Press::Done)];
        match self {
            Self::Asks { .. } => &ANSWERS,
            Self::StopPedalling => &DONE,
        }
    }

    pub fn asks(self) -> Advice {
        match self {
            Self::Asks { what, doubts } => what.asks(doubts),
            Self::StopPedalling => words::stop_pedalling(),
        }
    }
}

/// What the window makes of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// It stops the check.
    Listens,
    /// The last one has only woken the computer.
    Woken,
    /// Another window has them.
    Behind,
}

/// What the screen shows of a check that is under way. Nothing is an empty text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shows {
    pub part: String,
    pub left: String,
    /// The rhythm to reach.
    pub aim: String,
    /// What the rhythm is called, and its unit.
    pub rhythm: &'static str,
    pub unit: &'static str,
    pub advice: Advice,
    /// What any key does.
    pub way: String,
}

/// The watts are never among it: legs can hold a target that the trainer ignores. `simulated`: nobody is asked anything after
/// the ride.
pub fn shows(view: &View, window: Window, simulated: bool) -> Shows {
    let view = &View {
        simulated: view.simulated || simulated,
        ..*view
    };
    let (rhythm, unit) = match view.rhythm.or(view.aim) {
        Some(Rhythm::Speed(_)) => ("Speed", "km/h"),
        _ => ("Cadence", "rpm"),
    };
    // how long the app goes on looking for the trainer is nothing that the rider can do anything about
    let left = match view.now {
        Now::Linking | Now::LinkLost | Now::LetGoNeedsLink => None,
        _ => view.left,
    };
    let left = left.map(|left| left.as_secs_f64().ceil() as u32);
    let aim = view.aim.map(|own| number(own.value()).into());
    let stops = words::way_to_stop(BY, view);
    let way = match window {
        // nothing is left to stop
        _ if stops.is_empty() => stops,
        Window::Woken => words::WOKEN.into(),
        Window::Behind if view.brake == Brake::Unknown => {
            "A click ends the test, not the brake".into()
        }
        Window::Behind => "A click here stops it".into(),
        Window::Listens => stops,
    };
    Shows {
        part: words::part(view),
        left: left.map_or(String::new(), |left| clock(left).0.into()),
        aim: aim.unwrap_or_default(),
        rhythm,
        unit,
        advice: words::advice(view),
        way,
    }
}

/// Hears when there is something else to do. That has a tone.
#[derive(Default)]
pub struct Calls(Option<(&'static str, usize)>);

impl Calls {
    /// Whether the rider is to do something else than the last time, or the same for another part. With nothing before it,
    /// it is not.
    pub fn hear(&mut self, view: &View) -> bool {
        let now = (words::advice(view).heading, view.part);
        self.0.replace(now).is_some_and(|last| last != now)
    }
}
