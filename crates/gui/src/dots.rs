//! The dots on a wire. A reading sends one along as soon as it is there, and nothing waits for it: the number has changed
//! by then. All of them run at the same speed, so the room between two is the time between two readings.
use crate::wire::Wire;
use glam::Vec2;

/// One dot, by the clock of the readings.
struct Dot {
    /// When it set off.
    since: f64,
    /// How long the wire was then. A dot is placed from the end of the wire, which stands still, and so the arm that moves
    /// at its beginning does not move it.
    way: f32,
}

/// Those of one wire.
#[derive(Default)]
pub struct Dots(Vec<Dot>);

impl Dots {
    /// Where they are now. `came`: when the last readings came. `speed`: pixels of the design in a second; without any there
    /// are no dots.
    pub fn go_on(
        &mut self,
        came: impl Iterator<Item = f64>,
        now: f64,
        speed: f32,
        wire: &Wire,
    ) -> Vec<Vec2> {
        let length = wire.length();
        let runs = came.filter(|since| *since <= now && speed > 0.);
        let runs = runs.map(|since| {
            let own = self.0.iter().find(|own| own.since == since);
            let way = own.map_or(length, |own| own.way);
            Dot { since, way }
        });
        let left = |own: &Dot| own.way - (now - own.since) as f32 * speed;
        self.0 = runs.filter(|own| left(own) > 0.).collect();
        self.0
            .iter()
            .map(|own| wire.before_end(left(own)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Ways, tests::WAYS};
    use glam::vec2;

    const SPEED: f32 = 500.;

    fn band(off: f32) -> Wire {
        Wire::heart(vec2(836. + off, 228. + off), &WAYS)
    }

    #[test]
    fn the_room_between_two_is_the_time_between_two_readings() {
        let mut dots = Dots::default();
        let wire = Wire::cadence(vec2(780.9, 464.4), &WAYS);
        let at = dots.go_on([10., 10.5, 11.2].into_iter(), 11.3, SPEED, &wire);
        assert_eq!(at.len(), 3);
        let room = |a: Vec2, b: Vec2| b.x - a.x;
        assert!((room(at[0], at[1]) - 250.).abs() < 0.1, "{at:?}");
        // the last one is not round the bend yet
        assert!((at[2].y - 514.4).abs() < 0.1 && at[2].x == 780.9);
        // the first one is at its number, and one of the next second is not here yet
        let at = dots.go_on([10., 10.5, 11.2, 13.].into_iter(), 11.7, SPEED, &wire);
        assert_eq!(at.len(), 2);
        assert!(dots.go_on([11.].into_iter(), 11.1, 0., &wire).is_empty());
    }

    #[test]
    fn the_arm_does_not_move_a_dot_that_has_left_it() {
        let mut dots = Dots::default();
        let mut last = None;
        for i in 0..40 {
            let now = 5. + f64::from(i) / 30.;
            let off = 12. * (f64::from(i) * 0.9).sin() as f32;
            let at = dots.go_on([5.].into_iter(), now, SPEED, &band(off))[0];
            if at.x > 900. && at.x < 1040. {
                let step = last.map_or(SPEED / 30., |last| at.x - last);
                assert!((step - SPEED / 30.).abs() < 0.05, "{step} at {at}");
                last = Some(at.x);
            }
        }
        assert!(last.is_some());
    }

    #[test]
    fn a_dot_goes_over_to_the_line_of_the_target_where_the_wire_does() {
        let sensor = vec2(676.1, 443.4);
        let wires = [
            Wire::power(sensor, &WAYS),
            Wire::off_target(sensor, &WAYS, 24.),
            Wire::off_target(sensor, &WAYS, -24.),
        ];
        let Ways {
            left, power_level, ..
        } = WAYS;
        for wire in &wires {
            let ends = wire.before_end(0.);
            assert!(ends.distance(vec2(left, power_level)) < 0.01, "{ends}");
            // beyond the joint all of them are one line
            for way in [20., 200., 340.] {
                let at = wire.before_end(way);
                assert!(at.distance(vec2(left + way, power_level)) < 0.1, "{at}");
            }
        }
    }
}
