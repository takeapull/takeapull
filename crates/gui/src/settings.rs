//! The settings: the sensors at the ends of their wires, the two numbers a ride is made of, and a few choices.
//!
//! Everything works at once. What is changed goes to [`Own`], which writes it; the sensors come from the connections,
//! and what is used of them is written too.
use crate::{
    feed::{
        devices::{Devices, Found},
        event::Sensor,
    },
    ink,
    own::Own,
    places::Fit,
    rows::{Row, update},
    ui,
    words::{NOTHING, number},
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{ops::RangeInclusive, rc::Rc};
use takeapull_store::{Figure, Settings};

/// Whose app it is, and which version.
const MAKER: &str = concat!(
    "Take a Pull ",
    env!("CARGO_PKG_VERSION"),
    " by Nikita Chuguevskiy"
);

/// What can be asked for on the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    By(ui::Number, i32),
    Set(ui::Number, i32),
    /// Shows what else could take the place of this sensor.
    Open(Sensor),
    Close,
    /// The one in this row of the list.
    Take(usize),
    Forget,
    Rider(usize),
    Tones(usize),
    Motion(usize),
    Newer(usize),
}

const RIDERS: [&str; 2] = ["Her", "Him"];
const TONES: [&str; 2] = ["On", "Off"];
const MOTIONS: [&str; 2] = ["Full", "Less"];
const FULL_SCREEN: [&str; 2] = ["On", "Off"];
const NEWER: [&str; 2] = ["On", "Off"];

const FTP: RangeInclusive<i32> = 50..=600;
const MAX_HEART: RangeInclusive<i32> = 100..=230;
/// The first maximum heart rate, for somebody who has never set one.
const FIRST_MAX_HEART: i32 = 180;

/// What `ui/layout.slint` says of the settings, in pixels of the design.
struct SettingsPlaces {
    /// The margins, and how much a plate goes beyond its word.
    edges: [f32; 2],
    beside: f32,
    note: f32,
    word: f32,
    gap: f32,
    /// The middle of the row of riders, and the left edges of the four switches.
    riders: f32,
    switches: [f32; 4],
    /// How long the name of a sensor may be beside one key and beside two, and in the list of trainers and that of straps.
    name_most: [f32; 2],
    found_most: [f32; 2],
}

impl SettingsPlaces {
    fn read(ui: &ui::App) -> Self {
        let (own, layout) = (ui.global::<ui::SettingsLayout>(), ui.global::<ui::Layout>());
        let tokens = ui.global::<ui::Tokens>();
        let px = tokens.get_px();
        let read = |length: f32| length / px;
        Self {
            edges: [own.get_trainer().x, own.get_heart().x].map(read),
            beside: read(layout.get_choice_beside()),
            note: read(tokens.get_note()),
            word: read(tokens.get_word()),
            gap: read(own.get_choices_gap()),
            riders: read(own.get_riders_middle()),
            switches: [
                own.get_tones().x,
                own.get_motions().x,
                own.get_full_screen().x,
                own.get_newer().x,
            ]
            .map(read),
            name_most: [own.get_name_most(), own.get_name_most_two()].map(read),
            found_most: [own.get_found_most(), own.get_found_most_lower()].map(read),
        }
    }
}

pub struct Panel {
    places: SettingsPlaces,
    /// The sensor whose list is open, and for how many seconds.
    open: Option<(Sensor, f64)>,
    /// The trainer can be checked.
    checks: bool,
    nearby: Rc<VecModel<ui::Nearby>>,
    riders: Rc<VecModel<ui::Choice>>,
    tones: Rc<VecModel<ui::Choice>>,
    motions: Rc<VecModel<ui::Choice>>,
    full_screen: Rc<VecModel<ui::Choice>>,
    newer: Rc<VecModel<ui::Choice>>,
    /// How the window was when this was said the last time, whether it filled the screen, and the second of the list. None if
    /// something else is to be said.
    told: Option<(Fit, bool, u32)>,
}

