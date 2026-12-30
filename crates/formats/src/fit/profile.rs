//! The numbers from the FIT profile that the encoder writes: message
//! numbers, field numbers and enum values. Only what this crate uses.
//! `docs/fit.md` says what is known of their origin.

/// Global message numbers.
pub(super) mod mesg {
    pub const FILE_ID: u16 = 0;
    pub const SESSION: u16 = 18;
    pub const LAP: u16 = 19;
    pub const RECORD: u16 = 20;
    pub const EVENT: u16 = 21;
    pub const ACTIVITY: u16 = 34;
    pub const HRV: u16 = 78;
}

/// Field numbers shared by most messages.
pub(super) const MESSAGE_INDEX: u8 = 254;
pub(super) const TIMESTAMP: u8 = 253;

pub(super) mod file_id {
    pub const TYPE: u8 = 0;
    pub const MANUFACTURER: u8 = 1;
    pub const PRODUCT: u8 = 2;
    pub const TIME_CREATED: u8 = 4;
    pub const PRODUCT_NAME: u8 = 8;
}

pub(super) mod event {
    pub const EVENT: u8 = 0;
    pub const EVENT_TYPE: u8 = 1;
}

pub(super) mod record {
    pub const HEART_RATE: u8 = 3;
    pub const CADENCE: u8 = 4;
    /// Metres, scale 100.
    pub const DISTANCE: u8 = 5;
    /// Metres per second, scale 1000.
    pub const SPEED: u8 = 6;
    pub const POWER: u8 = 7;
}

pub(super) mod hrv {
    /// Five times between beats, in seconds, scale 1000.
    pub const TIME: u8 = 0;
}

pub(super) mod lap {
    pub const EVENT: u8 = 0;
    pub const EVENT_TYPE: u8 = 1;
    pub const START_TIME: u8 = 2;
    pub const TOTAL_ELAPSED_TIME: u8 = 7;
    pub const TOTAL_TIMER_TIME: u8 = 8;
    pub const TOTAL_DISTANCE: u8 = 9;
    pub const AVG_SPEED: u8 = 13;
    pub const MAX_SPEED: u8 = 14;
    pub const AVG_HEART_RATE: u8 = 15;
    pub const MAX_HEART_RATE: u8 = 16;
    pub const AVG_CADENCE: u8 = 17;
    pub const MAX_CADENCE: u8 = 18;
    pub const AVG_POWER: u8 = 19;
    pub const MAX_POWER: u8 = 20;
    pub const SPORT: u8 = 25;
    pub const SUB_SPORT: u8 = 39;
    pub const TOTAL_WORK: u8 = 41;
}

pub(super) mod session {
    pub const EVENT: u8 = 0;
    pub const EVENT_TYPE: u8 = 1;
    pub const START_TIME: u8 = 2;
    pub const SPORT: u8 = 5;
    pub const SUB_SPORT: u8 = 6;
    pub const TOTAL_ELAPSED_TIME: u8 = 7;
    pub const TOTAL_TIMER_TIME: u8 = 8;
    pub const TOTAL_DISTANCE: u8 = 9;
    pub const AVG_SPEED: u8 = 14;
    pub const MAX_SPEED: u8 = 15;
    pub const AVG_HEART_RATE: u8 = 16;
    pub const MAX_HEART_RATE: u8 = 17;
    pub const AVG_CADENCE: u8 = 18;
    pub const MAX_CADENCE: u8 = 19;
    pub const AVG_POWER: u8 = 20;
    pub const MAX_POWER: u8 = 21;
    pub const FIRST_LAP_INDEX: u8 = 25;
    pub const NUM_LAPS: u8 = 26;
    pub const TRIGGER: u8 = 28;
    pub const TOTAL_WORK: u8 = 48;
}

pub(super) mod activity {
    pub const TOTAL_TIMER_TIME: u8 = 0;
    pub const NUM_SESSIONS: u8 = 1;
    pub const TYPE: u8 = 2;
    pub const EVENT: u8 = 3;
    pub const EVENT_TYPE: u8 = 4;
}

/// Enum values.
pub(super) const FILE_ACTIVITY: u8 = 4;
pub(super) const MANUFACTURER_DEVELOPMENT: u16 = 255;
pub(super) const EVENT_TIMER: u8 = 0;
pub(super) const EVENT_SESSION: u8 = 8;
pub(super) const EVENT_LAP: u8 = 9;
pub(super) const EVENT_ACTIVITY: u8 = 26;
pub(super) const EVENT_TYPE_START: u8 = 0;
pub(super) const EVENT_TYPE_STOP: u8 = 1;
pub(super) const EVENT_TYPE_STOP_ALL: u8 = 4;
pub(super) const SPORT_CYCLING: u8 = 2;
pub(super) const SUB_SPORT_INDOOR_CYCLING: u8 = 6;
pub(super) const SESSION_TRIGGER_ACTIVITY_END: u8 = 0;
pub(super) const ACTIVITY_MANUAL: u8 = 0;

/// Seconds from the Unix epoch to the FIT epoch, 1989-12-31T00:00:00Z.
pub(super) const FIT_EPOCH_UNIX_S: u64 = 631_065_600;
/// FIT times below this are relative to device power-on, not absolute.
pub(super) const MIN_ABSOLUTE_TIME: u32 = 0x1000_0000;
