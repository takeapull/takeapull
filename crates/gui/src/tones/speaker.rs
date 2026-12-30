//! The way to the loudspeaker. It is open only around the tones, because an open one costs something all the time, and it
//! has a thread of its own, because opening it takes longer than a picture may.
use super::{Cue, sound::Tone};
use crate::feed::live::Notes;
use anyhow::{Context, Result, bail};
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use takeapull_core::text;

/// So long after the last cue it is closed. It is longer than the time from [`Cue::Soon`] to the tone, so what is opened for
/// a tone is still open when that comes.
const LINGERS: Duration = Duration::from_millis(4500);
/// A tone that is later than this says something wrong, and is left out.
const LATE: Duration = Duration::from_millis(500);
/// Cues come a little early or late, those of a script with its pictures, and a beat that limps is heard at once. So a tone waits for as long
/// as a picture may be late, and one that comes a second after another is played exactly a second after it.
const STEADIES: Duration = Duration::from_millis(40);
const BEAT: Duration = Duration::from_secs(1);
/// More channels than these belong to more than one pair of ears.
const EARS: usize = 2;

pub struct Speaker(Sender<(Cue, Instant)>);

impl Speaker {
    /// `notes`: where it is written down that nothing can be heard. The screen says nothing of it.
    pub fn new(notes: Notes) -> Self {
        let (tells, told) = mpsc::channel();
        let mut complained = false;
        let open = move || {
            open().inspect_err(|error| {
                if !std::mem::replace(&mut complained, true) {
                    text::note(format!("The step tones cannot be heard: {error:#}"));
                    notes.say("tone", "the step tones cannot be heard".into());
                }
            })
        };
        thread::spawn(move || serve(&told, LINGERS, open));
        Self(tells)
    }

    /// Never waits, and never fails: without a loudspeaker there is silence.
    pub fn hear(&self, cue: Cue) {
        let _ = self.0.send((cue, Instant::now()));
    }
}

/// Plays a tone. It says no if that is no longer possible, because the headphones are gone, for example.
type Plays = Box<dyn Fn(Tone) -> bool>;

/// When a tone is played that was asked for `at` this moment, after one that was played at `before`.
fn due(before: Option<Instant>, at: Instant) -> Instant {
    let beat = before.map(|own| own + BEAT);
    let near = beat.filter(|own| (at..=at + 2 * STEADIES).contains(own));
    near.unwrap_or(at + STEADIES)
}

/// Opens the output when something is to be heard soon, plays, and closes it again.
fn serve(
    told: &Receiver<(Cue, Instant)>,
    lingers: Duration,
    mut open: impl FnMut() -> Result<Plays>,
) {
    let mut plays: Option<Plays> = None;
    let mut before = None;
    loop {
        let wait = if plays.is_some() {
            told.recv_timeout(lingers)
        } else {
            told.recv().map_err(RecvTimeoutError::from)
        };
        let (cue, at) = match wait {
            Ok(cue) => cue,
            Err(RecvTimeoutError::Timeout) => {
                plays = None;
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // once more if the one that is open does not work any longer
        for _ in 0..2 {
            if plays.is_none() {
                plays = open().ok();
            }
            let tone = cue.tone().filter(|_| at.elapsed() < LATE);
            let (Some(own), Some(tone)) = (&plays, tone) else {
                break;
            };
            let due = due(before, at);
            thread::sleep(due.saturating_duration_since(Instant::now()));
            if own(tone) {
                before = Some(due);
                break;
            }
            plays = None;
        }
    }
}

/// Opens the output that the system uses now.
fn open() -> Result<Plays> {
    let device = cpal::default_host().default_output_device();
    let device = device.context("there is no output")?;
    let config = device.default_output_config()?;
    let rate = config.sample_rate();
    let tones = Tone::BOTH.map(|tone| Arc::<[f32]>::from(tone.samples(rate)));
    let (gives, takes) = mpsc::channel();
    let gone = Arc::new(AtomicBool::new(false));
    let source = Source { takes, now: None };
    let build = match config.sample_format() {
        SampleFormat::F32 => stream::<f32>,
        SampleFormat::I32 => stream::<i32>,
        SampleFormat::I16 => stream::<i16>,
        other => bail!("the output wants {other}"),
    };
    let stream = build(&device, config.into(), source, gone.clone())?;
    stream.play()?;
    Ok(Box::new(move |tone| {
        // it is heard as long as this is there
        let _ = &stream;
        !gone.load(Ordering::Relaxed) && gives.send(tones[tone as usize].clone()).is_ok()
    }))
}

fn stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    mut source: Source,
    gone: Arc<AtomicBool>,
) -> Result<Stream> {
    let channels = usize::from(config.channels.max(1));
    let fill = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        for moment in data.chunks_mut(channels) {
            let sample = T::from_sample(source.next());
            for (channel, own) in moment.iter_mut().enumerate() {
                *own = if channel < EARS {
                    sample
                } else {
                    T::from_sample(0.)
                };
            }
        }
    };
    let fails = move |error: cpal::Error| {
        use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
        // it goes on after these
        if !matches!(error.kind(), DeviceChanged | RealtimeDenied | Xrun) {
            gone.store(true, Ordering::Relaxed);
        }
    };
    Ok(device.build_output_stream(config, fill, fails, None)?)
}