impl Panel {
    pub fn new(ui: &ui::App) -> Self {
        let own = Self {
            places: SettingsPlaces::read(ui),
            open: None,
            checks: false,
            nearby: Rc::default(),
            riders: Rc::default(),
            tones: Rc::default(),
            motions: Rc::default(),
            full_screen: Rc::default(),
            newer: Rc::default(),
            told: None,
        };
        let settings = ui.global::<ui::Settings>();
        settings.set_nearby(ModelRc::from(own.nearby.clone()));
        settings.set_riders(ModelRc::from(own.riders.clone()));
        settings.set_tones(ModelRc::from(own.tones.clone()));
        settings.set_motions(ModelRc::from(own.motions.clone()));
        settings.set_maker(MAKER.into());
        let full_screen = ui.global::<ui::FullScreen>();
        full_screen.set_switches(ModelRc::from(own.full_screen.clone()));
        let news = ui.global::<ui::News>();
        news.set_switches(ModelRc::from(own.newer.clone()));
        own
    }

    /// Whether there is a key to the check of the trainer.
    pub fn offer_check(&mut self, offers: bool) {
        self.checks = offers;
    }

    /// Nobody is on the settings any more.
    pub fn close(&mut self, devices: &mut Devices) {
        self.told = None;
        self.put_away(devices);
    }

    /// No list is open any more.
    fn put_away(&mut self, devices: &mut Devices) {
        self.open = None;
        devices.look(None);
    }

    /// Whether the list of this sensor is open.
    pub fn looks_for(&self, sensor: Sensor) -> bool {
        self.open.is_some_and(|own| own.0 == sensor)
    }

    /// Whether a list is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Says whether another sensor has been taken.
    pub fn ask(&mut self, ask: Ask, own: &mut Own, devices: &mut Devices) -> bool {
        self.told = None;
        match ask {
            Ask::By(number, by) => {
                let ftp = own.ftp() as i32;
                own.change(|own| {
                    let next = match (value(own, number), number) {
                        (Some(last), _) => last + by,
                        (None, ui::Number::Ftp) => ftp + by,
                        // whoever has none begins with the first one
                        (None, ui::Number::MaxHeart) => FIRST_MAX_HEART,
                        // that of the check is in no settings
                        (None, ui::Number::Easy) => return,
                    };
                    set(own, number, next);
                });
            }
            Ask::Set(number, to) => own.change(|own| set(own, number, to)),
            Ask::Open(sensor) if devices.hears() => {
                self.open = Some((sensor, 0.));
                devices.look(Some(sensor));
            }
            Ask::Open(_) | Ask::Close => self.put_away(devices),
            Ask::Take(place) => {
                if let Some((sensor, seconds)) = self.open
                    && let Some(found) = devices.found(sensor, seconds).get(place)
                    && found.value.is_some()
                {
                    devices.take(sensor, found);
                    return true;
                }
            }
            Ask::Forget => {
                if let Some((sensor, _)) = self.open {
                    devices.forget(sensor);
                }
            }
            Ask::Rider(place) => {
                let rider = [Figure::Her, Figure::Him][place.min(1)];
                own.change(|own| own.rider = rider);
            }
            Ask::Tones(place) => own.change(|own| own.step_tones = Some(place == 0)),
            Ask::Motion(place) => own.change(|own| own.less_motion = place > 0),
            Ask::Newer(place) => own.change(|own| own.look_for_newer = Some(place == 0)),
        }
        false
    }

    /// The time goes on for the values in an open list.
    pub fn go_on(&mut self, seconds: f64) {
        if let Some((_, gone)) = &mut self.open {
            *gone += seconds;
        }
    }

