//! Takes: the moves of many frames of a ride, for tests, tuning and films.
//!
//! A take is what the app would compute while it runs: the clocks up to each frame, and for each frame the pose of that
//! moment, solved. Frames do not depend on each other, so they are made on as many threads as there are.

use crate::live::{self, Input, Life, Model, Seed};
use crate::{Error, Moment, Moves, Pose, Rider, solver};
use std::sync::Mutex;
use std::thread;

/// Frames that a thread takes at a time.
const FRAMES: usize = 64;

/// A rider in one pose, or in a mix of poses, with a life of his own.
#[derive(Clone, Debug)]
pub struct Take<'a> {
    rider: &'a Rider,
    model: &'a Model,
    /// The pose, mixed by the shares.
    pub pose: Pose,
    /// Its numbers of life, mixed by the same shares.
    pub life: Life,
    seed: Seed,
}

impl<'a> Take<'a> {
    /// `who`: the rider's name in the live model. `shares`: names of poses with their shares, which add up to 1.
    ///
    /// # Errors
    ///
    /// If the rider or the model does not have one of the poses.
    pub fn new(
        rider: &'a Rider,
        model: &'a Model,
        who: &str,
        shares: &[(&str, f64)],
        seed: Seed,
    ) -> Result<Self, Error> {
        let poses = shares
            .iter()
            .map(|&(name, share)| Ok((rider.pose(name)?, share)));
        Ok(Self {
            rider,
            model,
            pose: Pose::mix(&poses.collect::<Result<Vec<_>, Error>>()?)?,
            life: model.life(who, shares)?,
            seed,
        })
    }

    /// The pose at one moment.
    pub fn pose_at(&self, input: &Input) -> Moment<'_> {
        live::frame(self.model, &self.life, &self.pose, self.seed, input)
    }

    /// The moves of all bones at one moment.
    pub fn frame(&self, input: &Input) -> Moves {
        solver::solve(&self.rider.body, &self.pose_at(input))
    }

    /// Makes every frame on so many threads and writes each to its part of `out`, which has as many numbers for each
    /// frame. The number of threads does not change a take.
    pub fn run<T: Send>(
        &self,
        frames: &[Input],
        threads: usize,
        out: &mut [T],
        write: impl Fn(&Moves, &mut [T]) + Sync,
    ) {
        each(frames, threads, out, |input, part| {
            write(&self.frame(input), part)
        });
    }
}

/// The clocks of a take. `seconds`, `turns`, `cadence` and `effort` have one number for each frame; the breaths are
/// added up from the first frame on, at the pace of the effort.
pub fn clocks(
    model: &Model,
    seconds: &[f64],
    turns: &[f64],
    cadence: &[f64],
    effort: &[f64],
) -> Vec<Input> {
    let mut breaths = 0.0;
    let mut last: Option<Input> = None;
    let rows = seconds.iter().zip(turns).zip(cadence.iter().zip(effort));
    rows.map(|((&seconds, &turns), (&cadence, &effort))| {
        if let Some(last) = last {
            breaths += (seconds - last.seconds) * (live::breaths(model, last.effort) / 60.0);
        }
        let now = Input {
            seconds,
            turns,
            breaths,
            cadence,
            effort,
        };
        last = Some(now);
        now
    })
    .collect()
}

/// Does the same with every input on so many threads. `out` has the same number of places for each input.
pub fn each<I: Sync, T: Send>(
    inputs: &[I],
    threads: usize,
    out: &mut [T],
    make: impl Fn(&I, &mut [T]) + Sync,
) {
    let wide = out.len() / inputs.len().max(1);
    assert_eq!(
        wide * inputs.len(),
        out.len(),
        "every input needs as many places"
    );
    if wide == 0 {
        return;
    }
    let work = Mutex::new(inputs.chunks(FRAMES).zip(out.chunks_mut(FRAMES * wide)));
    let worker = || {
        loop {
            let Some((inputs, out)) = work.lock().expect("no worker panics here").next() else {
                break;
            };
            for (input, part) in inputs.iter().zip(out.chunks_mut(wide)) {
                make(input, part);
            }
        }
    };
    thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(worker);
        }
        worker();
    });
}
