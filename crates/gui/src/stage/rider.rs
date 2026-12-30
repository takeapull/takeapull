//! The rider on the stage: he is read, he pedals or sits still, and he is drawn.
use super::{FRAME, Shown, Stage};
use crate::{
    card::{Card, Fetch},
    feed::Tick,
    rider::{Layer, Loaded, Ride, View, Who},
    screen::Sensors,
    ui,
};
use anyhow::Result;
use slint::{ComponentHandle, Image};
use std::sync::mpsc::channel;
use takeapull_figure::change::Position;

/// While nobody rides the crank has gone so much of a turn: then both legs are to be seen. It is brought there slowly, in
/// turns a minute.
const REST_TURN: f64 = 0.5;
const REST_CADENCE: f64 = 6.;
const REST_EFFORT: f64 = 0.5;

/// His picture on its way from a card that does not draw the window.
pub(super) struct Ordered {
    pub(super) picture: Fetch,
    /// Its place.
    at: ui::Place,
    /// The window has become another one since. It is not shown.
    pub(super) is_late: bool,
}

impl Stage {
    /// Reads the rider on a thread of his own. The screen is there before him.
    pub fn read_rider(&mut self, who: Who, card: Card) {
        let (send, receive) = channel();
        self.coming = Some(receive);
        (self.who, self.card) = (Some(who), Some(card.clone()));
        std::thread::spawn(move || {
            // nobody waits for him any more if the window has been closed
            let _ = send.send(Loaded::read(who, &card.device, &card.queue));
        });
    }

    /// Waits until the rider has been read.
    pub fn await_rider(&mut self) -> Result<()> {
        if let Some(coming) = self.coming.take() {
            self.rider = Some(coming.recv()??);
            // a layer is for one rider
            (self.layer, self.moved) = (Layer::default(), true);
            if matches!(self.shown, Shown::Settings | Shown::Launch) || self.check_stands() {
                self.rest();
            } else if let Some(rider) = &mut self.rider {
                rider.place(&self.ride.pose(&rider.cyclist));
            }
            // the ring is on his arm in the same picture
            self.show();
        }
        Ok(())
    }

    /// The rider sits still, and so does the machine. He begins to pedal from there.
    pub(super) fn rest(&mut self) {
        if let Some(rider) = self.rider.as_mut().filter(|_| self.moved) {
            self.ride = at_rest(rider);
            rider.place(&self.ride.pose(&rider.cyclist));
        }
    }

    /// Moves the rider on.
    pub(super) fn pedal(&mut self, seconds: f64) {
        if self.own.settings().less_motion || self.still {
            return self.rest();
        }
        let tick = &self.tick;
        // the cadence of a trainer may go on for seconds after the legs have stopped
        let stands = tick.paused || tick.waits || tick.let_go.is_some();
        // the mean on the screen would tell it two seconds later
        let last = tick.cadence_before.last().copied().flatten();
        let cadence = last.map(f64::from).or(tick.cadence.value);
        let cadence = cadence.filter(|_| !stands);
        let pushes = tick.power.value != Some(0.);
        let pose = self.grind.go_on(seconds, cadence, pushes, tick.pose);
        if pose != self.ride.position() {
            let cyclist = self.rider.as_ref().map(|rider| &rider.cyclist);
            self.ride.call(cyclist, pose);
        }
        self.cadence = tick.cadence.value.unwrap_or(self.cadence);
        if let Some(rider) = &mut self.rider {
            let cadence = if stands { 0. } else { self.cadence };
            self.moved |= !(self.ride.rests() && stands);
            if self.moved {
                self.ride
                    .go_on(&rider.cyclist, seconds, cadence, effort(tick));
                let pose = self.ride.pose(&rider.cyclist);
                rider.place(&pose);
            }
        }
    }

