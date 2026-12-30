//! The numbers of the living rider, `live.json`.
//!
//! Outside [`Model::poses`] nothing was measured: it is chosen from anatomy and by eye, see `docs/figure.md`. Units: degrees, millimetres, seconds.

use crate::{Error, Mode, Side, Trunk, Wave};
use serde::Deserialize;
use std::collections::HashMap;

/// The numbers of the living rider: what all riders and poses share, and for each pose and rider how much life there
/// is.
#[derive(Clone, Debug, Deserialize)]
pub struct Model {
    /// How fast things change.
    pub clock: Clock,
    /// Share of the change of a swing that all signals have in common: a rider who pushes for a few turns does it with
    /// the whole body.
    pub shared: f64,
    /// Each rider's own size of the swing of each signal, for the whole ride, as a share.
    pub style: f64,
    /// Least and most cadence that was measured, and the one at which its factor is 1, turns a minute.
    pub cadence: [f64; 3],
    /// What a harder effort changes.
    pub effort: Effort,
    /// The breath.
    pub breath: Breath,
    /// Feet, knees and elbows.
    pub limbs: Limbs,
    /// The small movements.
    pub events: Events,
    /// The shares of neck and head in where the rider looks.
    pub neck: Neck,
    /// How the cadence wanders, for films and tests.
    #[serde(rename = "cadence wander")]
    pub cadence_wander: Wander,
    /// By the name of the pose, then by the rider.
    pub poses: HashMap<String, HashMap<String, Life>>,
}

impl Model {
    /// From the text of `live.json`.
    ///
    /// # Errors
    ///
    /// If the text is not that of a model.
    pub fn from_json(text: &str) -> Result<Self, Error> {
        serde_json::from_str(text).map_err(|e| Error::new(format!("the live model: {e}")))
    }

    /// The numbers of life of a rider for a mix of poses, each `(name, share)`. The shares add up to 1, and a pose
    /// without a share does not count.
    ///
    /// # Errors
    ///
    /// If the model does not have one of the poses for this rider, or no pose has a share.
    pub fn life(&self, who: &str, shares: &[(&str, f64)]) -> Result<Life, Error> {
        let parts = shares.iter().map(|&(name, share)| {
            let life = self.poses.get(name).and_then(|riders| riders.get(who));
            let missing = || Error::new(format!("no numbers of life for {who:?} in {name:?}"));
            Ok((life.ok_or_else(missing)?, share))
        });
        let mut parts = parts.collect::<Result<Vec<_>, Error>>()?;
        parts.retain(|part| part.1 > 0.0);
        if parts.is_empty() {
            return Err(Error::new("a mix needs a pose with a share above 0"));
        }
        Ok(Life::mix(parts.iter().copied(), self))
    }
}

/// Two numbers and all that lies between them.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(from = "[f64; 2]")]
pub struct Span {
    /// The number at 0.
    pub from: f64,
    /// The number at 1.
    pub to: f64,
}

impl From<[f64; 2]> for Span {
    fn from([from, to]: [f64; 2]) -> Self {
        Self { from, to }
    }
}

impl Span {
    /// Between the two, by `share` from 0 to 1.
    pub fn at(self, share: f64) -> f64 {
        self.from + (self.to - self.from) * share
    }
}

/// How fast things change: how far two numbers of a noise are apart.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Clock {
    /// The quick part of a level, seconds.
    pub fast: f64,
    /// The slow part of a level, seconds.
    pub slow: f64,
    /// Size and timing of a swing, turns of the crank. Not a whole number, so that no turn is the one before.
    pub swing: f64,
}

/// What a harder effort changes. An effort is power over threshold power.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Effort {
    /// An easy effort, about 0.55.
    pub easy: f64,
    /// A hard effort, about 1.05. The steady one in the middle is as the riders were measured.
    pub hard: f64,
    /// Every swing is larger by this share when hard, smaller when easy.
    pub sway: f64,
    /// The head wanders less by this share when hard, more when easy.
    #[serde(rename = "head still")]
    pub head_still: f64,
    /// The head is lower by so many degrees when hard, higher when easy.
    #[serde(rename = "head low")]
    pub head_low: f64,
    /// The trunk is lower on bent elbows by so many degrees when hard, higher when easy.
    #[serde(rename = "lean low")]
    pub lean_low: f64,
    /// How much easier than the effort itself the rider is in the small movements and in how still the head is held.
    #[serde(default)]
    pub shift: f64,
}

