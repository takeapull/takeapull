//! The verdict on a trainer, by the fixed rules of
//! `docs/how-the-check-decides.md`. This is the one place of the code that knows
//! them.

use std::fmt;

use takeapull_core::device::Refusal;

use super::parts::{Showed, has_sent_power, parts, without_blame};
use super::{
    FASTER_LEAST, Faster, Findings, HELD_SHARE, Halt, LEGS_SHARE, LINK_WAIT, LetGo, PARTS,
    Relinked, Ridden, SPEED_MOVES, Target, WHEEL_SHARE,
};

/// Whether the trainer works with the app. The last two are no verdicts.
///
/// None of them says how exact it is: the way a rider pedals moves the watts
/// more than the error of a trainer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// It changed the load at every target, whatever the rhythm, let go, and
    /// came back after its link was dropped.
    Works,
    /// Its power can be read, but the app could not set its load at every
    /// target, or it did not come back.
    WorksInPart,
    /// It sends no power, brakes far too hard, loses its link for good, or does
    /// not let go.
    DoesNotWork,
    /// All of it was ridden, and it does not tell what the trainer did.
    Unclear,
    /// Too little was ridden to say anything about the trainer, or nothing at
    /// all, because there was no link.
    NotFinished,
}

impl Verdict {
    pub const ALL: [Self; 5] = [
        Self::Works,
        Self::WorksInPart,
        Self::DoesNotWork,
        Self::Unclear,
        Self::NotFinished,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Works => "works",
            Self::WorksInPart => "works in part",
            Self::DoesNotWork => "does not work",
            Self::Unclear => "unclear",
            Self::NotFinished => "not finished",
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The verdict and what decided it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub verdict: Verdict,
    /// What every part has shown, in order. It never contradicts the verdict.
    pub parts: [Showed; PARTS],
    pub reason: Reason,
    /// Another check may tell more.
    pub repeat: bool,
    /// Whether the gear was changed decides it, and only the rider knows:
    /// [`Findings::changed_gear`].
    pub asks_for_gear: bool,
}

/// What decided a verdict. As text it is one sentence of our own words for the
/// report, without watts and without per cent: they would read like a mark for
/// the trainer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// It changed the load at every target.
    Changed {
        /// It has said itself that it let go. If not, the rider has.
        says_so: bool,
        then: Then,
    },
    NoLink,
    /// None ever came.
    NoPower,
    /// It came, and then no more.
    PowerEnded,
    /// Nothing came, and the pedals turned.
    NothingCame,
    /// Nothing came, and nobody knows whether they turned.
    NothingKnown,
    TooHard,
    /// The computer slept.
    Slept,
    /// It slept twice under the same target.
    SleptInATarget,
    /// It went for good while nothing was on the brake.
    LinkGone,
    LinkGoneUnderATarget,
    LinkGoneTwice,
    DidNotLetGo,
    /// It says that it has, and the rider says no.
    StayedHard,
    NoTargets,
    LowestTooHigh,
    NoControl(Refusal),
    NoTarget(Refusal),
    /// The same after it had changed the load at every target.
    LaterNoControl(Refusal),
    LaterNoTarget(Refusal),
    /// The load was not what was asked. By how much is in the lines of the
    /// report about the targets.
    FarOff,
    TooFewReadings,
    /// The legs held the targets.
    Legs,
    Stopped,
    NobodyPedalled,
    /// It let go on the way only when it was asked again.
    LetGoLate,
    NotAllRidden,
    /// The check itself has.
    Failed,
    StoodStill,
    TooSlow,
    Unevenly,
    /// A target was missed, and nobody knows how fast the pedals turned.
    MissedWithoutCadence,
    NotFaster,
    /// The rider says that it was changed.
    OtherGear,
    /// It looks like that.
    AsInAnotherGear,
    /// Neither the trainer nor the legs held the watts.
    Between,
    /// It sends no cadence and no speed.
    NoRhythm,
}

