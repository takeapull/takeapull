//! Whether the window fills the screen. The first time it does, and after that it is as the rider has left it.
//!
//! Only what somebody has done is remembered: the switch, the keys, or the green button of a Mac. A window also changes without
//! anybody: another program or a question of the system comes before it, a desktop makes room, and at the end it goes away while
//! the app still looks at it. The app follows all that and remembers none of it.
//!
//! A Mac has two kinds of full screen. That of its green button moves the window to a space of its own, which takes a second,
//! and no other window of the app can open in its place there. So the app has the other kind, in which the window has no frame
//! and is as large as the screen; whoever presses the green button gets what he knows from there. In the app's own kind there is
//! no menu and no Dock, as in a game: a menu that slides in would lie over the key to quit.
use super::{
    App,
    anew::{MAC, place},
    front, screen,
};
use crate::{
    anew::Frame,
    args::{Args, Fills},
    leave::By,
    own::Own,
    ui,
};
use slint::{
    ComponentHandle, platform,
    winit_030::{WinitWindowAccessor, winit::window::Window},
};
use std::{cell::Cell, rc::Rc, time::Duration};
use takeapull_store::WindowFrame;

/// A system that has not done by then what the app has asked for does not do it.
const SETTLES: Duration = Duration::from_secs(5);
/// On Linux a question is a window like any other, and may lie behind one that fills the screen.
const LIES_BEHIND: bool = cfg!(any(target_os = "linux", test));

/// What the system says of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Says {
    pub fills: bool,
    /// With the kind of full screen that the green button of a Mac makes. macOS moves no window into it or out of it by itself,
    /// and the app asks for it only if it cannot have its own kind. Nowhere else does a window tell who has changed it.
    pub by_button: bool,
}

#[cfg(test)]
impl Filling {
    /// A test begins in the middle, and not with somebody who presses the button.
    pub fn know_button(&self, on: bool) {
        self.by_button.set(on);
    }
}

#[derive(Default)]
pub struct Filling {
    /// It does, as far as the app knows.
    on: Cell<bool>,
    /// It did so by the green button when the app last looked.
    by_button: Cell<bool>,
    /// There is no system in a test.
    #[cfg(test)]
    pub says: Cell<Option<Says>>,
    /// What the app has asked for, and when, until it is so.
    wanted: Cell<Option<(bool, Duration)>>,
    /// It does so again once somebody has answered a question.
    aside: Cell<bool>,
    /// A Mac can fill the screen only with a window that is there.
    begins: Cell<bool>,
    /// How it was when it filled nothing. That is the way back.
    window: Cell<Option<WindowFrame>>,
}

/// How the window begins: as it was left, and the first time it fills the screen. A folder that is named on the command line is
/// there to try things out, so in that it is a window until somebody has chosen.
pub fn frame(args: &Args, own: &mut Own) -> Frame {
    let chosen = own.settings().full_screen;
    if args.anew {
        // it was chosen in the other window, whose settings may be in another folder
        if args.chosen {
            let fills = args.fills == Some(Fills::Screen);
            own.change(|own| own.full_screen = Some(fills));
        }
        return Frame {
            size: args.size(),
            place: args.place,
            fills: args.fills,
            chosen: args.chosen,
        };
    }
    let is_window = args.window || args.asked_size().is_some();
    let fills = args.full_screen || !is_window && chosen.unwrap_or(args.data.is_none());
    let before = own.settings().window.filter(|own| Args::has_size(own.size));
    let before = before.filter(|_| args.asked_size().is_none());
    Frame {
        size: before.map_or(args.size(), |own| own.size),
        place: before.and_then(|own| own.place),
        fills: fills.then_some(Fills::Screen),
        chosen: false,
    }
}