impl Effort {
    /// The effort at which the riders were measured, half way from an easy to a hard one.
    pub fn steady(&self) -> f64 {
        (self.easy + self.hard) / 2.0
    }
}

/// The breath. Its pace has nothing to do with the cranks.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Breath {
    /// Breaths a minute, easy to hard.
    pub pace: Span,
    /// How deep a breath is, easy to hard; 1 is about a full one at a steady effort.
    pub depth: Span,
    /// The pace wanders by this part of a breath from one breath to the next.
    pub wander: f64,
    /// Over so many breaths.
    #[serde(rename = "wander over")]
    pub wander_over: f64,
    /// The pace drifts by this part of a breath over many breaths, so that it never stays in step with the cranks.
    pub drifts: f64,
    /// Over so many breaths.
    #[serde(rename = "drifts over")]
    pub drifts_over: f64,
    /// No breath is as deep as the last: by this share.
    pub uneven: f64,
    /// Breathing in is quicker than breathing out.
    pub skew: f64,
    /// The belly is ahead of the chest by this part of a breath.
    #[serde(rename = "belly leads")]
    pub belly_leads: f64,
    /// How much a full chest grows ahead and to the side, as shares.
    pub ribs: [f64; 2],
    /// How much a full belly grows ahead and to the side, as shares.
    pub belly: [f64; 2],
    /// The back tips up between the shoulders by so many degrees for a full chest, and neck and head take it back, so
    /// that the eyes stay where they were.
    pub lifts: Lifts,
    /// Both collar bones rise by so many degrees for a full chest.
    #[serde(rename = "shoulders lift")]
    pub shoulders_lift: f64,
}

/// By how many degrees the breath tips each bone up.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Lifts {
    /// The spine below the chest.
    #[serde(rename = "Spine2")]
    pub spine2: f64,
    /// The chest.
    #[serde(rename = "Chest")]
    pub chest: f64,
    /// The neck, which goes the other way.
    #[serde(rename = "Neck")]
    pub neck: f64,
    /// The head, which goes the other way.
    #[serde(rename = "Head")]
    pub head: f64,
}

impl Lifts {
    /// Each bone with its degrees.
    pub(super) fn each(self) -> [(Trunk, f64); 4] {
        [
            (Trunk::Spine2, self.spine2),
            (Trunk::Chest, self.chest),
            (Trunk::Neck, self.neck),
            (Trunk::Head, self.head),
        ]
    }
}

/// How lively feet, knees and elbows are. `level` is a slow wander, `own` what one side of one rider has
/// for the whole ride: left and right are no mirror images.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Limbs {
    /// Size of the swing of a foot from turn to turn, as a share.
    #[serde(rename = "foot size")]
    pub foot_size: f64,
    /// Its timing from turn to turn, degrees of the crank.
    #[serde(rename = "foot late")]
    pub foot_late: f64,
    /// Its timing on this side for the whole ride, degrees of the crank.
    #[serde(rename = "foot side")]
    pub foot_side: f64,
    /// Degrees.
    #[serde(rename = "foot level")]
    pub foot_level: f64,
    /// Degrees.
    #[serde(rename = "foot own")]
    pub foot_own: f64,
    /// Outwards for 1 ahead.
    #[serde(rename = "knee level")]
    pub knee_level: f64,
    /// Outwards for 1 ahead.
    #[serde(rename = "knee own")]
    pub knee_own: f64,
    /// Degrees.
    #[serde(rename = "bend level")]
    pub bend_level: f64,
    /// Degrees.
    #[serde(rename = "bend own")]
    pub bend_own: f64,
    /// No elbow is asked for less bend than this, degrees.
    #[serde(rename = "bend least")]
    pub bend_least: f64,
    /// Degrees.
    #[serde(rename = "swivel level")]
    pub swivel_level: f64,
    /// Degrees.
    #[serde(rename = "swivel own")]
    pub swivel_own: f64,
    /// An elbow that gives turns outwards by so many degrees for a degree of bend.
    #[serde(rename = "swivel per bend")]
    pub swivel_per_bend: f64,
    /// An arm on the bar opens no further than this bend, degrees. Within a few millimetres of straight the point of
    /// the elbow would move 6 to 19 mm for a millimetre of reach.
    #[serde(rename = "arm least")]
    pub arm_least: f64,
    /// Half the width of a soft start of that, mm.
    #[serde(rename = "arm soft")]
    pub arm_soft: f64,
}

