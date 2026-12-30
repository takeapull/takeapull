//! The zones of a figure as a row of bars, one for each: a crest that is highest where the rider is.
//!
//! The zone and the place in it come from the core. The crest does not follow every reading: it stays where it is until the
//! rider is clearly elsewhere, and then goes there at once.
use crate::{places::Fit, rows::update, ui};
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;
use takeapull_core::zones::Scale;

/// How it is drawn, in pixels of the design and in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CrestLook {
    /// How wide a bar is, and how high far from the rider.
    pub bar: f32,
    /// How much higher it is where he is.
    pub swells: f32,
    /// How far that is to be seen, in bars.
    pub wide: f32,
    /// How far away he has to be for the crest to go there, in bars, and how long it takes.
    pub moves_by: f32,
    pub step: f64,
}

/// What there is to say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said {
    /// The figure, and of what whole it is a part.
    Of(f64, u32),
    /// The sensor is lost.
    Lost,
    /// Nobody knows of what the figure is a part, or there never was one.
    Nothing,
}

pub struct Crest {
    scale: Scale,
    zone: Option<u8>,
    /// Where it was, where it goes, counted in bars, and since when.
    way: Option<([f32; 2], f64)>,
    heights: Rc<VecModel<f32>>,
}

impl Crest {
    pub fn new(scale: Scale) -> Self {
        Self {
            scale,
            zone: None,
            way: None,
            heights: Rc::default(),
        }
    }

    /// The crest at a second.
    pub fn show(&mut self, said: Said, now: f64, look: &CrestLook, fit: Fit) -> ui::Crest {
        let at = self.go_on(said, now, look);
        let bars = (0..self.scale.count()).map(|i| look.height(i, at) * fit.px);
        update(&self.heights, bars.collect());
        let zone = self.zone.map_or(0, i32::from);
        ui::Crest {
            there: said != Said::Nothing,
            lost: said == Said::Lost,
            lit: zone,
            name: match zone {
                0 => SharedString::new(),
                zone => slint::format!("Z{zone}"),
            },
            heights: ModelRc::from(self.heights.clone()),
        }
    }

    /// Where it is highest, counted in bars. None if there is no zone.
    fn go_on(&mut self, said: Said, now: f64, look: &CrestLook) -> Option<f32> {
        let zone = match said {
            Said::Of(value, whole) => self.scale.zone_after(self.zone, value, whole),
            _ => None,
        };
        self.zone = zone;
        let (Some(zone), Said::Of(value, whole)) = (zone, said) else {
            self.way = None;
            return None;
        };
        // the middle of the first zone is that of the first bar
        let at = f32::from(zone) - 1.5 + self.scale.place(zone, value, whole) as f32;
        let (way, since) = *self.way.get_or_insert(([at; 2], f64::NEG_INFINITY));
        let shown = between(way, now - since, look.step);
        if (at - way[1]).abs() < look.moves_by {
            return Some(shown);
        }
        self.way = Some(([shown, at], now));
        Some(between([shown, at], 0., look.step))
    }
}

impl CrestLook {
    fn height(&self, bar: u8, at: Option<f32>) -> f32 {
        let far = at.map(|at| (f32::from(bar) - at) / self.wide);
        self.bar + far.map_or(0., |far| self.swells * (-far * far).exp())
    }
}

/// So many seconds on the way, which takes `step`.
fn between([from, to]: [f32; 2], seconds: f64, step: f64) -> f32 {
    if seconds >= step {
        return to;
    }
    let share = (seconds / step) as f32;
    from + (to - from) * share * share * (3. - 2. * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: CrestLook = CrestLook {
        bar: 10.,
        swells: 20.,
        wide: 1.5,
        moves_by: 0.2,
        step: 0.3,
    };

    fn heights(at: f32) -> Vec<f32> {
        (0..7).map(|i| LOOK.height(i, Some(at)).round()).collect()
    }

    #[test]
    fn the_bars_swell_where_the_rider_is() {
        let mut own = Crest::new(Scale::POWER);
        // 82.5 per cent is the middle of the third zone
        let at = own.go_on(Said::Of(206.25, 250), 0., &LOOK).unwrap();
        assert!((at - 2.).abs() < 1e-5 && own.zone == Some(3));
        assert_eq!(heights(at), [13., 23., 30., 23., 13., 10., 10.]);
        // nobody is beyond the ends
        for (watts, at) in [(1., -0.5), (9000., 6.5)] {
            let own = Crest::new(Scale::POWER).go_on(Said::Of(watts, 250), 0., &LOOK);
            assert!((own.unwrap() - at).abs() < 0.05, "{own:?} for {watts}");
        }
    }

    #[test]
    fn it_stays_until_the_rider_is_clearly_elsewhere_and_then_goes_there_in_a_moment() {
        let mut own = Crest::new(Scale::POWER);
        let mut at = |watts: f64, now: f64| own.go_on(Said::Of(watts, 250), now, &LOOK).unwrap();
        let first = at(206.25, 0.);
        // 7 W are 0.19 of a bar
        assert_eq!([at(213., 1.), at(199.5, 2.), at(207., 3.)], [first; 3]);
        // and 8 W are 0.21: not at once, and after 0.3 s it is there
        assert_eq!(at(214.25, 4.), first);
        let half = at(214.25, 4.15);
        assert!((half - first - 0.107).abs() < 2e-3, "{half}");
        let there = at(214.25, 4.3);
        assert!((there - first - 0.213).abs() < 2e-3, "{there}");
        // what it stays at is where it went
        assert_eq!(at(209., 5.), there);
        // whoever wants less motion sees it there at once, and not sooner
        let less = CrestLook { step: 0., ..LOOK };
        let mut own = Crest::new(Scale::POWER);
        let mut at = |watts: f64| own.go_on(Said::Of(watts, 250), 0., &less).unwrap();
        assert_eq!(at(206.25), at(213.));
        assert!((at(214.25) - at(206.25)).abs() > 0.2);
    }

    #[test]
    fn a_zone_holds_on_at_its_bound() {
        let mut own = Crest::new(Scale::POWER);
        let mut zone = |watts: f64| {
            own.go_on(Said::Of(watts, 250), 0., &LOOK);
            own.zone
        };
        // 90 per cent are 225 W, and 1.5 more are 229
        assert_eq!(
            [224., 226., 228., 229.].map(&mut zone),
            [3, 3, 3, 4].map(Some)
        );
        assert_eq!([224., 222., 221.].map(&mut zone), [4, 4, 3].map(Some));
    }

    #[test]
    fn who_does_not_pedal_and_a_sensor_that_is_lost_have_no_zone() {
        let mut own = Crest::new(Scale::HEART);
        own.go_on(Said::Of(150., 185), 0., &LOOK).unwrap();
        for said in [
            Said::Of(0., 185),
            Said::Lost,
            Said::Nothing,
            Said::Of(150., 0),
        ] {
            assert_eq!(own.go_on(said, 1., &LOOK), None);
            assert_eq!((own.zone, LOOK.height(3, None)), (None, 10.));
            // and what comes after that is there at once
            let at = own.go_on(Said::Of(180., 185), 2., &LOOK).unwrap();
            assert!(at > 3.9, "{at}");
        }
    }
}