/// What came after a load that changed at every target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    CameBack,
    NotFound,
    NoControl,
    /// Its link was not dropped, because it may still have braked.
    NotSeen,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Changed { says_so, then } => {
                let let_go = match says_so {
                    true => "it let go",
                    false => "the pedals turn easily again",
                };
                write!(f, "the load changed at every target, {let_go}, ")?;
                match then {
                    Then::CameBack => "and it came back after the link broke",
                    Then::NotFound => {
                        let within = LINK_WAIT.as_secs();
                        return write!(
                            f,
                            "but it was not found again within {within} s after the link broke"
                        );
                    }
                    Then::NoControl => "but it gave no control again after the link broke",
                    Then::NotSeen => {
                        "but it did not confirm that it let go, so nobody saw whether it comes back"
                    }
                }
            }
            Self::NoLink => "the app could not connect to it",
            Self::NoPower => "it sent no power",
            Self::PowerEnded => "it sent power at first, and then no more while the pedals turned",
            Self::NothingCame => "it sent nothing while the pedals turned",
            Self::NothingKnown => "it sent nothing, and nobody knows whether the pedals turned",
            Self::TooHard => "it braked much harder than it was asked to",
            Self::Slept => "the computer slept while it was ridden",
            Self::SleptInATarget => "the computer slept during a target",
            Self::LinkGone => "the link went and did not come back",
            Self::LinkGoneUnderATarget => "the link went under a target and did not come back",
            Self::LinkGoneTwice => "the link went during a target, twice",
            Self::DidNotLetGo => "it did not let go of the last target",
            Self::StayedHard => "it said that it let go, and the pedals stayed hard to turn",
            Self::NoTargets => "it offers no target power",
            Self::LowestTooHigh => "its lowest target is above the highest of this test",
            Self::NoControl(Refusal::NoResponse) => "it did not answer when asked for control",
            Self::NoControl(own) => {
                return write!(f, "it did not give control: {}", refusal(*own));
            }
            Self::NoTarget(Refusal::NoResponse) => "it did not answer when asked for a target",
            Self::NoTarget(own) => return write!(f, "it refused a target: {}", refusal(*own)),
            Self::LaterNoControl(own) => {
                return write!(
                    f,
                    "the load changed at every target, and later {}",
                    Self::NoControl(*own)
                );
            }
            Self::LaterNoTarget(own) => {
                return write!(
                    f,
                    "the load changed at every target, and later {}",
                    Self::NoTarget(*own)
                );
            }
            Self::FarOff => "its load stayed far from what the app asked",
            Self::TooFewReadings => "it sent too few readings under a target",
            Self::Legs => {
                "its power rose with the rhythm of the pedals, so the legs held the target"
            }
            Self::Stopped => "it was stopped before the end",
            Self::NobodyPedalled => "nobody pedalled",
            Self::LetGoLate => "it let go in between only when it was asked again",
            Self::NotAllRidden => "not all of it was ridden",
            Self::Failed => "the check itself failed",
            Self::StoodStill => "the pedals stood still during a target",
            Self::TooSlow => "the pedals turned too slowly to judge a target",
            Self::Unevenly => "the pedals turned too unevenly to judge a target",
            Self::MissedWithoutCadence => {
                "it missed a target, and without a cadence nobody knows how fast the pedals turned"
            }
            Self::NotFaster => "the pedals did not turn clearly faster when that was asked",
            Self::OtherGear => "the gear was changed while the pedals turned faster",
            Self::AsInAnotherGear => {
                "the pedals turned faster and the wheel did not, as after a gear change"
            }
            Self::Between => "its power followed the faster rhythm, but not all the way",
            Self::NoRhythm => {
                "it sends no cadence and no speed: nobody can tell whether the trainer or the legs \
                 held the target"
            }
        };
        f.write_str(text)
    }
}