/// The small movements. Each kind has slots of a fixed length in time, and a slot has its movement or not.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Events {
    /// A glance down to the bar or a look to one side.
    pub look: Look,
    /// The rider creeps ahead on the saddle and pushes back.
    pub seat: Creep,
    /// The shoulders roll up and back and drop.
    pub shoulders: Shrug,
    /// One elbow gives for a while.
    pub elbow: Rest,
    /// The rider sits up for a moment on straighter arms.
    #[serde(rename = "sit up")]
    pub sit_up: SitUp,
}

/// A glance down to the bar or a look to one side.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Look {
    /// Length of a slot, seconds.
    pub every: f64,
    /// How many slots have one, easy to hard.
    pub often: Span,
    /// Share of the looks that go down.
    #[serde(rename = "down share")]
    pub down_share: f64,
    /// How far down, degrees.
    pub down: Span,
    /// How far to a side, degrees.
    pub aside: Span,
    /// A look aside dips by this share of its degrees.
    #[serde(rename = "aside dips")]
    pub aside_dips: f64,
    /// A look aside tilts by this share of its degrees.
    #[serde(rename = "aside tilts")]
    pub aside_tilts: f64,
    /// Seconds that the head takes to get there: at least, and more for each degree.
    pub quick: [f64; 2],
    /// Seconds that it stays.
    pub stays: Span,
}

/// The rider creeps ahead on the saddle and pushes back.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Creep {
    /// Length of a slot, seconds.
    pub every: f64,
    /// How many slots have one, easy to hard.
    pub often: Span,
    /// How far ahead, mm.
    pub far: Span,
    /// Seconds that the way back takes.
    pub push: f64,
    /// Seconds that the way ahead takes.
    pub creep: Span,
}

/// The shoulders roll up and back and drop.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Shrug {
    /// Length of a slot, seconds.
    pub every: f64,
    /// How many slots have one, easy to hard.
    pub often: Span,
    /// Share of the rolls that both shoulders make.
    pub both: f64,
    /// How far up, degrees.
    pub up: f64,
    /// How far below their place they drop after it, degrees.
    pub drop: f64,
    /// How far back, degrees.
    pub back: f64,
}

/// One elbow gives for a while.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Rest {
    /// Length of a slot, seconds.
    pub every: f64,
    /// How many slots have one, easy to hard.
    pub often: Span,
    /// How much more it bends, degrees.
    pub more: Span,
    /// Seconds that it stays.
    pub hold: Span,
}

/// The rider sits up for a moment on straighter arms, the hands where they are.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct SitUp {
    /// Length of a slot, seconds.
    pub every: f64,
    /// How many slots have one, easy to hard.
    pub often: Span,
    /// Chest and head come up by so many degrees more than the elbows give.
    pub up: f64,
    /// The elbows open to this bend, degrees.
    pub straight: f64,
    /// The shoulders roll back by so many degrees.
    pub back: f64,
    /// Seconds up.
    pub rise: f64,
    /// Seconds that it stays.
    pub hold: Span,
    /// Seconds back.
    pub fall: f64,
}

