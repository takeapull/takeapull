//! The screen on which the trainer wakes up. It is the ride before its first second: everything stands where the ride has
//! it, so that "Start" only has to put the words away.
//!
//! It opens the app until somebody has said what his threshold power is, or has taken the guess, and it is there whenever a
//! workout is to begin without a trainer.
use crate::{
    alert,
    feed::{
        Tick,
        devices::{Away, Devices},
        event::Sensor,
    },
    ink,
    own::Own,
    places::Fit,
    ui,
    words::number,
};
use slint::ComponentHandle;
use std::rc::Rc;
use takeapull_ride::PlanError;

/// A trainer that sleeps for longer than this may have no power.
const LONG: f64 = 30.;
/// The threshold power changes by so many watts here: it is a guess.
pub const STEP: i32 = 5;

pub struct Launch {
    /// Nobody has ridden yet, and there is no other screen behind this one.
    first: bool,
    /// Nobody had ridden when this screen came.
    unridden: bool,
    /// The threshold power was a guess then.
    guesses: bool,
    awake: bool,
    /// Why this workout cannot be ridden, if it cannot.
    refused: Option<String>,
    /// Nobody knows whether the trainer still holds a load of the app.
    holds: bool,
    /// The workout that is about to begin, and how many minutes it has.
    workout: (Rc<str>, f64),
    /// Seconds for which somebody has waited for the trainer, and for which it has been listened to all sensors.
    waits: f64,
    listens: f64,
    /// Of what the words were made the last time.
    told: Option<Told>,
}

#[derive(PartialEq)]
struct Told {
    fit: Fit,
    is: [bool; 5],
    away: Away,
    ftp: u32,
    names: [Option<String>; 2],
    workout: (Rc<str>, f64),
    refused: Option<String>,
    trouble: Option<&'static str>,
}

impl Launch {
    pub fn new(first: bool, own: &Own) -> Self {
        Self {
            first,
            unridden: own.last_workout().is_none(),
            guesses: own.settings().ftp_w.is_none(),
            awake: false,
            refused: None,
            holds: false,
            workout: Default::default(),
            waits: 0.,
            listens: 0.,
            told: None,
        }
    }

    pub fn is_first(&self) -> bool {
        self.first
    }

    pub fn is_unridden(&self) -> bool {
        self.unridden
    }

    /// Whether the trainer is there.
    pub fn is_awake(&self) -> bool {
        self.awake
    }

    /// Whether the ride can begin.
    pub fn is_ready(&self) -> bool {
        self.awake && self.refused.is_none()
    }

    /// The workout in front, or somebody's threshold power, is another one, and so may be what is said against the ride.
    pub fn judge(&mut self, refusal: Option<&PlanError>) {
        self.refused = refusal.map(reason);
    }

    /// Listens for so many seconds more. The first time what answers is taken. Says whether the trainer has woken up or
    /// fallen asleep.
    pub fn go_on(&mut self, seconds: f64, devices: &mut Devices) -> bool {
        self.listens += seconds;
        if self.first {
            devices.take_known(self.listens);
        }
        let awake = devices.connected(Sensor::Power);
        self.waits = if awake { 0. } else { self.waits + seconds };
        std::mem::replace(&mut self.awake, awake) != awake
    }

