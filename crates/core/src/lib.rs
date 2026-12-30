//! Domain model of Take a Pull: workouts, sessions, power zones and metrics.
//!
//! UI-agnostic and permissively licensed, so other apps can build on it.
//!
//! - [`workout`]: workouts and steps, target resolution, `workout_id`,
//!   planned metrics.
//! - [`metrics`]: power metrics, live and over a whole series.
//! - [`zones`]: power zones.
//! - [`session`]: sessions, samples and events as recorded, and the sink a
//!   recorder writes to.
//! - [`text`]: text from a device or a file, made fit to be shown.
//! - [`device`]: the device boundary between trainers or sensors and the
//!   engine.

mod value;

pub mod device;
pub mod metrics;
pub mod session;
pub mod text;
pub mod workout;
pub mod zones;

pub use value::UnknownValue;
