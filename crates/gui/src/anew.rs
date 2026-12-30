//! The app opened anew beside itself: on the simulator, for somebody without a trainer, and from there back on the rider's own
//! trainer.
//!
//! The other window belongs to another program, so nothing in a window ever turns from real into simulated or back. That
//! program says on its standard output that its window is there, or that there will be none, and this one stays until then.
use crate::{
    alert::{self, Says},
    args::{Args, Fills},
};
use anyhow::Error;
use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};
use takeapull_core::text;
use takeapull_store::Figure;

/// A window that is not there after so long does not come any more. One in a slow virtual machine may take some seconds.
const COMES: Duration = Duration::from_secs(20);
/// The folder of the simulator in one that was named on the command line.
const INSIDE: &str = "simulator";

const THERE: &str = "there";
const TAKEN: &str = "taken";
const NOT: &str = "not";

/// Where the other window is to lead, and what goes along.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    ToSimulator {
        /// The workout that somebody has chosen, as `--workout` takes it.
        workout: Option<String>,
        rider: Figure,
        /// The threshold power, if somebody has said it.
        ftp_w: Option<u32>,
    },
    ToOwnTrainer,
}

/// Where the window is. The other one stands in its place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub size: [u32; 2],
    /// Not every system says that.
    pub place: Option<[i32; 2]>,
    pub fills: Option<Fills>,
    /// Somebody has chosen whether it fills the screen, and the other window may have another folder.
    pub chosen: bool,
}

/// What this app was begun with and the other one needs too.
#[derive(Clone, Debug, Default)]
pub struct Begun {
    data: Option<PathBuf>,
    own_data: Option<PathBuf>,
    processor: bool,
}

impl Begun {
    pub fn new(args: &Args) -> Self {
        // the other one may look for a path from somewhere else
        let whole = |own: &PathBuf| std::path::absolute(own).unwrap_or_else(|_| own.clone());
        Self {
            data: args.data.as_ref().map(whole),
            own_data: args.own_data.as_ref().map(whole),
            processor: args.processor,
        }
    }
}

/// The command line of the other window.
pub fn line(way: &Way, frame: Frame, begun: &Begun) -> Vec<OsString> {
    let mut line: Vec<OsString> = vec!["--anew".into()];
    let mut add = |name: &str, value: OsString| {
        // a value may begin with a minus
        let mut own = OsString::from(format!("--{name}="));
        own.push(value);
        line.push(own);
    };
    let folder = |own: &Path| own.as_os_str().to_owned();
    match way {
        Way::ToSimulator {
            workout,
            rider,
            ftp_w,
        } => {
            if let Some(own) = workout {
                add("workout", own.into());
            }
            let rider = match rider {
                Figure::Her => "her",
                Figure::Him => "him",
            };
            add("rider", rider.into());
            if let Some(own) = ftp_w {
                add("ftp", own.to_string().into());
            }
            if let Some(own) = &begun.data {
                add("data", folder(&own.join(INSIDE)));
                add("own-data", folder(own));
            }
        }
        Way::ToOwnTrainer => {
            if let Some(own) = begun.own_data.as_ref().or(begun.data.as_ref()) {
                add("data", folder(own));
            }
        }
    }
    let [width, height] = frame.size;
    if Args::has_size(frame.size) {
        add("size", format!("{width}x{height}").into());
    }
    if let Some([x, y]) = frame.place {
        add("place", format!("{x},{y}").into());
    }
    if let Some(own) = frame.fills {
        add("fills", own.name().into());
    }
    line.extend(frame.chosen.then(|| "--chosen".into()));
    line.extend(matches!(way, Way::ToSimulator { .. }).then(|| "--simulator".into()));
    line.extend(begun.processor.then(|| "--processor".into()));
    line
}

/// What came of the other window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It is there, and belongs to this process.
    There(u32),
    /// Somebody has it open already.
    Taken,
    Not,
}

impl Heard {
    fn read(line: &str) -> Option<Self> {
        match line.split_once(' ') {
            Some((THERE, process)) => process.parse().ok().map(Self::There),
            _ if line == TAKEN => Some(Self::Taken),
            _ if line == NOT => Some(Self::Not),
            // somebody else has something to say, such as a library
            _ => None,
        }
    }
}