/// The targets of a check: easy, higher, easy again.
const TARGETS: usize = 3;

/// Where the speed of a trainer comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpeedFrom {
    /// It goes with the pedals, whatever the target is.
    Wheel,
    /// It is computed: it goes up and down with the watts, while the pedals
    /// turn as before. It says nothing about gears.
    Watts,
    /// It cannot be told.
    Unknown,
}

/// By the three targets, over which the rider keeps rhythm and gear. A computed
/// speed goes back with the target. One shift of the gears does not.
pub(crate) fn speed_from(targets: &[Target]) -> SpeedFrom {
    let [easy, up, again] = targets else {
        return SpeedFrom::Unknown;
    };
    let is_change = up.asked_w > easy.asked_w && up.asked_w > again.asked_w;
    let ratio = |own: &Target| own.pace.filter(|_| own.is_held())?.kph_per_rpm();
    let ratios = (ratio(easy), ratio(up), ratio(again));
    let (Some(easy), Some(up), Some(again)) = ratios else {
        return SpeedFrom::Unknown;
    };
    let rises = [up / easy - 1.0, up / again - 1.0];
    if !is_change {
        SpeedFrom::Unknown
    } else if rises.iter().all(|own| *own >= SPEED_MOVES) {
        SpeedFrom::Watts
    } else if rises.iter().all(|own| own.abs() < SPEED_MOVES) {
        SpeedFrom::Wheel
    } else {
        SpeedFrom::Unknown
    }
}

/// Who kept the watts at the target, by what a faster rhythm did to them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Holder {
    Trainer,
    Legs,
    /// The pedals turned hardly faster.
    NotFaster,
    /// The pedals turned faster and the wheel did not: the gear may be another
    /// one.
    OtherGear,
    /// The watts followed, but by less than the legs would have made of it.
    Between,
}

/// `speed_tells`: the speed may be that of a wheel, and the gear another one.
pub(crate) fn who_holds(own: &Faster, speed_tells: bool) -> Holder {
    let (usual, faster) = (own.usual, own.faster);
    let rise = |was: Option<f64>, is: Option<f64>| {
        let was = was.filter(|own| *own > 0.0)?;
        Some(is? / was - 1.0)
    };
    let by_speed = rise(usual.speed_kph, faster.speed_kph);
    let by_cadence = rise(usual.cadence_rpm, faster.cadence_rpm);
    let watts = rise(Some(usual.power_w), Some(faster.power_w));
    let (Some(rhythm), Some(watts)) = (by_cadence.or(by_speed), watts) else {
        return Holder::NotFaster;
    };
    if rhythm < FASTER_LEAST - 1.0 {
        return Holder::NotFaster;
    }
    let has_left_the_wheel = by_speed.is_some_and(|own| own < rhythm * WHEEL_SHARE);
    if speed_tells && by_cadence.is_some() && has_left_the_wheel {
        return Holder::OtherGear;
    }
    match watts / rhythm {
        share if share.abs() <= HELD_SHARE => Holder::Trainer,
        share if share >= LEGS_SHARE => Holder::Legs,
        _ => Holder::Between,
    }
}

/// Of the last target. The word of the rider counts where the speed says
/// nothing. `None` if the pedals were never to turn faster, or without a rhythm.
pub(super) fn holder(found: &Findings) -> Option<Holder> {
    let is_computed = speed_from(&found.targets) == SpeedFrom::Watts;
    let speed_tells = !is_computed && found.changed_gear != Some(false);
    let own = found.faster.as_ref()?;
    Some(who_holds(own, speed_tells))
}

/// The first rule that fits decides. They are numbered as on the page.
pub fn judge(found: &Findings) -> Judged {
    let own = by_the_rules(found);
    Judged {
        parts: match own.verdict {
            Verdict::NotFinished => without_blame(own.parts),
            _ => own.parts,
        },
        ..own
    }
}