/// The shares of neck and head in where the rider looks.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Neck {
    /// Share of the neck.
    #[serde(rename = "Neck")]
    pub neck: f64,
    /// Share of the head.
    #[serde(rename = "Head")]
    pub head: f64,
}

/// How the cadence of a rider wanders.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Wander {
    /// By so many turns of the crank.
    pub turns: f64,
    /// Over so many seconds.
    pub over: f64,
}

/// The eleven movements of the trunk that were measured on riders turn by turn. `Pelvis`, `Chest` and `Head` are the
/// plates of markers that the riders wore; `Lean` is the line from the hips to the shoulders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)] // the names say it
pub enum Signal {
    PelvisRoll,
    PelvisPitch,
    PelvisYaw,
    PelvisSide,
    ChestRoll,
    ChestYaw,
    Lean,
    HeadPitch,
    HeadYaw,
    HeadSide,
    HeadUp,
}

impl Signal {
    /// All of them in the order of their channels.
    pub const ALL: [Self; 11] = [
        Self::PelvisRoll,
        Self::PelvisPitch,
        Self::PelvisYaw,
        Self::PelvisSide,
        Self::ChestRoll,
        Self::ChestYaw,
        Self::Lean,
        Self::HeadPitch,
        Self::HeadYaw,
        Self::HeadSide,
        Self::HeadUp,
    ];

    /// The name in `live.json`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::PelvisRoll => "pelvis roll",
            Self::PelvisPitch => "pelvis pitch",
            Self::PelvisYaw => "pelvis yaw",
            Self::PelvisSide => "pelvis side",
            Self::ChestRoll => "chest roll",
            Self::ChestYaw => "chest yaw",
            Self::Lean => "lean",
            Self::HeadPitch => "head pitch",
            Self::HeadYaw => "head yaw",
            Self::HeadSide => "head side",
            Self::HeadUp => "head up",
        }
    }

    /// Whether it is a movement of the head, which a rider holds still when it gets hard.
    pub(super) const fn is_of_head(self) -> bool {
        matches!(
            self,
            Self::HeadPitch | Self::HeadYaw | Self::HeadSide | Self::HeadUp
        )
    }
}

/// How lively one signal is.
#[derive(Clone, Debug, Deserialize)]
pub struct Liveliness {
    /// Its swing in the loop of the pose. Read from the loop, not a free number.
    pub wave: Wave,
    /// A swing of this rider's own on top. The pelvis of a rider nods once a turn, a little sooner for one and later
    /// for another, so the mean of all riders, which the loop has, shows next to nothing of it.
    pub own: Wave,
    /// How far a turn is from the mean turn: the size of the swing, as a share, and its timing, degrees of the crank.
    pub spread: [f64; 2],
    /// How far the level wanders, quickly and slowly, in the unit of the signal.
    pub level: [f64; 2],
    /// How the size follows the cadence: 1 + k1 c + k2 c c, c the turns a minute above the middle of the range.
    pub cadence: [f64; 2],
    /// What one unit of the signal turns and moves.
    pub mode: Mode,
}

/// The shares of the kinds of small movements that a pose has.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct Kinds {
    /// How often, not how far, the rider looks: a glance of a tenth of its size reads as a twitch.
    pub look: f64,
    /// Creeping ahead on the saddle.
    pub seat: f64,
    /// Rolling the shoulders.
    pub shoulders: f64,
    /// Easing an elbow.
    pub elbow: f64,
    /// Sitting up.
    #[serde(rename = "sit up")]
    pub sit_up: f64,
}

impl Default for Kinds {
    fn default() -> Self {
        Self {
            look: 1.0,
            seat: 1.0,
            shoulders: 1.0,
            elbow: 1.0,
            sit_up: 0.0,
        }
    }
}

/// How the leg that is down carries the hips of a pose out of the saddle.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Carries {
    /// Share of the rule: 1 out of the saddle, 0 on it.
    pub share: f64,
    /// Angle of the leg's own crank where it carries most, degrees.
    pub at: f64,
    /// How narrow that part of the turn is.
    pub power: f64,
    /// What brings the hips up or down under a chest that keeps its place: the mode of the lean of the pose.
    #[serde(skip)]
    pub mode: Mode,
}

