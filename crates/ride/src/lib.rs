//! One ride of Take a Pull as every client runs it: the plan, the devices
//! and the engine, put together.
//!
//! ```text
//! cli | gui  ──▶  RidePlan, Connections, Ride  ──▶  engine
//!                               │
//!                               └──▶  ble | sim
//! ```
//!
//! - [`RidePlan`]: a workout checked against the rider's FTP, the intensity
//!   range and the safety cap.
//! - [`Connections`]: the trainer and the heart-rate sensor, real ones over
//!   Bluetooth or simulated ones, linked from the start of the app to its end
//!   and lent to one ride after another.
//! - [`Ride`]: the engine on its task, wired to the devices, with what a
//!   session says about its setup filled in.
//! - [`Recording`]: the ride being written down, beside all of that.
//! - [`Devices`]: the same devices without a ride, for a bench.
//! - [`awake`]: what keeps the computer awake under all of that.
//! - [`signals`]: what ends a program from outside, for whoever has a trainer.
//! - [`check`]: three guided minutes that tell whether a trainer works with the
//!   app.
//! - [`steps`]: how well a trainer followed a target.
//! - [`TraceFile`]: what the links do, for a hardware test.
//! - `in_memory`: two devices whose links are slow to close, for tests. Only with
//!   the feature of that name, which no program turns on.
//!
//! This is the composition layer. The engine (`takeapull-engine`) knows a
//! device only as a pair of channels and depends on neither Bluetooth nor
//! the simulator; this crate is where the three meet. What goes in and out
//! of a ride are the engine's own types: [`UserCommand`], [`EngineEvent`]
//! and [`Snapshot`].
//!
//! Clients hold no workout logic and no device handling. They parse what
//! the rider asked for, show what comes out and pass commands on: anything
//! the command line can do, a window can do the same way.
//!
//! [`UserCommand`]: takeapull_engine::UserCommand
//! [`EngineEvent`]: takeapull_engine::EngineEvent
//! [`Snapshot`]: takeapull_engine::Snapshot

// They panic when the terminal has been closed, and that would be the end of a
// ride: `takeapull_core::text::note` does not.
#![warn(clippy::print_stderr, clippy::print_stdout)]

pub mod awake;
pub mod check;
mod connections;
mod devices;
mod doubt;
#[cfg(any(test, feature = "in-memory"))]
pub mod in_memory;
mod recording;
mod ride;
pub mod signals;
pub mod steps;
mod trace;

pub use connections::{
    Connections, Known, LOOK_SETTLE, LinkState, Live, Looking, NEARBY, Nearby, SEARCH_FOR,
    SensorState, State, TAKE_AFTER,
};
pub use devices::{
    BLUETOOTH_READY_TIMEOUT, Closing, DeviceChoice, Devices, OpenError, OpenProgress,
    SHUTDOWN_WAIT, ShutdownError, Wanted,
};
pub use doubt::{Kept, Watched, in_doubt, turns_easily};
pub use recording::{Recording, WRITE_WAIT, Written};
pub use ride::{DEFAULT_MAX_TARGET_W, Ended, EngineFailed, PlanError, Ride, RidePlan, VERSION};
/// What the links write into a [`TraceFile`].
pub use takeapull_ble::device::TraceSender;
pub use trace::{TraceFile, TraceWriter};
