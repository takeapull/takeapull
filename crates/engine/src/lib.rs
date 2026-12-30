//! Workout engine for Take a Pull: the workout clock, the ERG control loop,
//! the recorder and the events that clients react to.
//!
//! ```text
//! ble | sim  ── DeviceEvent ──▶  Engine  ── Snapshot, EngineEvent ──▶  cli | gui
//!            ◀──── Command ────          ◀──────── UserCommand ───────
//! ```
//!
//! - [`Engine`]: the engine as a state machine with no I/O. It owns the
//!   workout clock, the targets sent to the trainer and the recorder, which
//!   writes one [`Sample`] a second and every [`Event`] to a
//!   [`SessionSink`].
//! - [`spawn`]: the engine on a tokio task, wired to the device channels;
//!   clients send [`UserCommand`]s and read [`EngineEvent`]s and
//!   [`Snapshot`]s.
//!
//! The engine knows a device only as a [`DeviceLink`]: the two channels of
//! the device boundary in [`takeapull_core::device`]. It depends on neither
//! Bluetooth nor the simulator, so whoever wants only the state machine
//! gets only that.
//!
//! What surrounds a ride is the `takeapull-ride` crate, which every client
//! calls: the check of a workout against the safety cap, finding, opening
//! and shutting down the devices, real or simulated, and wiring the engine
//! to them.
//!
//! [`Sample`]: takeapull_core::session::Sample
//! [`Event`]: takeapull_core::session::Event
//! [`SessionSink`]: takeapull_core::session::SessionSink

mod engine;
mod event;
mod legs;
mod run;
mod view;

pub use engine::{
    EASE_S, Engine, Input, LEAD_S, MAX_INTENSITY_PCT, MIN_INTENSITY_PCT, Output, PAUSE_SHARE,
    PEDAL_TIMEOUT, READING_HOLD, RideConfig, SENSOR_TIMEOUT, STALL_GRACE_S, STALL_REARM_RPM,
    STALL_RPM, STALL_S, WAITING_W, WallClock, system_clock,
};
pub use event::{CommandRefusal, EngineEvent, EventKind, RideState, RideSummary, UserCommand};
pub use run::{CLOCK_GAP, DeviceLink, EngineHandle, RideEnd, SNAPSHOT_EVERY, Sleepless, spawn};
pub use view::{DeviceView, ErgView, Metrics, ResumeBy, Snapshot, StepView};
