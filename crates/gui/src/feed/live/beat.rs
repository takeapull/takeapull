//! What is to be heard on a ride, from the events of the engine.
use super::way::Way;
use crate::{
    feed::{Step, course::Course},
    tones::{Cue, Cues},
};
use takeapull_engine::EventKind;

pub struct Beat {
    cues: Cues,
    way: Way,
    /// Those that the rider sees.
    steps: Vec<Step>,
    paused: bool,
}

impl Beat {
    pub fn new(course: &Course) -> Self {
        Self {
            cues: Cues::default(),
            way: Way::new(course.workout()),
            steps: course.steps(),
            paused: false,
        }
    }

    /// What there is to hear now that this has happened.
    pub fn hear(&mut self, event: &EventKind) -> Option<Cue> {
        match event {
            EventKind::Started => {}
            EventKind::Second { sample, .. } => {
                self.way.go_on(sample);
            }
            EventKind::StepSkipped { to, .. } => self.way.skip_to(*to),
            EventKind::Paused { .. } => self.paused = true,
            EventKind::Resumed { .. } => self.paused = false,
            _ => return None,
        }
        self.cues.hear(self.step(), self.paused)
    }

    /// The step that is ridden now. None at the end.
    fn step(&self) -> Option<Step> {
        let position = self.way.position();
        self.steps.iter().find_map(|own| {
            let gone = position.checked_sub(own.begins_s)?;
            let remaining_s = own.duration_s.checked_sub(gone).filter(|left| *left > 0)?;
            Some(Step {
                remaining_s,
                ..*own
            })
        })
    }
}
