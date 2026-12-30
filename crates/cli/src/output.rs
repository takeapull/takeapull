//! Report output: to stdout, and to a file as well when `--out` is given.
//! Progress messages go to stderr and are not part of the report.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::Duration;

use anyhow::Context;
use clap::Args;
use takeapull_core::text;
/// A line on stderr.
pub use takeapull_core::text::note;
use takeapull_ride::signals::{ENDED_FROM_OUTSIDE, SIGNAL_LATE};
use tokio::sync::oneshot;

/// The exit codes of the commands that have a trainer, for their help.
pub const EXIT_CODES: &str = "\
Exit code, the first of these that is true:
  1    the trainer did not confirm that it let go
  130  the terminal was closed or the system ended the program, also after Ctrl-C
  1    not all of the report was written, or something else went wrong
  0    an ordinary end, also by Ctrl-C while riding";

/// How long a program that was ended from outside still tries to print.
const LAST_PRINTS: Duration = Duration::from_millis(500);

#[derive(Args)]
pub struct OutputArgs {
    /// Print JSON lines instead of text.
    #[arg(long)]
    pub json: bool,
    /// Also save the report to FILE.
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,
}

pub struct Output {
    file: Option<BufWriter<File>>,
    stdout: bool,
}

impl Output {
    pub fn new(path: Option<&Path>) -> anyhow::Result<Self> {
        let file = path
            .map(|p| File::create(p).with_context(|| format!("cannot create {}", p.display())))
            .transpose()?
            .map(BufWriter::new);
        Ok(Self { file, stdout: true })
    }

    /// What fails gets no more lines; the other one does.
    pub fn line(&mut self, text: impl AsRef<str>) -> anyhow::Result<()> {
        let text = text::printable(text.as_ref());
        let mut done = Ok(());
        if self.stdout {
            done = writeln!(std::io::stdout().lock(), "{text}");
            self.stdout = done.is_ok();
        }
        if let Some(file) = &mut self.file
            && let Err(error) = writeln!(file, "{text}")
        {
            self.file = None;
            done = done.and(Err(error));
        }
        done.context("not all of the report was written")
    }

    pub fn json(&mut self, value: &serde_json::Value) -> anyhow::Result<()> {
        self.line(value.to_string())
    }

    pub fn finish(mut self) -> anyhow::Result<()> {
        if let Some(file) = &mut self.file {
            file.flush().context("not all of the report was written")?;
        }
        Ok(())
    }
}

enum Print {
    Line(String),
    Note(String),
}

/// The output of a command that has a trainer under load. A thread prints, so
/// no print fails or takes time there, whatever has become of the terminal:
/// what went wrong is told at the end.
pub struct RideOutput {
    prints: Sender<Print>,
    /// The first thing that went wrong, once all is printed.
    printed: oneshot::Receiver<anyhow::Result<()>>,
    is_gone: Arc<AtomicBool>,
}

impl RideOutput {
    pub fn new(mut out: Output) -> Self {
        let (prints, to_print) = channel();
        let (tell, printed) = oneshot::channel();
        let is_gone = Arc::<AtomicBool>::default();
        let gone = is_gone.clone();
        thread::spawn(move || {
            let mut done = Ok(());
            for print in to_print {
                match print {
                    Print::Note(text) => note(text),
                    Print::Line(text) => done = done.and(out.line(text)),
                }
                let is_left = done.is_ok() || out.stdout || out.file.is_some();
                gone.store(!is_left, Ordering::Relaxed);
            }
            let _ = tell.send(done.and(out.finish()));
        });
        Self {
            prints,
            printed,
            is_gone,
        }
    }

    pub fn line(&self, text: impl Into<String>) {
        let _ = self.prints.send(Print::Line(text.into()));
    }

    pub fn json(&self, value: &serde_json::Value) {
        self.line(value.to_string());
    }

    /// A progress message, in its place between the lines.
    pub fn note(&self, text: impl Into<String>) {
        let _ = self.prints.send(Print::Note(text.into()));
    }

    /// Nothing takes the lines any more.
    pub fn is_gone(&self) -> bool {
        self.is_gone.load(Ordering::Relaxed)
    }