    pub fn show(&mut self, ui: &ui::App, fit: Fit, own: &Own, devices: &Devices) {
        let heard = devices.connected(Sensor::Heart);
        let told = Some(Told {
            fit,
            is: [
                self.first,
                self.awake,
                heard,
                self.waits >= LONG,
                self.holds,
            ],
            away: devices.away(),
            ftp: own.ftp(),
            names: [Sensor::Power, Sensor::Heart].map(|sensor| devices.own(sensor)),
            workout: self.workout.clone(),
            refused: self.refused.clone(),
            trouble: own.trouble(),
        });
        if self.told == told {
            return;
        }
        self.told = told;
        let launch = ui.global::<ui::Launch>();
        launch.set_first(self.first);
        launch.set_guesses(self.guesses);
        launch.set_awake(self.awake);
        launch.set_heard(heard);
        launch.set_away(match devices.away() {
            Away::Asleep => ui::Away::Asleep,
            Away::Held => ui::Away::Held,
            Away::Unchosen => ui::Away::Unchosen,
        });
        launch.set_overlong(self.waits >= LONG);
        launch.set_ftp(number(own.ftp().into()));
        launch.set_refused(self.refused.clone().unwrap_or_default().into());
        launch.set_trouble(own.trouble().unwrap_or_default().into());
        let tokens = ui.global::<ui::Tokens>();
        let layout = ui.global::<ui::LaunchLayout>();
        let short = |sensor, nobody: &str, most| {
            let name = devices.own(sensor).unwrap_or(nobody.into());
            ink::short(&name, false, most).into()
        };
        let most = layout.get_name_most() / tokens.get_word();
        let beside = layout.get_name_most_beside() / tokens.get_note();
        let name = |sensor, nobody| short(sensor, nobody, most);
        launch.set_trainer(name(Sensor::Power, ""));
        launch.set_trainer_beside(short(Sensor::Power, "", beside));
        launch.set_cadence(name(Sensor::Cadence, ""));
        launch.set_heart(name(Sensor::Heart, "Optional"));
        launch.set_doubt(
            if self.holds {
                alert::HOLDS_IN_SHORT
            } else {
                ""
            }
            .into(),
        );
        self.say_workout(ui);
    }

    /// Its name gives way to the words on the right of the row.
    fn say_workout(&self, ui: &ui::App) {
        let launch = ui.global::<ui::Launch>();
        let (p, note) = (
            ui.global::<ui::Layout>(),
            ui.global::<ui::Tokens>().get_note(),
        );
        let minutes = number(self.workout.1);
        let mut name = ink::cut(&self.workout.0, true, p.get_name_most() / note);
        if self.first {
            name = format!("First ride: {name}");
        }
        if self.holds {
            // what is as long as before: the words, and behind the name a point and the minutes
            let behind = ink::reach("·", false) + ink::reach(&format!("{minutes} min"), false);
            let words = ink::width(alert::HOLDS_IN_SHORT, false);
            let gaps = p.get_facts_gap() + 2. * p.get_name_gap();
            let row = p.get_words().x - p.get_so_far().x - gaps;
            name = ink::cut(&name, true, row / note - words - behind);
        }
        launch.set_name(name.into());
        launch.set_minutes(minutes);
    }

    /// The workout that is about to begin.
    pub fn say(&mut self, tick: &Tick) {
        self.workout = (tick.name.clone(), f64::from(tick.plan.duration_s()) / 60.);
    }

    /// Whether nobody knows that the trainer has let go of the last load.
    pub fn set_holds(&mut self, holds: bool) {
        self.holds = holds;
    }
}

/// Why a workout is not one to ride, in one line.
fn reason(refusal: &PlanError) -> String {
    match refusal {
        PlanError::AboveCap { peak_w, cap_w } => {
            format!("It asks for {peak_w} W, and {cap_w} W is the most")
        }
        PlanError::Workout(_) => "Something in its steps is wrong".into(),
        PlanError::Ftp | PlanError::Intensity => "It does not fit your threshold power".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::devices::scripted::Scripted;
    use takeapull_core::device::AdapterState;

    #[test]
    fn it_wakes_with_the_trainer_and_sleeps_with_it() {
        let given = ["trainer:new@2-5", "heart:nobody"].map(|own| own.parse().unwrap());
        let mut devices = Devices::Script(Box::new(Scripted::new(AdapterState::On, &given)));
        let own = Own::on_paper();
        let mut launch = Launch::new(true, &own);
        let mut changes = Vec::new();
        for second in 0..40 {
            if launch.go_on(1., &mut devices) {
                changes.push((second, launch.is_awake()));
            }
            devices.go_on(1.);
        }
        assert_eq!(changes, [(2, true), (5, false)]);
        assert!(launch.waits >= LONG && devices.own(Sensor::Power).is_some());
        // whoever knows his sensors gets no others
        let given = ["trainer:new".parse().unwrap()];
        let mut devices = Devices::Script(Box::new(Scripted::new(AdapterState::On, &given)));
        assert!(!Launch::new(false, &own).go_on(1., &mut devices));
    }
}
