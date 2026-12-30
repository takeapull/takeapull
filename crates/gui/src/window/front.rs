//! The window in front of the others when the app is opened, once, with the keys of the keyboard, and what only macOS has around
//! it: a menu bar and a Dock.
//!
//! A Mac draws nothing in a window that lies behind others. One that is to take the place of another window may be made behind
//! that, because the program there still has the front, so it comes forward before it has a picture.
use super::{App, Birth};
use slint::{Timer, winit_030::winit::event::WindowEvent};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use takeapull_core::device::AdapterState;
use tokio::sync::Notify;
#[cfg(target_os = "macos")]
use {
    objc2::{MainThreadMarker, rc::Retained},
    objc2_app_kit::{
        NSApplication, NSApplicationPresentationOptions, NSNormalWindowLevel, NSWindow,
    },
};
#[cfg(all(target_os = "macos", not(test)))]
use {objc2_app_kit::NSRunningApplication, std::os::unix::process::parent_id};

/// A window that has not got the keys by then stands behind something. The rider needs Bluetooth all the same.
const WAITS: Duration = Duration::from_secs(2);
/// So long after a window has got the keys the system has changed what is around it.
const CHANGES: Duration = Duration::from_millis(250);
#[cfg(target_os = "macos")]
const HIDDEN: NSApplicationPresentationOptions =
    NSApplicationPresentationOptions::HideDock.union(NSApplicationPresentationOptions::HideMenuBar);

#[derive(Default)]
pub struct Front {
    /// Whoever waits until the window is in front.
    waits: RefCell<Option<Arc<Notify>>>,
    /// How it was when somebody looked last.
    around: Cell<Around>,
    /// In a test, that somebody has gone to another program.
    #[cfg(test)]
    pub elsewhere: Cell<bool>,
}

/// What may have taken the keys from the window, and is over once this changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Around {
    /// The app has the front, and no other program.
    is_active: bool,
    /// It is not known as long as the question of the system about it is open.
    bluetooth: AdapterState,
}

impl Around {
    /// The window may ask for them when the app has just got the front, or a question of the system has just been answered, and
    /// never in between: Spotlight has the keys while this app is still the active one.
    fn gives_keys_back(self, before: Self) -> bool {
        self.is_active && self != before
    }
}

impl Default for Around {
    fn default() -> Self {
        Self {
            is_active: false,
            bluetooth: AdapterState::Unknown,
        }
    }
}

impl Front {
    /// Only macOS asks something of its own when the app comes near Bluetooth. Elsewhere nobody has to wait.
    pub(super) fn wait_for(&self, seen: Arc<Notify>) {
        self.waits.replace(Some(seen));
        if !super::anew::MAC {
            self.is_there();
        }
    }

    fn is_there(&self) {
        // whoever comes to it later finds it said
        self.waits.take().iter().for_each(|own| own.notify_one());
    }

    /// A question of the system over a window without a picture would be one over nothing.
    pub(super) fn look(&self, birth: &Birth) {
        if birth.has_had_keys.get() && birth.has_picture.get() {
            self.is_there();
        }
    }

    #[cfg(test)]
    pub fn waits(&self) -> bool {
        self.waits.borrow().is_some()
    }

    /// Whether the front belongs to this app, or to the window of it that has opened this one.
    fn is_ours(&self) -> bool {
        #[cfg(test)]
        return !self.elsewhere.get();
        #[cfg(not(test))]
        is_ours()
    }
}

impl App {
    /// macOS puts a new window behind that of the program which has the front, and at the first start that may be the Finder or
    /// the question about Bluetooth. So this one comes forward by itself with its first picture, and never again after that.
    /// The question waits until it has the keys: an alert of the system is over every window, whichever comes last.
    pub(super) fn stand_in_front(self: &Rc<Self>, event: &WindowEvent) {
        match event {
            WindowEvent::RedrawRequested if !self.is_waited_for() => {
                if !self.birth.is_forward.replace(true) {
                    come_forward();
                }
            }
            WindowEvent::Focused(true) => {
                self.birth.has_had_keys.set(true);
                self.front.look(&self.birth);
                Timer::single_shot(CHANGES, keep_bars_hidden);
            }
            _ => {}
        }
        self.come_over_other();
    }

    /// Nobody waits for ever until this window is in front.
    pub(super) fn limit_wait(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        Timer::single_shot(WAITS, move || {
            weak.upgrade().iter().for_each(|app| app.front.is_there());
        });
    }

    /// One in place of another window does so before its first picture, and nobody sees it until then. Whoever has gone to another
    /// program meanwhile stays there: then it comes once he is back.
    pub(super) fn come_over_other(&self) {
        let own = &self.birth;
        let may_come = self.is_waited_for() && own.is_known.get() && !own.is_forward.get();
        if may_come && self.front.is_ours() && come_forward() {
            own.is_forward.set(true);
            #[cfg(test)]
            self.anew.steps.borrow_mut().push("forward");
        }
    }

