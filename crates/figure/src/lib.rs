//! The moving rider of Take a Pull: where every bone of a rider is, for any riding pose and any moment of a ride.
//!
//! A pose is data: a set of numbers for the trunk, the feet, the elbows and the grip, each a [`Wave`] over one turn of
//! the cranks. Four modules make motion of it.
//!
//! - [`solver`] turns the numbers of a pose at one moment into the moves of about 110 bones. It keeps the contacts
//!   exact: shoe on pedal, hand on bar, seat on saddle.
//! - [`live`] makes a pose alive. It gives the pose of one moment as a pure function of a seed, the time and four numbers
//!   from the app: turns of the crank, breaths, cadence and effort.
//! - [`change`] brings the living rider from one riding pose to another: a plan, made once when a pose is called for, and
//!   a pure function of time.
//! - [`take`] runs a rider over many frames, for tests, tuning and films.
//!
//! The crate knows nothing of a screen. It has no input or output, keeps nothing between two calls and allocates nothing
//! while a frame is made; only the plan of a change takes some memory, once for a call.
//!
//! [`data`] has the numbers of the two riders of the app built in. Their meshes and skeletons are in `assets/scene` of the
//! repository, and `docs/figure.md` there says how the motion was found and where its limits are.
//!
//! # Space and signs
//!
//! Metres, X ahead, Y to the rider's left, Z up, the bottom bracket is 0. The numbers of a pose are millimetres and
//! degrees, as in the data files; the angle of the crank is in radians: right pedal ahead 0, down a quarter turn later.
//! The left leg and the left arm go by their own crank, half a turn on. [`Angles`] says which way a turn goes.
//!
//! # A frame
//!
//! ```
//! use takeapull_figure::live::{self, Input, Seed};
//! use takeapull_figure::{Pose, Trunk, data, solver};
//!
//! # fn main() -> Result<(), takeapull_figure::Error> {
//! // once
//! let rider = data::rider("her")?;
//! let model = data::model()?;
//!
//! // when the shares of the poses change
//! let pose = Pose::mix(&[(rider.pose("hoods")?, 0.7), (rider.pose("drops")?, 0.3)])?;
//! let life = model.life("her", &[("hoods", 0.7), ("drops", 0.3)])?;
//!
//! // each frame
//! let input = Input { seconds: 12.0, turns: 17.6, breaths: 6.2, cadence: 88.0, effort: 0.8 };
//! let now = live::frame(&model, &life, &pose, Seed(1905), &input);
//! let moves = solver::solve(&rider.body, &now);
//! let head = moves[Trunk::Head].transform_point3(rider.body.trunk[Trunk::Head as usize]);
//! assert!(head.z > 1.0);
//! # Ok(())
//! # }
//! ```
//!
//! # A change of pose
//!
//! ```
//! use takeapull_figure::change::{Position, Riding};
//! use takeapull_figure::live::{Input, Seed};
//! use takeapull_figure::{data, solver};
//!
//! # fn main() -> Result<(), takeapull_figure::Error> {
//! let (rider, model) = (data::rider("him")?, data::model()?);
//! let positions = data::positions("him", &rider, &model)?;
//! let input = |seconds: f64| Input {
//!     seconds,
//!     turns: seconds * 88.0 / 60.0,
//!     breaths: seconds * 0.5,
//!     cadence: 88.0,
//!     effort: 0.8,
//! };
//!
//! let mut riding = Riding::new(Position::Hoods);
//! riding.call(&positions, &model, Seed(1877), Position::Standing, &input(10.0));
//!
//! // each frame
//! let now = input(12.0);
//! riding.go_on(&positions, &model, Seed(1877), &now);
//! let (moment, state) = positions.frame(&model, riding.plan(), Seed(1877), &now);
//! let moves = solver::solve(&rider.body, &moment);
//! # let _ = (moves, state);
//! # Ok(())
//! # }
//! ```

#![warn(missing_docs)]

pub mod body;
mod bone;
pub mod change;
pub mod data;
mod geometry;
pub mod hands;
pub mod live;
mod mode;
pub mod pose;
pub mod solver;
pub mod take;
mod wave;

pub use body::Body;
pub use bone::{Bone, FINGERS, Limb, Moves, Side, Sides, Trunk};
pub use glam;
pub use mode::Mode;
pub use pose::{Angles, Moment, Pose};
pub use wave::{Phase, Wave};

use hands::Fingers;
use pose::{Collar, Hair, Posture, Stands, Swell};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::fmt;

/// A rider: the body and the poses with their grips.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "RiderFile")]
pub struct Rider {
    /// The body.
    pub body: Body,
    /// The poses by name, each with its grips.
    pub poses: BTreeMap<String, Pose>,
    /// The fingers of a hand in the air, close together and lightly bent: the grip `open`, which no pose holds. None
    /// where the data does not have it.
    pub open: Option<Sides<Fingers>>,
}

#[derive(Deserialize)]
struct RiderFile {
    body: Body,
    grips: hands::Grips,
    poses: BTreeMap<String, pose::PoseFile>,
}

impl TryFrom<RiderFile> for Rider {
    type Error = Error;

    fn try_from(file: RiderFile) -> Result<Self, Error> {
        let RiderFile { body, grips, poses } = file;
        let open = grips.get("open").map(|hands| {
            Ok(Sides {
                right: hands.right.fingers()?,
                left: hands.left.fingers()?,
            })
        });
        let poses = poses
            .into_iter()
            .map(|(name, file)| match file.pose(&grips) {
                Ok(pose) => Ok((name, pose)),
                Err(e) => Err(Error::new(format!("pose {name:?}: {e}"))),
            });
        Ok(Self {
            body,
            poses: poses.collect::<Result<_, _>>()?,
            open: open.transpose()?,
        })
    }
}

impl Rider {
    /// One rider out of the texts of `body.json`, `grips.json` and `poses.json`, which hold all riders by name.
    ///
    /// # Errors
    ///
    /// If a text is not what the file should be, or the rider is not in it.
    pub fn from_json(who: &str, body: &str, grips: &str, poses: &str) -> Result<Self, Error> {
        fn of<T: for<'de> Deserialize<'de>>(who: &str, file: &str, text: &str) -> Result<T, Error> {
            let riders: Result<HashMap<String, T>, _> = serde_json::from_str(text);
            let mut riders = riders.map_err(|e| Error::new(format!("{file}: {e}")))?;
            let missing = || Error::new(format!("{file} has no rider {who:?}"));
            riders.remove(who).ok_or_else(missing)
        }
        RiderFile {
            body: of(who, "body.json", body)?,
            grips: of(who, "grips.json", grips)?,
            poses: of(who, "poses.json", poses)?,
        }
        .try_into()
    }

    /// A pose by its name.
    ///
    /// # Errors
    ///
    /// If the rider does not have it.
    pub fn pose(&self, name: &str) -> Result<&Pose, Error> {
        let pose = self.poses.get(name);
        pose.ok_or_else(|| Error::new(format!("the rider has no pose {name:?}")))
    }

    /// The bones that this rider has, in the order in which the solver makes them.
    pub fn bones(&self) -> impl Iterator<Item = Bone> {
        let tail = self.body.tail.is_some();
        Bone::all().filter(move |bone| tail || !matches!(bone, Bone::Tail1 | Bone::Tail2))
    }
}

/// What is wrong with the numbers of a rider.
#[derive(Clone, Debug)]
pub struct Error(String);

impl Error {
    fn new(what: impl Into<String>) -> Self {
        Self(what.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.0
    }
}