impl App {
    /// Just before the window is made. `window`: how it is without that.
    pub(super) fn begin_filling(&self, ui: &ui::App, fills: Option<Fills>, window: WindowFrame) {
        self.filling.window.set(Some(window));
        match fills {
            Some(Fills::Screen) if MAC => {
                // The app has the front from here on, and its window comes about a second later. Until then the one that has
                // opened it is seen, and that has no menu over it.
                if self.is_waited_for() {
                    front::hide_bars();
                }
                self.filling.begins.set(true);
                self.know_filled(true);
            }
            Some(Fills::Screen) => self.fill(ui, true),
            Some(Fills::Desktop) => ui.window().set_maximized(true),
            None => {}
        }
    }

    /// The window is there, and on a Mac nobody has seen it yet.
    pub(super) fn fill_first(&self) {
        let Some(ui) = self.ui.upgrade().filter(|_| self.filling.begins.get()) else {
            return;
        };
        let is_on_screen = |own: &Window| own.current_monitor().is_some();
        if ui.window().with_winit_window(is_on_screen) == Some(true) {
            self.filling.begins.set(false);
            self.fill(&ui, true);
        }
    }

    /// What `fill_first` does, without a system.
    #[cfg(test)]
    pub(super) fn begun(&self) {
        if self.filling.begins.take() {
            self.fill(&self.ui.unwrap(), true);
        }
    }

    /// Asks the system for it.
    fn fill(&self, ui: &ui::App, on: bool) {
        self.filling.wanted.set(Some((on, self.begins.elapsed())));
        self.know_filled(on);
        #[cfg(target_os = "macos")]
        if ui
            .window()
            .with_winit_window(|own| self.fill_simply(own, on))
            == Some(true)
        {
            return;
        }
        ui.window().set_fullscreen(on);
        #[cfg(test)]
        self.filling.says.set(Some(Says {
            fills: on,
            by_button: false,
        }));
    }

    /// Without a space of its own. Says whether that was it: a window that the green button has made so is another matter.
    #[cfg(target_os = "macos")]
    fn fill_simply(&self, own: &Window, on: bool) -> bool {
        use slint::winit_030::winit::{
            dpi::{LogicalPosition, LogicalSize},
            platform::macos::WindowExtMacOS,
        };
        // winit hides the bars with that for good, and gives back what was before when it ends
        own.set_borderless_game(on);
        let is_done = !(on && own.current_monitor().is_none()) && own.set_simple_fullscreen(on);
        if !(on && is_done) {
            // winit gives back what it has found, and that was hidden already if another window waited for this one
            front::show_bars();
        }
        if !is_done {
            own.set_borderless_game(false);
            return false;
        }
        if let Some(WindowFrame { size, place }) = self.filling.window.get().filter(|_| !on) {
            let _ = own.request_inner_size(LogicalSize::new(size[0], size[1]));
            let fine = own.scale_factor();
            let [inner, outer] = [own.inner_position(), own.outer_position()]
                .map(|own| own.map_or(0., |own| own.to_logical::<f64>(fine).y));
            // its place is that of the picture, and is set as that of the title over it
            if let Some([x, y]) = place.map(|own| own.map(f64::from)) {
                own.set_outer_position(LogicalPosition::new(x, y - (inner - outer)));
            }
        }
        true
    }

    fn know_filled(&self, on: bool) {
        self.filling.on.set(on);
        self.stage.borrow_mut().fill(on);
    }

    pub(super) fn fills_screen(&self) -> bool {
        self.filling.on.get()
    }

    /// How the window is when it fills nothing.
    pub(super) fn as_window(&self) -> Option<WindowFrame> {
        self.filling.window.get()
    }

    /// The rider wants it so, now and the next time.
    pub(super) fn choose_filling(self: &Rc<Self>, on: bool) {
        self.filling.aside.set(false);
        if on != self.fills_screen()
            && let Some(ui) = self.ui.upgrade()
        {
            self.note_window(&ui);
            self.fill(&ui, on);
        }
        self.keep_filling(on);
        self.frame();
    }

    fn keep_filling(&self, on: bool) {
        let window = self.as_window();
        self.stage.borrow_mut().keep_window(Some(on), window);
    }

