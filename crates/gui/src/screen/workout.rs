//! The workout under the ride: the plan as blocks, what has been ridden as a line over them with "now" at its end, and the
//! ruler.
use super::Screen;
use crate::{
    chart::Road,
    feed::{Plan, Tick, pauses::Pause},
    graph::{self, Moving, Ridden, Targets},
    path::Path,
    ui,
};
use glam::vec2;
use std::rc::Rc;

/// The graph of a workout on the screen.
pub(super) struct Workout {
    plan: Rc<Plan>,
    road: Road,
    targets: Targets,
    /// What the line was made of: the seconds ridden, and the number on the screen as a share of the threshold power.
    made_of: Option<(usize, f32)>,
    /// It stands over keys, and is lower.
    pub(super) keys: bool,
    /// The ground of the ruler, which stays where it is.
    ground: f32,
    /// Which block is that of now, once they are drawn.
    present: Option<Option<usize>>,
    /// The levels ridden so far. Within a moment they go to their new heights.
    ridden: Moving,
    /// The line up to where its end begins.
    done: Option<Path>,
    /// How far down the upright of "now" goes, if there is one.
    upright: Option<Option<f32>>,
    /// The ruler, and which of its ticks gives way to that of "now".
    ruler: ui::Minutes,
    hidden: Option<usize>,
}

impl Screen {
    /// The blocks of the workout, and the line of what has been ridden with "now" at its end.
    pub(super) fn show_workout(&mut self, screen: &ui::Riding<'_>, tick: &Tick) {
        // on a pause its keys stand where low power is, and before the ride those that lead into it
        let keys = tick.paused || self.keys;
        let known = self.workout.take();
        let known = known.filter(|own| Rc::ptr_eq(&own.plan, &tick.plan) && own.keys == keys);
        let mut own = known.unwrap_or_else(|| self.begin_workout(screen, tick, keys));
        let (count, axis) = (tick.ridden.len(), own.road.axis);
        let shown = self.height_of_now(tick);
        // at the end the last one stays that of now
        let second = count.min((own.plan.duration_s() as usize).saturating_sub(1));
        let target = own.targets.at(second);
        let present = target.and_then(|own_w| own.road.blocks.at(second as u32, axis.y(own_w)));
        if own.present != Some(present) {
            own.present = Some(present);
            let blocks = &own.road.blocks;
            screen.set_blocks(self.fit.stroke(&blocks.others(present), 0.));
            let present = present.map(|own| blocks.one(own));
            screen.set_present(self.fit.stroke(&present.unwrap_or_default(), 0.));
        }
        let fresh = own.made_of != Some((count, shown));
        if fresh {
            own.made_of = Some((count, shown));
            // the pause that begins, too
            let begins = tick.let_go.map(|own| Pause {
                from: own.from,
                to: count as u32,
            });
            let pauses: Vec<_> = tick.pauses.iter().copied().chain(begins).collect();
            let ride = Ridden {
                power: &tick.ridden,
                pauses: &pauses,
                shown: Some(shown),
            };
            let levels = graph::ridden(&axis, &own.targets, &own.road.blocks.runs, ride);
            own.ridden.set(levels, tick.seconds);
        }
        let moves = own.ridden.go_on(tick.seconds, self.places.step);
        if fresh || moves {
            let line = graph::ridden_line(own.ridden.drawn(), &axis, [false; 2]);
            let now = vec2(axis.x(count as f32), axis.y(shown));
            let weight = axis.pen.weight;
            let from = self.end_from(now.x);
            let [done, end] = line.around(from - weight, from + weight);
            if own.done.as_ref() != Some(&done) {
                screen.set_done(self.fit.stroke(&done, weight));
                own.done = Some(done);
            }
            screen.set_end_from(from * self.fit.px);
            screen.set_end(self.fit.stroke(&end, weight));
            let end = line.end().filter(|end| (end.x - now.x).abs() < 0.1);
            let now = end.unwrap_or(now);
            screen.set_now(self.fit.place(now));
            let p = &self.places;
            // the ring lies on ground of its own
            let ring = p.now / 2. + p.moat;
            let block = own.road.blocks.top(now.x);
            let low = upright(p.workout.y, now.y - ring, block, p.dash[0]);
            if own.upright != Some(low) {
                screen.set_dashes(low.map_or_else(ui::Stroke::default, |low| self.dashes(low)));
                own.upright = Some(low);
            }
            let tick = p.ruler.held(&axis, now.x);
            screen.set_tick_at(tick * self.fit.px);
            let near = |x: &f32| (x - tick).abs() < p.tick_clear;
            let hidden = own.road.marks.ticks.iter().position(near);
            if own.hidden != hidden {
                own.hidden = hidden;
                let ticks = own.road.marks.ticks.iter().enumerate();
                let ticks = ticks.filter(|(i, _)| Some(*i) != hidden).map(|own| *own.1);
                let ticks = p.ruler.ticks(own.ground, ticks);
                own.ruler.ticks = self.fit.stroke(&ticks, p.ruler.weight);
                screen.set_minutes(own.ruler.clone());
            }
        }
        self.workout = Some(own);
    }

