//! Take a Pull, the desktop app.
//!
//! From the feed to the screen, once for every picture: [`feed`] says what goes on in the ride, [`stage`] moves the rider
//! and lets [`screen`] turn it into lines and words, whose places are in `ui/layout.slint`. A window and a picture
//! without a window ([`shot`]) go the same way and are drawn by the same renderer.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
// they panic when the terminal has been closed: `takeapull_core::text::note` does not
#![warn(clippy::print_stderr, clippy::print_stdout)]

mod alert;
mod anew;
mod args;
mod behind;
mod calendar;
mod card;
mod chart;
mod check;
mod chooser;
mod console;
mod crest;
mod diary;
mod dots;
mod fault;
mod feed;
mod first;
#[cfg(test)]
mod gallery;
mod graph;
mod headless;
mod ink;
mod input;
mod launch;
mod leave;
mod machine;
#[cfg(any(target_os = "linux", test))]
mod needs;
mod newer;
mod outside;
mod own;
mod path;
mod places;
mod progress;
mod rider;
mod rows;
#[cfg(test)]
mod scratch;
mod screen;
mod season;
mod settings;
mod shot;
mod stage;
mod steps;
mod summary;
mod target;
mod title;
mod tones;
mod trace;
mod window;
mod wire;
mod words;

/// What `slint-build` makes of the folder `ui`.
mod ui {
    slint::include_modules!();
}

use alert::Says;
use anyhow::{Context, Result, anyhow};
use behind::Ride;
use chrono::NaiveDate;
use clap::Parser;
use diary::Diary;
use feed::{live::beside::Beside, script, show_ride, today::first_ride};
use own::Own;
use stage::World;
use std::{
    convert::Infallible,
    io,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use takeapull_core::{
    text,
    workout::{Scaling, Workout},
};
use takeapull_ride::TraceFile;
use takeapull_store::{Claim, Figure, Store};

/// So long an app waits for one that is just closing.
const YIELDS: Duration = Duration::from_secs(2);

/// Where the rider's own files are: in this folder or in that of the system. A picture has none.
fn files(args: &args::Args, picture: bool) -> Option<io::Result<Store>> {
    if picture && args.data.is_none() {
        return None;
    }
    // what is ridden on the simulator is not among the rides of anybody
    let usual = match args.simulator {
        true => takeapull_store::simulator_data_dir,
        false => takeapull_store::default_data_dir,
    };
    let dir = args.data.clone().or_else(usual);
    let nowhere = || io::Error::other("this system has no folder for them");
    let open = |dir| Store::open(&dir).unwrap_or_else(|_| Store::at(dir));
    Some(dir.ok_or_else(nowhere).map(open))
}

/// These files belong to this app as long as it runs. None if that cannot be said of them.
fn claim(files: &Store) -> Result<Option<Claim>> {
    let begins = Instant::now();
    loop {
        match files.claim() {
            Ok(Some(own)) => return Ok(Some(own)),
            Ok(None) if begins.elapsed() < YIELDS => thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                let folder = files.root().display();
                let why = anyhow!("only one at a time can use {folder}, and one is still there");
                return Err(why.context(Says(alert::OPEN)));
            }
            // nothing can be written there, and whoever reads the settings says so
            Err(_) => return Ok(None),
        }
    }
}

/// What belongs to the rider.
fn own(args: &args::Args, files: Option<io::Result<Store>>) -> Own {
    let mut own = files.map_or_else(Own::on_paper, Own::new);
    if let Some(version) = &args.newer {
        own.news.pretend(version);
    }
    own.ride_as(args.rider.map(|who| match who {
        rider::Who::Her => Figure::Her,
        rider::Who::Him => Figure::Him,
    }));
    own.measure_by(args.ftp);
    own
}

