//! Power zones: seven zones by share of FTP. Heart rate zones: five by share of
//! the maximum heart rate.
//!
//! | zone | share of FTP |
//! |---|---|
//! | 1 | below 55 % |
//! | 2 | 55 % to below 75 % |
//! | 3 | 75 % to below 90 % |
//! | 4 | 90 % to below 105 % |
//! | 5 | 105 % to below 120 % |
//! | 6 | 120 % to below 150 % |
//! | 7 | 150 % and above |
//!
//! Those of the heart rate begin at 60, 70, 80 and 90 % of its maximum.
//!
//! A value on a boundary belongs to the zone above it. A zone that is shown while
//! somebody rides holds on a little longer, see [`Scale::zone_after`].

use serde::Serialize;

/// Lower bounds of zones 2 to 7, in percent of FTP.
pub const POWER_ZONE_BOUNDS_PCT: [u32; 6] = [55, 75, 90, 105, 120, 150];

/// Lower bounds of zones 2 to 5, in percent of the maximum heart rate.
pub const HEART_ZONE_BOUNDS_PCT: [u32; 4] = [60, 70, 80, 90];
/// So far beyond a boundary, in percent of the same whole, a zone that is shown
/// changes. A value that wanders about a boundary does not make it flicker.
pub const HOLD_PCT: f64 = 1.5;

/// The zones of one quantity, by its share of a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    bounds: &'static [u32],
    /// Where the first zone begins when it is drawn, in percent. A value below
    /// stands there.
    from: u32,
    /// Where the last one ends, if it does. A value above stands there.
    to: Option<u32>,
}

impl Scale {
    /// Watts of the threshold power.
    pub const POWER: Self = Self {
        bounds: &POWER_ZONE_BOUNDS_PCT,
        from: 0,
        to: None,
    };
    /// Beats of the maximum heart rate.
    pub const HEART: Self = Self {
        bounds: &HEART_ZONE_BOUNDS_PCT,
        from: 50,
        to: Some(100),
    };

    /// Number of zones.
    pub const fn count(&self) -> u8 {
        self.bounds.len() as u8 + 1
    }

    /// The zone of `value`. `None` when the whole is 0 or the value is not a
    /// number.
    pub fn zone(&self, value: f64, whole: u32) -> Option<u8> {
        self.zone_beyond(value, whole, 0.0)
    }

    /// The zone to show for `value` after `last` was shown: another one only when
    /// the value is [`HOLD_PCT`] beyond the boundary. `None` at 0 as well: whoever
    /// does not pedal is in no zone.
    pub fn zone_after(&self, last: Option<u8>, value: f64, whole: u32) -> Option<u8> {
        let zone = self.zone(value, whole).filter(|_| value > 0.0)?;
        let Some(last) = last else {
            return Some(zone);
        };
        if zone > last {
            Some(self.zone_beyond(value, whole, -HOLD_PCT)?.max(last))
        } else {
            Some(self.zone_beyond(value, whole, HOLD_PCT)?.min(last))
        }
    }

    /// How far into `zone` the value is, from 0 at its lower end to 1 at its upper
    /// one. A zone without an end is never full: it is half full at twice the value
    /// where it begins.
    pub fn place(&self, zone: u8, value: f64, whole: u32) -> f64 {
        let at = |n: usize| self.bounds.get(n).copied();
        let n = usize::from(zone.clamp(1, self.count())) - 1;
        let from = f64::from(n.checked_sub(1).and_then(at).unwrap_or(self.from));
        let share = value * 100.0 / f64::from(whole);
        let place = match at(n).or(self.to) {
            Some(to) => (share - from) / (f64::from(to) - from),
            None => 1.0 - from / share.max(from),
        };
        place.clamp(0.0, 1.0)
    }

    /// The zone of a value that is so many percent of the whole more.
    fn zone_beyond(&self, value: f64, whole: u32, more_pct: f64) -> Option<u8> {
        if whole == 0 || value.is_nan() {
            return None;
        }
        // Compare value * 100 with bound * whole, which is exact for whole
        // watts, so 110 W at FTP 200 is zone 2 and not 54.99... %.
        let whole = f64::from(whole);
        let scaled = value * 100.0 + more_pct * whole;
        let mut above = self.bounds.iter();
        let above = above.position(|&own| scaled < f64::from(own) * whole);
        Some(above.unwrap_or(self.bounds.len()) as u8 + 1)
    }
}

/// A power zone, 1 to 7.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(into = "u8")]
pub struct PowerZone(u8);

impl From<PowerZone> for u8 {
    fn from(zone: PowerZone) -> u8 {
        zone.0
    }
}

impl PowerZone {
    /// Number of zones.
    pub const COUNT: u8 = 7;

    /// Zone `number`, if it is 1 to 7.
    pub const fn new(number: u8) -> Option<Self> {
        if number >= 1 && number <= Self::COUNT {
            Some(Self(number))
        } else {
            None
        }
    }

    /// The zone of `watts` for `ftp_w`. `None` when FTP is 0 or the power
    /// is not a number.
    pub fn of(watts: f64, ftp_w: u32) -> Option<Self> {
        Scale::POWER.zone(watts, ftp_w).map(Self)
    }

    pub const fn number(self) -> u8 {
        self.0
    }

    /// Lower bound in percent of FTP; 0 for zone 1.
    pub const fn lower_pct(self) -> u32 {
        match self.0 {
            1 => 0,
            n => POWER_ZONE_BOUNDS_PCT[n as usize - 2],
        }
    }

