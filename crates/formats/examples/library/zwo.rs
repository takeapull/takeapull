//! What the generator writes: `.zwo` elements in whole percent of FTP and
//! whole seconds, and the file around them.

use std::fmt::Write as _;

use takeapull_core::workout::{Category, Shape};

/// One element of a `.zwo` workout. Powers are whole percent of FTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum El {
    /// Part of the warm-up: a ramp, or a level when `from == to`.
    Warm {
        s: u32,
        from: u32,
        to: u32,
        rpm: Option<u32>,
    },
    /// Part of the cool-down: a ramp down, or a level.
    Cool { s: u32, from: u32, to: u32 },
    /// Steady riding. Below 55 % a reader takes it for a rest.
    Steady { s: u32, pct: u32, rpm: Option<u32> },
    /// A ramp in the main set.
    Ramp {
        s: u32,
        from: u32,
        to: u32,
        rpm: Option<u32>,
    },
    /// `n` passes of an effort and a rest, read as work and recovery
    /// whatever their power.
    Reps {
        n: u32,
        on_s: u32,
        on: u32,
        off_s: u32,
        off: u32,
    },
}

impl El {
    /// Seconds the element lasts.
    pub fn seconds(&self) -> u32 {
        match *self {
            Self::Warm { s, .. }
            | Self::Cool { s, .. }
            | Self::Steady { s, .. }
            | Self::Ramp { s, .. } => s,
            Self::Reps { n, on_s, off_s, .. } => n * (on_s + off_s),
        }
    }

    fn write(&self, out: &mut String) {
        let cadence = |rpm: Option<u32>| rpm.map_or(String::new(), |r| format!(" Cadence=\"{r}\""));
        let _ = match *self {
            Self::Warm { s, from, to, rpm } => writeln!(
                out,
                "        <Warmup Duration=\"{s}\" PowerLow=\"{}\" PowerHigh=\"{}\"{}/>",
                share(from),
                share(to),
                cadence(rpm)
            ),
            // The higher value in `PowerLow`: a cool-down runs from it down
            // to `PowerHigh`.
            Self::Cool { s, from, to } => writeln!(
                out,
                "        <Cooldown Duration=\"{s}\" PowerLow=\"{}\" PowerHigh=\"{}\"/>",
                share(from),
                share(to)
            ),
            Self::Steady { s, pct, rpm } => writeln!(
                out,
                "        <SteadyState Duration=\"{s}\" Power=\"{}\"{}/>",
                share(pct),
                cadence(rpm)
            ),
            Self::Ramp { s, from, to, rpm } => writeln!(
                out,
                "        <Ramp Duration=\"{s}\" PowerLow=\"{}\" PowerHigh=\"{}\"{}/>",
                share(from),
                share(to),
                cadence(rpm)
            ),
            Self::Reps {
                n,
                on_s,
                on,
                off_s,
                off,
            } => writeln!(
                out,
                "        <IntervalsT Repeat=\"{n}\" OnDuration=\"{on_s}\" OnPower=\"{}\" \
                 OffDuration=\"{off_s}\" OffPower=\"{}\"/>",
                share(on),
                share(off)
            ),
        };
    }
}

/// Whole percent as the fraction a `.zwo` file holds: 95 is `0.95`.
fn share(pct: u32) -> String {
    format!("{}.{:02}", pct / 100, pct % 100)
}

/// A generated workout before it is written.
#[derive(Debug, Clone)]
pub struct Spec {
    pub zone: Category,
    pub shape: Shape,
    /// The main set in short, such as `4 × 6`.
    pub structure: String,
    /// One sentence on what the workout is for.
    pub about: &'static str,
    /// A benchmark, meant to be repeated: written as the tag
    /// [`BENCHMARK_TAG`].
    pub bench: bool,
    pub elements: Vec<El>,
}

pub use takeapull_formats::zwo::BENCHMARK_TAG;

/// A generated workout: its key and the text of its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    pub key: String,
    pub name: String,
    pub text: String,
}

/// The word for a zone in a workout's name.
pub fn zone_word(zone: Category) -> &'static str {
    match zone {
        Category::Recovery => "Recovery",
        Category::Endurance => "Endurance",
        Category::Tempo => "Tempo",
        Category::SweetSpot => "Sweet Spot",
        Category::Threshold => "Threshold",
        Category::Vo2max => "VO2 Max",
        Category::Anaerobic => "Anaerobic",
        Category::Sprint => "Sprint",
        other => panic!("no library zone {other}"),
    }
}

/// The word for a shape in a workout's name: `Delta`.
pub fn shape_word(shape: Shape) -> String {
    let word = shape.as_str();
    format!("{}{}", word[..1].to_ascii_uppercase(), &word[1..])
}

/// The structure as a key spells it: lower case, `x` for ` × `, and one
/// `-` for every run of other characters but letters and digits.
pub fn slug(structure: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in structure.replace(" × ", "x").chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl Spec {
    pub fn seconds(&self) -> u32 {
        self.elements.iter().map(El::seconds).sum()
    }

    pub fn key(&self) -> String {
        format!(
            "{}-{}-{}-{}",
            self.zone
                .code()
                .expect("a training zone")
                .to_ascii_lowercase(),
            self.shape.as_str(),
            self.seconds() / 60,
            slug(&self.structure)
        )
    }

    pub fn name(&self) -> String {
        format!(
            "{} {} {}",
            zone_word(self.zone),
            shape_word(self.shape),
            self.structure
        )
    }

    pub fn generate(&self) -> Generated {
        let mut text = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!-- Take a Pull open-library workout, made by crates/formats/examples/library. \
             Released under CC0 1.0 Universal: https://creativecommons.org/publicdomain/zero/1.0/ -->\n\
             <workout_file>\n    <author>Take a Pull contributors</author>\n",
        );
        let _ = writeln!(text, "    <name>{}</name>", escape(&self.name()));
        let _ = writeln!(
            text,
            "    <description>{}</description>",
            escape(self.about)
        );
        text.push_str("    <sportType>bike</sportType>\n");
        let _ = writeln!(text, "    <category>{}</category>", self.zone.as_str());
        if self.bench {
            let _ = writeln!(text, "    <tags><tag name=\"{BENCHMARK_TAG}\"/></tags>");
        }
        text.push_str("    <workout>\n");
        for element in &self.elements {
            element.write(&mut text);
        }
        text.push_str("    </workout>\n</workout_file>\n");
        Generated {
            key: self.key(),
            name: self.name(),
            text,
        }
    }
}
