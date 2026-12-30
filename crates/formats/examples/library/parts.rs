//! What a table row is made of: a warm-up, a main set written in parts, and
//! a cool-down that fills the workout to its length.
//!
//! Every power is a whole percent of FTP and every length a whole number
//! of seconds; `M` is a minute, so `Hold(12 * M, 95)` reads as 12 minutes
//! at 95 %.

use takeapull_core::workout::{Category, Shape};

use super::zwo::{El, Spec};

/// A minute, in seconds.
pub const M: u32 = 60;

/// Cadence of a spin-up in the warm-up, in rpm.
const SPIN_RPM: u32 = 105;

/// Where every cool-down ends, in percent of FTP.
const COOL_END: u32 = 45;

/// Shortest and longest cool-down, in seconds.
const COOL_S: (u32, u32) = (4 * M, 15 * M);

/// A calm warm-up: at most 75 % of FTP, but for openers.
#[derive(Debug, Clone, Copy)]
pub enum Warm {
    /// One ramp over `min` minutes.
    Ramp { min: u32, from: u32, to: u32 },
    /// Levels: minutes at a power, each.
    Steps(&'static [(u32, u32)]),
    /// A ramp, then `n` spin-ups of 30 s at the ramp's top at
    /// [`SPIN_RPM`], each followed by 90 s at that power: `min` minutes in
    /// all.
    Spins {
        min: u32,
        from: u32,
        to: u32,
        n: u32,
    },
    /// A ramp, then `n` openers of `s` seconds at `pct`, each followed by
    /// easy riding at the ramp's top to make 2 minutes: `min` minutes in
    /// all. Openers stay short and moderate: at most 30 s and 110 %.
    Openers {
        min: u32,
        from: u32,
        to: u32,
        n: u32,
        s: u32,
        pct: u32,
    },
}

pub const fn ramp(min: u32, from: u32, to: u32) -> Warm {
    Warm::Ramp { min, from, to }
}

pub const fn steps(levels: &'static [(u32, u32)]) -> Warm {
    Warm::Steps(levels)
}

pub const fn spins(min: u32, from: u32, to: u32, n: u32) -> Warm {
    Warm::Spins { min, from, to, n }
}

pub const fn openers(min: u32, from: u32, to: u32, n: u32, s: u32, pct: u32) -> Warm {
    Warm::Openers {
        min,
        from,
        to,
        n,
        s,
        pct,
    }
}

impl Warm {
    fn elements(self) -> Vec<El> {
        let level = |s, pct, rpm| El::Warm {
            s,
            from: pct,
            to: pct,
            rpm,
        };
        let ramp = |s, from, to| El::Warm {
            s,
            from,
            to,
            rpm: None,
        };
        match self {
            Self::Ramp { min, from, to } => vec![ramp(min * M, from, to)],
            Self::Steps(levels) => levels
                .iter()
                .map(|&(min, pct)| level(min * M, pct, None))
                .collect(),
            Self::Spins { min, from, to, n } => {
                let mut out = vec![ramp(min * M - n * 120, from, to)];
                for _ in 0..n {
                    out.push(level(30, to, Some(SPIN_RPM)));
                    out.push(level(90, to, None));
                }
                out
            }
            Self::Openers {
                min,
                from,
                to,
                n,
                s,
                pct,
            } => {
                assert!(s <= 30 && pct <= 110, "openers are short and moderate");
                let mut out = vec![ramp(min * M - n * 120, from, to)];
                for _ in 0..n {
                    out.push(level(s, pct, None));
                    out.push(level(120 - s, to, None));
                }
                out
            }
        }
    }
}

/// A piece of a main set.
#[derive(Debug, Clone, Copy)]
pub enum Part {
    /// Steady riding: seconds, percent.
    Hold(u32, u32),
    /// Steady riding at a cadence: seconds, percent, rpm.
    Spin(u32, u32, u32),
    /// A ramp: seconds, from, to.
    Ramp(u32, u32, u32),
    /// A ramp at a cadence: seconds, from, to, rpm.
    RampSpin(u32, u32, u32, u32),
    /// A rest, below 55 % so that a reader takes it for one: seconds,
    /// percent.
    Rest(u32, u32),
    /// `n` passes of an effort and a recovery, read as work and recovery
    /// whatever their power: n, seconds on, percent on, seconds off,
    /// percent off.
    Reps(u32, u32, u32, u32, u32),
    /// `n` efforts with recoveries between them: as [`Part::Reps`] for all
    /// but the last, which has no recovery after it.
    Pulls(u32, u32, u32, u32, u32),
    /// The same parts `n` times over.
    Times(u32, &'static [Part]),
    /// `n` blocks of the same parts with a rest between them: n, parts,
    /// seconds of rest, percent of rest.
    Sets(u32, &'static [Part], u32, u32),
}

impl Part {
    fn expand(self, out: &mut Vec<El>) {
        match self {
            Self::Hold(s, pct) => out.push(El::Steady { s, pct, rpm: None }),
            Self::Spin(s, pct, rpm) => out.push(El::Steady {
                s,
                pct,
                rpm: Some(rpm),
            }),
            Self::Ramp(s, from, to) => out.push(El::Ramp {
                s,
                from,
                to,
                rpm: None,
            }),
            Self::RampSpin(s, from, to, rpm) => out.push(El::Ramp {
                s,
                from,
                to,
                rpm: Some(rpm),
            }),
            Self::Rest(s, pct) => {
                assert!(pct < 55, "a rest written on its own stays below 55 %");
                out.push(El::Steady { s, pct, rpm: None });
            }
            Self::Reps(n, on_s, on, off_s, off) => out.push(El::Reps {
                n,
                on_s,
                on,
                off_s,
                off,
            }),
            Self::Pulls(n, on_s, on, off_s, off) => {
                if n > 1 {
                    Self::Reps(n - 1, on_s, on, off_s, off).expand(out);
                }
                Self::Hold(on_s, on).expand(out);
            }
            Self::Times(n, parts) => {
                for _ in 0..n {
                    for part in parts {
                        part.expand(out);
                    }
                }
            }
            Self::Sets(n, parts, rest_s, rest_pct) => {
                for i in 0..n {
                    if i > 0 {
                        Self::Rest(rest_s, rest_pct).expand(out);
                    }
                    for part in parts {
                        part.expand(out);
                    }
                }
            }
        }
    }
}

/// One workout of a family's table.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    /// Length of the whole workout, in minutes.
    pub min: u32,
    /// The main set in short, such as `4 × 6`: the end of the name.
    pub structure: &'static str,
    pub warm: Warm,
    /// The power the cool-down starts from. Its length is what is left of
    /// the workout's minutes.
    pub cool: u32,
    pub main: &'static [Part],
    /// One sentence on what this workout is for.
    pub about: &'static str,
    /// A benchmark: plain, steady to pace, meant to be repeated.
    pub bench: bool,
}

pub const fn r(
    min: u32,
    structure: &'static str,
    warm: Warm,
    cool: u32,
    main: &'static [Part],
    about: &'static str,
) -> Row {
    Row {
        min,
        structure,
        warm,
        cool,
        main,
        about,
        bench: false,
    }
}

impl Row {
    /// The same row, marked as a benchmark.
    pub const fn bench(self) -> Self {
        Self {
            bench: true,
            ..self
        }
    }
}

/// A zone and a shape, and the table of its workouts.
#[derive(Debug, Clone, Copy)]
pub struct Family {
    pub zone: Category,
    pub shape: Shape,
    pub rows: &'static [Row],
}

impl Family {
    pub fn specs(&self) -> Vec<Spec> {
        self.rows.iter().map(|row| self.spec(row)).collect()
    }

    fn spec(&self, row: &Row) -> Spec {
        let mut elements = row.warm.elements();
        for part in row.main {
            part.expand(&mut elements);
        }
        let used: u32 = elements.iter().map(El::seconds).sum();
        let cool_s = (row.min * M).checked_sub(used).unwrap_or_else(|| {
            panic!(
                "{} {}: longer than {} min",
                row.structure, self.shape, row.min
            )
        });
        assert!(
            (COOL_S.0..=COOL_S.1).contains(&cool_s),
            "{:?} {} {}: a cool-down of {cool_s} s",
            self.zone,
            self.shape,
            row.structure
        );
        elements.push(El::Cool {
            s: cool_s,
            from: row.cool,
            to: COOL_END,
        });
        Spec {
            zone: self.zone,
            shape: self.shape,
            structure: row.structure.to_owned(),
            about: row.about,
            bench: row.bench,
            elements,
        }
    }
}