    /// Draws the rider for the next picture of the window. Says whether there is something new to see.
    ///
    /// A card apart gets one order at a time too. One that is made of software takes a second for each, and a window that
    /// is dragged by its corner has a new size every time: with an order for each of them the memory is soon full.
    pub fn draw_rider(&mut self, card: &Card) -> Result<bool> {
        if let Some(own) = &self.fetch {
            if !own.picture.is_there() {
                return Ok(false);
            }
            self.show_picture()?;
        }
        let wanted = self.moved
            && (matches!(self.shown, Shown::Ride | Shown::Settings | Shown::Launch)
                || self.check_has_rider());
        let view = self.view();
        let Some(rider) = self.rider.as_ref().filter(|_| wanted) else {
            return Ok(false);
        };
        self.moved = false;
        let texture = self.layer.draw(&card.device, &card.queue, rider, view);
        let at = view.frame().at / self.fit.scale;
        let at = ui::Place { x: at.x, y: at.y };
        if let Some(own) = self.layer.texture().filter(|_| card.apart) {
            self.fetch = Some(Ordered {
                picture: Fetch::new(card, own),
                at,
                is_late: false,
            });
            return Ok(false);
        }
        let riding = self.ui.global::<ui::Riding>();
        if let Some(own) = texture {
            riding.set_rider(Image::try_from(own)?);
        }
        riding.set_rider_at(at);
        riding.set_rider_grown(1.);
        Ok(true)
    }

    /// Waits for the picture of the rider, if one is on its way, and for the next one if that is late. Says whether there
    /// was one.
    pub fn await_picture(&mut self) -> Result<bool> {
        let is_late = self.fetch.as_ref().is_some_and(|own| own.is_late);
        let is_new = self.show_picture()?;
        let Some(card) = self.card.clone().filter(|_| is_late) else {
            return Ok(is_new);
        };
        self.draw_rider(&card)?;
        self.show_picture()
    }

    /// Waits for the picture that is on its way, and shows it if it is not late.
    fn show_picture(&mut self) -> Result<bool> {
        let Some(own) = self.fetch.take() else {
            return Ok(false);
        };
        let picture = own.picture.take()?;
        if own.is_late {
            return Ok(false);
        }
        let riding = self.ui.global::<ui::Riding>();
        riding.set_rider(Image::from_rgba8_premultiplied(picture));
        riding.set_rider_at(own.at);
        riding.set_rider_grown(1.);
        Ok(true)
    }

    /// The window is another one, and all else on the screen fits it at once. A slow computer needs a second for the next
    /// picture of the rider: until then the last one stands where that will be, and as large. One that is still on its way
    /// is for the window as it was, but the card is at it all the same.
    pub(super) fn refit_rider(&mut self) {
        self.fetch.iter_mut().for_each(|own| own.is_late = true);
        let frame = self.view().frame();
        let riding = self.ui.global::<ui::Riding>();
        let was = riding.get_rider().size().width;
        if was > 0 {
            let at = frame.at / self.fit.scale;
            riding.set_rider_at(ui::Place { x: at.x, y: at.y });
            riding.set_rider_grown(frame.size[0] as f32 / was as f32);
        }
    }

    /// Where the rider is on the screen that is there.
    pub(super) fn view(&self) -> View {
        let p = self.screen.places();
        match self.shown {
            Shown::Settings => p.rider(self.fit, p.lower),
            _ => self.view,
        }
    }

    /// The sensors of the machine as it stands on the ride. The arm band is where it is on the screen.
    pub(super) fn sensors(&self) -> Sensors {
        let p = self.screen.places();
        let mut sensors = p.sensors;
        if self.shown == Shown::Settings {
            sensors.band.y += p.lower;
        }
        if let Some(rider) = &self.rider {
            sensors.band = rider.band(self.view()) / self.fit.dots();
        }
        sensors
    }
}

/// How a rider sits while nobody rides.
fn at_rest(rider: &Loaded) -> Ride {
    let cyclist = &rider.cyclist;
    let mut ride = Ride::new(Position::Hoods, REST_CADENCE, REST_EFFORT);
    while ride.pose(cyclist).turns < REST_TURN {
        ride.go_on(cyclist, FRAME, REST_CADENCE, REST_EFFORT);
    }
    ride
}

/// Power as a share of the threshold power. Without a reading it is that of the plan.
pub(super) fn effort(tick: &Tick) -> f64 {
    tick.power
        .value
        .or(tick.target_w)
        .unwrap_or(0.5 * tick.ftp_w)
        / tick.ftp_w
}
