//! A check of the trainer on the thread of the ride: its beginning, its end, and what goes on beside its pictures. A window
//! that is covered has no pictures, and all of this goes on.
use super::beside::Beside;
use crate::{check::Calls, tones::Cue};
use takeapull_core::text;
use takeapull_ride::{
    Connections,
    awake::Stays,
    check::{CheckPlan, Findings, Habit, Stopper, View},
};
use tokio::{sync::watch, task::JoinHandle, time::Instant};

/// A check that is to begin.
pub struct Checks {
    pub plan: CheckPlan,
    /// What the trainer of the simulator is like. Without it, and on a real one, it is the trainer that is in use.
    pub like: Option<Habit>,
    pub beside: Beside,
}

/// What a check has found. None if it did not begin or was cut off.
pub type Checked = Option<Box<Findings>>;

/// A check that is under way.
pub struct Checking {
    stopper: Stopper,
    ended: JoinHandle<Checked>,
}

impl Checking {
    /// `tell`: how it stands from now on. None without a trainer.
    pub fn begin(
        connections: &Connections,
        own: Checks,
        tell: impl FnOnce(watch::Receiver<View>),
    ) -> Option<Self> {
        let Checks { plan, like, beside } = own;
        let check = match like {
            Some(like) => connections.check_like(plan, like),
            None => connections.check(plan),
        }?;
        tell(check.view());
        // it is over with the check, and then the computer may sleep again
        tokio::spawn(accompany(check.view(), beside));
        Some(Self {
            stopper: check.stopper(),
            ended: tokio::spawn(async move {
                let failed = |error| text::note(format!("The trainer was not checked: {error}"));
                check.end().await.map_err(failed).ok().map(Box::new)
            }),
        })
    }

    pub fn stop(&self) {
        self.stopper.stop();
    }
}

/// What the check has found, once it is over. Without one it never is.
pub async fn checked(checking: &mut Option<Checking>) -> Checked {
    let Some(own) = checking else {
        return std::future::pending().await;
    };
    let found = (&mut own.ended).await.unwrap_or_default();
    *checking = None;
    found
}

/// Goes along with one check: the display stays awake, and a tone says that there is something else to do.
async fn accompany(mut view: watch::Receiver<View>, beside: Beside) {
    let _awake = beside.holds.map(|holds| {
        let mut own = Stays::new(holds, Instant::now());
        own.go_on();
        own
    });
    let mut calls = Calls::default();
    loop {
        let calls = calls.hear(&view.borrow_and_update());
        if let Some(hears) = beside.hears.as_ref().filter(|_| calls) {
            hears(Cue::Change);
        }
        if view.changed().await.is_err() {
            return;
        }
    }
}
