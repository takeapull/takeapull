//! Another window of the app in place of this one: on the simulator, or back on the rider's own trainer. This one stays until
//! the other one is there, and then closes as if somebody had closed it. If there is none, it stays and says so.
use super::{App, NEAR, Opening, opening::Screen};
use crate::{
    alert,
    anew::{self, Begun, Coming, Frame, Heard, Way},
    args::{Args, Fills},
    leave::By,
};
use slint::{
    ComponentHandle, LogicalPosition, PhysicalPosition, Timer, TimerMode, WindowPosition, platform,
    winit_030::{WinitWindowAccessor, winit::window::Window},
};
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    io,
    rc::Rc,
    time::{Duration, Instant},
};
use takeapull_core::text;
use takeapull_sim::CONNECT_DELAY;
use takeapull_store::WindowFrame;

/// How often this window asks whether the other one is there.
const ASKS: Duration = Duration::from_millis(50);
/// A window behind that of another program may never be drawn. It is there all the same.
const UNDRAWN: Duration = Duration::from_secs(2);
/// This window goes once the other one lies over it, so that nobody sees what is behind them. A Mac tells that, but maybe late,
/// and this window has its picture until then. Not every other system does, and there it is so after a short while.
const COVERS: Duration = Duration::from_millis(if MAC { 2000 } else { 500 });
/// A simulated trainer that says nothing after so long is one that somebody wants to see asleep.
const WAKES: Duration = CONNECT_DELAY.saturating_add(Duration::from_millis(500));

#[derive(Default)]
pub struct Anew {
    begun: RefCell<Begun>,
    coming: RefCell<Option<Coming>>,
    asks: Timer,
    /// When the other one was there.
    pub there: Cell<Option<Instant>>,
    /// Of the other side: another window waits for this one.
    waited_for: Cell<bool>,
    /// What it has done until then.
    #[cfg(test)]
    pub steps: RefCell<Vec<&'static str>>,
}

impl App {
    pub(super) fn know_begun(&self, args: &Args) {
        self.anew.begun.replace(Begun::new(args));
        self.anew.waited_for.set(args.anew);
    }

    pub(super) fn is_waited_for(&self) -> bool {
        self.anew.waited_for.get()
    }

    /// The first picture of a window that takes the place of another one is whole: the rider is in it, and nobody has to see
    /// that a simulated trainer was asleep, or that a number was missing. Until then the other window is seen, so nothing is lost
    /// by the wait. Everywhere else the screen is there before the rider.
    pub(super) fn begin_whole(self: &Rc<Self>) {
        if !self.is_waited_for() {
            return;
        }
        // what is drawn can be seen, also if the system has not said so yet
        self.covered.set(false);
        let read = self.stage.borrow_mut().await_rider();
        self.frame();
        let begins = Instant::now();
        while self.stage.borrow().waits_for_simulated() && begins.elapsed() < WAKES {
            std::thread::sleep(NEAR);
            self.frame();
        }
        let drawn = read.and_then(|()| self.stage.borrow_mut().await_picture());
        if let Err(error) = drawn {
            text::note(format!("There is no picture of the rider: {error:#}"));
        }
    }

    /// Somebody has pressed the key. Nobody holds the stage now.
    pub(super) fn open_anew(self: &Rc<Self>, way: &Way) {
        let line = anew::line(way, self.stands(), &self.anew.begun.borrow());
        self.open_with(&line, Coming::open);
    }

    pub(super) fn open_with(
        self: &Rc<Self>,
        line: &[OsString],
        open: impl FnOnce(&[OsString]) -> io::Result<Coming>,
    ) {
        match open(line) {
            Ok(own) => {
                self.anew.coming.replace(Some(own));
                let weak = Rc::downgrade(self);
                self.anew.asks.start(TimerMode::Repeated, ASKS, move || {
                    weak.upgrade().iter().for_each(App::ask_for_other);
                });
            }
            Err(error) => {
                text::note(format!("The app cannot open anew: {error}"));
                self.hear_of_other(Heard::Not);
            }
        }
    }

    fn ask_for_other(self: &Rc<Self>) {
        let heard = self.anew.coming.borrow().as_ref().and_then(Coming::heard);
        if let Some(heard) = heard {
            self.hear_of_other(heard);
        }
    }

    fn hear_of_other(self: &Rc<Self>, heard: Heard) {
        self.anew.asks.stop();
        let coming = self.anew.coming.take();
        if let Heard::There(process) = heard {
            alert::give_way(process);
            self.anew.there.set(Some(Instant::now()));
            let weak = Rc::downgrade(self);
            self.anew.asks.start(TimerMode::Repeated, NEAR, move || {
                weak.upgrade().iter().for_each(App::go_behind_other);
            });
            return;
        }
        coming.into_iter().for_each(Coming::give_up);
        self.stage.borrow_mut().stay_without_other_window(heard);
        self.frame();
    }

    /// The usual way out: the trainer lets go, and whatever is asked at the end is asked.
    fn go_behind_other(self: &Rc<Self>) {
        let is_over = |since: Instant| self.covered.get() || since.elapsed() >= COVERS;
        if self.anew.there.get().is_none_or(is_over)
            && let Some(ui) = self.ui.upgrade()
        {
            self.anew.asks.stop();
            let closes = platform::WindowEvent::CloseRequested;
            ui.window().dispatch_event(closes);
            self.ended.by(By::OtherWindow);
        }
    }

