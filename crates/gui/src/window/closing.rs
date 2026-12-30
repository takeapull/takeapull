//! The end of the app. The window stays until it is known whether the trainer has let go, so that there is something to see
//! until then. Whoever has to be told that it may still brake hears it at once, and the rest is done behind that.
use super::{App, NEAR, front};
use crate::{
    alert::{self, Answer},
    leave::By,
    stage::Stage,
};
use slint::{CloseRequestResponse, ComponentHandle, TimerMode};
use std::{cell::RefCell, rc::Rc};
use takeapull_ride::awake::{self, Keeps};

/// What there is to say once the window has gone. First of the trainer, because that may still brake, unless the summary has
/// said it: meanwhile its link is closed and the ride is stored. Then of a ride that is stored nowhere. Nobody may hold the
/// stage while somebody reads.
pub fn say_last(
    stage: &RefCell<Stage>,
    has_let_go: bool,
    say: impl Fn(&str),
    ask: impl Fn(&str) -> Option<Answer>,
) {
    if !has_let_go && !stage.borrow().says_it_holds() {
        say(alert::HOLDS);
    }
    // a program without a window is slowed down
    let awake = awake::hold(Keeps::App);
    stage.borrow_mut().close();
    drop(awake);
    loop {
        let unsaved = stage.borrow_mut().unsaved();
        let Some(sentence) = unsaved else { break };
        match ask(&sentence) {
            Some(Answer::TryAgain) => drop(stage.borrow_mut().close()),
            Some(Answer::GiveUp) | None => stage.borrow_mut().give_up(),
        }
    }
}

impl App {
    /// Somebody closes the window. It goes on until the trainer has confirmed that it let go, or is known not to have. Then
    /// it is hidden, and with that the loop ends. Closing it once more changes nothing.
    pub(super) fn close(self: &Rc<Self>) -> CloseRequestResponse {
        self.clear_way();
        if self.way_out.has_let_go().is_some() {
            return CloseRequestResponse::HideWindow;
        }
        if !self.closes.running() {
            let late = self.late(self.begins.elapsed());
            self.stage.borrow_mut().stay(late);
            let weak = Rc::downgrade(self);
            self.closes.start(TimerMode::Repeated, NEAR, move || {
                let app = weak.upgrade();
                let known = app.filter(|own| own.way_out.has_let_go().is_some());
                known.iter().for_each(|own| own.hide());
            });
        }
        CloseRequestResponse::KeepWindowShown
    }

    /// The app ends, and the program when the link to the trainer is closed and everything is stored. Somebody is told only
    /// if the trainer or the ride did not come to a good end. On "Quit" the system ends the program right after this: then
    /// the window is still there, and has its last picture until it is known whether the trainer has let go.
    pub(super) fn leave(&self) {
        self.leave_and(alert::say, |sentence| {
            alert::ask(sentence, "Close without the ride")
        });
    }

    pub(super) fn leave_and(&self, say: impl Fn(&str), ask: impl Fn(&str) -> Option<Answer>) {
        let awake = awake::hold(Keeps::App);
        // the trainer first: it waits for nothing that is still being drawn
        self.clear_way();
        // whoever closes the window has said so by now
        self.ended.by(By::Quit);
        self.timer.stop();
        let has_let_go = self.stage.borrow_mut().lets_go();
        self.hide();
        drop(awake);
        say_last(&self.stage, has_let_go, say, ask);
    }

    /// The first thing on every way out: the trainer lets go, and nothing else holds the window any more.
    fn clear_way(&self) {
        self.way_out.take();
        self.keep_window();
        self.give_up_other();
        self.put_question_away();
    }

    /// What was asked in the window has no window any more, and is asked again at the end if it still matters.
    fn put_question_away(&self) {
        self.put_files_away();
        if self.asking.replace(false) {
            alert::put_away();
        }
    }

    fn hide(&self) {
        self.closes.stop();
        self.ui.upgrade().iter().for_each(|ui| {
            // it has gone already if that was known at once
            let _ = ui.hide();
        });
        // whatever is said now has no window that fills the screen
        front::show_bars();
    }
}
