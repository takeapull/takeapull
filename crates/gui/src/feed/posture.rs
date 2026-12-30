//! How a rider sits for what is asked: low when it is steady, out of the saddle for a short hard step, upright to rest. And
//! out of the saddle whatever is asked while the cranks go slowly: nobody grinds along sitting down.
use takeapull_figure::change::Position;

/// Seconds that a step may have at most to be ridden standing.
const SHORT: u32 = 60;
/// Seconds before the end of the workout in which the rider sits up, whatever is asked.
pub const LAST: u32 = 6;
/// Seconds after which a rider who may rest sits up.
const RELIEF: u32 = 8;

/// `effort`: the target as a share of the threshold power. `turn`: the number of the step, for some variety.
pub fn of(effort: f64, duration_s: u32, elapsed_s: u32, turn: usize) -> Position {
    match effort {
        e if e >= 1.1 && duration_s <= SHORT => Position::Standing,
        e if e >= 1.0 => Position::Hoods,
        e if e >= 0.85 && !turn.is_multiple_of(2) => Position::Drops,
        e if e >= 0.85 => Position::Hoods,
        e if e <= 0.6 && elapsed_s >= RELIEF && duration_s > 2 * RELIEF => Position::Recovery,
        _ => Position::Hoods,
    }
}

/// Turns a minute below which the rider stands up, and from which he sits down again. In between he stays as he is.
const GRINDS: f64 = 50.;
const TURNS: f64 = 58.;
/// Seconds of it until he does so. To rise takes a second more, and then it looks late already.
const RISES: f64 = 1.;
const SITS: f64 = 3.;
/// For so many seconds after the legs have begun the cadence says nothing: a trainer smooths it. A Cycplus T2 climbed to 60 in
/// about 9 s.
const BEGINS: f64 = 10.;
/// Whoever loses more turns than this meanwhile is about to stop, and does not stand up for that.
const FALLS: f64 = 7.;

/// Whether the cranks go so slowly that the rider is out of the saddle.
#[derive(Default)]
pub struct Grind {
    stands: bool,
    /// Seconds since the legs have begun.
    turning: f64,
    /// Seconds that speak for the other way, and the cadence at which they began.
    long: f64,
    from: f64,
}

impl Grind {
    /// Goes on by so many seconds. `cadence`: that of the last second, None if it is not known or the ride stands. `pushes`: there
    /// is power on the pedals. A trainer that smooths goes on with its cadence for seconds after the legs have stopped.
    /// `planned`: the pose for what is asked, and the answer while there is nothing to say against it.
    pub fn go_on(
        &mut self,
        seconds: f64,
        cadence: Option<f64>,
        pushes: bool,
        planned: Position,
    ) -> Position {
        let Some(cadence) = cadence.filter(|own| *own > 0.) else {
            *self = Self::default();
            return planned;
        };
        self.turning += seconds;
        let (changes, after) = match self.stands {
            true => (cadence >= TURNS, SITS),
            false => (pushes && cadence < GRINDS && self.turning > BEGINS, RISES),
        };
        let stops = !self.stands && cadence < self.from - FALLS;
        if !changes || stops || self.long == 0. {
            (self.long, self.from) = (0., cadence);
        }
        if changes {
            self.long += seconds;
        }
        if self.long > after {
            (self.stands, self.long) = (!self.stands, 0.);
        }
        match planned {
            own if !self.stands => own,
            Position::Drops | Position::Climb => Position::Climb,
            _ => Position::Standing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The poses of a rider who has got going, at the end of a second at every one of these cadences. A picture is a part of
    /// a second that adds up to it.
    fn rides(planned: Position, cadences: &[f64]) -> Vec<Position> {
        let mut own = Grind::default();
        own.go_on(BEGINS, Some(85.), true, planned);
        let mut second = |cadence: &f64| {
            let picture = |_, _| own.go_on(1. / 64., Some(*cadence), true, planned);
            (0..64).fold(planned, picture)
        };
        cadences.iter().map(&mut second).collect()
    }

    fn stands(planned: Position, cadences: &[f64]) -> Vec<bool> {
        let up = [Position::Standing, Position::Climb];
        let own = rides(planned, cadences);
        own.iter().map(|own| up.contains(own)).collect()
    }

    #[test]
    fn a_rider_who_grinds_stands_up_whatever_is_asked() {
        for (planned, up) in [
            (Position::Hoods, Position::Standing),
            (Position::Recovery, Position::Standing),
            (Position::Aero, Position::Standing),
            (Position::Drops, Position::Climb),
        ] {
            let own = rides(planned, &[85., 85., 85., 85., 42., 38., 41., 36., 45.]);
            assert_eq!(own[..5], [planned; 5]);
            assert_eq!(own[5..], [up; 4]);
        }
        // the one who stands already goes on
        for planned in [Position::Standing, Position::Climb] {
            assert_eq!(rides(planned, &[40.; 9]), [planned; 9]);
        }
    }

    #[test]
    fn he_sits_down_when_the_cranks_turn_again_and_not_at_once() {
        let mut cadences = vec![40.; 3];
        // between the two he stays as he is, and a moment is not enough
        cadences.extend([
            54., 54., 54., 54., 62., 62., 55., 62., 62., 62., 62., 54., 54., 54.,
        ]);
        let own = stands(Position::Hoods, &cadences);
        assert!(!own[0]);
        assert_eq!(own[1..13], [true; 12]);
        assert_eq!(own[13..], [false; 4]);
    }

    #[test]
    fn whoever_begins_or_stops_stays_in_the_saddle() {
        // as a T2 has told it
        let mut own = Grind::default();
        for cadence in [15., 18., 25., 31., 40., 45., 50., 55., 61., 70.] {
            for _ in 0..60 {
                let pose = own.go_on(1. / 60., Some(cadence), true, Position::Hoods);
                assert_eq!(pose, Position::Hoods);
            }
        }
        let stops = [
            85., 85., 85., 85., 60., 49., 41., 33., 25., 17., 9., 0., 0., 85., 85.,
        ];
        assert_eq!(stands(Position::Hoods, &stops), [false; 15]);
        // the cadence goes on and the power does not
        let mut own = Grind::default();
        own.go_on(BEGINS, Some(85.), true, Position::Hoods);
        for _ in 0..300 {
            let pose = own.go_on(1. / 60., Some(45.), false, Position::Hoods);
            assert_eq!(pose, Position::Hoods);
        }
    }

    #[test]
    fn without_a_cadence_the_plan_counts() {
        let mut own = Grind::default();
        let mut next = |cadence| own.go_on(1. / 60., cadence, true, Position::Hoods);
        for _ in 0..800 {
            next(Some(40.));
        }
        assert_eq!(next(Some(40.)), Position::Standing);
        assert_eq!(next(None), Position::Hoods);
        // and then it is counted anew
        assert_eq!(next(Some(40.)), Position::Hoods);
    }
}
