//! What can be asked of the app on the command line: a workout, where the rides are kept, and the simulator. All the rest is
//! for making pictures and for trying things out.
//!
//! A picture is one of a script or of the simulator. A window is on the rider's own trainer or on the simulator, and what is
//! made up is not to be had on a real one.
#[cfg(any(test, debug_assertions))]
use crate::check::made_up::State;
use crate::{
    feed::{devices::given::Given, event::Event},
    input::Input,
    rider::Who,
    title::Kind,
};
use anyhow::{Result, bail};
use chrono::NaiveDate;
use std::path::PathBuf;
use takeapull_core::device::AdapterState;
use takeapull_figure::change::Position;
use takeapull_ride::check::Habit;

/// That of the design.
const SIZE: [u32; 2] = [1600, 1000];

/// Take a Pull. Without more it opens its window, on your own trainer and heart rate strap
#[derive(clap::Parser)]
#[command(name = "takeapull-gui", version = takeapull_ride::VERSION)]
pub struct Args {
    /// The workout to play: the name of its file in the open library, or the path of any workout file. Without this it is
    /// the one ridden last, and in a picture th-delta-60-3x9
    #[arg(long)]
    pub workout: Option<String>,
    /// Ride with a simulated trainer and strap, in a window or in a picture. What happens on the way is said with `event`,
    /// where "off" is not to be had. The rides have a folder of their own
    #[arg(long, conflicts_with_all = ["ride", "pose"])]
    pub simulator: bool,
    /// A ride to show instead of a made-up one: a file with a line for every second, such as 257,92.5,161
    #[arg(long, value_name = "FILE")]
    pub ride: Option<PathBuf>,
    /// Who rides. Without this it is the one of the settings
    #[arg(long, value_enum)]
    pub rider: Option<Who>,
    /// Hold one pose: hoods, drops, aero, standing, climb or recovery. At a low cadence the rider stands up all the same
    #[arg(long, value_parser = pose)]
    pub pose: Option<Position>,
    /// Begin on the ride, at this second of it, and not on the first screen. In a window a ride on the simulator begins with
    /// its first second all the same
    #[arg(long)]
    pub at: Option<f64>,
    /// The title to begin with. Without this it is the full one when the app is opened for the first time and the short one
    /// after that, and a picture has none
    #[arg(long, value_enum, conflicts_with = "at")]
    pub title: Option<Kind>,
    /// Show the check of a trainer in a state that is made up. Only an app that is built to work on it has them
    #[cfg(any(test, debug_assertions))]
    #[arg(long, value_name = "STATE", conflicts_with_all = ["at", "title"], value_enum, hide = true)]
    pub check: Option<State>,
    /// What is wrong with the simulated trainer when it is checked, such as keeps-the-load
    #[arg(long, value_name = "HABIT", requires = "simulator", hide = true)]
    pub like: Option<Habit>,
    /// Something that happens on the ride, from one second to another: heart:1920-1980 (or cadence, power) loses a
    /// sensor, pause:1950-1970 pauses, off:1900-1950:0.9 rides at 90 per cent of the target
    #[arg(long)]
    pub event: Vec<Event>,
    /// What there is of a sensor: trainer or heart, and after a colon here, silent (it sleeps), held (by another app), new
    /// (none is known yet), alone (and only one answers), nobody (and none does) or two (the pedals of two trainers turn).
    /// trainer:new@4-20 is awake between these seconds
    #[arg(long)]
    pub sensor: Vec<Given>,
    /// As if this were so of Bluetooth
    #[arg(long, value_enum)]
    bluetooth: Option<Radio>,
    /// As if this version of the app were out, such as 9.0.0. A picture asks nobody whether there is one
    #[arg(long, value_name = "VERSION")]
    pub newer: Option<String>,
    /// The folder of the settings and the rides, instead of that of this computer. A picture without it has none: it is the
    /// same for everybody
    #[arg(long, value_name = "FOLDER")]
    pub data: Option<PathBuf>,
    /// The day that is today, such as 2026-12-23, which it is in a picture without this
    #[arg(long, value_name = "DAY")]
    pub day: Option<NaiveDate>,
    /// Fill the folder of `data`, which must have no rides yet, with twelve weeks that nobody rode, and with a plan
    #[arg(long, requires = "data")]
    pub season: bool,

