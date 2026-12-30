//! The gallery: a picture of every screen as it was accepted, and whether the app still draws it like that.
//!
//! The pictures hang in `tests/gallery`. They are made in the way of `--shot`, on a day and with rides that are always the
//! same. The processor draws them, so no graphics card has a say, and the rider in 3D is not in them. Where a screen has
//! changed, the new picture is in `target/gallery/new`, and one that shows what is not as it was in `target/gallery/differs`.
//! `docs/design.md` says how the new ones are hung.
mod compare;

use crate::{args::Args, season};
use chrono::NaiveDate;
use clap::Parser;
use compare::Picture;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};
use takeapull_store::Store;

/// What each is called, and what the app is asked for. SEASON is a folder with twelve weeks of rides, and NEW is none yet.
const SCREENS: [(&str, &str); 28] = [
    ("title", "--title full --input 2.6:move:5,5"),
    ("first-launch", "--data NEW"),
    ("today", ""),
    ("library", "--input 0.1:click:1163,875 --input 1:move:5,5"),
    ("ride", "--at 1943"),
    ("ride-off-target", "--at 1943 --event off:1900-1950:0.9"),
    ("ride-small", "--at 1943 --size 1000x600"),
    // whoever has not said yet whether the app may look for new versions
    (
        "ride-question",
        "--data NEW --at 1040 --input 0.3:click:1400,44 --input 0.8:move:5,995",
    ),
    ("pause", "--at 1500 --event pause:1490-1600"),
    (
        "pause-lost",
        "--at 1500 --event power:1490-1600 --event cadence:1490-1600 --event pause:1490-1600",
    ),
    (
        "pause-lost-small",
        "--at 1500 --event power:1490-1600 --event cadence:1490-1600 --event pause:1490-1600 --size 1000x600",
    ),
    ("summary", "--at 3590 --input 16:move:5,5"),
    (
        "summary-asks",
        "--at 1500 --input 0.1:key:space --input 0.3:down:e --input 2.5:up:e --input 6:move:5,5",
    ),
    ("calendar", "--data SEASON --input 0.1:click:640,70"),
    (
        "calendar-day",
        "--data SEASON --input 0.1:click:640,70 --input 0.4:click:760,340 --input 1:move:5,5",
    ),
    ("progress", "--data SEASON --input 0.1:click:760,70"),
    ("settings", "--input 0.1:click:900,70"),
    (
        "simulator",
        "--simulator --anew --data NEW --input 3:move:5,5",
    ),
    ("simulator-today", "--simulator"),
    ("simulator-ride", "--simulator --at 700"),
    // wider than the design
    (
        "full-screen",
        "--data NEW --full-screen --size 1600x900 --input 3:move:5,5",
    ),
    // the check of a trainer in states that nobody has ridden. No program that is shipped has them
    ("check", "--data NEW --check intro --input 1:move:5,5"),
    ("check-hold", "--data NEW --check hold --input 1:move:5,5"),
    ("check-lost", "--data NEW --check lost --input 0:move:5,5"),
    ("check-asks", "--data NEW --check asks --input 1:move:5,5"),
    (
        "check-works",
        "--data NEW --check works-stop --input 1:move:5,5",
    ),
    (
        "check-in-doubt",
        "--data NEW --check not-finished-doubt --input 1:move:5,5",
    ),
    (
        "check-report",
        "--data NEW --check report --input 1:move:5,5",
    ),
];
/// All of them together, in bytes.
const ROOM: u64 = 1_350_000;

fn gallery() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/gallery")
}

/// Where a picture hangs.
fn hangs(name: &str) -> PathBuf {
    gallery().join(name).with_extension("png")
}

/// Where new ones go: into the folder of what cargo makes, wherever that is.
pub fn made(name: &str) -> PathBuf {
    let own = std::env::current_exe().unwrap();
    let mut above = own.ancestors();
    let target = above.find(|own| own.join("CACHEDIR.TAG").is_file());
    target.expect("a test that cargo has built").join(name)
}

/// What the app needs to draw the screens, in the temp folder as long as a test runs.
struct Studio(PathBuf);

