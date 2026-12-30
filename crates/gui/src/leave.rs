//! The ways out of the app. On all of them a ride that is under way ends, is stored, and lets go of the trainer.
use crate::{feed::live::WayOut, ui};
use slint::{
    ComponentHandle, Weak,
    platform::WindowEvent,
    winit_030::{CustomApplicationHandler, EventResult, winit::event_loop::ActiveEventLoop},
};
use std::sync::{Arc, OnceLock};
use takeapull_core::text;
use takeapull_ride::signals::Signals;
use tokio::runtime::Builder;

/// Does something when the app begins and ends. The end is told also where the system does not come back from the loop of
/// the window: "Quit" on a Mac and the end of a session end the process there.
pub struct Ways<O, L> {
    /// Just before the window is made.
    pub opens: O,
    pub leaves: L,
}

impl<O: FnMut(&ActiveEventLoop), L: FnMut()> CustomApplicationHandler for Ways<O, L> {
    fn resumed(&mut self, system: &ActiveEventLoop) -> EventResult {
        (self.opens)(system);
        EventResult::Propagate
    }

    fn exiting(&mut self, _: &ActiveEventLoop) -> EventResult {
        (self.leaves)();
        EventResult::Propagate
    }
}

/// Who wanted the app to end. An app that went by itself says so as well: without a word in the terminal nobody can tell
/// afterwards whether it was asked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The system says no more than that.
    Window,
    Key,
    Signal,
    OtherWindow,
    /// Of the other side: whoever has opened this window does not wait for it any more.
    Alone,
    Quit,
    Error,
}

impl By {
    fn words(self) -> &'static str {
        match self {
            Self::Window => "its window was closed, by its cross, by keys or by another program",
            Self::Key => "somebody pressed the key to quit",
            Self::Signal => "it was sent a signal, its terminal was closed, or the session is over",
            Self::OtherWindow => "another window of it has taken over",
            Self::Alone => "the window that has opened it does not wait any more",
            Self::Quit => "somebody quit it, or the session is over",
            Self::Error => "something went wrong",
        }
    }
}

/// Whoever was first counts, and is named in the terminal at once: nobody knows how far the app gets after that. The
/// trainer comes before it, because a terminal can hold up whoever writes to it.
#[derive(Clone, Default)]
pub struct Ended(Arc<OnceLock<By>>);

impl Ended {
    pub fn by(&self, own: By) {
        if self.0.set(own).is_ok() {
            text::note(format!("Take a Pull ends: {}.", own.words()));
        }
    }

    #[cfg(test)]
    pub fn who(&self) -> Option<By> {
        self.0.get().copied()
    }
}

/// As if somebody had closed the window.
pub fn close(ui: &ui::App) {
    ui.window().dispatch_event(WindowEvent::CloseRequested);
}

/// Ctrl+C in the terminal, a terminal that is closed, a system that asks the program to end, or a computer that is switched
/// off, is like closing the window.
/// The ride does not wait for the window to hear of it.
pub fn heed_signals(way_out: WayOut, ended: Ended, ui: Weak<ui::App>) {
    std::thread::spawn(move || {
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let signals = runtime.block_on(async {
            let mut signals = Signals::new()?;
            signals.next().await;
            Ok::<_, std::io::Error>(signals)
        })?;
        way_out.take();
        ended.by(By::Signal);
        // a loop that has not begun yet hears of it first of all
        let _ = ui.upgrade_in_event_loop(|ui| close(&ui));
        // another one does not cut the release short
        std::mem::forget(signals);
        Ok::<_, std::io::Error>(())
    });
}