impl Carries {
    /// The rule for a mix of poses. Only the poses that have it say how the leg carries, each by its part of it: how a
    /// rider leans on the saddle says nothing about standing.
    fn mix<'a>(parts: impl Iterator<Item = (&'a Self, f64)> + Clone) -> Self {
        let share = parts.clone().map(|(rule, part)| rule.share * part).sum();
        if share == 0.0 {
            return Self::default();
        }
        let own = parts.map(|(rule, part)| (rule, rule.share * part / share));
        Self {
            share,
            at: own.clone().map(|(rule, part)| rule.at * part).sum(),
            power: own.clone().map(|(rule, part)| rule.power * part).sum(),
            mode: Mode::mix(own.map(|(rule, part)| (&rule.mode, part))),
        }
    }
}

/// How lively feet and knees of a pose are against those of the comfortable position.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct Liveness {
    /// The swing and the slow level of the feet.
    pub foot: f64,
    /// How far the knees point outwards.
    pub knee: f64,
}

impl Default for Liveness {
    fn default() -> Self {
        Self {
            foot: 1.0,
            knee: 1.0,
        }
    }
}

/// How much life one rider has in one pose, or in a mix of poses.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "LifeFile")]
pub struct Life {
    /// The signals of the trunk, in the order of [`Signal::ALL`].
    pub signals: [Liveliness; 11],
    /// What the seat going 1 mm ahead for good moves. It follows the slope of the saddle, and the elbows bend for half
    /// of the way.
    pub seat: Mode,
    /// What brings the trunk one degree lower on bent elbows.
    pub low: Mode,
    /// Share of the wander of the lean for which the elbows bend; the seat rocks for the rest.
    pub elbows_take: f64,
    /// The small movements of the pose.
    pub kinds: Kinds,
    /// How large all of them are, from 0 to 1. Less than 1 only while the rider changes to another pose: they fade then,
    /// and one that is under way makes no jump.
    pub small: f64,
    /// Out of the saddle the leg that is down carries the hips.
    pub stands: Carries,
    /// Feet and knees.
    pub limbs: Liveness,
    // What a pose need not say. Only the functions of the same names may read it: they know what silence means, and so a
    // mix counts it as a single pose does.
    cadence: Option<[f64; 2]>,
    low_share: Option<f64>,
    deep: Option<f64>,
    home: Option<f64>,
}

#[derive(Deserialize)]
struct LifeFile {
    signal: HashMap<String, Liveliness>,
    seat: Mode,
    low: Mode,
    #[serde(rename = "elbows take")]
    elbows_take: f64,
    #[serde(default)]
    kinds: Kinds,
    #[serde(default)]
    stands: Carries,
    #[serde(default)]
    limbs: Liveness,
    cadence: Option<[f64; 2]>,
    #[serde(rename = "low share")]
    low_share: Option<f64>,
    deep: Option<f64>,
    home: Option<f64>,
}

impl TryFrom<LifeFile> for Life {
    type Error = Error;

    fn try_from(mut file: LifeFile) -> Result<Self, Error> {
        let mut signals = Vec::with_capacity(Signal::ALL.len());
        for signal in Signal::ALL {
            let name = signal.name();
            let missing = || Error::new(format!("the live model has no signal {name:?}"));
            signals.push(file.signal.remove(name).ok_or_else(missing)?);
        }
        let lean = signals[Signal::Lean as usize].mode;
        // the leg takes the hips up and down by this mode, so it has to move them, and all poses the same way
        if file.stands.share > 0.0 && lean.up() >= 0.0 {
            let needs = "the lean of a pose out of the saddle must bring the hips down: `Pelvis` `z` below 0";
            return Err(Error::new(needs));
        }
        Ok(Self {
            signals: signals.try_into().expect("one for each signal"),
            seat: file.seat,
            low: file.low,
            elbows_take: file.elbows_take,
            kinds: file.kinds,
            small: 1.0,
            stands: Carries {
                mode: lean,
                ..file.stands
            },
            limbs: file.limbs,
            cadence: file.cadence,
            low_share: file.low_share,
            deep: file.deep,
            home: file.home,
        })
    }
}