    /// The end of the command and its exit code, once the trainer, the devices
    /// and the files are done: see [`EXIT_CODES`]. `released`: whether the
    /// trainer has let go. `from_outside`: once somebody outside asks for the
    /// end. `others`: what else went wrong.
    pub async fn exit(
        self,
        released: anyhow::Result<()>,
        from_outside: impl Future<Output = ()>,
        others: impl IntoIterator<Item = anyhow::Result<()>>,
    ) -> anyhow::Result<ExitCode> {
        drop(self.prints);
        let mut printed = self.printed;
        tokio::pin!(from_outside);
        let (printed, from_outside) = tokio::select! {
            biased;
            () = &mut from_outside => {
                // A terminal can hold it up for ever, and time is short.
                let printed = within(LAST_PRINTS, &mut printed).await;
                (printed.and_then(Result::ok).unwrap_or(Ok(())), true)
            }
            printed = &mut printed => {
                let printed = printed.context("the output failed")?;
                // A print fails before the signal comes.
                let late = if printed.is_err() { SIGNAL_LATE } else { Duration::ZERO };
                let is_asked = within(late, from_outside).await.is_some();
                (printed, is_asked)
            }
        };
        let others = others.into_iter().chain([printed]);
        let mut errors = others.filter_map(Result::err);
        let first = match released {
            Err(error) => Some(error),
            Ok(()) if from_outside => None,
            Ok(()) => errors.next(),
        };
        errors.for_each(|error| note(format!("Error: {error:#}")));
        match first {
            Some(error) => Err(error),
            None if from_outside => Ok(ExitCode::from(ENDED_FROM_OUTSIDE)),
            None => Ok(ExitCode::SUCCESS),
        }
    }
}

#[cfg(test)]
impl RideOutput {
    /// Output that goes nowhere.
    pub fn silent() -> Self {
        Self::new(Output {
            file: None,
            stdout: false,
        })
    }

    /// Output that nothing takes any more.
    pub fn broken() -> Self {
        let only_read = File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
        let own = Self::new(Output {
            file: Some(BufWriter::with_capacity(0, only_read)),
            stdout: false,
        });
        own.line("");
        while !own.is_gone() {
            thread::yield_now();
        }
        own
    }
}

/// Waits so long by the clock of the computer: that of a simulated ride goes
/// faster.
async fn within<T>(wait: Duration, what: impl Future<Output = T>) -> Option<T> {
    let (over, is_over) = oneshot::channel::<()>();
    thread::spawn(move || {
        thread::sleep(wait);
        drop(over);
    });
    let is_over = async {
        let _ = is_over.await;
        // The runtime looks for signals only when its tasks let it.
        tokio::task::yield_now().await;
    };
    tokio::select! {
        biased;
        own = what => Some(own),
        () = is_over => None,
    }
}

/// The answer of a command that has no report: a line on stdout.
///
/// Like all that is printed here it holds no control characters: names and
/// paths come from devices and files, and could be made to rule the terminal.
pub fn print_line(text: impl AsRef<str>) {
    println!("{}", text::printable(text.as_ref()));
}

/// Bytes as lowercase hex without separators.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lowercase_and_packed() {
        assert_eq!(hex(&[0x00, 0xAB, 0x10]), "00ab10");
        assert_eq!(hex(&[]), "");
    }

    /// When the signal comes, in ms after the end of the command.
    #[tokio::test]
    async fn the_trainer_goes_before_the_end_from_outside_and_that_before_the_output() {
        let trainer = || Err(anyhow::anyhow!("it may brake"));
        let signal = async |after: Option<u64>| match after {
            Some(0) => {}
            Some(ms) => {
                within(Duration::from_millis(ms), std::future::pending::<()>()).await;
            }
            None => std::future::pending().await,
        };
        for (out, released, comes, code) in [
            (RideOutput::silent(), Ok(()), None, Ok(ExitCode::SUCCESS)),
            (
                RideOutput::silent(),
                Ok(()),
                Some(0),
                Ok(ExitCode::from(130)),
            ),
            (
                RideOutput::silent(),
                trainer(),
                Some(0),
                Err("it may brake"),
            ),
            (
                RideOutput::broken(),
                Ok(()),
                Some(0),
                Ok(ExitCode::from(130)),
            ),
            (
                RideOutput::broken(),
                Ok(()),
                Some(100),
                Ok(ExitCode::from(130)),
            ),
            (RideOutput::broken(), trainer(), None, Err("it may brake")),
            (RideOutput::broken(), Ok(()), None, Err("not all of the")),
        ] {
            match (out.exit(released, signal(comes), []).await, code) {
                (Ok(own), Ok(code)) => assert_eq!(own, code),
                (Err(own), Err(text)) => assert!(own.to_string().contains(text), "{own}"),
                (own, code) => panic!("{own:?} instead of {code:?}"),
            }
        }
    }
}
