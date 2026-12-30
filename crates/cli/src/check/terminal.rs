//! The terminal of `takeapull check`: what is typed, what is shown, and the
//! signals that end a program.
//!
//! While the trainer may hold a load nothing here may fail loudly. A write to
//! a terminal that was closed is ignored, and a signal takes the load away
//! before the program ends.

use std::collections::VecDeque;
use std::io::{self, IsTerminal, Read, stdin, stdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc as sync_mpsc};
use std::thread;

use crossterm::QueueableCommand;
use crossterm::cursor::MoveToPreviousLine;
use crossterm::terminal::{self, Clear, ClearType};
use takeapull_core::text;
use takeapull_ride::check::{LetGo, Stopper};
use takeapull_ride::signals::{self, ENDED_FROM_OUTSIDE, SIGNAL_LATE};
use tokio::sync::mpsc;

/// Whether every key counts at once, without Enter.
static RAW: AtomicBool = AtomicBool::new(false);

/// Whether the last trainer that was asked for something may still brake.
static MAY_BRAKE: AtomicBool = AtomicBool::new(false);

/// Whether a print has failed.
static BROKEN: AtomicBool = AtomicBool::new(false);

/// Whether a terminal takes no more keys. It may be closed.
static NO_MORE_KEYS: AtomicBool = AtomicBool::new(false);

/// How a check has left its trainer. One that asked for nothing does not
/// answer for the one before it.
pub fn was_left(let_go: LetGo) {
    if let_go != LetGo::NothingAsked {
        MAY_BRAKE.store(!let_go.is_sure(), Ordering::Relaxed);
    }
}

fn may_brake() -> bool {
    MAY_BRAKE.load(Ordering::Relaxed)
}

/// The exit code for whoever ends the program from outside. A trainer that may
/// still brake is the more important news.
fn code() -> i32 {
    if may_brake() {
        1
    } else {
        ENDED_FROM_OUTSIDE.into()
    }
}

/// Ends the program at once.
pub fn leave() -> ! {
    end_raw();
    std::process::exit(code())
}

/// The end of the program without a signal: see [`EXIT_CODES`]. Where the
/// terminal seems to be gone the signal may still come, and [`Signals`] ends
/// the program then.
///
/// [`EXIT_CODES`]: crate::output::EXIT_CODES
pub fn finish(done: anyhow::Result<()>) -> anyhow::Result<()> {
    let is_broken = BROKEN.load(Ordering::Relaxed);
    if is_broken || NO_MORE_KEYS.load(Ordering::Relaxed) {
        thread::sleep(SIGNAL_LATE);
    }
    done?;
    if may_brake() {
        // The rider has read it, and this is for whoever called.
        std::process::exit(1);
    }
    if is_broken {
        anyhow::bail!("not all of the report was written");
    }
    Ok(())
}

/// Prints lines. That a terminal is gone counts only in [`finish`].
pub fn say(lines: &[impl AsRef<str>]) {
    let end = if RAW.load(Ordering::Relaxed) {
        "\r\n"
    } else {
        "\n"
    };
    let text: String = lines
        .iter()
        .map(|line| format!("{}{end}", text::printable(line.as_ref())))
        .collect();
    BROKEN.fetch_or(print(&text).is_err(), Ordering::Relaxed);
}

/// Prints the start of a line that the rider finishes.
fn prompt(text: &str) {
    let _ = print(&format!("{text} "));
}