    /// `fills`: the window fills the screen now, whoever has made it so.
    pub fn show(&mut self, ui: &ui::App, fit: Fit, own: &Own, devices: &Devices, fills: bool) {
        let settings = ui.global::<ui::Settings>();
        settings.set_trainer(self.seat(devices, Sensor::Power));
        settings.set_heart(self.seat(devices, Sensor::Heart));
        settings.set_trouble(own.trouble().unwrap_or_default().into());
        // a stranger may answer in the middle of a second
        let now = self.open.map_or(0, |(_, gone)| (4. * gone) as u32);
        if self.told == Some((fit, fills, now)) {
            return;
        }
        self.told = Some((fit, fills, now));
        settings.set_ftp(number(own.ftp().into()));
        let max_heart = own.settings().max_hr_bpm;
        settings.set_max_heart(max_heart.map_or(SharedString::new(), |own| number(own.into())));
        self.show_nearby(devices, fit);

        // nothing is chosen there before the rider has chosen it
        let looks = own.looks_for_newer().map(|own| usize::from(!own));
        let (p, has_tones, own) = (&self.places, own.has_tones(), own.settings());
        let row = |left| Row {
            left,
            gap: p.gap,
            size: p.note,
        };
        let rider = usize::from(own.rider == Figure::Him);
        update(&self.riders, row(p.riders).centred(&RIDERS, rider, fit));
        let [tones, motions, full_screen, newer] = p.switches.map(|left| row(left + p.beside));
        let off = usize::from(!has_tones);
        update(&self.tones, tones.choices(&TONES, Some(off), fit));
        let less = usize::from(own.less_motion);
        update(&self.motions, motions.choices(&MOTIONS, Some(less), fit));
        let window = usize::from(!fills);
        update(
            &self.full_screen,
            full_screen.choices(&FULL_SCREEN, Some(window), fit),
        );
        update(&self.newer, newer.choices(&NEWER, looks, fit));
    }

    /// The sensor at the end of its wire.
    fn seat(&self, devices: &Devices, sensor: Sensor) -> ui::Seat {
        let p = &self.places;
        let (open, name) = (self.looks_for(sensor), devices.own(sensor));
        let can_forget = open && name.is_some();
        let can_check = self.checks && sensor == Sensor::Power && !open && name.is_some();
        // the key to the check stands behind "Change", so it takes no room from the name
        let most = p.name_most[usize::from(can_forget)] / p.word;
        ui::Seat {
            none: name.is_none(),
            name: name.map_or("None".into(), |name| ink::short(&name, true, most).into()),
            open,
            can_forget,
            can_check,
        }
    }

    fn show_nearby(&self, devices: &Devices, fit: Fit) {
        let Some((sensor, seconds)) = self.open else {
            return update(&self.nearby, Vec::new());
        };
        let p = &self.places;
        let found = devices.found(sensor, seconds).into_iter();
        let found = found.map(|found| {
            let Found {
                name, value, own, ..
            } = found;
            let most = p.found_most[usize::from(sensor == Sensor::Heart)];
            let name = ink::short(&name, true, most / p.note);
            let width = ink::width(&name, own) * p.note;
            let left = if sensor == Sensor::Heart {
                p.edges[1] - p.beside - width
            } else {
                p.edges[0] + p.beside
            };
            ui::Nearby {
                choice: ui::Choice {
                    text: name.into(),
                    left: left * fit.px,
                    width: width * fit.px,
                    chosen: own,
                },
                silent: value.is_none(),
                value: value.map_or(NOTHING.into(), number),
            }
        });
        update(&self.nearby, found.collect());
    }
}

fn value(own: &Settings, which: ui::Number) -> Option<i32> {
    match which {
        ui::Number::Ftp => own.ftp_w,
        ui::Number::MaxHeart => own.max_hr_bpm,
        ui::Number::Easy => None,
    }
    .map(|own| own as i32)
}

fn set(own: &mut Settings, which: ui::Number, to: i32) {
    let within = |range: RangeInclusive<i32>| to.clamp(*range.start(), *range.end()) as u32;
    match which {
        ui::Number::Ftp => own.set_ftp(within(FTP)),
        ui::Number::MaxHeart => own.max_hr_bpm = Some(within(MAX_HEART)),
        ui::Number::Easy => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_stays_in_its_range_and_the_first_press_sets_the_first_one() {
        let mut own = Settings::default();
        set(&mut own, ui::Number::Ftp, 700);
        assert_eq!(own.ftp_w, Some(600));
        set(&mut own, ui::Number::Ftp, 3);
        set(&mut own, ui::Number::MaxHeart, 187);
        assert_eq!((own.ftp_w, own.max_hr_bpm), (Some(50), Some(187)));
        assert_eq!(value(&Settings::default(), ui::Number::MaxHeart), None);
    }
}
