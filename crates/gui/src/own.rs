//! What belongs to the rider on this computer: the settings, and the folder where they are kept with the rides.
use crate::{newer::News, title::Kind};
use chrono::NaiveDate;
use std::{
    io::{self, ErrorKind},
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
    time::Duration,
};
use takeapull_core::{device::Identity, text, workout::Workout};
use takeapull_ride::{Kept, Known};
use takeapull_store::{FTP_GUESS_W, Figure, KnownDevice, Settings, Store};

/// The rider of the pictures.
const PAPER_FTP: u32 = 270;
const PAPER_MAX_HR: u32 = 186;
/// Seconds after the last change in which the settings are written. A key that is held changes them ten times a second.
const RESTS: f64 = 0.4;
/// Seconds after which a folder that could not be written is tried again.
const LOOKS: f64 = 3.;
/// A folder that has not answered after so long hangs, as one on a network that has gone does. A disk that sleeps may need
/// some seconds.
const ANSWERS: Duration = Duration::from_secs(5);
const HANGS: &str = "their folder does not answer";

pub struct Own {
    /// None on a picture, and where there is no folder. Then nothing is written.
    store: Option<Store>,
    /// The settings could be read. Those that could not are left as they are.
    writes: bool,
    /// Why no ride can be saved now, in a few words, and how long ago that was tried.
    trouble: Option<(&'static str, f64)>,
    /// A look at the folder that has not come back.
    looking: Option<Receiver<io::Result<()>>>,
    paper: bool,
    settings: Settings,
    /// Who rides because this run was begun that way. That is not written.
    given: Option<Figure>,
    /// The same for the threshold power.
    given_ftp: Option<u32>,
    /// The sensors in the settings are those that are in use.
    keeps_devices: bool,
    /// Something has been changed and not written yet, for so many seconds.
    waits: Option<f64>,
    /// What there is to say of a newer version of the app.
    pub news: News,
}

impl Own {
    /// The rider of a picture, the same for everybody.
    pub fn on_paper() -> Self {
        let settings = Settings {
            ftp_w: Some(PAPER_FTP),
            max_hr_bpm: Some(PAPER_MAX_HR),
            ..Settings::default()
        };
        Self {
            store: None,
            writes: false,
            trouble: None,
            looking: None,
            paper: true,
            settings,
            given: None,
            given_ftp: None,
            keeps_devices: false,
            waits: None,
            news: News::default(),
        }
    }

    /// What is in the files of the app. Without them the app is there all the same, and remembers nothing.
    pub fn new(store: io::Result<Store>) -> Self {
        let nowhere = |error| {
            text::note(format!("Rides cannot be saved: {error}"));
            (why(&error), 0.)
        };
        let (store, trouble) = match store {
            Ok(own) => {
                let trouble = own.check().err();
                (Some(own), trouble.map(nowhere))
            }
            Err(error) => (None, Some(nowhere(error))),
        };
        // a folder that is not there now may hold something when it is back
        let there = store.as_ref().filter(|own| own.root().is_dir());
        let settings = there.and_then(|own| {
            let failed = |error| text::note(format!("The settings cannot be read: {error}"));
            own.settings().map_err(failed).ok()
        });
        Self {
            // whoever has said no may have said it in settings that cannot be read now
            news: News::new(there.filter(|_| settings.is_some())),
            store,
            writes: settings.is_some(),
            trouble,
            looking: None,
            paper: false,
            settings: settings.unwrap_or_default(),
            given: None,
            given_ftp: None,
            keeps_devices: false,
            waits: None,
        }
    }

    /// Whoever is asked for rides, until somebody else is chosen in the settings.
    pub fn ride_as(&mut self, rider: Option<Figure>) {
        self.given = rider;
        self.settings.rider = rider.unwrap_or(self.settings.rider);
    }