    /// Write a picture of the screen, without a window
    #[arg(long, value_name = "FILE", conflicts_with_all = ["frames", "bench"])]
    pub shot: Option<PathBuf>,
    /// Write a row of pictures into a folder, without a window
    #[arg(long, value_name = "FOLDER", conflicts_with = "bench")]
    pub frames: Option<PathBuf>,
    /// Write the step tones into a sound file (WAV), from the second `at` to the end of the ride, without a window and
    /// without playing them
    #[arg(long, value_name = "FILE", conflicts_with_all = ["shot", "frames", "bench"])]
    pub tones: Option<PathBuf>,
    /// How many pictures
    #[arg(long, default_value_t = 30, requires = "frames")]
    pub count: u32,
    /// Seconds from one picture to the next
    #[arg(long, default_value_t = 1. / 30., requires = "frames")]
    pub every: f64,
    /// A key or the pointer at a second after the first picture, in a picture and in a window too: 0.5:key:space, 1:down:s,
    /// 2.6:up:s, 1:move:1400,870 or 1:click:1400,870. Keys with a name are space, enter, tab, escape, left, right, up,
    /// down, pageup, pagedown, home, end and f11. In a window the title comes first, and any key or click ends it. 1:hold:A.zwo|B.erg holds
    /// files over it, and 1:drop:A.zwo|B.erg lets them go
    #[arg(long, conflicts_with = "bench")]
    pub input: Vec<Input>,
    /// Measure so many frames, without a window
    #[arg(long, value_name = "FRAMES")]
    pub bench: Option<u32>,
    /// Draw the frames at the pace of the window: `time` then says what the app takes of the computer
    #[arg(long, requires = "bench")]
    pub paced: bool,
    /// Write down how regular the seconds, the tones and the connections of a ride were, to find out what went wrong. There
    /// are no names in it
    #[arg(long, value_name = "FILE", hide = true)]
    pub trace: Option<PathBuf>,
    /// Draw with the processor alone, as on a computer without a usable graphics card: the rider sits still
    #[arg(long)]
    pub processor: bool,
    /// Size of the window or of a picture, before `scale`, such as 1280x800. A picture without it is 1600x1000, and a window
    /// with it does not fill the screen
    #[arg(long, value_parser = size)]
    size: Option<[u32; 2]>,
    /// Open in a window, whatever it was the last time. With `data` the app does so by itself where nobody has chosen yet
    #[arg(long, conflicts_with = "full_screen")]
    pub window: bool,
    /// Open in full screen, whatever it was the last time. A picture is then one of that, with the key to quit
    #[arg(long)]
    pub full_screen: bool,
    /// Pixels of a picture for one of the window
    #[arg(long, default_value_t = 1.)]
    pub scale: f32,

    /// Another window of the app has opened this one in its own place, see `anew.rs`: it waits to hear on standard output
    /// that this one is there. No title runs then, and on the simulator the workout is to begin
    #[arg(long, hide = true)]
    pub anew: bool,
    /// The threshold power of this run in watts, instead of that of the settings
    #[arg(long, value_name = "WATTS", hide = true)]
    pub ftp: Option<u32>,
    /// Where the window stands, as its system counts, such as 1200,38
    #[arg(long, value_name = "PLACE", value_parser = place, allow_hyphen_values = true, hide = true)]
    pub place: Option<[i32; 2]>,
    /// What the window fills
    #[arg(long, value_enum, hide = true)]
    pub fills: Option<Fills>,
    /// Whether it fills the screen is what somebody has chosen, and not only how the app begins
    #[arg(long, requires = "anew", hide = true)]
    pub chosen: bool,
    /// The folder to which the way back from the simulator leads, if it was named
    #[arg(long, value_name = "FOLDER", requires = "simulator", hide = true)]
    pub own_data: Option<PathBuf>,
    /// The same picture on every computer, for a test: the processor draws it, and there is no rider. Nobody can ask for this
    #[arg(skip)]
    pub alike: bool,
}

/// How much a window takes that has no size of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Fills {
    /// Everything, and no bar of the system is there.
    Screen,
    /// What the bars of the system leave.
    Desktop,
}

impl Fills {
    /// As the command line calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Desktop => "desktop",
        }
    }
}

/// How it is with Bluetooth, where that is made up.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
enum Radio {
    On,
    Off,
    /// The system does not let the app use it
    Refused,
    Missing,
}

impl From<Radio> for AdapterState {
    fn from(own: Radio) -> Self {
        match own {
            Radio::On => Self::On,
            Radio::Off => Self::Off,
            Radio::Refused => Self::NotAllowed,
            Radio::Missing => Self::Missing,
        }
    }
}

/// What is wanted without a window.
pub enum Job {
    Shot(PathBuf),
    Frames(PathBuf),
    Tones(PathBuf),
    Bench(u32),
}