fn by_the_rules(found: &Findings) -> Judged {
    let judged = |verdict, reason| Judged {
        verdict,
        parts: parts(found),
        reason,
        repeat: matches!(verdict, Verdict::Unclear | Verdict::NotFinished),
        asks_for_gear: false,
    };
    let broken = |reason| judged(Verdict::DoesNotWork, reason);
    let in_part = |reason| judged(Verdict::WorksInPart, reason);
    let not_finished = |reason| judged(Verdict::NotFinished, reason);

    // 1. No link, or no power to read. Without a link nothing was tested, and
    // another app may have the trainer.
    match found.halt {
        Some(Halt::NoLink) => return not_finished(Reason::NoLink),
        Some(Halt::NoPower) if has_sent_power(found) => return broken(Reason::PowerEnded),
        Some(Halt::NoPower) => return broken(Reason::NoPower),
        Some(Halt::NothingCame) => {
            return match found.pedalled {
                Some(true) => broken(Reason::NothingCame),
                _ => not_finished(Reason::NothingKnown),
            };
        }
        // 2. A load that nobody asked for.
        Some(Halt::TooHard { .. }) => return broken(Reason::TooHard),
        _ => {}
    }

    // A link that went says nothing either if nothing was asked over it, or if
    // it was the computer that slept.
    if found.halt == Some(Halt::LinkLost) || found.let_go == LetGo::LinkGone {
        if found.sleeps > 0 {
            return not_finished(Reason::Slept);
        }
        if found.let_go == LetGo::NothingAsked {
            return not_finished(Reason::LinkGone);
        }
    }

    // 3. It has to let go. What the rider feels counts more than what the
    // trainer says, but a link that went under a target does not count as good
    // because the pedals turn: many trainers let go when nobody is there.
    let feels_free = found.turns_easily.unwrap_or(found.let_go.is_sure());
    if !feels_free || found.let_go == LetGo::LinkGone {
        return broken(match found.let_go {
            LetGo::LinkGone => Reason::LinkGoneUnderATarget,
            LetGo::NotConfirmed => Reason::DidNotLetGo,
            _ => Reason::StayedHard,
        });
    }
    if found.halt == Some(Halt::LinkLost) {
        return broken(Reason::LinkGone);
    }

    // 4. It takes no targets, or no more.
    let holder = holder(found);
    let has_changed = found.targets.len() == TARGETS
        && found.targets.iter().all(Target::is_held)
        && holder == Some(Holder::Trainer);
    match found.halt {
        Some(Halt::NoTargets) => return in_part(Reason::NoTargets),
        Some(Halt::LowestTooHigh) => return in_part(Reason::LowestTooHigh),
        Some(Halt::NoControl(reason)) => {
            return Judged {
                // Often another app has it, and can be closed.
                repeat: reason == Refusal::NotPermitted,
                ..in_part(match has_changed {
                    true => Reason::LaterNoControl(reason),
                    false => Reason::NoControl(reason),
                })
            };
        }
        Some(Halt::NoTarget(reason)) => {
            return in_part(match has_changed {
                true => Reason::LaterNoTarget(reason),
                false => Reason::NoTarget(reason),
            });
        }
        _ => {}
    }

    // 5. The load is not what was asked, and that was not up to the rider.
    let mut targets = found.targets.iter();
    if targets.any(|own| own.is_missed() && own.held.is_some()) {
        return in_part(Reason::FarOff);
    }
    if found.targets.iter().any(Target::is_missed) {
        return in_part(Reason::TooFewReadings);
    }
    // 6. Or it was the rider who followed.
    if holder == Some(Holder::Legs) {
        return in_part(Reason::Legs);
    }

    // 7. Something kept us from seeing all of it.
    let mut targets = found.targets.iter();
    let cut = targets.find(|own| own.ridden.is_cut() && !own.is_held());
    // One that sends no rhythm can be ridden no further.
    let last = found.targets.get(TARGETS - 1);
    let has_rhythm = last.is_some_and(|own| own.pace.is_some_and(|own| own.rhythm().is_some()));
    let all = found.targets.len() == TARGETS && (holder.is_some() || !has_rhythm);
    let missed = found.targets.iter().find(|own| !own.is_held());
    let not_ridden_to_its_end = || {
        not_finished(match found.halt {
            Some(Halt::Stopped) => Reason::Stopped,
            Some(Halt::NotPedalled) => Reason::NobodyPedalled,
            Some(Halt::DidNotLetGo) => Reason::LetGoLate,
            None if found.sleeps > 0 => Reason::Slept,
            _ => Reason::NotAllRidden,
        })
    };
    match (found.halt, cut.map(|own| own.ridden)) {
        (Some(Halt::Failed), _) => return not_finished(Reason::Failed),
        (_, Some(Ridden::StoodStill)) => return not_finished(Reason::StoodStill),
        (_, Some(Ridden::Slept)) => return not_finished(Reason::SleptInATarget),
        (_, Some(_)) => return not_finished(Reason::LinkGoneTwice),
        _ if all || (missed.is_some() && found.targets.len() == TARGETS) => {}
        _ => return not_ridden_to_its_end(),
    }

    // 8. All of it was ridden, and it does not tell.
    let unclear = |reason| judged(Verdict::Unclear, reason);
    if let Some(own) = missed {
        return unclear(match own.ridden {
            Ridden::TooSlow => Reason::TooSlow,
            Ridden::Unevenly => Reason::Unevenly,
            _ => Reason::MissedWithoutCadence,
        });
    }
    match holder {
        Some(Holder::Trainer | Holder::Legs) => {}
        Some(Holder::NotFaster) => return unclear(Reason::NotFaster),
        Some(Holder::OtherGear) if found.changed_gear == Some(true) => {
            return unclear(Reason::OtherGear);
        }
        Some(Holder::OtherGear) => {
            return Judged {
                asks_for_gear: true,
                ..unclear(Reason::AsInAnotherGear)
            };
        }
        Some(Holder::Between) => return unclear(Reason::Between),
        None => {
            return Judged {
                repeat: false,
                ..unclear(Reason::NoRhythm)
            };
        }
    }

    // 9. What is left has changed the load at every target and let go. Then it
    // has to come back as well.
    let says_so = found.let_go.is_sure();
    let then = match found.relinked {
        Some(Relinked::Found { .. }) => Then::CameBack,
        Some(Relinked::NotFound) => Then::NotFound,
        Some(Relinked::NoControl) => Then::NoControl,
        // Its link is not dropped while it may brake. That it does not is the
        // word of the rider, who was asked only at the end.
        None if found.halt == Some(Halt::DidNotLetGo) && !says_so => Then::NotSeen,
        None => return not_ridden_to_its_end(),
    };
    let verdict = match then {
        Then::CameBack => Verdict::Works,
        Then::NotFound | Then::NoControl | Then::NotSeen => Verdict::WorksInPart,
    };
    judged(verdict, Reason::Changed { says_so, then })
}

