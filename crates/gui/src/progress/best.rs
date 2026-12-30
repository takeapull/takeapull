//! The best power: the highest mean that was ridden for every time from a minute to an hour.
use std::ops::RangeInclusive;
use takeapull_core::session::PowerCurve;

/// Seconds. The curve of a ride has shorter and longer ones too.
pub const TIMES: RangeInclusive<u32> = 60..=3600;

/// Seconds, and the mean power in watts, the shortest time first. A time that nobody has ridden is not there.
pub type Curve = Vec<(u32, f64)>;

/// The best of all these rides. What was held for a long time was held for every shorter one too, so the curve never rises.
pub fn curve<'a>(rides: impl Iterator<Item = &'a PowerCurve>) -> Curve {
    let mut all = PowerCurve::new();
    rides.for_each(|own| all.merge(own));
    let mut curve: Curve = all.points().filter(|own| own.1 > 0.).collect();
    let mut most = 0.;
    for (_, watts) in curve.iter_mut().rev() {
        most = watts.max(most);
        *watts = most;
    }
    curve.retain(|own| TIMES.contains(&own.0));
    curve
}

pub fn watts(curve: &[(u32, f64)], time: u32) -> Option<f64> {
    curve.iter().find(|own| own.0 == time).map(|own| own.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use takeapull_core::session::{Sample, SessionSummary};

    fn ridden(parts: &[(u32, i32)]) -> PowerCurve {
        let watts = parts.iter().flat_map(|own| (0..own.0).map(|_| own.1));
        let row = |(t_s, power_w): (u32, i32)| Sample {
            t_s,
            power_w: Some(power_w),
            ..Sample::default()
        };
        let rows: Vec<_> = (0..).zip(watts).map(row).collect();
        SessionSummary::from_rows(None, &rows).power_curve
    }

    #[test]
    fn the_best_of_every_ride_counts_and_never_rises() {
        // 330 W for a minute after an easy one, and 200 W for ten minutes
        let rides = [ridden(&[(60, 100), (60, 330)]), ridden(&[(600, 200)])];
        let curve = curve(rides.iter());
        assert_eq!(curve.first(), Some(&(60, 330.)));
        assert_eq!(watts(&curve, 120), Some(215.));
        // nobody held more for longer
        assert_eq!(watts(&curve, 180), Some(200.));
        assert_eq!(curve.last(), Some(&(600, 200.)));
        assert!(curve.windows(2).all(|own| own[0].1 >= own[1].1));
        assert_eq!(watts(&curve, 1200), None);
    }

    #[test]
    fn without_a_ride_there_is_none() {
        assert!(super::curve(std::iter::empty()).is_empty());
        assert!(super::curve([ridden(&[(300, 0)])].iter()).is_empty());
    }
}
