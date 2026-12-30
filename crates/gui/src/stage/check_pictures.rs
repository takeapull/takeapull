//! Pictures of the check of a trainer that passes for a real one: what nobody sees on the simulator. They are for somebody to
//! look at, in `target/check`. The way to them is that of [`super::check_tests`], where a browser is only asked for, and never
//! opened. In the app no trainer of the simulator can pass for a real one: what does that is only built for tests.
use super::{
    check_tests::{Rider, sits, with_many_targets},
    ride_tests::until,
    *,
};
use crate::{gallery, headless::Paper, shot};
use std::{fs, path::PathBuf, sync::mpsc::channel};
use takeapull_ride::check::Habit;

/// Long enough for what Slint moves by itself, and for a text that has its size after the first picture of it.
const RESTS: usize = 15;

struct Easel {
    paper: Paper,
    ui: ui::App,
    folder: PathBuf,
    now: f64,
}

impl Easel {
    fn sits(&self, habit: Habit, is_new: bool) -> Rider {
        let mut rider = sits(&self.ui, "pictures", Some(habit), true, is_new);
        let card = self.paper.card().clone();
        rider.stage.read_rider(rider.stage.who(), card);
        rider.stage.await_rider().unwrap();
        rider
    }

    /// On the screen before the check.
    fn opens(&self, habit: Habit) -> Rider {
        let mut rider = self.sits(habit, true);
        rider.wakes_trainer();
        rider.opens_check();
        rider
    }

    /// The ride is over.
    fn rides(&self, habit: Habit) -> Rider {
        let mut rider = self.opens(habit);
        rider.press("Start");
        rider.rides();
        rider
    }

    /// `frames`: so many of them go by until then.
    fn draws(&mut self, rider: &mut Rider, name: &str, frames: usize) {
        for _ in 0..frames {
            self.now += FRAME;
            self.paper.set_time(self.now);
            rider.stage.go_on(FRAME);
            self.draw(rider);
        }
        self.paper.draw_all();
        self.draw(rider);
        let file = self.folder.join(name).with_extension("png");
        self.paper.write(&file).unwrap();
    }

    fn draw(&self, rider: &mut Rider) {
        shot::draw_rider(&mut rider.stage, &self.paper).unwrap();
        self.paper.draw().unwrap();
    }

    /// The rhythm on it is that of the seconds before.
    fn draws_question(&mut self, rider: &mut Rider, name: &str) {
        rider.waits(4.);
        self.draws(rider, name, RESTS);
    }

    /// Every page of the report, up to the one with the key that sends.
    fn draws_report(&mut self, rider: &mut Rider, name: &str) {
        self.reads_on(rider);
        rider.press("Report");
        for page in 1.. {
            self.draws(rider, &format!("{name}-{page}"), RESTS);
            if !rider.keys().contains(&"Next page".to_owned()) {
                return;
            }
            rider.press("Next page");
        }
    }

    /// Answers this, and goes on until there is a result.
    fn answers(&self, rider: &mut Rider, name: &str) {
        while rider.page() == ui::CheckPage::Question {
            self.reads_on(rider);
            rider.press(name);
        }
    }

    /// No key is heard in the first moment.
    fn reads_on(&self, rider: &mut Rider) {
        rider.waits(0.6);
    }
}

#[test]
#[ignore = "draws pictures to be looked at, and needs a graphics card"]
fn the_check_of_a_real_trainer_is_drawn() {
    // so many windows after another take more than a test has without this
    let big = std::thread::Builder::new().stack_size(64 << 20);
    big.spawn(draw_all).unwrap().join().unwrap();
}