fn refusal(own: Refusal) -> &'static str {
    match own {
        Refusal::NotSupported => "not supported",
        Refusal::InvalidParameter => "invalid value",
        Refusal::Failed => "failed",
        Refusal::NotPermitted => "not permitted",
        Refusal::NoResponse => "no answer",
    }
}

#[cfg(test)]
mod tests {
    use super::super::Pace;
    use super::*;
    use crate::steps::Held;

    fn pace(power_w: f64, cadence_rpm: Option<f64>, speed_kph: Option<f64>) -> Pace {
        Pace {
            power_w,
            cadence_rpm,
            speed_kph,
        }
    }

    #[test]
    fn a_faster_rhythm_shows_who_holds_the_target() {
        let usual = pace(100.0, Some(80.0), Some(30.0));
        for (faster, holder) in [
            // A fifth faster.
            (pace(100.0, Some(96.0), Some(36.0)), Holder::Trainer),
            (pace(106.0, Some(96.0), Some(36.0)), Holder::Trainer),
            (pace(94.0, Some(96.0), Some(36.0)), Holder::Trainer),
            (pace(110.0, Some(96.0), Some(36.0)), Holder::Between),
            (pace(85.0, Some(96.0), Some(36.0)), Holder::Between),
            // A brake that stands still, and one with a fan.
            (pace(120.0, Some(96.0), Some(36.0)), Holder::Legs),
            (pace(173.0, Some(96.0), Some(36.0)), Holder::Legs),
            // Not fast enough to tell.
            (pace(100.0, Some(89.0), Some(33.4)), Holder::NotFaster),
            (pace(100.0, Some(70.0), Some(26.0)), Holder::NotFaster),
            // An easier gear under a brake that stands still.
            (pace(100.0, Some(96.0), Some(30.0)), Holder::OtherGear),
            // One of the two is enough.
            (pace(100.0, Some(96.0), None), Holder::Trainer),
            (pace(120.0, None, Some(36.0)), Holder::Legs),
            (pace(100.0, None, None), Holder::NotFaster),
        ] {
            let own = Faster { usual, faster };
            assert_eq!(who_holds(&own, true), holder, "{faster:?}");
            // A computed speed changes nothing but this.
            let computed = match holder {
                Holder::OtherGear => Holder::Trainer,
                own => own,
            };
            assert_eq!(who_holds(&own, false), computed, "{faster:?}");
        }
    }