    /// The height at which the ridden line ends, as a share of the threshold power: that of the number on the screen.
    /// Without one, and on a pause, it is that of the last second, and where the legs have let go that of the last one in
    /// which they pedalled. In the first seconds of the ride and after a pause, even if the next one comes in them, "now"
    /// waits on the plan.
    fn height_of_now(&self, tick: &Tick) -> f32 {
        let share = |w: f64| (w / tick.ftp_w) as f32;
        let last = tick.ridden.last().copied().flatten();
        let target = tick.target_w.map(share);
        let settles = self.places.off_target.settles;
        let since = tick
            .since_pause()
            .map_or(tick.ridden.len(), |own| own as usize);
        let shown = tick.power.value.filter(|_| !tick.paused);
        let let_go = tick.let_go.map(|own| own.share);
        let shown = let_go.or(shown.map(share)).or(last);
        let height = if (since as f64) < settles {
            let before = tick.pauses.last().and_then(|own| own.from.checked_sub(1));
            let before = before.and_then(|own| tick.ridden.get(own as usize).copied()?);
            target.or(before).or(shown)
        } else {
            shown.or(target)
        };
        height.unwrap_or_default()
    }

    /// Where the end of the ridden line begins, on a whole pixel of the screen.
    fn end_from(&self, now: f32) -> f32 {
        let p = &self.places;
        let from = ((now - p.end_before) / p.end_every).floor() * p.end_every;
        (from.max(p.workout.x) * self.fit.dots()).floor() / self.fit.dots()
    }

    /// The upright of "now" down to here, as if "now" were at 0.
    fn dashes(&self, low: f32) -> ui::Stroke {
        let p = &self.places;
        let way = Path::round(&[p.workout.y, low].map(|y| vec2(0., y)), 0.);
        let [dash, space] = p.dash;
        self.fit.stroke(&way.dashed(dash, space), p.thin.weight)
    }

    /// What stays as it is until a pause, and until the ride goes on: the ruler and the place of every block.
    fn begin_workout(&self, screen: &ui::Riding<'_>, tick: &Tick, keys: bool) -> Workout {
        let (p, fit) = (&self.places, self.fit);
        let road = Road::new(&tick.plan, p.workout, p.workout_percent, p.ride, p);
        let ground = road.axis.ground;
        let ruler = road.marks.written(&p.ruler, ground, fit);
        screen.set_minutes(ruler.clone());
        let tick_of_now = p.ruler.ticks(ground, [0.].into_iter());
        screen.set_now_tick(fit.stroke(&tick_of_now, p.ruler.weight));
        Workout {
            plan: tick.plan.clone(),
            targets: Targets::new(&tick.plan, tick.ftp_w as f32),
            made_of: None,
            keys,
            ground,
            present: None,
            road: if keys {
                road.lowered(p.over_keys)
            } else {
                road
            },
            ridden: Moving::default(),
            done: None,
            upright: None,
            ruler,
            hidden: None,
        }
    }
}

/// How far down the upright of "now" goes from its `top`: to the `ring`, or to the `block` under it where that is higher. On a
/// block it could hardly be seen. What is shorter than a dash is none.
fn upright(top: f32, ring: f32, block: Option<f32>, dash: f32) -> Option<f32> {
    let low = block.map_or(ring, |block| ring.min(block));
    (low - top >= dash).then_some(low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upright_stands_on_the_ground_only() {
        let low = |ring, block| upright(608., ring, block, 8.);
        // over the target it ends at the ring, and under it at the block
        assert_eq!(low(650., Some(700.)), Some(650.));
        assert_eq!(low(750., Some(700.)), Some(700.));
        assert_eq!(low(750., None), Some(750.));
        // there is no place for a dash
        assert_eq!([615., 616.].map(|ring| low(ring, None)), [None, Some(616.)]);
        assert_eq!(low(700., Some(610.)), None);
    }
}
