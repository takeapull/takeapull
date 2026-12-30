//! A rider who is not there: what a second of riding is like, after the one before.
use super::legs::{legs, noise, smooth_noise};
use takeapull_figure::change::Position;

/// A second of the ride.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    /// The second of the workout.
    pub position: u32,
    pub paused: bool,
    /// Watts that the trainer brakes with, and by how much more than a second ago.
    pub brake: f64,
    rise: f64,
    /// The mean of this second, watts.
    pub power: f64,
    pub cadence: f64,
    pub heart: f64,
}

/// What a second asks.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    pub position: u32,
    /// The target as a share of the threshold power, and how much of it the rider gives.
    pub target: f64,
    pub given: f64,
    pub pose: Position,
    /// Threshold power, watts.
    pub ftp: f64,
}

impl Row {
    /// Before the first second.
    pub fn before(ftp: f64) -> Self {
        Self {
            position: 0,
            paused: false,
            brake: 0.5 * ftp,
            rise: 0.,
            power: 0.5 * ftp,
            cadence: 84.,
            heart: 96.,
        }
    }

    /// The second after this one, in which the rider pedals.
    pub fn ride(self, second: usize, asked: Asked) -> Self {
        let (seconds, chance) = (second as f64, |channel| noise(channel, second as i64));
        let effort = asked.target * asked.given;
        let turns = match asked.pose {
            Position::Standing | Position::Climb => 72.,
            _ if effort > 1.0 => 94.,
            _ if effort > 0.8 => 91.,
            _ => 86.,
        };
        // it wanders over half a minute and a little every second
        let wander = 2.2 * smooth_noise(1, seconds / 14.) + 0.7 * chance(2);
        let cadence = self.cadence.max(60.) + (turns - self.cadence.max(60.)) * 0.3 + 0.45 * wander;
        // a trainer takes two or three seconds to a new target and goes a little too far
        let rise = 0.25 * self.rise + 0.6 * (effort * asked.ftp - self.brake);
        let brake = self.brake + rise;
        // it brakes a little later than the cadence changes
        let faster = if self.paused {
            0.
        } else {
            cadence - self.cadence
        };
        Self {
            position: asked.position,
            paused: false,
            brake,
            rise,
            power: brake + legs(seconds, asked.target) + 1.6 * faster,
            cadence,
            heart: self.beats(second, effort),
        }
    }

    /// The second after this one, in which he stands still.
    pub fn rest(self, second: usize, position: u32) -> Self {
        Self {
            position,
            paused: true,
            brake: 0.,
            rise: 0.,
            power: 0.,
            // the crank runs down in two or three seconds
            cadence: if self.cadence > 12. {
                0.45 * self.cadence
            } else {
                0.
            },
            heart: self.beats(second, 0.),
        }
    }

    /// The heart follows slowly, faster up than down, and gets a little faster over the hour.
    fn beats(self, second: usize, effort: f64) -> f64 {
        let steady = 84. + 80. * effort + 5. * (second as f64 / 3600.);
        let lag = if steady > self.heart { 38. } else { 55. };
        self.heart + (steady - self.heart) / lag + 0.35 * noise(3, second as i64)
    }
}