    /// Whoever closes this window meanwhile wants no other one.
    pub(super) fn give_up_other(&self) {
        self.anew.asks.stop();
        self.anew
            .coming
            .take()
            .into_iter()
            .for_each(Coming::give_up);
    }

    /// Where this window is. The size is the one that Slint uses, without the frame. One that fills the screen says where it
    /// was before, if that was on the same screen.
    fn stands(&self) -> Frame {
        let Some(ui) = self.ui.upgrade() else {
            return Frame::default();
        };
        let window = ui.window();
        let fills = if self.fills_screen() {
            Some(Fills::Screen)
        } else {
            // a Mac has no such thing: there it is a size like any other
            let is_wide = !MAC && window.is_maximized();
            is_wide.then_some(Fills::Desktop)
        };
        let here = window.with_winit_window(|own| own.current_monitor().and_then(super::screen));
        let is_here = |own: &WindowFrame| {
            let (size, screens) = (own.size.map(f64::from), here.flatten());
            own.place
                .is_none_or(|place| screen_of(place, size, screens.as_slice()).is_some())
        };
        let chosen = self.stage.borrow().has_chosen_to_fill(self.fills_screen());
        let before = self.as_window().filter(|_| fills == Some(Fills::Screen));
        if let Some(WindowFrame { size, place }) = before.filter(is_here) {
            return Frame {
                size,
                place,
                fills,
                chosen,
            };
        }
        let size = window.size().to_logical(window.scale_factor());
        Frame {
            size: [size.width, size.height].map(|side| side.round() as u32),
            place: window.with_winit_window(place).flatten(),
            fills,
            chosen,
        }
    }

    /// If this window is not drawn after a while, nobody waits any longer for its picture.
    pub(super) fn will_tell_other(self: &Rc<Self>) {
        if self.is_waited_for() {
            self.tell_other(UNDRAWN);
        }
    }

    /// There is a picture in this window. The window that has opened it hears of the first one, and that is whole, see
    /// [`App::begin_whole`].
    pub(super) fn has_picture(self: &Rc<Self>) {
        let is_first = !self.birth.has_picture.replace(true);
        self.front.look(&self.birth);
        if is_first && self.is_waited_for() {
            // Slint hands it to the system right after this
            self.tell_other(Duration::ZERO);
        }
    }

    fn tell_other(self: &Rc<Self>, wait: Duration) {
        let weak = Rc::downgrade(self);
        Timer::single_shot(wait, move || {
            let app = weak
                .upgrade()
                .filter(|own| !own.birth.is_told.replace(true));
            let Some(app) = app else { return };
            #[cfg(test)]
            app.anew.steps.borrow_mut().push("there");
            app.stays_if(anew::window_is_there());
        });
    }

    /// `is_heard`: the window that has opened this one still waits for it.
    pub(super) fn stays_if(&self, is_heard: bool) {
        if !is_heard && let Some(ui) = self.ui.upgrade() {
            // it was given up meanwhile
            let closes = platform::WindowEvent::CloseRequested;
            ui.window().dispatch_event(closes);
            self.ended.by(By::Alone);
        }
    }
}

/// A Mac counts places in the pixels of the design, whatever the screen, and puts a new window where its picture begins.
/// Others count those of the screen, and mean the frame. Wayland tells nobody.
pub(super) const MAC: bool = cfg!(target_os = "macos");

pub(super) fn place(own: &Window) -> Option<[i32; 2]> {
    if MAC {
        let at = own.inner_position().ok()?;
        let at = at.to_logical::<f64>(own.scale_factor());
        return Some([at.x.round() as i32, at.y.round() as i32]);
    }
    let at = own.outer_position().ok()?;
    Some([at.x, at.y])
}

/// How many of the pixels in which places are counted one of the design has.
pub(super) fn unit(fine: f64) -> f64 {
    if MAC { 1. } else { fine }
}

pub(super) fn position([x, y]: [f64; 2]) -> WindowPosition {
    match MAC {
        true => LogicalPosition::new(x as f32, y as f32).into(),
        false => PhysicalPosition::new(x.round() as i32, y.round() as i32).into(),
    }
}

/// The screen on which most of a window is, by its middle.
pub(super) fn screen_of(place: [i32; 2], size: [f64; 2], screens: &[Screen]) -> Option<Screen> {
    let holds = |own: &&Screen| {
        [0, 1].into_iter().all(|side| {
            let middle = f64::from(place[side]) + own.unit * size[side] / 2.;
            let ends = own.begins[side] + own.unit * own.size[side];
            (own.begins[side]..ends).contains(&middle)
        })
    };
    screens.iter().find(holds).copied()
}

/// How a window opens on this screen in place of one that stood there, and where.
pub(super) fn in_place(
    size: [f64; 2],
    place: [i32; 2],
    fills: Option<Fills>,
    screen: Screen,
) -> (Opening, [f64; 2]) {
    let usual = Opening::new(size, screen.size);
    // The size of one that fills all that there is, or was on a larger screen, is none of its own. That is for later.
    if fills == Some(Fills::Desktop) || size[0] > screen.size[0] || size[1] >= screen.size[1] {
        return (usual, screen.at(&usual));
    }
    // somebody may have made it larger than it would open
    (Opening { size, ..usual }, place.map(f64::from))
}
