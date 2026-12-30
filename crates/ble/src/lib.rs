//! Bluetooth LE transport for Take a Pull: Fitness Machine (FTMS), Cycling
//! Power, Heart Rate and Cycling Speed and Cadence. Protocol bytes never
//! leave this crate.
//!
//! - [`gatt`]: assigned numbers and names of known UUIDs.
//! - [`decode`]: pure decoders for characteristic values.
//! - [`probe`]: read-only scan and GATT inspection, for the hardware bench.
//! - [`control_point`]: Fitness Machine Control Point requests and
//!   responses.
//! - [`controller`]: FTMS trainer control as a state machine without I/O.
//! - [`device`]: trainers and heart-rate straps as tokio tasks behind the
//!   device boundary.
//! - [`readings`]: notifications and read values as readings and
//!   capabilities of the device boundary.
//! - [`search`]: telling the wanted device from the others nearby, also
//!   when its id has changed, and what a scan saw.
//! - [`survey`]: what a trainer offers and how it answers, in our own words.
//! - [`memory`]: a trainer link without a radio, for a simulated trainer.
//! - [`unit_number`]: what may tell one unit of a model from the next.

mod adapter;
mod aside;
pub mod control_point;
pub mod controller;
pub mod decode;
mod details;
pub mod device;
pub mod gatt;
pub mod memory;
pub mod probe;
pub mod readings;
mod role;
pub mod search;
pub mod survey;
pub mod unit_number;

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_is_logged() {
        assert_eq!(log::STATIC_MAX_LEVEL, log::LevelFilter::Off);
    }
}