/// The workout in front: the one that is asked for, else that which was ridden last, and on which day. On the simulator the
/// show ride comes before all others.
fn today(args: &args::Args, own: &Own, has_rides: bool) -> Result<(Workout, Option<NaiveDate>)> {
    let paper = own.is_paper().then_some("th-delta-60-3x9");
    if let Some(asked) = args.workout.as_deref().or(paper) {
        return Ok((script::workout(asked)?, None));
    }
    if args.simulator && !has_rides {
        return Ok((show_ride::workout().clone(), None));
    }
    let library = takeapull_store::open_library_workouts();
    let first = || Some((first_ride(&library, Scaling::new(own.ftp()))?.clone(), None));
    let last = own.last_workout().or_else(first);
    last.context("the open library is empty")
}

fn main() -> Result<()> {
    console::find();
    let args = args::Args::parse();
    let pictures = args.pictures()?;
    if pictures.is_some() {
        return open(&args, pictures);
    }
    if args.anew {
        anew::wait_for_window();
    }
    let ran = with_window(&args);
    // a graphics card that promised more than it can do
    if ran.as_ref().is_err_and(alert::is_blind) && !args.processor {
        let Err(error) = by_processor();
        text::note(format!("It cannot begin again: {error}"));
    }
    // whoever has opened a window sees no terminal
    if let Err(error) = ran.as_ref()
        && !anew::fails(error)
    {
        alert::say(&alert::sentence(error));
    }
    ran
}

/// Whatever goes wrong here comes back as an error, a fault in the program too.
fn with_window(args: &args::Args) -> Result<()> {
    #[cfg(target_os = "linux")]
    needs::look()?;
    fault::heed();
    fault::caught(|| open(args, None))
}

/// Begins again as another program, which draws with the processor alone: Slint can choose only once. That one also says
/// what is wrong with it.
fn by_processor() -> io::Result<Infallible> {
    let own = std::env::current_exe()?;
    let args = std::env::args_os().skip(1);
    let mut again = Command::new(own).args(args).arg("--processor").spawn()?;
    std::process::exit(again.wait()?.code().unwrap_or(1));
}

fn open(args: &args::Args, pictures: Option<args::Job>) -> Result<()> {
    let measured = args.ride.as_deref().map(script::measured).transpose()?;
    // a place where nothing can be written is said before anything begins
    let trace = args.trace.as_deref().map(TraceFile::create).transpose();
    let trace = trace.context("there can be no trace")?;
    let paper = NaiveDate::from_ymd_opt(2026, 12, 23).filter(|_| pictures.is_some());
    let day = args.day.or(paper);
    let files = files(args, pictures.is_some());
    let there = files.as_ref().and_then(|own| own.as_ref().ok());
    let _claim = there.map(claim).transpose()?;
    if args.season
        && let Some(files) = there
    {
        let today = day.unwrap_or_else(|| chrono::Local::now().date_naive());
        season::fill(files, today)?;
    }
    let mut own = own(args, files);
    let mut diary = Diary::new(own.store().cloned(), day);
    diary.recover(own.ftp());
    let (workout, last_on) = today(args, &own, diary.has_rides())?;
    // whoever begins on the ride has no first screen before it, and whoever comes from another window has seen the title
    let title = match args.title {
        None if args.at.is_none() && pictures.is_none() && !args.anew => own.title(),
        title => title,
    };
    let asked = args.workout.is_some() || own.is_paper();
    let ride = Ride {
        workout,
        measured: measured.unwrap_or_default(),
        trace,
    };
    let world = |own, (feed, devices)| World {
        diary,
        asked,
        last_on,
        feed,
        devices,
        own,
        beside: Beside::default(),
    };
    let Some(job) = pictures else {
        let frame = window::frame(args, &mut own);
        return window::run(args, frame, title, |window| {
            let behind = behind::window(args, &mut own, ride, window)?;
            Ok(world(own, behind))
        });
    };
    // Only those that keep the pace of a window have a time of their own. Nobody gets to a later second of a ride with that,
    // so whoever measures there makes the time go by.
    let paced = args.paced && args.at.is_none();
    let behind = match args.simulator {
        true => behind::simulator(args, &own, ride, paced)?,
        false => behind::script(args, &own, ride),
    };
    shot::run(job, args, world(own, behind))
}