fn draw_all() {
    let (paper, ui) = Paper::new([1600, 1000], 1.).unwrap();
    let folder = gallery::made("check");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let mut own = Easel {
        paper,
        ui,
        folder,
        now: 0.,
    };
    let own = &mut own;

    // the two ways in
    let mut rider = own.sits(Habit::Good, true);
    rider.wakes_trainer();
    own.draws(&mut rider, "01-entry", RESTS);
    rider.opens_check();
    own.draws(&mut rider, "03-before", RESTS);
    let mut rider = own.sits(Habit::Good, false);
    until(&mut rider.stage, FRAME, |own| own.can_check());
    rider.stage.grant(Wish::Go(ui::Room::Settings));
    own.draws(&mut rider, "02-settings", RESTS);

    // the ride. What is short is drawn at once
    let mut rider = own.opens(Habit::NoLink);
    rider.press("Start");
    own.draws(&mut rider, "04-links", RESTS);
    let is_at = |own: &Rider, part: &str| own.check().get_part() == part;
    let mut rider = own.opens(Habit::Good);
    rider.press("Start");
    rider.rides_until(FRAME / 4., |own| is_at(own, "Waiting for the pedals"));
    own.draws(&mut rider, "05-waits-for-pedals", 4);
    let mut rider = own.opens(Habit::StaysAway);
    rider.press("Start");
    rider.rides_until(FRAME, |own| own.headline() == "Keep pedalling");
    own.draws(&mut rider, "06-link-cut", RESTS);
    let mut rider = own.opens(Habit::GoesAway);
    rider.press("Start");
    rider.rides_until(FRAME, |own| own.headline() == "The link is lost");
    rider.waits(5.);
    own.draws(&mut rider, "07-link-lost", RESTS);

    // a trainer that does everything, and its report
    let mut rider = own.opens(Habit::Good);
    rider.press("Start");
    rider.rides_until(0.25, |own| {
        is_at(own, "Part 6 of 6") && own.check().get_left() == "0:01"
    });
    rider.rides_until(FRAME / 4., |own| own.headline() == "Almost done");
    own.draws(&mut rider, "08-almost-done", 2);
    rider.rides();
    own.draws_question(&mut rider, "09-asks-free");
    own.answers(&mut rider, "Yes");
    own.draws(&mut rider, "10-works", RESTS);
    own.draws_report(&mut rider, "20-report-short");
    own.reads_on(&mut rider);
    rider.press("Open on GitHub");
    assert_eq!(rider.sent().len(), 1);
    let (tell, opened) = channel();
    rider.stage.wait_for_form(opened);
    tell.send(false).unwrap();
    own.draws(&mut rider, "23-no-browser", RESTS);
    own.reads_on(&mut rider);
    rider.press("Done");
    own.reads_on(&mut rider);
    rider.press("Report");
    own.reads_on(&mut rider);
    rider.press("Open on GitHub");
    assert_eq!(rider.sent().len(), 1);
    let (tell, opened) = channel();
    rider.stage.wait_for_form(opened);
    tell.send(true).unwrap();
    own.draws(&mut rider, "24-sent", RESTS);

    // one that does not let go, not even when the app links to it again
    let mut rider = own.rides(Habit::KeepsTheLoad);
    rider.deafens_trainer();
    own.draws_question(&mut rider, "11-asks-free-in-doubt");
    own.answers(&mut rider, "Not sure");
    own.draws(&mut rider, "13-did-not-let-go", RESTS);
    // and the screen behind it says so too, whatever the workout is called
    own.reads_on(&mut rider);
    rider.press("Done");
    own.draws(&mut rider, "25-launch-in-doubt", RESTS);
    let mut workout = rider.stage.feed.workout().clone();
    workout.name = Some("Threshold with a long name that somebody has written himself".into());
    rider.stage.feed.take(&workout);
    rider.stage.wait_for_trainer();
    own.draws(&mut rider, "26-launch-long-name", RESTS);
    let mut rider = own.rides(Habit::KeepsTheLoad);
    own.reads_on(&mut rider);
    rider.press("No");
    own.draws_question(&mut rider, "12-not-free");

    // but the pedals turn freely
    let mut rider = own.rides(Habit::KeepsTheLoad);
    own.answers(&mut rider, "Yes");
    own.draws(&mut rider, "18-works-in-part", RESTS);

    let mut rider = own.rides(Habit::ShiftsDown);
    own.reads_on(&mut rider);
    rider.press("Yes");
    assert_eq!(rider.headline(), "Did you change gear?");
    own.draws_question(&mut rider, "14-asks-gear");
    own.answers(&mut rider, "Yes");
    own.draws(&mut rider, "15-other-gear", RESTS);
    let mut rider = own.rides(Habit::ShiftsDown);
    own.answers(&mut rider, "Not sure");
    own.draws(&mut rider, "19-not-sure-of-gear", RESTS);
    // it works, and one part has shown something else
    let mut rider = own.rides(Habit::StaysOff);
    own.answers(&mut rider, "Yes");
    own.draws(&mut rider, "17-works-but-stays-off", RESTS);

    // reports that are not like most of them
    let mut rider = own.rides(Habit::Good);
    own.answers(&mut rider, "Yes");
    rider.stage.report_else(with_many_targets);
    own.draws_report(&mut rider, "21-report-long");
    assert!(rider.keys().contains(&"Copy and open".to_owned()));
    let mut rider = own.rides(Habit::Good);
    own.answers(&mut rider, "Yes");
    rider
        .stage
        .report_else(|own| (own.details.make, own.details.model) = (None, None));
    own.draws_report(&mut rider, "22-report-no-model");
}
