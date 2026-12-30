//! One picture at a time.
//!
//! A graphics card takes orders as fast as they come and works them off one after the other, however long that takes. Whoever
//! orders more than it can draw sees what was true long ago, needs more memory with every picture, and waits at the end until
//! all of them are drawn. So the next picture is ordered only when the last one is there, and a slow card has fewer of them.
use crate::card::Card;
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use wgpu::PollType;

/// A card that has said nothing for so long is not slow but gone. The next picture then finds out.
const GONE: Duration = Duration::from_secs(10);
/// How often it is asked by somebody who has to wait for it.
const ASKS: Duration = Duration::from_millis(2);

#[derive(Default)]
pub struct Pictures {
    /// So many orders were given, the last of them then.
    given: Cell<u64>,
    since: Cell<Option<Instant>>,
    /// The last of them that was for a whole window, and not only for the rider in it.
    window: Cell<u64>,
    /// So many are done.
    done: Arc<AtomicU64>,
}

impl Pictures {
    /// The rider was drawn, for the next picture of the window.
    pub fn draw_rider(&self, card: &Card) {
        let order = self.given.get() + 1;
        self.given.set(order);
        self.since.set(Some(Instant::now()));
        let done = self.done.clone();
        card.queue.on_submitted_work_done(move || {
            done.fetch_max(order, Ordering::Relaxed);
        });
    }

    /// The window was drawn.
    pub fn draw_window(&self, card: &Card) {
        self.draw_rider(card);
        self.window.set(self.given.get());
    }

    /// Whether the card is still at something.
    pub fn under_way(&self, card: &Card) -> bool {
        self.lacks(self.given.get(), card)
    }

    /// Waits until the last picture of the window is there. That is so already, unless the window is drawn once more because
    /// the pointer or a key has changed something.
    pub fn wait_for_window(&self, card: &Card) {
        while self.lacks(self.window.get(), card) {
            std::thread::sleep(ASKS);
        }
    }

    fn lacks(&self, order: u64, card: &Card) -> bool {
        // it says nothing by itself
        let _ = card.device.poll(PollType::Poll);
        let is_gone = self.since.get().is_none_or(|own| own.elapsed() > GONE);
        self.done.load(Ordering::Relaxed) < order && !is_gone
    }
}