impl Args {
    /// How it is with Bluetooth, where that is made up.
    pub fn bluetooth(&self) -> AdapterState {
        self.bluetooth.map_or(AdapterState::On, AdapterState::from)
    }

    /// The size that is asked for, if there is one.
    pub fn asked_size(&self) -> Option<[u32; 2]> {
        self.size
    }

    /// The size of a picture, and of a window that nobody has made another one.
    pub fn size(&self) -> [u32; 2] {
        self.size.unwrap_or(SIZE)
    }

    /// Whether `size` takes that.
    pub fn has_size(sides: [u32; 2]) -> bool {
        sides.iter().all(|side| (100..=8000).contains(side))
    }

    /// The first thing here that nobody can ask of a real trainer.
    fn made_up(&self) -> Option<&'static str> {
        let all = [
            ("--ride", self.ride.is_some()),
            ("--pose", self.pose.is_some()),
            ("--at", self.at.is_some()),
            #[cfg(any(test, debug_assertions))]
            ("--check", self.check.is_some()),
            ("--event", !self.event.is_empty()),
            ("--sensor", !self.sensor.is_empty()),
            ("--bluetooth", self.bluetooth.is_some()),
            ("--newer", self.newer.is_some()),
            ("--input", !self.input.is_empty()),
        ];
        all.into_iter()
            .find_map(|(name, there)| there.then_some(name))
    }

    /// None if a window is wanted.
    pub fn pictures(&self) -> Result<Option<Job>> {
        if !(0.25..=8.).contains(&self.scale) {
            bail!("a scale of {}? It is from 0.25 to 8", self.scale);
        }
        let shot = self.shot.clone().map(Job::Shot);
        let frames = self.frames.clone().map(Job::Frames);
        let tones = self.tones.clone().map(Job::Tones);
        let sights = shot.or(frames).or(tones);
        let job = sights.or(self.bench.map(Job::Bench));
        if let (None, false, Some(own)) = (&job, self.simulator, self.made_up()) {
            bail!("{own} is for pictures, and in a window for --simulator");
        }
        Ok(job)
    }
}

fn pose(name: &str) -> Result<Position> {
    let own = Position::ALL.into_iter().find(|own| own.name() == name);
    own.ok_or_else(|| anyhow::anyhow!("no pose {name}"))
}

fn size(text: &str) -> Result<[u32; 2]> {
    let known = text.split_once('x').and_then(|(width, height)| {
        let sides = [width.parse().ok()?, height.parse().ok()?];
        Args::has_size(sides).then_some(sides)
    });
    known.ok_or_else(|| anyhow::anyhow!("{text}? A size is such as 1600x1000"))
}

fn place(text: &str) -> Result<[i32; 2]> {
    let known = text.split_once(',');
    let known = known.and_then(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]));
    known.ok_or_else(|| anyhow::anyhow!("{text}? A place is such as 1200,38"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, Parser};

    #[test]
    fn a_picture_is_asked_for_in_one_way_at_a_time() {
        Args::command().debug_assert();
        let parse = |line: &str| Args::try_parse_from(line.split(' '));
        let args = parse("gui --shot a.png --at 1943 --size 1200x750 --scale 2").unwrap();
        assert_eq!((args.size(), args.at), ([1200, 750], Some(1943.)));
        assert!(matches!(args.pictures(), Ok(Some(Job::Shot(_)))));
        assert!(parse("gui").unwrap().pictures().unwrap().is_none());
        // a window on the rider's own trainer takes nothing that is made up
        for made_up in [
            "--at 60",
            "--check hold",
            "--event heart:3-9",
            "--sensor trainer:two",
            "--bluetooth on",
            "--newer 9.0.0",
            "--input 1:key:enter",
            "--pose drops",
        ] {
            let own = |more: &str| parse(&format!("gui {made_up}{more}"));
            assert!(own("").unwrap().pictures().is_err(), "{made_up}");
            assert!(own(" --shot a").unwrap().pictures().is_ok());
            // the simulator has no poses to hold
            let simulated = own(" --simulator").map(|own| own.pictures().is_ok());
            assert!(simulated.unwrap_or(made_up == "--pose drops"));
        }
        for wrong in [
            "--shot a --bench 9",
            "--shot a --tones b",
            "--size 12",
            "--pose lying",
            "--check nothing",
            "--check hold --at 60",
            "--event legs:1-2",
            "--window --full-screen",
        ] {
            assert!(parse(&format!("gui {wrong}")).is_err(), "{wrong}");
        }
    }
}