    /// A Mac has active apps in which no window has the keys, and then the keyboard is dead until somebody clicks.
    pub(super) fn look_at_keys(&self) {
        let around = Around {
            is_active: is_active(),
            bluetooth: self.stage.borrow().bluetooth(),
        };
        let before = self.front.around.replace(around);
        let asks = self.asking.get() || self.files.choosing.get();
        if around.gives_keys_back(before) && !asks {
            take_keys();
        }
    }
}

#[cfg(all(target_os = "macos", not(test)))]
fn is_ours() -> bool {
    let other = i32::try_from(parent_id()).ok();
    let other = other.and_then(NSRunningApplication::runningApplicationWithProcessIdentifier);
    is_active() || other.is_some_and(|own| own.isActive())
}

/// Elsewhere a new window is in front by itself.
#[cfg(not(any(target_os = "macos", test)))]
fn is_ours() -> bool {
    true
}

fn is_active() -> bool {
    #[cfg(target_os = "macos")]
    return app().is_some_and(|app| app.isActive());
    #[cfg(not(target_os = "macos"))]
    false
}

/// Not from another window of the app, such as a dialog.
fn take_keys() {
    #[cfg(target_os = "macos")]
    if let Some(app) = app().filter(|app| app.keyWindow().is_none()) {
        windows(&app).for_each(|own| listen(&own));
    }
}

/// The keys go to this window as soon as the app is the active one, and in it to the picture.
#[cfg(target_os = "macos")]
fn listen(own: &NSWindow) {
    own.makeKeyWindow();
    own.makeFirstResponder(own.contentView().as_deref().map(|view| &**view));
}

/// The window of the app. What the system or a dialog adds lies higher, or has a window that it stands on.
#[cfg(target_os = "macos")]
fn windows(app: &NSApplication) -> impl Iterator<Item = Retained<NSWindow>> {
    let all = app.windows().to_vec().into_iter();
    all.filter(|own| own.isVisible() && own.level() == NSNormalWindowLevel)
}

#[cfg(target_os = "macos")]
fn app() -> Option<Retained<NSApplication>> {
    MainThreadMarker::new().map(NSApplication::sharedApplication)
}

/// Says whether there was a window to come forward. Elsewhere than on a Mac it does so by itself.
fn come_forward() -> bool {
    #[cfg(all(target_os = "macos", not(test)))]
    return app().is_some_and(|app| {
        let all: Vec<_> = windows(&app).collect();
        for own in &all {
            // "regardless" is of whether the app is the active one already
            own.orderFrontRegardless();
            listen(own);
        }
        app.activate();
        !all.is_empty()
    });
    #[cfg(not(all(target_os = "macos", not(test))))]
    true
}

/// The app has said how it wants the bars while it is the active one, and the system remembers that. One that was set while
/// the app was still on its way to the front may not have been heard.
fn keep_bars_hidden() {
    #[cfg(target_os = "macos")]
    if let Some(app) = app()
        && app.isActive()
        && app.presentationOptions() == HIDDEN
        && !app.currentSystemPresentationOptions().contains(HIDDEN)
    {
        show_bars();
        hide_bars();
    }
}

/// As in a game, for as long as the app is the active one.
pub(super) fn hide_bars() {
    #[cfg(target_os = "macos")]
    if let Some(app) = app() {
        app.setPresentationOptions(HIDDEN);
    }
}

/// A window that fills the screen has hidden them. They come back with its end, and also where it only goes away.
pub fn show_bars() {
    #[cfg(target_os = "macos")]
    if let Some(app) = app().filter(|app| app.presentationOptions() == HIDDEN) {
        app.setPresentationOptions(NSApplicationPresentationOptions::Default);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_asks_for_the_keys_once_when_somebody_comes_back() {
        let around = |is_active, bluetooth| Around {
            is_active,
            bluetooth,
        };
        use AdapterState::{NotAllowed, On, Unknown};
        let mut before = Around::default();
        for (now, asks, when) in [
            (around(false, Unknown), false, "another program is in front"),
            (around(true, Unknown), true, "the app has come to the front"),
            (
                around(true, Unknown),
                false,
                "the system asks, or Spotlight",
            ),
            (around(true, NotAllowed), true, "the question is answered"),
            (around(true, NotAllowed), false, "Spotlight is open"),
            (around(false, NotAllowed), false, "Cmd and Tab"),
            (around(false, On), false, "allowed in the settings"),
            (around(true, On), true, "and back"),
            (around(true, On), false, "from then on"),
        ] {
            assert_eq!(now.gives_keys_back(before), asks, "{when}");
            before = now;
        }
    }
}