impl Studio {
    fn new(name: &str) -> Self {
        let own = format!("takeapull-gui-gallery-{name}-{}", std::process::id());
        let own = Self(std::env::temp_dir().join(own));
        fs::create_dir_all(&own.0).unwrap();
        own
    }

    fn with_season(self) -> Self {
        let day = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        season::fill(&Store::open(self.0.join("season")).unwrap(), day).unwrap();
        self
    }

    /// Lets the app draw a screen. `alike`: without the rider, as on any other computer.
    fn shoot(&self, name: &str, asked: &str, alike: bool) -> Picture {
        let file = self.0.join(name).with_extension("png");
        let words = asked.split_whitespace().map(|word| match word {
            "SEASON" => self.0.join("season").into_os_string(),
            "NEW" => self.0.join(name).into_os_string(),
            word => word.into(),
        });
        let shot = ["takeapull-gui".into(), "--shot".into(), file.clone().into()];
        let mut args = Args::parse_from(shot.into_iter().chain(words));
        args.alike = alike;
        // Slint has one window in a thread, and never a second one
        let app = move || crate::open(&args, args.pictures().unwrap()).unwrap();
        thread::spawn(app).join().unwrap();
        Picture::read(&file)
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "nobody has seen yet how this system draws them, see ci.yml"
)]
fn every_screen_is_as_it_hangs_in_the_gallery() {
    let made = made("gallery");
    let [new, differs] = ["new", "differs"].map(|own| made.join(own));
    let _ = fs::remove_dir_all(&made);
    let studio = Studio::new("all").with_season();
    let mut changed = Vec::new();
    for (name, asked) in SCREENS {
        let own = studio.shoot(name, asked, true);
        let old = Some(hangs(name)).filter(|own| own.exists());
        let old = old.map(|own| Picture::read(&own));
        let change = old.as_ref().map(|old| own.change(old));
        if let Some(None) = change {
            continue;
        }
        let [new, differs] = [&new, &differs].map(|own| {
            fs::create_dir_all(own).unwrap();
            own.join(name).with_extension("png")
        });
        own.write(&new);
        changed.push(match old.zip(change.flatten()) {
            Some((old, change)) => {
                own.differs(&old).write(&differs);
                let [new, differs] = [new.display(), differs.display()];
                format!("{name}: {change}\n  now {new}\n  and what is not as it was {differs}")
            }
            None => format!("{name}: there is no picture yet\n  now {}", new.display()),
        });
    }
    assert!(
        changed.is_empty(),
        "{} of {} screens are not as they hang in the gallery.\n{}\nIf they are meant to be like that, hang the new ones:\n  \
         cp {}/* {}/",
        changed.len(),
        SCREENS.len(),
        changed.join("\n"),
        new.display(),
        gallery().display()
    );
}

/// He is not in the gallery, because every graphics card draws him a little differently.
#[test]
#[cfg(target_os = "macos")]
fn the_rider_is_where_he_belongs() {
    if crate::card::any().is_err() {
        return;
    }
    let studio = Studio::new("rider");
    for name in ["first-launch", "ride", "settings"] {
        let (_, asked) = SCREENS.into_iter().find(|own| own.0 == name).unwrap();
        // he sits still, and so does everything else
        let asked = format!("{asked} --processor");
        let [without, with] = [true, false].map(|alike| studio.shoot(name, &asked, alike));
        let own = with.change(&without).expect("a rider");
        let [left, _, _, bottom] = own.around;
        assert!(
            own.blocks > 400 && left >= 512 && bottom <= 608,
            "{name}: {own}"
        );
    }
}

#[test]
fn the_gallery_has_no_other_pictures_and_stays_small() {
    let mut names = Vec::new();
    let mut bytes = 0;
    for own in fs::read_dir(gallery()).unwrap() {
        let own = own.unwrap();
        // the Finder leaves a file of its own in every folder that somebody has looked at
        if own.path().extension().is_some_and(|own| own == "png") {
            names.push(own.path());
            bytes += own.metadata().unwrap().len();
        }
    }
    let mut wanted = SCREENS.map(|(name, _)| hangs(name));
    names.sort();
    wanted.sort();
    assert_eq!(names, wanted);
    assert!(bytes < ROOM, "{bytes}");
}