/// Another window on its way.
pub struct Coming {
    child: Child,
    hears: Receiver<Heard>,
    since: Instant,
}

impl Coming {
    pub fn open(line: &[OsString]) -> io::Result<Self> {
        Self::begin(Command::new(std::env::current_exe()?).args(line))
    }

    fn begin(own: &mut Command) -> io::Result<Self> {
        let own = own.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut child = own.spawn()?;
        let says = child.stdout.take();
        let (tells, hears) = channel();
        thread::spawn(move || {
            let lines = says
                .into_iter()
                .flat_map(|own| BufReader::new(own).lines().map_while(Result::ok));
            // one that ends without a word has failed
            let heard = lines.filter_map(|own| Heard::read(own.trim())).next();
            tells.send(heard.unwrap_or(Heard::Not))
        });
        Ok(Self {
            child,
            hears,
            since: Instant::now(),
        })
    }

    /// None as long as it is on its way.
    pub fn heard(&self) -> Option<Heard> {
        match self.hears.try_recv() {
            Ok(own) => Some(own),
            Err(TryRecvError::Empty) if self.since.elapsed() < COMES => None,
            Err(_) => Some(Heard::Not),
        }
    }

    /// Nobody wants it any more.
    pub fn give_up(mut self) {
        // it may have gone by itself
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The window that has opened this one waits to hear of it.
static WAITED_FOR: AtomicBool = AtomicBool::new(false);

/// This app was opened by another window of it.
pub fn wait_for_window() {
    WAITED_FOR.store(true, Ordering::Relaxed);
}

/// This window is there. Says whether it may stay: nobody hears of it if it was given up meanwhile.
pub fn window_is_there() -> bool {
    !WAITED_FOR.swap(false, Ordering::Relaxed) || tell(&format!("{THERE} {}", std::process::id()))
}

/// There will be no window. Says whether another one says so, and nobody else has to.
pub fn fails(error: &Error) -> bool {
    let is_waited_for = WAITED_FOR.swap(false, Ordering::Relaxed);
    if is_waited_for {
        text::note(alert::sentence(error));
        let is_taken = matches!(error.downcast_ref(), Some(Says(alert::OPEN)));
        tell(if is_taken { TAKEN } else { NOT });
    }
    is_waited_for
}

fn tell(what: &str) -> bool {
    let mut out = io::stdout();
    writeln!(out, "{what}").and_then(|()| out.flush()).is_ok()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use anyhow::anyhow;
    use clap::Parser;

    fn parsed(way: &Way, frame: Frame, begun: &[&str]) -> Args {
        let begun = Args::parse_from(["gui"].iter().chain(begun));
        let line = line(way, frame, &Begun::new(&begun));
        let args = Args::parse_from([OsString::from("gui")].into_iter().chain(line));
        // it opens a window, and there is nothing in it that a window does not take
        assert!(args.anew && args.pictures().unwrap().is_none());
        args
    }

    fn try_it() -> Way {
        Way::ToSimulator {
            workout: Some("tp-pull-30-3x4".into()),
            rider: Figure::Him,
            ftp_w: Some(245),
        }
    }

    const FRAME: Frame = Frame {
        size: [1334, 834],
        place: Some([-1200, 38]),
        fills: Some(Fills::Screen),
        chosen: true,
    };

    #[test]
    fn what_is_chosen_goes_along_to_the_simulator() {
        let own = parsed(&try_it(), FRAME, &[]);
        assert!(own.simulator && !own.processor);
        assert_eq!(own.workout.as_deref(), Some("tp-pull-30-3x4"));
        assert_eq!(own.rider, Some(crate::rider::Who::Him));
        assert_eq!((own.ftp, own.size()), (Some(245), [1334, 834]));
        assert_eq!(own.place, Some([-1200, 38]));
        assert!(own.fills == Some(Fills::Screen) && own.chosen);
        // both have the folders of the system, each its own
        assert_eq!((own.data, own.own_data), (None, None));
        // what nobody has said is not made up
        let way = Way::ToSimulator {
            workout: None,
            rider: Figure::Her,
            ftp_w: None,
        };
        let own = parsed(&way, Frame::default(), &["--processor"]);
        assert!(own.processor && own.size() == [1600, 1000]);
        assert!(own.fills.is_none() && !own.chosen);
        assert_eq!((own.workout, own.ftp, own.place), (None, None, None));
    }

    #[test]
    fn the_way_back_leads_to_the_folder_that_it_came_from() {
        let here = std::env::current_dir().unwrap();
        let folder = "with a blank/-x";
        let there = parsed(&try_it(), FRAME, &["--data", folder]);
        assert_eq!(there.own_data, Some(here.join(folder)));
        assert_eq!(there.data, Some(here.join(folder).join("simulator")));
        let args = |own: &Args| Begun::new(own);
        let back = line(&Way::ToOwnTrainer, FRAME, &args(&there));
        let back = Args::parse_from([OsString::from("gui")].into_iter().chain(back));
        assert_eq!(back.data, Some(here.join(folder)));
        assert!(back.anew && !back.simulator && back.own_data.is_none());
        assert!(back.workout.is_none() && back.rider.is_none() && back.ftp.is_none());
        assert_eq!(back.place, FRAME.place);
        // whoever has named one folder for the simulator gets no other one
        let back = parsed(&Way::ToOwnTrainer, FRAME, &["--simulator", "--data", "x"]);
        assert_eq!(back.data, Some(here.join("x")));
        assert!(
            parsed(&Way::ToOwnTrainer, FRAME, &["--simulator"])
                .data
                .is_none()
        );
    }

    #[test]
    fn a_window_that_waits_hears_what_came_of_the_other_one() {
        assert_eq!(Heard::read("there 4711"), Some(Heard::There(4711)));
        assert_eq!(Heard::read("taken"), Some(Heard::Taken));
        assert_eq!(Heard::read("not"), Some(Heard::Not));
        for other in ["", "there", "there x", "a warning of some library"] {
            assert_eq!(Heard::read(other), None);
        }
    }

    const WHAT: &str = "TAKEAPULL_TEST_ANEW";

    /// Not a test by itself: the next one runs it as the other window.
    #[test]
    #[ignore = "another test runs it"]
    fn is_the_other_window() {
        let Ok(what) = std::env::var(WHAT) else {
            return;
        };
        wait_for_window();
        let open = || anyhow!("one is still there").context(Says(alert::OPEN));
        // what the test itself says stands before that on the line
        println!();
        match what.as_str() {
            "there" => assert!(window_is_there() && !fails(&open())),
            "taken" => assert!(fails(&open()) && !fails(&open())),
            "not" => assert!(fails(&anyhow!("no card"))),
            "hangs" => thread::sleep(Duration::from_secs(60)),
            _ => std::process::exit(1),
        }
    }

    /// The other window, as far as nobody sees it.
    pub fn other(what: &str) -> Coming {
        let own = std::env::current_exe().unwrap();
        let mut own = Command::new(own);
        let test = "anew::tests::is_the_other_window";
        own.args(["--exact", test, "--ignored", "--nocapture"]);
        Coming::begin(own.env(WHAT, what)).unwrap()
    }

    #[test]
    fn the_other_window_is_another_program_and_says_how_it_goes() {
        let heard = |what: &str| {
            let own = other(what);
            let heard = own.hears.recv().unwrap();
            (heard, own.child.id())
        };
        let (there, process) = heard("there");
        assert_eq!(there, Heard::There(process));
        assert_eq!(heard("taken").0, Heard::Taken);
        assert_eq!(heard("not").0, Heard::Not);
        assert_eq!(heard("dies").0, Heard::Not);
        // one that hangs is waited for, and goes when nobody wants it any more
        let own = other("hangs");
        thread::sleep(Duration::from_millis(300));
        assert_eq!(own.heard(), None);
        let begins = Instant::now();
        own.give_up();
        assert!(begins.elapsed() < Duration::from_secs(5));
        // and a program that is not there never began
        assert!(Coming::begin(&mut Command::new("/there/is/none")).is_err());
    }
}
