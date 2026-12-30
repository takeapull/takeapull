//! What goes on beside the pictures of a ride, on the thread of its engine: its tones, and the computer that has to stay
//! awake. A window that is covered has no pictures, and all of this goes on.
use super::beat::Beat;
use crate::tones::Cue;
use std::sync::Arc;
use takeapull_core::session::Background;
use takeapull_engine::EventKind;
use takeapull_ride::{
    TraceWriter,
    awake::{Beat as Wall, Holds, Stays},
};
use tokio::time::Instant;

/// Somebody who hears the tones of a ride.
pub type Hears = Arc<dyn Fn(Cue) + Send + Sync>;

/// Makes what tells whether the computer has slept.
pub type Beats = Arc<dyn Fn() -> Wall + Send + Sync>;

/// What a window gives to its rides. A picture and a test have nothing of it.
#[derive(Clone, Default)]
pub struct Beside {
    pub hears: Option<Hears>,
    pub holds: Option<Holds>,
    pub beats: Option<Beats>,
    /// What the session says of the rider.
    pub background: Background,
}

/// Goes along with one ride. When it is dropped the computer may sleep again.
pub struct Companion {
    beat: Beat,
    hears: Option<Hears>,
    stays: Option<Stays>,
    /// When the last second of the engine was over.
    last: Option<Instant>,
}

impl Companion {
    /// Somebody has pressed "Start".
    pub fn new(beat: Beat, beside: Beside) -> Self {
        Self {
            beat,
            hears: beside.hears,
            stays: beside.holds.map(|own| Stays::new(own, Instant::now())),
            last: None,
        }
    }

    /// Something has happened on the ride.
    pub fn hear(&mut self, event: &EventKind, trace: Option<&TraceWriter>) {
        let now = Instant::now();
        let note = |source, text| {
            let _ = trace.map(|own| own.note(source, text));
        };
        if let Some(cue) = self.beat.hear(event)
            && let Some(hears) = &self.hears
        {
            hears(cue);
            note("tone", format!("{cue:?}"));
        }
        match event {
            EventKind::Second { sample, .. } => {
                if let Some(last) = self.last.replace(now) {
                    let gap = (now - last).as_secs_f64();
                    note("second", format!("t_s {}: after {gap:.3} s", sample.t_s));
                }
            }
            EventKind::Paused { .. } => self.stays.iter_mut().for_each(|own| own.pause(now)),
            EventKind::Started | EventKind::Resumed { .. } => {
                self.stays.iter_mut().for_each(Stays::go_on);
            }
            _ => {}
        }
    }

    /// When the display need not stay awake any longer, if that is near.
    pub fn dims(&self) -> Option<Instant> {
        self.stays.as_ref()?.dims()
    }

    /// Lets the display sleep until somebody pedals again.
    pub fn dim(&mut self) {
        self.stays.iter_mut().for_each(Stays::dim);
    }
}