#[cfg(not(test))]
fn print(text: &str) -> io::Result<()> {
    use io::Write;

    let mut out = stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

#[cfg(test)]
thread_local! {
    /// What a test has shown so far.
    pub static SHOWN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(test)]
fn print(text: &str) -> io::Result<()> {
    SHOWN.with_borrow_mut(|own| own.push_str(text));
    Ok(())
}

/// Every key counts at once for as long as this lives.
pub struct Raw(());

impl Raw {
    /// `None` when nobody types: input comes from a file or a pipe.
    pub fn start(input: &Input) -> Option<Self> {
        if !input.is_terminal() {
            return None;
        }
        terminal::enable_raw_mode().ok()?;
        RAW.store(true, Ordering::Relaxed);
        Some(Self(()))
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        end_raw();
    }
}

fn end_raw() {
    if RAW.swap(false, Ordering::Relaxed) {
        let _ = terminal::disable_raw_mode();
    }
}

/// What is typed. One thread reads it, and only when asked to: on Windows a
/// read keeps the mode it began with.
pub struct Input {
    ask: sync_mpsc::Sender<()>,
    typed: mpsc::UnboundedReceiver<Vec<u8>>,
    asked: bool,
    bytes: VecDeque<u8>,
    ended: bool,
    is_terminal: bool,
}

impl Input {
    pub fn new() -> Self {
        let (ask, asked) = sync_mpsc::channel();
        let (type_, typed) = mpsc::unbounded_channel();
        thread::spawn(move || {
            while asked.recv().is_ok() {
                let mut bytes = vec![0; 256];
                let count = stdin().read(&mut bytes).unwrap_or(0);
                bytes.truncate(count);
                if type_.send(bytes).is_err() {
                    return;
                }
            }
        });
        Self {
            ask,
            typed,
            asked: false,
            bytes: VecDeque::new(),
            ended: false,
            is_terminal: stdin().is_terminal(),
        }
    }

    /// Lines that are typed ahead, and then nothing more comes.
    #[cfg(test)]
    pub fn typed(lines: &str) -> Self {
        let (type_, typed) = mpsc::unbounded_channel();
        let _ = type_.send(lines.into());
        Self {
            ask: sync_mpsc::channel().0,
            typed,
            asked: true,
            bytes: VecDeque::new(),
            ended: false,
            is_terminal: false,
        }
    }

    /// Whether it was one at the start. One that was closed is none any more.
    pub fn is_terminal(&self) -> bool {
        self.is_terminal
    }

    /// The next byte, or `None` once there are no more. Can be dropped and
    /// called again without a loss.
    async fn byte(&mut self) -> Option<u8> {
        while self.bytes.is_empty() && !self.ended {
            if !self.asked {
                self.asked = self.ask.send(()).is_ok();
            }
            let typed = self.typed.recv().await.unwrap_or_default();
            self.asked = false;
            self.ended = typed.is_empty();
            NO_MORE_KEYS.fetch_or(self.ended && self.is_terminal, Ordering::Relaxed);
            self.bytes.extend(typed);
        }
        self.bytes.pop_front()
    }

    /// Waits for any key, or for the end of the terminal, and returns whether
    /// it was a key. Never returns for input that nobody types.
    pub async fn any_key(&mut self) -> bool {
        if !self.is_terminal() {
            return std::future::pending().await;
        }
        let is_key = self.byte().await.is_some();
        // An arrow is one key and three bytes.
        self.bytes.clear();
        is_key
    }

    /// Asks for a key and returns what it types, in lower case; without a
    /// terminal, a line that is not empty.
    pub async fn key(&mut self, question: &str) -> Option<String> {
        prompt(question);
        let first = loop {
            match self.byte().await {
                None => {
                    say(&[""]);
                    return None;
                }
                // Ctrl-C, which is a key like others while every key counts.
                Some(0x03) => leave(),
                Some(b'\r' | b'\n') if !self.is_terminal() => {}
                Some(own) => break own,
            }
        };
        // A letter that is not ASCII is one key and more than one byte.
        let mut typed = vec![first];
        if self.is_terminal() {
            typed.extend(self.bytes.drain(..));
        } else {
            while let Some(own) = self.byte().await.filter(|own| *own != b'\n') {
                typed.push(own);
            }
        }
        say(&[""]);
        Some(String::from_utf8_lossy(&typed).to_lowercase())
    }

    /// Asks for a line.
    pub async fn line(&mut self, question: &str) -> Option<String> {
        prompt(question);
        let mut line = Vec::new();
        loop {
            match self.byte().await {
                Some(b'\n') => break,
                Some(own) => line.push(own),
                None if line.is_empty() => {
                    say(&[""]);
                    return None;
                }
                None => break,
            }
        }
        Some(String::from_utf8_lossy(&line).trim().to_string())
    }
}

/// Whether there is a letter in it that no keyboard with Latin letters types.
pub fn has_other_letters(typed: &str) -> bool {
    let is_latin = |own: char| {
        own.is_ascii() || matches!(own, 'ª' | 'º' | 'À'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
    };
    typed
        .chars()
        .any(|own| own.is_alphabetic() && !is_latin(own))
}

/// Draws the same lines again and again in one place. Without a terminal that
/// is wide and high enough it does nothing, and says so.
#[derive(Default)]
pub struct Canvas {
    drawn: Vec<String>,
}

impl Canvas {
    /// Whether the terminal has room for `lines` of 80 columns.
    pub fn fits(lines: usize) -> bool {
        let has_room = |(wide, high): (u16, u16)| wide >= 80 && usize::from(high) > lines + 1;
        stdout().is_terminal() && terminal::size().is_ok_and(has_room)
    }

    pub fn draw(&mut self, lines: Vec<String>) {
        if lines == self.drawn {
            return;
        }
        self.clear();
        say(&lines);
        self.drawn = lines;
    }

    /// Takes away what it has drawn.
    pub fn clear(&mut self) {
        let above = u16::try_from(self.drawn.len()).unwrap_or(0);
        if above > 0 {
            let mut out = stdout().lock();
            let _ = out
                .queue(MoveToPreviousLine(above))
                .and_then(|out| out.queue(Clear(ClearType::FromCursorDown)))
                .map(|_| ());
        }
        self.drawn.clear();
    }
}

/// Watches for what ends a program: Ctrl-C outside of a check, a closed
/// terminal, a logout, a shutdown.
#[derive(Clone, Default)]
pub struct Signals {
    /// The check that has to be ended first.
    riding: Arc<Mutex<Option<Stopper>>>,
    ended: Arc<AtomicBool>,
}

impl Signals {
    /// Watches on a thread of its own: it has to work whatever the rest does.
    pub fn watch() -> std::io::Result<Self> {
        let own = Self::default();
        let watched = own.clone();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        thread::spawn(move || {
            runtime.block_on(async {
                let Ok(mut signals) = signals::Signals::new() else {
                    return;
                };
                loop {
                    signals.next().await;
                    watched.ended.store(true, Ordering::Relaxed);
                    match &*watched.lock() {
                        Some(stopper) => stopper.stop(),
                        None => leave(),
                    }
                }
            });
        });
        Ok(own)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Stopper>> {
        self.riding.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// From now on a signal ends this check, and the program after it.
    pub fn riding(&self, stopper: Stopper) {
        *self.lock() = Some(stopper);
        if self.has_ended() {
            // It came just before.
            if let Some(stopper) = &*self.lock() {
                stopper.stop();
            }
        }
    }

    /// The trainer is free: a signal ends the program again, and one that came
    /// during the check ends it now.
    pub fn is_over(&self) {
        *self.lock() = None;
    }

    pub fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_of_another_keyboard_are_known() {
        // The key of "y" on a Russian and on a Greek keyboard.
        for own in ["н", "Н", "υ", "yн", "が", "ｙ"] {
            assert!(has_other_letters(own), "{own}");
        }
        for own in [
            "y", "x", "7", "?", "", "\u{1b}[A", "é", "ß", "ł", "\u{fffd}",
        ] {
            assert!(!has_other_letters(own), "{own}");
        }
    }

    #[test]
    fn a_signal_after_a_check_does_not_hide_that_the_trainer_may_brake() {
        for (let_go, own) in [
            (LetGo::NothingAsked, 130),
            (LetGo::NotConfirmed, 1),
            // That check was another one.
            (LetGo::NothingAsked, 1),
            (LetGo::Confirmed(std::time::Duration::ZERO), 130),
        ] {
            was_left(let_go);
            assert_eq!(code(), own, "{let_go:?}");
        }
    }
}
