//! Levels that change: a new height does not jump, it comes within a moment.
use crate::steps::Level;

/// Pixels that nobody sees.
const NEAR: f32 = 1e-3;

#[derive(Clone, Debug, Default)]
pub struct Moving {
    /// What they are on the way to, and from what.
    to: Vec<Level>,
    from: Vec<Level>,
    /// The second at which that changed.
    changed: f64,
    drawn: Vec<Level>,
}

impl Moving {
    /// Other levels from this second on.
    pub fn set(&mut self, levels: Vec<Level>, now: f64) {
        self.from = std::mem::take(&mut self.drawn);
        self.to = levels;
        self.changed = now;
    }

    /// The way goes on, and takes so many seconds in all. Whether something is drawn otherwise than before.
    pub fn go_on(&mut self, now: f64, step: f64) -> bool {
        if self.drawn == self.to {
            return false;
        }
        let share = if step > 0. {
            ((now - self.changed) / step).clamp(0., 1.) as f32
        } else {
            1.
        };
        self.drawn = between(&self.from, &self.to, share);
        true
    }

    /// As they are drawn now.
    pub fn drawn(&self) -> &[Level] {
        &self.drawn
    }
}

/// Levels on their way to other heights. One comes from the height that the line had where it begins, and a new one from that
/// of the last one there was.
fn between(from: &[Level], to: &[Level], share: f32) -> Vec<Level> {
    if share >= 1. {
        return to.to_vec();
    }
    let share = share * share * (3. - 2. * share);
    let mut before = from.iter().peekable();
    let levels = to.iter().map(|level| {
        while before.next_if(|own| own.to <= level.from + NEAR).is_some() {}
        let from = before.peek().copied().or(from.last());
        let from = from.map_or(level.at, |own| own.at);
        Level {
            at: from + (level.at - from) * share,
            ..*level
        }
    });
    levels.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(levels: &[Level]) -> Vec<f32> {
        levels.iter().map(|own| own.at).collect()
    }

    #[test]
    fn a_new_height_comes_within_a_moment() {
        let mut own = Moving::default();
        let first = vec![Level::flat(0., 10., 50.), Level::flat(10., 14., 40.)];
        own.set(first.clone(), 7.);
        // what is there for the first time is where it is
        assert!(own.go_on(7., 0.3));
        assert_eq!(own.drawn(), first);
        assert!(!own.go_on(7.1, 0.3));
        // the last one is wider and lower, and another one begins
        let second = vec![
            Level::flat(0., 10., 50.),
            Level::flat(10., 20., 60.),
            Level::flat(20., 23., 60.),
        ];
        own.set(second.clone(), 8.);
        assert!(own.go_on(8., 0.3));
        assert_eq!(at(own.drawn()), [50., 40., 40.]);
        assert_eq!(own.drawn()[2].to, 23.);
        assert!(own.go_on(8.15, 0.3));
        assert_eq!(at(own.drawn()), [50., 50., 50.]);
        assert!(own.go_on(8.3, 0.3));
        assert_eq!(own.drawn(), second);
        assert!(!own.go_on(9., 0.3));
        // where the first ones are gone the others keep theirs
        own.set(
            vec![Level::flat(10., 20., 60.), Level::flat(20., 26., 60.)],
            9.,
        );
        assert!(own.go_on(9.1, 0.3));
        assert_eq!(at(own.drawn()), [60., 60.]);
    }

    #[test]
    fn without_a_moment_it_is_there_at_once() {
        let mut own = Moving::default();
        own.set(vec![Level::flat(0., 10., 50.)], 0.);
        own.go_on(0., 0.);
        own.set(vec![Level::flat(0., 10., 80.)], 1.);
        assert!(own.go_on(1., 0.));
        assert_eq!(at(own.drawn()), [80.]);
    }
}
