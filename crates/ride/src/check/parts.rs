//! What each of the six parts of a check has shown of the trainer, beside the
//! verdict.
//!
//! The two never contradict each other. A trainer that works has done all of
//! them but perhaps the fifth, which the verdict leaves out: in a ride the app
//! asks for the load again after a stop. A check that was not finished blames the
//! trainer for no target. Whether it lets go at the end is none of the parts: one
//! that keeps its load can have done all six and still not work.

use takeapull_core::device::Refusal;

use super::judge::{Holder, holder};
use super::plan::BORDERS;
use super::{AfterStop, Findings, Halt, JUDGED, LetGo, PARTS, Relinked, Ridden, Target};
use crate::steps::band_w;

/// What a part of the ride has shown of the trainer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showed {
    /// It did what was asked. It did not in any other case.
    Done,
    /// No power came, the load was far from what was asked, or the trainer was
    /// not found again.
    NotDone,
    /// The load was far over what was asked, and the check ended there: under
    /// any target, those of the last two parts included.
    TooHard,
    /// The load went with the legs.
    AsLegsDo,
    /// Nothing was on the brake any more after the stop.
    StayedOff,
    /// It was found again, and took no orders.
    NoControl,
    /// It said nothing to what was asked of it, and the check ended there.
    NoAnswer,
    /// It said no to it, and the check ended there.
    Refused,
    /// It was ridden, and nobody can say.
    NotClear,
    /// The check did not come so far, or the trainer takes no targets at all.
    NotTried,
}

impl Showed {
    /// All of them, for whoever has a word for each.
    pub const ALL: [Self; 10] = [
        Self::Done,
        Self::NotDone,
        Self::TooHard,
        Self::AsLegsDo,
        Self::StayedOff,
        Self::NoControl,
        Self::NoAnswer,
        Self::Refused,
        Self::NotClear,
        Self::NotTried,
    ];

    /// It is a word against the trainer.
    fn is_against(self) -> bool {
        !matches!(self, Self::Done | Self::NotClear | Self::NotTried)
    }
}

/// What every part has shown, in order.
pub(super) fn parts(found: &Findings) -> [Showed; PARTS] {
    let mut own = [
        showed_power(found),
        target(found, 0),
        target(found, 1),
        match target(found, 2) {
            Showed::Done => faster(found),
            other => other,
        },
        after_stop(found),
        relinked(found),
    ];
    // What ended the check belongs to the part in which it came, whatever that
    // had shown before.
    let has_come_back = found.ended_in == PARTS;
    let ended_by = match found.halt {
        Some(Halt::TooHard { .. }) => Some(Showed::TooHard),
        // It was found again, and sends no power now.
        Some(Halt::NoPower) if has_come_back => Some(Showed::NotClear),
        Some(Halt::NoPower) => Some(Showed::NotDone),
        Some(Halt::NoControl(_)) if has_come_back => Some(Showed::NoControl),
        // Nothing is asked of it in the first part.
        Some(Halt::NoControl(own) | Halt::NoTarget(own)) if found.ended_in > 1 => Some(match own {
            Refusal::NoResponse => Showed::NoAnswer,
            _ => Showed::Refused,
        }),
        _ => None,
    };
    if let Some(showed) = ended_by {
        own[found.ended_in - 1] = showed;
    }
    own
}

/// The same for a check that was not finished, though a target was missed: the
/// computer slept, and the link was gone for good. The verdict takes nothing of
/// it for certain.
pub(super) fn without_blame(mut own: [Showed; PARTS]) -> [Showed; PARTS] {
    let targets = own[..4].iter_mut();
    targets
        .filter(|own| own.is_against())
        .for_each(|own| *own = Showed::NotClear);
    own
}

fn showed_power(found: &Findings) -> Showed {
    // Whether the pedals turned, only the rider can say.
    if found.halt == Some(Halt::NothingCame) && found.pedalled == Some(true) {
        return Showed::NotDone;
    }
    match has_sent_power(found) {
        true => Showed::Done,
        false => Showed::NotTried,
    }
}

/// Whatever came after that.
pub(super) fn has_sent_power(found: &Findings) -> bool {
    found.ended_in > 1 || free_w(found).is_some()
}

fn target(found: &Findings, at: usize) -> Showed {
    found.targets.get(at).map_or(Showed::NotTried, by_its_load)
}

/// By the measure of the verdict, [`super::MISSED_BY`].
fn by_its_load(own: &Target) -> Showed {
    match own.ridden {
        _ if own.is_held() => Showed::Done,
        Ridden::Well => Showed::NotDone,
        _ => Showed::NotClear,
    }
}

fn faster(found: &Findings) -> Showed {
    match holder(found) {
        Some(Holder::Trainer) => Showed::Done,
        Some(Holder::Legs) => Showed::AsLegsDo,
        Some(Holder::NotFaster | Holder::OtherGear | Holder::Between) | None => Showed::NotClear,
    }
}

fn after_stop(found: &Findings) -> Showed {
    match found.after_stop {
        Some(AfterStop::TookUp(_)) => Showed::Done,
        Some(AfterStop::NotRidden) => Showed::NotClear,
        // It was not back within the band of a ride. That alone says little: one
        // that is always some per cent off never gets there.
        Some(AfterStop::LetItBe) => match &found.after_stop_target {
            Some(own) => match by_its_load(own) {
                Showed::NotDone if is_off(found, own) => Showed::StayedOff,
                showed => showed,
            },
            None => Showed::NotClear,
        },
        // Something came in between, such as a lost link.
        None if found.ended_in > 5 => Showed::NotClear,
        None => Showed::NotTried,
    }
}

/// The mean power of the first part, in which nothing is asked: over its last
/// [`JUDGED`], or over what there is of it.
fn free_w(found: &Findings) -> Option<f64> {
    let first = found.per_second.iter().take(BORDERS[1] as usize);
    let first: Vec<f64> = first.flatten().copied().collect();
    let late = first.len().saturating_sub(JUDGED.as_secs() as usize);
    let late = &first[late..];
    (!late.is_empty()).then(|| late.iter().sum::<f64>() / late.len() as f64)
}

/// Whether there was no load at all: no more power than the same legs had made
/// of it before anything was asked.
fn is_off(found: &Findings, own: &Target) -> bool {
    let highest = free_w(found).unwrap_or_default() + band_w(own.asked_w);
    own.held.is_some_and(|held| held.mean_w <= highest)
}

fn relinked(found: &Findings) -> Showed {
    // After that it may have gone once more under its target, and for good.
    let is_gone = found.let_go == LetGo::LinkGone;
    match found.relinked {
        Some(Relinked::Found { .. }) if is_gone && found.sleeps > 0 => Showed::NotClear,
        Some(Relinked::Found { .. }) if is_gone => Showed::NotDone,
        Some(Relinked::Found { .. }) => Showed::Done,
        Some(Relinked::NotFound) => Showed::NotDone,
        Some(Relinked::NoControl) => Showed::NoControl,
        None => Showed::NotTried,
    }
}