    /// The threshold power of this run, until somebody sets another one.
    pub fn measure_by(&mut self, ftp_w: Option<u32>) {
        self.given_ftp = ftp_w;
        if ftp_w.is_some() {
            (self.settings.ftp_w, self.settings.ftp_source) = (ftp_w, None);
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn ftp(&self) -> u32 {
        self.settings.ftp_w.unwrap_or(FTP_GUESS_W)
    }

    /// Whether somebody has said what the threshold power is, or has taken the guess.
    pub fn knows_ftp(&self) -> bool {
        self.settings.ftp_w.is_some()
    }

    /// Why no ride can be saved now, in a few words, if that is so.
    pub fn trouble(&self) -> Option<&'static str> {
        self.trouble.map(|own| own.0)
    }

    /// Looks whether a ride could be saved now.
    pub fn look(&mut self) {
        if !self.paper
            && let Some(store) = self.store.clone()
        {
            self.look_by(move || store.check(), ANSWERS);
        }
    }

    /// The same by a `check` that may never come back. Nobody waits for it longer than so, and not twice.
    fn look_by(
        &mut self,
        check: impl FnOnce() -> io::Result<()> + Send + 'static,
        answers: Duration,
    ) {
        let hangs = |own: &Receiver<_>| matches!(own.try_recv(), Err(TryRecvError::Empty));
        let looked = if self.looking.as_ref().is_some_and(hangs) {
            None
        } else {
            let (tell, looking) = channel();
            thread::spawn(move || tell.send(check()));
            let looked = looking.recv_timeout(answers).ok();
            self.looking = looked.is_none().then_some(looking);
            looked
        };
        let looked = looked.unwrap_or_else(|| Err(ErrorKind::TimedOut.into()));
        self.trouble = looked.err().map(|error| (why(&error), 0.));
    }

    /// Whether the folder answers now. One that does not would hold up whoever asks it for anything.
    pub fn answers(&mut self) -> bool {
        self.look();
        self.trouble() != Some(HANGS)
    }

    /// Whether the steps of a ride are to be heard. They are unless somebody has said no.
    pub fn has_tones(&self) -> bool {
        self.settings.step_tones != Some(false)
    }

    /// Whether the app may ask for a newer version of itself, if somebody has said that already.
    pub fn looks_for_newer(&self) -> Option<bool> {
        self.settings.look_for_newer
    }

    /// Whether the rider is to be asked that. Not where the answer could not be kept: the next start would ask again.
    pub fn asks_for_newer(&self) -> bool {
        self.writes && self.trouble.is_none() && self.looks_for_newer().is_none()
    }

    /// Nobody has ridden here or has said what his threshold power is. Where the files cannot be read that is not known.
    pub fn is_new(&self) -> bool {
        self.writes && self.settings.ftp_w.is_none() && self.last_workout().is_none()
    }

    /// Whoever starts with the guess beside the key takes it.
    pub fn accept_ftp(&mut self) {
        self.change(Settings::accept_ftp);
    }

    /// Everything works at once, and is written in a moment.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings != before {
            self.waits = Some(0.);
        }
    }

    /// The trainer and the strap that were in use the last time.
    pub fn known(&self) -> Known {
        let identity = |own: &KnownDevice| Identity {
            id: own.id.clone(),
            name: own.name.clone(),
        };
        Known {
            trainer: self.settings.trainer.as_ref().map(identity),
            heart_rate: self.settings.heart_rate.as_ref().map(identity),
        }
    }

    /// Where it is written down which trainer may still brake. That of the simulator is no real one.
    pub fn doubts(&self, simulated: bool) -> Kept {
        let store = self.store.as_ref()?;
        Some(Box::new(store.doubts(simulated)))
    }

    /// Keeps the trainer and the strap that are in use, for the next launch.
    pub fn keep(&mut self, [trainer, heart_rate]: [Option<KnownDevice>; 2]) {
        self.keeps_devices = true;
        let trainer = trainer.map(|own| own.known_as(self.settings.trainer.as_ref()));
        if self.settings.trainer != trainer || self.settings.heart_rate != heart_rate {
            self.change(|own| (own.trainer, own.heart_rate) = (trainer, heart_rate));
        }
    }

    /// Whether the trainer that was in use the last time has passed the check.
    pub fn has_passed(&self) -> bool {
        let trainer = self.settings.trainer.as_ref();
        trainer.is_some_and(|own| own.passed_check)
    }

    /// The trainer in use has passed the check, at least in part, or this time it has not.
    pub fn pass(&mut self, passed: bool) {
        self.change(|own| {
            let trainer = own.trainer.iter_mut();
            trainer.for_each(|own| own.passed_check = passed);
        });
    }

    /// The time goes on by so many seconds.
    pub fn go_on(&mut self, seconds: f64) {
        if let Some((_, ago)) = &mut self.trouble {
            *ago += seconds;
            if *ago >= LOOKS {
                self.look();
            }
        }
        if let Some(waits) = &mut self.waits {
            *waits += seconds;
            if *waits >= RESTS {
                self.write();
            }
        }
    }

