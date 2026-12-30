//! Pictures of the screen and the tones of a ride without a window, and what a frame costs.
use crate::{
    args::{Args, Job},
    headless::Paper,
    input::{Files, Inputs},
    stage::{Stage, World},
    tones::{Cue, sound::Wav},
    ui,
};
use anyhow::{Context, Result};
use slint::ComponentHandle;
use std::{
    io::{Write, stdout},
    time::{Duration, Instant},
};

pub fn run(job: Job, args: &Args, world: World) -> Result<()> {
    let paper = match args.processor || args.alike {
        true => Paper::by_processor,
        false => Paper::new,
    };
    let (mut paper, ui) = paper(args.size(), args.scale)?;
    if args.alike {
        paper.card = None;
    }
    let mut stage = Stage::new(ui.clone_strong(), world, args.at);
    if args.anew {
        stage.go_to_start();
    }
    #[cfg(any(test, debug_assertions))]
    args.check.into_iter().for_each(|own| stage.pretend(own));
    stage.fill(args.full_screen);
    if args.processor {
        stage.keep_still();
    }
    args.title.into_iter().for_each(|kind| stage.open(kind));
    stage.listen(|| {});
    let who = stage.who();
    if let Some(card) = &paper.card {
        stage.read_rider(who, card.clone());
        stage.await_rider()?;
    }
    stage.ride_to(args.at.unwrap_or(0.));
    let picture = |stage: &mut Stage| {
        draw_rider(stage, &paper)?;
        paper.draw()
    };
    // a text has its size after the first picture of it
    picture(&mut stage)?;
    let made = match job {
        Job::Shot(_) | Job::Frames(_) | Job::Tones(_) => {
            let mut show = Show {
                paper: &paper,
                ui: &ui,
                stage: &mut stage,
                inputs: Inputs::new(&args.input),
                now: 0.,
            };
            let last = show.inputs.last().unwrap_or(0.);
            match job {
                Job::Shot(file) => {
                    show.go_on_to(last)?;
                    paper.draw_all();
                    picture(&mut stage)?;
                    paper.write(&file)
                }
                Job::Frames(folder) => {
                    std::fs::create_dir_all(&folder)
                        .with_context(|| format!("cannot make {}", folder.display()))?;
                    for i in 0..args.count {
                        show.go_on_to(f64::from(i) * args.every)?;
                        picture(show.stage)?;
                        paper.write(&folder.join(format!("{i:05}.png")))?;
                    }
                    Ok(())
                }
                Job::Tones(file) => show.listen(Wav::new(&file)?),
                Job::Bench(_) => unreachable!(),
            }
        }
        Job::Bench(frames) if args.paced => {
            let begins = Instant::now();
            let mut due = 0.;
            for _ in 0..frames {
                let frame = stage.frame();
                let wait = Duration::from_secs_f64(due).saturating_sub(begins.elapsed());
                std::thread::sleep(wait);
                due += frame;
                stage.go_on(frame);
                // like a window, it draws only what has changed
                let moved = draw_rider(&mut stage, &paper)?;
                if moved || paper.wishes() > 0 {
                    paper.draw()?;
                }
                // like a window, it does not wait for the graphics card
                if let Some(card) = &paper.card {
                    card.device.poll(wgpu::PollType::Poll)?;
                }
            }
            Ok(())
        }
        Job::Bench(frames) => {
            writeln!(
                stdout(),
                "{}, {}x{} at {}",
                paper.name,
                args.size()[0],
                args.size()[1],
                args.scale
            )?;
            for (name, rider, screen) in [
                ("everything", true, true),
                ("the rider alone", true, false),
                ("the screen alone", false, true),
            ] {
                let mut costs = [const { Vec::new() }; 4];
                for _ in 0..frames {
                    let mut begins = Instant::now();
                    let mut lap = |cost: usize| {
                        let now = Instant::now();
                        costs[cost].push(now - begins);
                        begins = now;
                    };
                    stage.go_on(stage.frame());
                    lap(0);
                    if rider {
                        draw_rider(&mut stage, &paper)?;
                    }
                    lap(1);
                    if screen {
                        paper.draw()?;
                    }
                    lap(2);
                    paper.finish()?;
                    lap(3);
                }
                let names = ["ride and lines", "rider", "Slint", "graphics card"];
                let said = names.iter().zip(&mut costs).map(|(name, cost)| {
                    let [median, most] = [50, 95].map(|share| part(cost, share));
                    format!("{name} {median:.2} ({most:.2})")
                });
                writeln!(
                    stdout(),
                    "{name}, ms (95 of 100 below): {}",
                    said.collect::<Vec<_>>().join(", ")
                )?;
            }
            Ok(())
        }
    };
    // a ride that goes on is stored or not like one in a window that closes
    stage.close();
    made
}

/// Says whether there is a new picture of the rider.
pub fn draw_rider(stage: &mut Stage, paper: &Paper) -> Result<bool> {
    let Some(card) = &paper.card else {
        return Ok(false);
    };
    let is_new = stage.draw_rider(card)?;
    Ok(is_new | stage.await_picture()?)
}

/// The app on paper, in a time of its own.
struct Show<'a> {
    paper: &'a Paper,
    ui: &'a ui::App,
    stage: &'a mut Stage,
    inputs: Inputs,
    now: f64,
}

impl Show<'_> {
    /// Goes on in steps of a frame, and does what is to be done in between.
    fn go_on_to(&mut self, at: f64) -> Result<()> {
        loop {
            self.paper.set_time(self.now);
            for own in self.inputs.play(self.ui.window(), self.now) {
                match own {
                    Files::Held(files) => self.stage.hold_over(&files),
                    Files::Dropped(files) => self.stage.open_files(&files),
                }
            }
            self.paper.set_time(self.now);
            let step = self.stage.frame().min(at - self.now).max(0.);
            self.stage.go_on(step);
            // another one may have been chosen, and time does not go by for his sake
            self.stage.await_rider()?;
            self.now += step;
            // what has come onto the screen is laid out with a picture
            draw_rider(self.stage, self.paper)?;
            self.paper.set_time(self.now);
            if step < 1e-9 {
                return Ok(());
            }
            self.paper.draw()?;
        }
    }
}

impl Show<'_> {
    /// Goes on until the ride is over and everything has been done, and writes down what is heard.
    fn listen(mut self, mut wav: Wav) -> Result<()> {
        while self.inputs.next().is_some() || self.stage.rides() {
            let frame = self.stage.frame();
            if self.inputs.next().is_some() {
                self.go_on_to(self.now + frame)?;
            } else {
                // nobody looks
                self.stage.go_on(frame);
                self.now += frame;
            }
            for tone in self.stage.cues().into_iter().filter_map(Cue::tone) {
                wav.play(self.now, tone)?;
            }
        }
        wav.close(self.now + 0.5)
    }
}

/// Milliseconds that so many per cent of the times are below.
fn part(times: &mut [Duration], percent: usize) -> f64 {
    times.sort_unstable();
    let i = (times.len() * percent / 100).min(times.len().saturating_sub(1));
    times.get(i).map_or(0., |time| 1e3 * time.as_secs_f64())
}