    /// Upper bound in percent of FTP, exclusive; `None` for zone 7.
    pub const fn upper_pct(self) -> Option<u32> {
        match self.0 {
            7 => None,
            n => Some(POWER_ZONE_BOUNDS_PCT[n as usize - 1]),
        }
    }

    /// Lower and exclusive upper bound in watts for `ftp_w`.
    pub fn range_w(self, ftp_w: u32) -> (f64, Option<f64>) {
        let w = |pct: u32| f64::from(pct) * f64::from(ftp_w) / 100.0;
        (w(self.lower_pct()), self.upper_pct().map(w))
    }
}

/// The zone of `watts` for `ftp_w`; see [`PowerZone::of`].
pub fn power_zone(watts: f64, ftp_w: u32) -> Option<PowerZone> {
    PowerZone::of(watts, ftp_w)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(watts: f64, ftp: u32) -> u8 {
        power_zone(watts, ftp).unwrap().number()
    }

    #[test]
    fn boundaries_belong_to_the_zone_above() {
        let ftp = 200;
        assert_eq!(zone(0.0, ftp), 1);
        assert_eq!(zone(-5.0, ftp), 1);
        assert_eq!(zone(109.0, ftp), 1);
        assert_eq!(zone(110.0, ftp), 2);
        assert_eq!(zone(149.9, ftp), 2);
        assert_eq!(zone(150.0, ftp), 3);
        assert_eq!(zone(180.0, ftp), 4);
        assert_eq!(zone(209.9, ftp), 4);
        assert_eq!(zone(210.0, ftp), 5);
        assert_eq!(zone(240.0, ftp), 6);
        assert_eq!(zone(299.0, ftp), 6);
        assert_eq!(zone(300.0, ftp), 7);
        assert_eq!(zone(1500.0, ftp), 7);
        // 55 % of 260 W is 143 W; 143 / 260 * 100 is 55.00000000000001
        // in binary, the comparison does not go through that division.
        assert_eq!(zone(143.0, 260), 2);
        assert_eq!(zone(142.0, 260), 1);
        assert_eq!(power_zone(100.0, 0), None);
        assert_eq!(power_zone(f64::NAN, 200), None);
        assert_eq!(zone(f64::INFINITY, 200), 7);
    }

    #[test]
    fn ranges_tile_the_axis() {
        let zones: Vec<_> = (1..=7).map(|n| PowerZone::new(n).unwrap()).collect();
        assert_eq!(zones[0].range_w(200), (0.0, Some(110.0)));
        assert_eq!(zones[3].range_w(200), (180.0, Some(210.0)));
        assert_eq!(zones[6].range_w(200), (300.0, None));
        for pair in zones.windows(2) {
            assert_eq!(pair[0].upper_pct(), Some(pair[1].lower_pct()));
        }
        assert_eq!(PowerZone::new(0), None);
        assert_eq!(PowerZone::new(8), None);
    }

    #[test]
    fn a_heart_rate_has_five_zones() {
        let zone = |bpm| Scale::HEART.zone(bpm, 200);
        let own = [40.0, 119.0, 120.0, 139.0, 140.0, 160.0, 180.0, 210.0];
        let zones = own.map(|bpm| zone(bpm).unwrap());
        assert_eq!(zones, [1, 1, 2, 2, 3, 4, 5, 5]);
        assert_eq!(Scale::HEART.count(), 5);
        assert_eq!(Scale::HEART.zone(150.0, 0), None);
    }

    #[test]
    fn a_zone_that_is_shown_changes_only_beyond_its_boundary() {
        // 90 % of 200 W is 180 W, and 1.5 % of them are 3 W
        let mut last = None;
        let mut shown = |watts| {
            last = Scale::POWER.zone_after(last, watts, 200);
            last.unwrap()
        };
        // the first one is as it is
        assert_eq!(shown(181.0), 4);
        assert_eq!([179.0, 177.0, 176.9].map(&mut shown), [4, 4, 3]);
        assert_eq!([180.0, 182.9, 183.0].map(&mut shown), [3, 3, 4]);
        // over several at once, and as far as it is beyond them
        assert_eq!([300.0, 303.0].map(&mut shown), [6, 7]);
        assert_eq!([109.0, 106.0].map(&mut shown), [2, 1]);
        assert_eq!(Scale::POWER.zone_after(Some(3), f64::NAN, 200), None);
        // whoever does not pedal is in none, and comes back into the right one
        assert_eq!(Scale::POWER.zone_after(Some(3), 0.0, 200), None);
        assert_eq!(Scale::POWER.zone_after(None, 1.0, 200), Some(1));
    }

    #[test]
    fn a_place_in_a_zone_goes_from_end_to_end() {
        let power = |zone, watts| Scale::POWER.place(zone, watts, 200);
        assert_eq!([180.0, 195.0, 210.0].map(|w| power(4, w)), [0.0, 0.5, 1.0]);
        // the zone that holds on, and what is beyond the ends
        assert_eq!([power(4, 178.0), power(3, 182.0)], [0.0, 1.0]);
        assert_eq!([power(1, 55.0), power(1, -5.0)], [0.5, 0.0]);
        // the last one of the power has no end
        assert_eq!([290.0, 300.0, 600.0].map(|w| power(7, w)), [0.0, 0.0, 0.5]);
        assert!((0.7..1.0).contains(&power(7, 1500.0)));
        let heart = |zone, bpm| Scale::HEART.place(zone, bpm, 200);
        assert_eq!([heart(1, 60.0), heart(1, 110.0)], [0.0, 0.5]);
        assert_eq!([heart(5, 190.0), heart(5, 205.0)], [0.5, 1.0]);
    }
}
