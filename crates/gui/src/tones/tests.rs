use super::{
    Cue, Cues,
    sound::{Tone, Wav},
};
use crate::{
    feed::{
        Command,
        script::{Script, workout},
    },
    scratch::Folder,
};
use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};

/// What is heard on a ride and in which second. `asks`: what the rider asks for, and when.
fn heard(workout: Workout, asks: &[(f64, Command)]) -> Vec<(u32, Cue)> {
    let mut script = Script::new(workout, Vec::new(), None, Vec::new());
    let (mut cues, mut heard, mut asks) = (Cues::default(), Vec::new(), asks.iter().peekable());
    for i in 0.. {
        let now = f64::from(i) / 30. + 0.01;
        while let Some((_, command)) = asks.next_if(|ask| ask.0 <= now) {
            script.command(*command, now);
        }
        let tick = script.at(now);
        heard.extend(
            cues.hear(tick.step.filter(|_| !tick.over), tick.paused)
                .map(|cue| (now as u32, cue)),
        );
        if tick.over {
            break;
        }
    }
    heard
}

/// Steps of so many seconds, in turn hard and easy.
fn steps(seconds: &[u32]) -> Workout {
    let mut own = Workout::new(Origin::UserCreated);
    for (i, seconds) in seconds.iter().enumerate() {
        let percent = [120., 50.][i % 2];
        let step = Step::steady(StepRole::Work, *seconds, TargetKind::PctFtp, percent);
        own.push(step);
    }
    own
}

/// The seconds of these.
fn of(heard: &[(u32, Cue)], cue: Cue) -> Vec<u32> {
    let own = heard.iter().filter(|own| own.1 == cue);
    own.map(|own| own.0).collect()
}

#[test]
fn the_last_three_seconds_of_a_step_and_the_next_one_are_heard() {
    let own = heard(steps(&[60, 30, 10]), &[]);
    let whole = |at: u32| {
        let ticks = (1..=3).rev().map(move |left| (at - left, Cue::Tick));
        [(at - 4, Cue::Soon)]
            .into_iter()
            .chain(ticks)
            .chain([(at, Cue::Change)])
    };
    assert_eq!(
        own,
        [60, 90, 100]
            .into_iter()
            .flat_map(whole)
            .collect::<Vec<_>>()
    );
    // two powers in turn that differ are steps, and the end of the ride is heard as every other
    let own = heard(workout("vo-switch-75-4x9x40-20").unwrap(), &[]);
    let (ticks, changes) = (of(&own, Cue::Tick), of(&own, Cue::Change));
    assert_eq!(ticks.len(), 3 * changes.len());
    assert!(changes.len() > 72 && changes.last() == Some(&4500));
}

#[test]
fn a_short_step_has_only_its_change() {
    let own = heard(steps(&[30, 9, 3, 1, 12]), &[]);
    assert_eq!(of(&own, Cue::Change), [30, 39, 42, 43, 55]);
    assert_eq!(of(&own, Cue::Tick), [27, 28, 29, 52, 53, 54]);
}

#[test]
fn a_pause_is_silent_and_nothing_is_heard_twice() {
    let pause = |at| (at, Command::TogglePause);
    // from the tick at 28 on for ten seconds
    let own = heard(steps(&[30, 30]), &[pause(28.4), pause(38.4)]);
    assert_eq!(of(&own, Cue::Tick)[..2], [27, 28]);
    let silent = own.iter().all(|own| !(29..38).contains(&own.0));
    assert!(silent, "{own:?}");
    assert_eq!(of(&own, Cue::Tick).len(), 6);
    assert_eq!(of(&own, Cue::Change).len(), 2);
}

#[test]
fn a_step_that_is_skipped_has_only_the_tone_of_the_next_one() {
    let skip = |at| (at, Command::SkipStep);
    let own = heard(steps(&[30, 30, 30]), &[skip(12.)]);
    assert_eq!(own[0], (12, Cue::Change));
    assert_eq!(own[1], (38, Cue::Soon));
    // two of them on a pause: the one that begins is heard when the ride goes on
    let pause = |at| (at, Command::TogglePause);
    let own = heard(
        steps(&[30, 30, 30]),
        &[pause(12.), skip(14.), skip(15.), pause(20.)],
    );
    assert_eq!(of(&own, Cue::Change).len(), 2);
    assert!((20..=21).contains(&own[0].0), "{own:?}");
    // and the last one to the end
    let own = heard(steps(&[30]), &[skip(12.)]);
    assert_eq!(own, [(12, Cue::Change)]);
}

#[test]
fn a_tone_is_soft_and_quiet_and_as_long_as_it_should_be() {
    for rate in [44_100, 48_000, 96_000] {
        for (tone, length, loudest) in [(Tone::Tick, 0.05, 0.16), (Tone::Change, 0.12, 0.25)] {
            let own = tone.samples(rate);
            assert!((own.len() as f32 / rate as f32 - length).abs() < 1e-3);
            let most = own.iter().fold(0_f32, |a, b| a.max(b.abs()));
            assert!((most - loudest).abs() < 1e-4);
            // it begins and ends with nothing, and the first and the last thousandth of a second are hardly there
            let part = rate as usize / 1000;
            let of = |own: &[f32]| own.iter().fold(0_f32, |a, b| a.max(b.abs())) / most;
            assert!(own[0] == 0. && own[own.len() - 1].abs() < 1e-6);
            assert!(of(&own[..part / 2]) < 0.1 && of(&own[own.len() - part..]) < 0.01);
        }
    }
    // the pitch, from how often it goes up through nothing
    let pitch = |tone: Tone| {
        let own = tone.samples(48_000);
        let ups: Vec<_> = (1..own.len())
            .filter(|&i| own[i - 1] <= 0. && own[i] > 0.)
            .collect();
        48_000. * (ups.len() - 1) as f32 / (ups[ups.len() - 1] - ups[0]) as f32
    };
    let [tick, change] = Tone::BOTH.map(pitch);
    assert!((change / tick - 1.5).abs() < 0.02, "{tick} {change}");
}

#[test]
fn a_sound_file_has_its_tones_where_they_were() {
    let folder = Folder::new("tones");
    let file = folder.join("tones.wav");
    let mut wav = Wav::new(&file).unwrap();
    wav.play(0.5, Tone::Tick).unwrap();
    wav.play(1., Tone::Change).unwrap();
    // one that comes too soon waits
    wav.play(1.05, Tone::Tick).unwrap();
    wav.close(2.).unwrap();
    let own = std::fs::read(&file).unwrap();
    let number = |at: usize| u32::from_le_bytes(own[at..at + 4].try_into().unwrap());
    assert_eq!((&own[..4], &own[8..16]), (&b"RIFF"[..], &b"WAVEfmt "[..]));
    assert_eq!((number(4), number(24)), (own.len() as u32 - 8, 48_000));
    assert_eq!((number(40), own.len()), (4 * 48_000, 44 + 4 * 48_000));
    let samples: Vec<_> = own[44..]
        .as_chunks()
        .0
        .iter()
        .map(|own| i16::from_le_bytes(*own))
        .collect();
    let loud = |from: f32, to: f32| {
        let [from, to] = [from, to].map(|second| (second * 48_000.) as usize);
        samples[from..to].iter().any(|own| own.abs() > 300)
    };
    assert!(!loud(0., 0.5) && loud(0.5, 0.55) && !loud(0.56, 1.));
    assert!(loud(1., 1.1) && loud(1.13, 1.16) && !loud(1.18, 2.));
}