    /// Writes what has been changed. Only what is set here: the sensors of the script are not real, and never take the place
    /// of those in the file.
    pub fn write(&mut self) {
        let waits = self.waits.is_some() && self.writes;
        let Some(store) = self.store.as_ref().filter(|_| waits) else {
            return;
        };
        self.waits = None;
        let (own, given, devices) = (&self.settings, self.given, self.keeps_devices);
        let is_given = self.given_ftp.is_some() && self.given_ftp == own.ftp_w;
        let written = store.update_settings(|file| {
            if !is_given {
                (file.ftp_w, file.ftp_source) = (own.ftp_w, own.ftp_source);
            }
            file.max_hr_bpm = own.max_hr_bpm;
            if given != Some(own.rider) {
                file.rider = own.rider;
            }
            file.step_tones = own.step_tones;
            file.less_motion = own.less_motion;
            file.look_for_newer = own.look_for_newer;
            file.title_seen = own.title_seen;
            (file.full_screen, file.window) = (own.full_screen, own.window);
            if devices {
                file.trainer.clone_from(&own.trainer);
                file.heart_rate.clone_from(&own.heart_rate);
            }
        });
        if let Err(error) = written {
            text::note(format!("The settings cannot be written: {error}"));
        }
    }

    /// The film that opens the window: all of it on the first launch, which is noted at once, and the short one on every
    /// other. Where that cannot be noted it is the short one: nobody has to see the long one twice.
    pub fn title(&mut self) -> Option<Kind> {
        if self.settings.less_motion {
            return None;
        }
        let noted = self.writes && self.trouble.is_none();
        if !noted || self.settings.title_seen {
            return Some(Kind::Short);
        }
        self.change(|own| own.title_seen = true);
        self.write();
        Some(Kind::Full)
    }

    /// The workout that a picture shows, where none is asked for.
    pub fn is_paper(&self) -> bool {
        self.paper
    }

    /// The workout that was ridden last, and on which day.
    pub fn last_workout(&self) -> Option<(Workout, Option<NaiveDate>)> {
        self.store.as_ref()?.last_workout().ok()?
    }

    /// The folder with the files of the rides.
    pub fn rides(&self) -> Option<PathBuf> {
        let folder = self.store.as_ref()?.copies_dir();
        std::fs::create_dir_all(&folder).ok()?;
        Some(folder)
    }

    pub fn store(&self) -> Option<&Store> {
        self.store.as_ref()
    }
}