/// The tones one after the other, each to its end, and silence between them.
struct Source {
    takes: Receiver<Arc<[f32]>>,
    /// The one that is heard now, and how much of it has been.
    now: Option<(Arc<[f32]>, usize)>,
}

impl Source {
    fn next(&mut self) -> f32 {
        if self.now.as_ref().is_none_or(|(tone, at)| *at >= tone.len()) {
            self.now = self.takes.try_recv().ok().map(|tone| (tone, 0));
        }
        let Some((tone, at)) = &mut self.now else {
            return 0.;
        };
        *at += 1;
        tone.get(*at - 1).copied().unwrap_or(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc, sync::Mutex};

    #[test]
    fn the_output_is_open_only_around_the_tones() {
        type Later = Arc<Mutex<Option<Sender<(Cue, Instant)>>>>;
        struct Closes(Rc<RefCell<Vec<String>>>, Later);
        impl Drop for Closes {
            fn drop(&mut self) {
                self.0.borrow_mut().push("closed".into());
                // The rest is asked for as soon as it is closed for the first time, however long that takes.
                if let Some(tells) = self.1.lock().unwrap().take() {
                    tells.send((Cue::Change, Instant::now())).unwrap();
                    // much too late
                    let before = Instant::now().checked_sub(2 * LATE).unwrap();
                    tells.send((Cue::Tick, before)).unwrap();
                }
            }
        }
        let log = Rc::new(RefCell::new(Vec::new()));
        let (tells, told) = mpsc::channel();
        for cue in [Cue::Change, Cue::Soon, Cue::Tick, Cue::Change] {
            tells.send((cue, Instant::now())).unwrap();
        }
        let later = Arc::new(Mutex::new(Some(tells)));
        // If it is never closed, this ends all the same, and fails.
        let own = later.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(30));
            own.lock().unwrap().take();
        });
        let mut opened = 0;
        let mut open = || -> Result<Plays> {
            opened += 1;
            // there is none at first, and later the headphones are taken off once
            anyhow::ensure!(opened > 1, "none");
            let (closes, last) = (Closes(log.clone(), later.clone()), opened == 3);
            log.borrow_mut().push(format!("opened {opened}"));
            Ok(Box::new(move |tone| {
                if !last {
                    closes.0.borrow_mut().push(format!("{tone:?}"));
                }
                !last
            }))
        };
        serve(&told, Duration::from_millis(80), &mut open);
        let own = log.borrow().join(", ");
        assert_eq!(
            own,
            "opened 2, Tick, Change, closed, opened 3, closed, opened 4, Change, closed"
        );
    }

    #[test]
    fn a_beat_is_even_although_the_pictures_are_not() {
        let begins = Instant::now();
        let mut before = None;
        // the last two are long after them
        let asked = [0, 1033, 1998, 3012, 9000, 9500];
        let played = asked.map(|ms| {
            let own = due(before, begins + Duration::from_millis(ms));
            before = Some(own);
            (own - begins).as_millis()
        });
        assert_eq!(played, [40, 1040, 2040, 3040, 9040, 9540]);
    }

    #[test]
    fn tones_come_one_after_the_other_and_whole() {
        let (gives, takes) = mpsc::channel();
        let mut source = Source { takes, now: None };
        let mut next = |count: usize| (0..count).map(|_| source.next()).collect::<Vec<_>>();
        assert_eq!(next(2), [0., 0.]);
        gives.send(Arc::from([1., 2.])).unwrap();
        gives.send(Arc::from([3.])).unwrap();
        assert_eq!(next(5), [1., 2., 3., 0., 0.]);
    }

    #[test]
    #[ignore = "opens the output of this computer, and plays nothing"]
    fn it_is_open_before_the_first_tick() {
        for _ in 0..3 {
            let begins = Instant::now();
            let own = open().unwrap();
            let opened = begins.elapsed();
            thread::sleep(Duration::from_secs(1));
            drop(own);
            println!("opened in {opened:?}");
            assert!(opened < Duration::from_secs(1));
        }
    }
}