impl Life {
    /// How lively one signal is.
    pub fn signal(&self, signal: Signal) -> &Liveliness {
        &self.signals[signal as usize]
    }

    /// Least and most cadence that the swings of this pose follow, turns a minute: the range over which its position was
    /// measured, or that of the model.
    pub fn cadence(&self, model: &Model) -> [f64; 2] {
        let [least, most, _] = model.cadence;
        self.cadence.unwrap_or([least, most])
    }

    /// Share of what an effort lowers the trunk of this pose: where the elbows give less reach for a degree of lean than
    /// on the hoods, as much as bends them as far as there.
    pub fn low_share(&self) -> f64 {
        self.low_share.unwrap_or(1.0)
    }

    /// How deep a breath is against the model's.
    pub fn deep(&self) -> f64 {
        self.deep.unwrap_or(1.0)
    }

    /// The effort for which the pose is built: there trunk and head are where the pose has them.
    pub fn home(&self, model: &Model) -> f64 {
        self.home.unwrap_or(model.effort.steady())
    }

    /// The numbers of life for a mix of poses, whose shares are above 0 and add up to 1: each number by the shares,
    /// swings as arrows. The order of the poses does not matter. It allocates nothing.
    pub(crate) fn mix<'a>(
        parts: impl Iterator<Item = (&'a Self, f64)> + Clone,
        model: &Model,
    ) -> Self {
        let number = |of: &dyn Fn(&Self) -> f64| -> f64 {
            let parts = parts.clone();
            parts.map(|(life, share)| of(life) * share).sum()
        };
        let mode = |of: &dyn Fn(&'a Self) -> &'a Mode| {
            Mode::mix(parts.clone().map(|(life, share)| (of(life), share)))
        };
        let signals = Signal::ALL.map(|signal| {
            let pair = |of: &dyn Fn(&Liveliness) -> [f64; 2]| {
                [0, 1].map(|i| number(&|life| of(life.signal(signal))[i]))
            };
            let wave = |of: &dyn Fn(&Liveliness) -> Wave| -> Wave {
                let parts = parts.clone();
                parts
                    .map(|(life, share)| of(life.signal(signal)) * share)
                    .sum()
            };
            Liveliness {
                wave: wave(&|s| s.wave),
                own: wave(&|s| s.own),
                spread: pair(&|s| s.spread),
                level: pair(&|s| s.level),
                cadence: pair(&|s| s.cadence),
                mode: mode(&|life| &life.signal(signal).mode),
            }
        });
        Self {
            signals,
            seat: mode(&|life| &life.seat),
            low: mode(&|life| &life.low),
            elbows_take: number(&|life| life.elbows_take),
            kinds: Kinds {
                look: number(&|life| life.kinds.look),
                seat: number(&|life| life.kinds.seat),
                shoulders: number(&|life| life.kinds.shoulders),
                elbow: number(&|life| life.kinds.elbow),
                sit_up: number(&|life| life.kinds.sit_up),
            },
            small: 1.0,
            stands: Carries::mix(parts.clone().map(|(life, share)| (&life.stands, share))),
            limbs: Liveness {
                foot: number(&|life| life.limbs.foot),
                knee: number(&|life| life.limbs.knee),
            },
            cadence: Some([0, 1].map(|i| number(&|life| life.cadence(model)[i]))),
            low_share: Some(number(&Self::low_share)),
            deep: Some(number(&Self::deep)),
            home: Some(number(&|life| life.home(model))),
        }
    }

    /// Bend of the elbows for one degree of lean, where the elbows bend for it.
    pub(super) fn bend_per_lean(&self) -> Option<f64> {
        let bend = self.low.bend?;
        Some(Side::BOTH.iter().map(|&side| bend[side]).sum::<f64>() / 2.0)
    }
}
