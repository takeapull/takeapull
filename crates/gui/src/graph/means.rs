//! What has been ridden, as levels of a small line.
//!
//! A column of a line in a cell or on a card is minutes long, and the worst three seconds of nine minutes would make a set
//! look lost that was held. So it shows its mean. And its columns are the levels of the plan, of which the long ones are
//! divided: an effort and the rest after it are never one. In a ramp they lean with it.
use super::{Axis, Planned, plan::Place};
use crate::steps::Level;

/// `power`: of every second up to the end of the ride, as a share of the threshold power. Where there is none for a whole
/// column there is no line.
pub fn means(axis: &Axis, planned: &Planned, power: &[Option<f32>]) -> Vec<Level> {
    let columns = planned
        .runs
        .iter()
        .flat_map(|run| divided(run, axis, power));
    columns.collect()
}

/// The columns of a level, as far as it was ridden.
fn divided<'a>(
    run: &Place,
    axis: &Axis,
    power: &'a [Option<f32>],
) -> impl Iterator<Item = Level> + use<'a> {
    let (axis, run) = (*axis, *run);
    let [begins, ends] = run.seconds.map(|second| second as usize);
    let whole = ends - begins;
    let ridden = power.len().min(ends).saturating_sub(begins);
    let count = (ridden / axis.column as usize).max(1);
    (0..count).filter_map(move |i| {
        let own = [i, i + 1].map(|i| ridden * i / count);
        let seconds = power.get(begins + own[0]..begins + own[1])?;
        let known = || seconds.iter().flatten();
        let mean = known().sum::<f32>() / known().count() as f32;
        let x = |second: usize| run.level.from + run.level.width() * second as f32 / whole as f32;
        mean.is_finite().then(|| Level {
            lean: run.level.lean,
            ..Level::flat(x(own[0]), x(own[1]), axis.y(mean))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::{
        planned, ridden_line,
        tests::{CARD, plan},
    };
    use super::*;
    use crate::{graph::Look, places::Box};

    const CELL: Box = Box {
        x: 8.,
        y: 27.,
        width: 100.,
        height: 75.,
    };

    fn axis(own: &crate::feed::Plan) -> Axis {
        Axis::new(CELL, 0.6, own, Look { stand: 3., ..CARD })
    }

    /// Power of these seconds at these per cent.
    fn power(steps: &[(usize, f32)]) -> Vec<Option<f32>> {
        let steps = steps.iter();
        steps
            .flat_map(|&(seconds, share)| vec![(share > 0.).then_some(share / 100.); seconds])
            .collect()
    }

    #[test]
    fn an_effort_and_the_rest_after_it_are_never_one() {
        let own = plan(&[
            (1200, 60., 60.),
            (180, 115., 115.),
            (180, 50., 50.),
            (180, 115., 115.),
            (1860, 60., 60.),
        ]);
        let axis = axis(&own);
        let seconds = [
            (1200, 60.),
            (180, 113.),
            (180, 52.),
            (180, 90.),
            (1860, 60.),
        ];
        let levels = means(&axis, &planned(&own, &axis), &power(&seconds));
        let shares: Vec<_> = levels.iter().map(|own| 100. * axis.share(own.at)).collect();
        for share in [113., 52., 90.] {
            let is = |own: &f32| (own - share).abs() < 0.1;
            assert_eq!(shares.iter().filter(|own| is(own)).count(), 1, "{shares:?}");
        }
        assert!(
            levels
                .windows(2)
                .all(|own| (own[0].to - own[1].from).abs() < 1e-3)
        );
        // it comes down to the ground on both sides
        let line = ridden_line(&levels, &axis, [true; 2]);
        assert_eq!(line.end().unwrap().y, axis.ground);
        assert!((line.bounds()[1].x - 106.5).abs() < 1e-2);
    }

    #[test]
    fn it_ends_where_the_ride_did_and_leaves_out_what_is_not_known() {
        let own = plan(&[(1200, 60., 60.), (1200, 0., 0.), (1200, 80., 80.)]);
        let axis = axis(&own);
        let seconds = [(1200, 60.), (600, 0.), (600, 70.), (300, 80.)];
        let levels = means(&axis, &planned(&own, &axis), &power(&seconds));
        assert!((levels.last().unwrap().to - axis.x(2700.)).abs() < 1e-2);
        let gap = levels.windows(2).find(|own| own[1].from - own[0].to > 1.);
        let gap = gap.unwrap();
        assert!(
            (gap[0].to - axis.x(1200.)).abs() < 1e-2 && (gap[1].from - axis.x(1800.)).abs() < 1.
        );
        assert!(means(&axis, &planned(&own, &axis), &[]).is_empty());
    }
}