    /// Nothing before the window is there, and nothing once it goes: Slint gives the window away before the loop ends, and then
    /// there is nobody left who could say how it is.
    fn system_says(&self, ui: &ui::App) -> Option<Says> {
        let goes = self.closes.running() || !ui.window().is_visible();
        if self.filling.begins.get() || goes {
            return None;
        }
        let said = ui.window().with_winit_window(says);
        #[cfg(test)]
        let said = said.or(self.filling.says.get());
        said
    }

    /// Looks whether the window is as the app knows it, and follows what the app has not asked for. That is a choice only if
    /// nobody but the rider can have done it.
    pub(super) fn look_at_filling(&self, now: Duration) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(Says { fills, by_button }) = self.system_says(&ui) else {
            return;
        };
        let own = &self.filling;
        let has_pressed = own.by_button.replace(by_button) != by_button;
        match own.wanted.get() {
            Some((on, _)) if on == fills => own.wanted.set(None),
            Some((_, since)) if now < since + SETTLES => return,
            Some(_) => {
                own.wanted.set(None);
                self.know_filled(fills);
            }
            None if fills != own.on.get() => {
                own.aside.set(false);
                self.know_filled(fills);
                if has_pressed {
                    self.keep_filling(fills);
                }
            }
            None => {}
        }
        self.note_window(&ui);
    }

    fn note_window(&self, ui: &ui::App) {
        let window = ui.window();
        // a Mac has no such thing: there it is a size like any other
        let is_wide = !MAC && window.is_maximized();
        if self.fills_screen() || is_wide || self.minimised.get() || !window.is_visible() {
            return;
        }
        let size = window.size().to_logical(window.scale_factor());
        let size = [size.width, size.height].map(|side| side.round() as u32);
        // it has not got its size back yet
        let here = window.with_winit_window(|own| own.current_monitor().and_then(screen));
        let is_grown = here
            .flatten()
            .is_some_and(|own| f64::from(size[1]) >= own.size[1]);
        if Args::has_size(size) && !is_grown {
            let place = window.with_winit_window(place).flatten();
            self.filling.window.set(Some(WindowFrame { size, place }));
        }
    }

    /// The window is about to go. The next one stands where it stood.
    pub(super) fn keep_window(&self) {
        if let Some(ui) = self.ui.upgrade().filter(|ui| ui.window().is_visible()) {
            self.note_window(&ui);
            let window = self.as_window();
            self.stage.borrow_mut().keep_window(None, window);
        }
    }

    /// Something is asked now. Where that may lie behind the window, it does not fill the screen until there is an answer.
    pub(super) fn step_aside(&self) {
        if LIES_BEHIND
            && self.fills_screen()
            && let Some(ui) = self.ui.upgrade()
        {
            self.filling.aside.set(true);
            self.fill(&ui, false);
        }
    }

    /// There may be a question and the dialog for files at once, and then it waits for both.
    pub(super) fn step_back(&self) {
        let is_open = self.asking.get() || self.files.choosing.get();
        if !is_open
            && self.filling.aside.take()
            && let Some(ui) = self.ui.upgrade().filter(|ui| ui.window().is_visible())
        {
            self.note_window(&ui);
            self.fill(&ui, true);
        }
    }

    /// The key to quit is what the cross of the window is, where there is none.
    pub(super) fn quit(self: &Rc<Self>) {
        if self.begin_to_go(By::Key)
            && let Some(ui) = self.ui.upgrade()
        {
            let closes = platform::WindowEvent::CloseRequested;
            ui.window().dispatch_event(closes);
        }
    }
}

#[cfg(target_os = "macos")]
fn says(own: &Window) -> Says {
    use slint::winit_030::winit::platform::macos::WindowExtMacOS;
    let by_button = own.fullscreen().is_some();
    Says {
        fills: by_button || own.simple_fullscreen(),
        by_button,
    }
}

#[cfg(not(target_os = "macos"))]
fn says(own: &Window) -> Says {
    Says {
        fills: own.fullscreen().is_some(),
        by_button: false,
    }
}