/// Why nothing can be written, in a few words.
pub fn why(error: &io::Error) -> &'static str {
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full",
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => "their folder is locked",
        ErrorKind::NotFound => "their folder is not there",
        ErrorKind::TimedOut => HANGS,
        _ => "their folder cannot be used",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::store;
    use std::fs;

    #[test]
    fn the_whole_title_is_shown_on_the_first_launch_only() {
        let store = store("title");
        let launch = || Own::new(Ok(store.clone())).title();
        assert_eq!([launch(), launch()], [Some(Kind::Full), Some(Kind::Short)]);
        assert!(Own::new(Ok(store.clone())).news.is_kept());
        store.update_settings(|own| own.less_motion = true).unwrap();
        assert_eq!(launch(), None);
        // a file that cannot be read is left as it is
        fs::write(store.settings_path(), "{ half").unwrap();
        let mut own = Own::new(Ok(store.clone()));
        assert_eq!(own.title(), Some(Kind::Short));
        // nobody knows whether he wants the app to look for a newer version, so it does not
        assert!(!own.news.is_kept());
        // and it does not ask him, because the answer could not be kept
        assert!(own.looks_for_newer().is_none() && !own.asks_for_newer());
        own.change(|own| own.ftp_w = Some(300));
        own.write();
        assert_eq!(fs::read_to_string(store.settings_path()).unwrap(), "{ half");
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_told_until_it_can() {
        let store = store("locked");
        fs::remove_dir(store.sessions_dir()).unwrap();
        fs::write(store.sessions_dir(), "").unwrap();
        let mut own = Own::new(Ok(store.clone()));
        assert_eq!(own.trouble(), Some("their folder cannot be used"));
        // the film is not used up where that cannot be noted
        assert!(own.title() == Some(Kind::Short) && own.is_new());
        own.go_on(LOOKS);
        assert!(own.trouble().is_some());
        fs::remove_file(store.sessions_dir()).unwrap();
        own.go_on(LOOKS / 2.);
        assert!(own.trouble().is_some());
        own.go_on(LOOKS / 2.);
        assert_eq!(own.trouble(), None);
        // a disk that is not there may have settings of its own, and nobody writes over them
        fs::remove_dir_all(store.root()).unwrap();
        fs::write(store.root(), "").unwrap();
        let mut own = Own::new(Ok(store.clone()));
        assert!(own.trouble().is_some() && !own.is_new() && !own.knows_ftp());
        fs::remove_file(store.root()).unwrap();
        let kept = Store::open(store.root()).unwrap();
        kept.update_settings(|own| own.ftp_w = Some(270)).unwrap();
        own.accept_ftp();
        own.go_on(LOOKS);
        assert!(own.trouble().is_none() && own.knows_ftp());
        assert_eq!(kept.settings().unwrap().ftp_w, Some(270));
        // and a picture has no folder and no trouble
        assert_eq!(Own::on_paper().trouble(), None);
        let words = [
            (ErrorKind::StorageFull, "the disk is full"),
            (ErrorKind::PermissionDenied, "their folder is locked"),
            (ErrorKind::NotFound, "their folder is not there"),
        ];
        assert!(words.iter().all(|own| why(&own.0.into()) == own.1));
    }

    #[test]
    fn the_rider_is_asked_only_where_the_answer_can_be_kept() {
        let store = store("asks");
        let own = || Own::new(Ok(store.clone()));
        assert!(own().asks_for_newer() && !Own::on_paper().asks_for_newer());
        assert!(!Own::new(Err(ErrorKind::NotFound.into())).asks_for_newer());
        for yes in [true, false] {
            store
                .update_settings(|own| own.look_for_newer = Some(yes))
                .unwrap();
            assert!(own().looks_for_newer() == Some(yes) && !own().asks_for_newer());
        }
        // it is asked again once the folder can be used
        store
            .update_settings(|own| own.look_for_newer = None)
            .unwrap();
        let mut own = own();
        own.trouble = Some((HANGS, 0.));
        assert!(!own.asks_for_newer());
        own.trouble = None;
        assert!(own.asks_for_newer());
    }

    #[test]
    fn a_folder_that_hangs_is_waited_for_once() {
        let store = store("hangs");
        let mut own = Own::new(Ok(store.clone()));
        let (answer, disk) = channel::<()>();
        let moment = Duration::from_millis(50);
        own.look_by(move || disk.recv().map_err(io::Error::other), moment);
        assert_eq!(own.trouble(), Some(HANGS));
        // as long as it hangs nobody waits again, and nobody asks it for more
        let begins = std::time::Instant::now();
        assert!(!own.answers() && begins.elapsed() < ANSWERS / 2);
        own.look_by(|| panic!("it is asked again"), moment);
        assert_eq!(own.trouble(), Some(HANGS));
        // once it is back it is looked at anew
        answer.send(()).unwrap();
        while !own.answers() {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(own.trouble(), None);
    }

    #[test]
    fn a_change_is_written_once_nobody_changes_more_and_keeps_the_real_sensors() {
        let store = store("change");
        let trainer = Some(KnownDevice::new("real".into(), None));
        store
            .update_settings(|own| own.trainer = trainer.clone())
            .unwrap();
        let mut own = Own::new(Ok(store.clone()));
        assert!(own.is_new() && own.ftp() == 200);
        for ftp in 241..=250 {
            own.change(|own| own.ftp_w = Some(ftp));
            own.go_on(0.1);
        }
        assert_eq!((own.ftp(), store.settings().unwrap().ftp_w), (250, None));
        own.go_on(0.35);
        let written = store.settings().unwrap();
        assert_eq!((written.ftp_w, written.trainer), (Some(250), trainer));
        assert!(!Own::new(Ok(store.clone())).is_new() && !Own::on_paper().is_new());
        // whoever rides this once is not kept, and whoever is chosen is
        let mut own = Own::new(Ok(store.clone()));
        own.ride_as(Some(Figure::Him));
        let mut written = |change: fn(&mut Settings)| {
            own.change(change);
            own.write();
            (own.settings().rider, store.settings().unwrap().rider)
        };
        let ftp = written(|own| own.ftp_w = Some(260));
        assert_eq!(ftp, (Figure::Him, Figure::Her));
        let kept = written(|own| own.rider = Figure::Her);
        assert_eq!(kept, (Figure::Her, Figure::Her));
    }
}