    #[test]
    fn a_computed_speed_goes_up_and_down_with_the_target() {
        let speed = |targets: [(u16, Option<f64>, Option<f64>); 3]| {
            let targets = targets.map(|(asked_w, cadence_rpm, speed_kph)| {
                let mean_w = f64::from(asked_w);
                Target {
                    asked_w,
                    held: Some(Held {
                        mean_w,
                        scatter_w: 5.0,
                    }),
                    reached: None,
                    pace: Some(pace(mean_w, cadence_rpm, speed_kph)),
                    ridden: Ridden::Well,
                }
            });
            speed_from(&targets)
        };
        let of = |easy, up, again| {
            speed([
                (100, Some(85.0), Some(easy)),
                (150, Some(85.0), Some(up)),
                (100, Some(85.0), Some(again)),
            ])
        };
        assert_eq!(of(30.0, 30.4, 29.8), SpeedFrom::Wheel);
        assert_eq!(of(28.6, 32.7, 28.4), SpeedFrom::Watts);
        // From 120 to 150 W on a flat road.
        assert_eq!(of(30.4, 32.7, 30.4), SpeedFrom::Watts);
        // One shift that stays, and a lighter gear for the harder target.
        assert_eq!(of(30.0, 34.0, 34.0), SpeedFrom::Unknown);
        assert_eq!(of(30.0, 26.0, 30.0), SpeedFrom::Unknown);
        // The legs were faster, and the wheel with them.
        let faster = speed([
            (100, Some(80.0), Some(28.0)),
            (150, Some(92.0), Some(32.2)),
            (100, Some(80.0), Some(28.0)),
        ]);
        assert_eq!(faster, SpeedFrom::Wheel);
        for own in [(None, Some(30.0)), (Some(85.0), None)] {
            let targets = [100, 150, 100].map(|watts| (watts, own.0, own.1));
            assert_eq!(speed(targets), SpeedFrom::Unknown);
        }
        // A trainer that takes no higher target.
        let same = [28.6, 32.7, 28.4].map(|kph| (100, Some(85.0), Some(kph)));
        assert_eq!(speed(same), SpeedFrom::Unknown);
        assert_eq!(speed_from(&[]), SpeedFrom::Unknown);
    }
}
