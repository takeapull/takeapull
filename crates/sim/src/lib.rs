//! Simulated trainer and sensors for Take a Pull, so the engine and the
//! clients can be tested without hardware.
//!
//! The simulator sits behind the same device boundary as `ble`
//! ([`takeapull_core::device`]): each device takes [`Command`]s on one
//! channel and sends [`DeviceEvent`]s on another. It does not speak
//! Bluetooth; it plays a rider on a trainer like the Cycplus T2.
//!
//! - [`World`]: the model, with no I/O, on a clock of 100 ms ticks. Power
//!   follows the ERG target with the lag and noise of the T2's step test.
//!   Cadence wanders around the rider's cadence and rises in a sprint. Heart
//!   rate follows power slowly, and goes on rising for some seconds after a
//!   sprint.
//! - [`spawn`]: the model as a tokio task with a trainer and a heart-rate
//!   sensor, on tokio's clock. Under a paused tokio clock an hour-long ride
//!   runs in a fraction of a second.
//! - [`run_scaled`]: a runtime whose clock the simulator and the engine
//!   share, paced to run a set number of times faster than real time, so
//!   that a ride does not depend on how busy the machine is.
//! - [`Room`]: one or more riders whose devices are heard, linked and let go
//!   again as often as wanted, for whatever lives longer than a ride.
//! - [`Fault`]: what can be scripted, or put into a running [`Room`]: a
//!   sensor dropout, a link that drops, a device asleep, in use elsewhere or
//!   back under a new id, Bluetooth switched off, the rider stopping or
//!   slowing down, the trainer refusing control or ignoring commands.
//!
//! Everything random comes from [`SimConfig::seed`], so the same
//! configuration and the same commands at the same times give the same
//! readings.
//!
//! [`Command`]: takeapull_core::device::Command
//! [`DeviceEvent`]: takeapull_core::device::DeviceEvent

mod clock;
mod rng;
mod task;
mod world;

pub use clock::{PACE_STEP, run_scaled};
pub use task::{Faults, Room, Sim, SimLink, spawn};
pub use world::{
    CONNECT_DELAY, CONTROL_DELAY, CadenceSensor, Fault, MISSING_AFTER, NO_RESPONSE_AFTER, Output,
    RESPONSE_DELAY, Scripted, SimConfig, SimDevice, TICK, World,
};
