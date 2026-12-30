//! The two tones, and a file with them. Each is a sine with a little of its second harmonic that comes and goes softly: dry,
//! and nothing in it that could click.
use anyhow::{Context, Result};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
};

/// How much of the second harmonic there is.
const HARMONIC: f32 = 0.2;
/// Seconds until a tone is at its loudest.
const RISES: f32 = 0.004;
/// How fast it fades after that. With more it is a knock, with less an organ.
const FADES: f32 = 2.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Another second of the step is over.
    Tick,
    /// A fifth higher, longer and a little louder: here is the next step.
    Change,
}

impl Tone {
    pub const BOTH: [Self; 2] = [Self::Tick, Self::Change];

    /// Hertz, seconds, and its loudest moment as a share of what the output can do. How loud that is, the volume of the
    /// system says.
    const fn form(self) -> (f32, f32, f32) {
        match self {
            Self::Tick => (660., 0.05, 0.16),
            Self::Change => (990., 0.12, 0.25),
        }
    }

    /// The tone for an output that takes so many numbers a second.
    pub fn samples(self, rate: u32) -> Vec<f32> {
        let (pitch, length, loudest) = self.form();
        let rate = rate as f32;
        let samples = (0..=(length * rate) as u32).map(|i| {
            let second = i as f32 / rate;
            let turn = TAU * pitch * second;
            let rises = (FRAC_PI_2 * (second / RISES).min(1.)).sin().powi(2);
            let gone = ((second - RISES) / (length - RISES)).clamp(0., 1.);
            let fades = (-FADES * gone).exp() * (FRAC_PI_2 * gone).cos().powi(2);
            (turn.sin() + HARMONIC * (2. * turn).sin()) * rises * fades
        });
        let mut samples: Vec<_> = samples.collect();
        let most = samples
            .iter()
            .fold(f32::MIN_POSITIVE, |a, b| a.max(b.abs()));
        samples.iter_mut().for_each(|own| *own *= loudest / most);
        samples
    }
}

/// A sound file (WAV, one channel of 16 bits) that is written from its beginning to its end.
pub struct Wav {
    file: BufWriter<File>,
    /// How many samples there are.
    count: u32,
}

impl Wav {
    /// Samples a second.
    pub const RATE: u32 = 48_000;
    const HEADER: u32 = 44;

    pub fn new(file: &Path) -> Result<Self> {
        let open =
            File::create(file).with_context(|| format!("cannot write {}", file.display()))?;
        let mut file = BufWriter::new(open);
        // how long it is stands before the sound, and is not known yet
        file.write_all(&[0; Self::HEADER as usize])?;
        Ok(Self { file, count: 0 })
    }

    /// Nothing up to this second.
    fn silence(&mut self, until: f64) -> Result<()> {
        let until = (until * f64::from(Self::RATE)).round() as u32;
        while self.count < until {
            self.write(0.)?;
        }
        Ok(())
    }

    fn write(&mut self, sample: f32) -> Result<()> {
        let sample = (sample * f32::from(i16::MAX)).round() as i16;
        self.count += 1;
        Ok(self.file.write_all(&sample.to_le_bytes())?)
    }

    /// A tone at this second, or after the one before if that is still there.
    pub fn play(&mut self, second: f64, tone: Tone) -> Result<()> {
        self.silence(second)?;
        let samples = tone.samples(Self::RATE);
        samples.into_iter().try_for_each(|own| self.write(own))
    }

    /// The file ends at this second.
    pub fn close(mut self, second: f64) -> Result<()> {
        self.silence(second)?;
        let bytes = 2 * self.count;
        let mut header = Vec::with_capacity(Self::HEADER as usize);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(Self::HEADER - 8 + bytes).to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16_u32.to_le_bytes());
        // plain numbers, one channel
        header.extend_from_slice(&[1, 0, 1, 0]);
        header.extend_from_slice(&Self::RATE.to_le_bytes());
        header.extend_from_slice(&(2 * Self::RATE).to_le_bytes());
        // two bytes a moment, 16 bits a sample
        header.extend_from_slice(&[2, 0, 16, 0]);
        header.extend_from_slice(b"data");
        header.extend_from_slice(&bytes.to_le_bytes());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)?;
        Ok(self.file.flush()?)
    }
}
