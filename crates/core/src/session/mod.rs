//! Sessions: what a ride recorded, in the shape of `session`, `setup`,
//! `stream` and `event` in `docs/dataset.md`.
//!
//! - [`Session`]: one `session` row, with the [`Setup`] and the prescription
//!   ([`WorkoutRecord`]) it was ridden against.
//! - [`Sample`]: one `stream` row, one per second of the session.
//! - [`Event`]: one `event` row: a pause, a skip, a sensor drop and so on.
//! - [`SessionTotals`]: the counts and metrics of a session, built from its
//!   samples and events. The engine and crash recovery use the same code,
//!   so a session closed after a crash has the same totals it would have had.
//! - [`SessionSummary`]: what the rows of a session add up to: histograms,
//!   the power curve, the sums behind the metrics and per-step results.
//!   Built a row at a time, merged across sessions, rebuilt from the
//!   stream.
//! - [`Held`]: how many sets of the plan were held, counted from the per-step
//!   results.
//! - [`SessionSink`]: where a recorder writes; [`MemorySink`] keeps it in
//!   memory for tests.

mod held;
mod rr;
mod sample;
mod sink;
mod summary;
mod totals;

use serde::{Deserialize, Serialize};

use crate::device::Details;
use crate::value::value_enum;
use crate::workout::{Category, Origin, Scaling, Step, Workout, WorkoutId};

pub use held::{Held, REST_PCT, REST_S, REST_TIMES, held, margin_w, seconds_held, sets, step_held};
pub use rr::RrRow;
pub use sample::{CsvError, Sample};
pub use sink::{MemorySink, Recorded, SessionSink};
pub use summary::{
    CURVE_DURATIONS_S, Histogram, MAX_CADENCE_RPM, MAX_HR_BPM, MAX_POWER_W, PowerCurve,
    SUMMARY_VERSION, SessionSummary, StepResult, WeightedSums, step_results,
};
pub use totals::SessionTotals;

value_enum! {
    /// How complete a donated session is.
    pub enum Tier ("tier", Later) {
        /// Prescription, streams and post-ride survey.
        Full = "full",
        /// Prescription and streams, no survey.
        Recorded = "recorded",
        /// An imported activity: streams only.
        History = "history",
    }
}

value_enum! {
    pub enum Sport ("sport", Later) {
        Cycling = "cycling",
    }
}

value_enum! {
    /// How the trainer was driven.
    pub enum Mode ("mode", Later) {
        Erg = "erg",
        Resistance = "resistance",
        Slope = "slope",
        Free = "free",
    }
}

value_enum! {
    /// Why a session ended.
    pub enum EndReason ("end reason", Later) {
        /// The workout clock reached the end of the workout, with or
        /// without skipped steps. Whether every step was played is
        /// [`Session::completed`].
        Completed = "completed",
        /// The rider ended it before the end of the workout.
        StoppedEarly = "stopped_early",
        /// The rider rode on past the end of the workout.
        Extended = "extended",
        /// It ended while the trainer was lost.
        DeviceLost = "device_lost",
        /// The app stopped without ending it, for example in a crash. Set
        /// when an unfinished session is closed on the next start.
        AppClosed = "app_closed",
    }
}

value_enum! {
    /// What the rider says ended a session early, or got in the way of it.
    pub enum StopReason ("stop reason") {
        TooHard = "too_hard",
        /// The same would have gone well on another day.
        OffDay = "off_day",
        Time = "time",
        Unwell = "unwell",
        Equipment = "equipment",
        Other = "other",
    }
}

value_enum! {
    /// Where a session came from.
    pub enum Source ("session source", Later) {
        /// Recorded by the app on a real trainer.
        Native = "native",
        ImportFit = "import_fit",
        ImportGoldencheetah = "import_goldencheetah",
        GoldencheetahOpendata = "goldencheetah_opendata",
        /// Recorded by the app against its simulated trainer. For testing
        /// only; never donated.
        Simulator = "simulator",
    }
}

value_enum! {
    /// What an [`Event`] is.
    pub enum EventType ("event type", Later) {
        Pause = "pause",
        Resume = "resume",
        IntensityChange = "intensity_change",
        StepSkip = "step_skip",
        StepExtend = "step_extend",
        ErgOff = "erg_off",
        ErgOn = "erg_on",
        ModeChange = "mode_change",
        ErgStall = "erg_stall",
        SensorDrop = "sensor_drop",
        SensorReconnect = "sensor_reconnect",
        Calibration = "calibration",
        IntervalRpe = "interval_rpe",
        Stop = "stop",
        /// A power target outside what the trainer accepts, or above the
        /// app's safety cap, was replaced by the nearest one allowed.
        TargetClamp = "target_clamp",
        /// The computer slept, and nothing was measured meanwhile.
        ClockGap = "clock_gap",
    }
}

value_enum! {
    /// Why a session paused: the `ref` of a `pause` event.
    pub enum PauseCause ("pause cause") {
        /// The rider paused.
        Manual = "manual",
        /// No pedalling for 3 s.
        NoPedaling = "no_pedaling",
        /// The link to the trainer dropped.
        TrainerLost = "trainer_lost",
    }
}

value_enum! {
    /// A device whose readings can drop: the `ref` of `sensor_drop` and
    /// `sensor_reconnect` events.
    pub enum Sensor ("sensor") {
        Trainer = "trainer",
        HeartRate = "heart_rate",
    }
}

value_enum! {
    /// How the app talks to the trainer.
    pub enum ControlProtocol ("control protocol", Later) {
        Ftms = "ftms",
        WahooExt = "wahoo_ext",
        TacxFecBle = "tacx_fec_ble",
        AntFec = "ant_fec",
        None = "none",
    }
}

value_enum! {
    /// Where the primary power reading comes from.
    pub enum PowerSource ("power source", Later) {
        Trainer = "trainer",
        Crank = "crank",
        Spider = "spider",
        PedalsDual = "pedals_dual",
        PedalsSingle = "pedals_single",
        Hub = "hub",
        Virtual = "virtual",
    }
}

value_enum! {
    pub enum CadenceSource ("cadence source", Later) {
        TrainerEstimate = "trainer_estimate",
        Sensor = "sensor",
        PowerMeter = "power_meter",
    }
}

value_enum! {
    pub enum OsFamily ("OS family", Later) {
        Linux = "linux",
        Macos = "macos",
        Windows = "windows",
        Android = "android",
        Ios = "ios",
    }
}

impl OsFamily {
    /// The OS this binary was built for, if it is one of the schema's.
    pub fn current() -> Option<Self> {
        match std::env::consts::OS {
            "linux" => Some(Self::Linux),
            "macos" => Some(Self::Macos),
            "windows" => Some(Self::Windows),
            "android" => Some(Self::Android),
            "ios" => Some(Self::Ios),
            _ => None,
        }
    }
}

value_enum! {
    /// Where an FTP comes from.
    pub enum FtpSource ("FTP source", Later) {
        RampTest = "ramp_test",
        Test20min = "test_20min",
        Test8min = "test_8min",
        LongTest = "long_test",
        Lab = "lab",
        Estimated = "estimated",
        /// The rider said it, and nobody asked where he has it from.
        Manual = "manual",
        /// The value the app begins with. The rider has not changed it.
        AppDefault = "app_default",
    }
}

value_enum! {
    /// Where the rider took the workout from.
    pub enum Choice ("choice", Later) {
        /// It was in front because it was planned for that day.
        Planned = "planned",
        /// It was in front for another reason.
        Front = "front",
        /// It was offered beside the one in front.
        Alternative = "alternative",
        Library = "library",
        /// A workout of the rider's own: its file was just opened in the
        /// window, or named on the command line.
        File = "file",
    }
}

impl Choice {
    /// For a workout that was named on the command line.
    pub fn named(origin: Origin) -> Self {
        match origin {
            Origin::OpenLibrary => Self::Library,
            _ => Self::File,
        }
    }
}

value_enum! {
    /// Why a workout was in front of the others offered.
    pub enum FrontReason ("front reason", Later) {
        PlannedToday = "planned_today",
        /// Nothing was planned for that day, and this one for a later day.
        PlannedLater = "planned_later",
        /// Nothing was planned.
        LastRidden = "last_ridden",
        /// Nothing was planned, and nothing ridden yet.
        FirstRide = "first_ride",
    }
}

/// What only the app around a ride knows of it: the rider, and how he came to
/// this workout. Everything is optional: a missing value is null.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Background {
    pub ftp_source: Option<FtpSource>,
    /// Maximum heart rate, in bpm, if the rider has set it.
    pub max_hr: Option<u32>,
    pub scheduled: Option<bool>,
    pub recommended_by: Option<String>,
    /// The one in front first.
    pub candidate_workout_ids: Option<Vec<WorkoutId>>,
    /// From 1; `None` when it was not among them.
    pub chosen_rank: Option<u32>,
    pub choice: Option<Choice>,
    pub front_reason: Option<FrontReason>,
}

/// The part of a `setup` row the app knows at this stage. Everything is
/// optional: a missing value is null. Never a device name, address or
/// serial number.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Setup {
    /// From the Device Information Service.
    pub trainer_make: Option<String>,
    pub trainer_model: Option<String>,
    pub trainer_firmware: Option<String>,
    pub trainer_hardware: Option<String>,
    pub hr_make: Option<String>,
    pub hr_model: Option<String>,
    pub hr_firmware: Option<String>,
    pub hr_hardware: Option<String>,
    pub control_protocol: Option<ControlProtocol>,
    pub power_source: Option<PowerSource>,
    pub cadence_source: Option<CadenceSource>,
    pub indoor: Option<bool>,
    pub source_app: Option<String>,
    pub source_app_version: Option<String>,
    pub os_family: Option<OsFamily>,
}

impl Setup {
    /// What the trainer or the heart-rate sensor says of its make.
    pub fn set_details(&mut self, sensor: Sensor, own: Details) {
        let (make, model, firmware, hardware) = match sensor {
            Sensor::Trainer => (
                &mut self.trainer_make,
                &mut self.trainer_model,
                &mut self.trainer_firmware,
                &mut self.trainer_hardware,
            ),
            Sensor::HeartRate => (
                &mut self.hr_make,
                &mut self.hr_model,
                &mut self.hr_firmware,
                &mut self.hr_hardware,
            ),
        };
        (*make, *model) = (own.make, own.model);
        (*firmware, *hardware) = (own.firmware, own.hardware);
    }
}

/// One step of the prescription as recorded with a session: a
/// `workout_step` row without the workout ID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepRecord {
    pub step_index: u32,
    #[serde(flatten)]
    pub step: Step,
}

/// The prescription a session was ridden against: a `workout` row with its
/// steps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkoutRecord {
    pub workout_id: WorkoutId,
    pub origin: Origin,
    pub generator: Option<String>,
    /// Only for open-library workouts, as the schema says; a name from the
    /// rider's own file is free text and is not recorded.
    pub name: Option<String>,
    pub category: Option<Category>,
    pub planned_duration_s: u32,
    /// For `ftp_used_w` at 100 % intensity scaling.
    pub planned_intensity: Option<f64>,
    pub planned_load: Option<f64>,
    pub steps: Vec<StepRecord>,
}

impl WorkoutRecord {
    /// The record of `workout`, with planned metrics for `ftp_w`.
    pub fn new(workout: &Workout, ftp_w: u32) -> Self {
        let planned = workout.planned(Scaling::new(ftp_w));
        Self {
            workout_id: workout.id(),
            origin: workout.origin,
            generator: None,
            name: if workout.origin == Origin::OpenLibrary {
                workout.name.clone()
            } else {
                None
            },
            category: workout.category,
            planned_duration_s: planned.duration_s,
            planned_intensity: planned.intensity,
            planned_load: planned.load,
            steps: workout
                .steps
                .iter()
                .enumerate()
                .map(|(i, step)| StepRecord {
                    step_index: u32::try_from(i).unwrap_or(u32::MAX),
                    step: step.clone(),
                })
                .collect(),
        }
    }

    /// The workout back, to replay or to compute totals. Without
    /// description; with the name only if it was recorded.
    pub fn to_workout(&self) -> Workout {
        Workout {
            name: self.name.clone(),
            description: None,
            category: self.category,
            origin: self.origin,
            steps: self.steps.iter().map(|s| s.step.clone()).collect(),
        }
    }
}

/// The version of the schema that sessions are recorded in. It goes up with a
/// release that changes a recorded field or what one means, and
/// `docs/dataset.md` says what each number changed.
pub const SCHEMA_VERSION: u32 = 1;

/// The `quality_flags` value of a session with a `clock_gap` event.
pub const CLOCK_GAPS: &str = "clock_gaps";

/// When a session started, by the clock on the wall. In the local session
/// file these are real; the date is shifted before a donation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartTime {
    /// RFC 3339, in UTC, to the second. Local only: never donated.
    pub started_at: String,
    /// Local calendar date, `YYYY-MM-DD`.
    pub date: String,
    /// ISO 8601 weekday of `date`: 1 is Monday, 7 is Sunday.
    pub weekday: u8,
    /// Local hour of the start, 0 to 23.
    pub local_hour: u8,
}

/// One `session` row, with its setup and prescription. Written when the
/// session starts, with the fields that only the end can fill left empty,
/// and written again when it ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// [`SCHEMA_VERSION`] when it was recorded; 0 in a file that has none.
    #[serde(default)]
    pub schema_version: u32,
    pub session_id: String,
    pub athlete_id: Option<String>,
    /// `None` for free rides.
    pub workout_id: Option<WorkoutId>,
    pub tier: Tier,
    /// See [`StartTime::started_at`].
    pub started_at: Option<String>,
    pub date: Option<String>,
    pub weekday: Option<u8>,
    pub local_hour: Option<u8>,
    pub sport: Sport,
    pub mode: Mode,
    pub ftp_used_w: Option<u32>,
    #[serde(flatten)]
    pub background: Background,
    /// The scaling chosen before the start. Changes during the ride are
    /// `intensity_change` events.
    pub intensity_scale_pct: Option<u32>,
    /// So many seconds before a step with a higher target the trainer was
    /// asked for it; 0 if that came with the step.
    #[serde(default)]
    pub target_lead_s: u32,
    pub planned_duration_s: Option<u32>,
    /// Seconds from start to end, pauses included: the number of samples.
    pub elapsed_s: Option<u32>,
    /// Seconds outside pauses in which the rider pedalled.
    pub pedaling_s: Option<u32>,
    /// The ride reached the end of the workout and no step was skipped.
    pub completed: Option<bool>,
    pub completion_fraction: Option<f64>,
    pub end_reason: Option<EndReason>,
    pub pause_count: Option<u32>,
    pub pause_total_s: Option<u32>,
    pub intensity_change_count: Option<u32>,
    pub skipped_step_count: Option<u32>,
    pub erg_stall_count: Option<u32>,
    pub sensor_drop_count: Option<u32>,
    pub sensor_drop_total_s: Option<u32>,
    pub plan_id: Option<String>,
    pub plan_week: Option<u32>,
    pub plan_day: Option<u32>,
    pub source: Source,
    pub content_hash: Option<String>,
    pub quality_flags: Option<Vec<String>>,
    pub setup: Setup,
    /// `None` for free rides.
    pub workout: Option<WorkoutRecord>,
}

impl Session {
    /// A session about to start: what is known before the first second.
    /// `scaling` is the FTP and the intensity scaling chosen before the
    /// start.
    pub fn starting(
        session_id: impl Into<String>,
        workout: &Workout,
        scaling: Scaling,
        source: Source,
        setup: Setup,
    ) -> Self {
        let record = WorkoutRecord::new(workout, scaling.ftp_w);
        Self {
            schema_version: SCHEMA_VERSION,
            session_id: session_id.into(),
            athlete_id: None,
            workout_id: Some(record.workout_id),
            tier: Tier::Recorded,
            started_at: None,
            date: None,
            weekday: None,
            local_hour: None,
            sport: Sport::Cycling,
            mode: Mode::Erg,
            ftp_used_w: Some(scaling.ftp_w),
            background: Background::default(),
            intensity_scale_pct: Some(scaling.intensity_scale_pct),
            target_lead_s: 0,
            planned_duration_s: Some(record.planned_duration_s),
            elapsed_s: None,
            pedaling_s: None,
            completed: None,
            completion_fraction: None,
            end_reason: None,
            pause_count: None,
            pause_total_s: None,
            intensity_change_count: None,
            skipped_step_count: None,
            erg_stall_count: None,
            sensor_drop_count: None,
            sensor_drop_total_s: None,
            plan_id: None,
            plan_week: None,
            plan_day: None,
            source,
            content_hash: None,
            quality_flags: None,
            setup,
            workout: Some(record),
        }
    }

    /// Sets the wall-clock fields.
    pub fn set_start_time(&mut self, start: &StartTime) {
        self.started_at = Some(start.started_at.clone());
        self.date = Some(start.date.clone());
        self.weekday = Some(start.weekday);
        self.local_hour = Some(start.local_hour);
    }

    /// Seconds outside pauses. `None` while the session is recorded.
    pub fn riding_s(&self) -> Option<u32> {
        let paused = self.pause_total_s.unwrap_or(0);
        Some(self.elapsed_s?.saturating_sub(paused))
    }

    /// Whether the session was ended, or closed after a crash.
    pub fn is_finished(&self) -> bool {
        self.end_reason.is_some()
    }
}

/// One `event` row. What `value_from`, `value_to` and `ref` hold depends on
/// the type; the constructors below are the only way the app makes events,
/// and `docs/dataset.md` lists the meaning of each.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Session second in which it happened.
    pub t_s: u32,
    #[serde(rename = "type")]
    pub kind: EventType,
    pub value_from: Option<f64>,
    pub value_to: Option<f64>,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
}

impl Event {
    fn new(t_s: u32, kind: EventType) -> Self {
        Self {
            t_s,
            kind,
            value_from: None,
            value_to: None,
            reference: None,
        }
    }

    fn values(mut self, from: Option<f64>, to: Option<f64>) -> Self {
        self.value_from = from;
        self.value_to = to;
        self
    }

    fn with_ref(mut self, reference: &str) -> Self {
        self.reference = Some(reference.to_owned());
        self
    }

    /// `ref`: the cause.
    pub fn pause(t_s: u32, cause: PauseCause) -> Self {
        Self::new(t_s, EventType::Pause).with_ref(cause.as_str())
    }

    /// `value_from`: how long the pause lasted, in seconds. `ref`: the
    /// cause of the pause that ends.
    pub fn resume(t_s: u32, cause: PauseCause, paused_s: u32) -> Self {
        Self::new(t_s, EventType::Resume)
            .values(Some(f64::from(paused_s)), None)
            .with_ref(cause.as_str())
    }

    /// Intensity scaling before and after, in percent.
    pub fn intensity_change(t_s: u32, from_pct: u32, to_pct: u32) -> Self {
        Self::new(t_s, EventType::IntensityChange)
            .values(Some(f64::from(from_pct)), Some(f64::from(to_pct)))
    }

    /// The step left and the step started; `to` is `None` when the skipped
    /// step was the last.
    pub fn step_skip(t_s: u32, from_step: u32, to_step: Option<u32>) -> Self {
        Self::new(t_s, EventType::StepSkip)
            .values(Some(f64::from(from_step)), to_step.map(f64::from))
    }

    /// `value_from`: the last power target, in watts, if there was one.
    pub fn erg_off(t_s: u32, last_target_w: Option<u16>) -> Self {
        Self::new(t_s, EventType::ErgOff).values(last_target_w.map(f64::from), None)
    }

    /// `value_to`: the new power target, in watts.
    pub fn erg_on(t_s: u32, target_w: u16) -> Self {
        Self::new(t_s, EventType::ErgOn).values(None, Some(f64::from(target_w)))
    }

    /// `value_from`: the power target, in watts. `value_to`: cadence, in
    /// rpm, when the stall was noticed.
    pub fn erg_stall(t_s: u32, target_w: u16, cadence_rpm: f64) -> Self {
        Self::new(t_s, EventType::ErgStall).values(Some(f64::from(target_w)), Some(cadence_rpm))
    }

    /// `ref`: which device stopped sending readings.
    pub fn sensor_drop(t_s: u32, sensor: Sensor) -> Self {
        Self::new(t_s, EventType::SensorDrop).with_ref(sensor.as_str())
    }

    /// `value_from`: how long the readings were missing, in seconds.
    /// `ref`: which device.
    pub fn sensor_reconnect(t_s: u32, sensor: Sensor, dropped_s: u32) -> Self {
        Self::new(t_s, EventType::SensorReconnect)
            .values(Some(f64::from(dropped_s)), None)
            .with_ref(sensor.as_str())
    }

    /// The end of the session. `ref`: the end reason.
    pub fn stop(t_s: u32, reason: EndReason) -> Self {
        Self::new(t_s, EventType::Stop).with_ref(reason.as_str())
    }

    /// The target asked for and the target sent, in watts.
    pub fn target_clamp(t_s: u32, requested_w: u16, applied_w: u16) -> Self {
        Self::new(t_s, EventType::TargetClamp)
            .values(Some(f64::from(requested_w)), Some(f64::from(applied_w)))
    }

    /// `value_from`: how long nothing was measured, in seconds. `value_to`:
    /// how many of these seconds have a row all the same, because the clock
    /// of the ride went on.
    pub fn clock_gap(t_s: u32, length_s: u32, rows_s: u32) -> Self {
        Self::new(t_s, EventType::ClockGap)
            .values(Some(f64::from(length_s)), Some(f64::from(rows_s)))
    }

    /// The pause cause in `ref`, for `pause` and `resume` events.
    pub fn pause_cause(&self) -> Option<PauseCause> {
        self.reference.as_deref()?.parse().ok()
    }

    /// The device in `ref`, for `sensor_drop` and `sensor_reconnect`.
    pub fn sensor(&self) -> Option<Sensor> {
        self.reference.as_deref()?.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workout::{StepRole, TargetKind};

    fn workout() -> Workout {
        let mut w = Workout::new(Origin::ImportedZwo);
        w.name = Some("My secret plan".into());
        w.push(Step::steady(StepRole::Work, 60, TargetKind::PctFtp, 90.0))
            .push(Step::free(StepRole::Cooldown, 30));
        w
    }

    #[test]
    fn events_serialise_with_dataset_names() {
        let event = Event::pause(42, PauseCause::NoPedaling);
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::json!({
                "t_s": 42,
                "type": "pause",
                "value_from": null,
                "value_to": null,
                "ref": "no_pedaling",
            })
        );
        let back: Event = serde_json::from_value(serde_json::to_value(&event).unwrap()).unwrap();
        assert_eq!(back, event);
        assert_eq!(back.pause_cause(), Some(PauseCause::NoPedaling));

        let skip = Event::step_skip(10, 3, None);
        assert_eq!(skip.value_from, Some(3.0));
        assert_eq!(skip.value_to, None);
        let clamp = Event::target_clamp(5, 2500, 2000);
        assert_eq!(
            serde_json::to_value(&clamp).unwrap()["type"],
            "target_clamp"
        );
        assert_eq!(
            Event::sensor_reconnect(9, Sensor::HeartRate, 4).sensor(),
            Some(Sensor::HeartRate)
        );
    }

    #[test]
    fn starting_session_has_prescription_and_no_end() {
        let w = workout();
        let s = Session::starting(
            "id",
            &w,
            Scaling::new(250).with_intensity_scale(95),
            Source::Simulator,
            Setup::default(),
        );
        assert_eq!(s.workout_id, Some(w.id()));
        assert_eq!(s.planned_duration_s, Some(90));
        assert_eq!(s.intensity_scale_pct, Some(95));
        assert!(!s.is_finished());
        // As text, where a field that is there twice would show.
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Session>(&text).unwrap(), s);
        let record = s.workout.as_ref().unwrap();
        // A name from the rider's own file is free text: not recorded.
        assert_eq!(record.name, None);
        assert_eq!(record.steps[1].step_index, 1);
        assert_eq!(record.to_workout().steps, w.steps);
        assert_eq!(record.to_workout().id(), w.id());

        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["source"], "simulator");
        assert_eq!(json["tier"], "recorded");
        assert_eq!(json["end_reason"], serde_json::Value::Null);
        assert_eq!(json["workout"]["steps"][0]["kind"], "steady");
        assert_eq!(json["workout"]["steps"][0]["step_index"], 0);
        let back: Session = serde_json::from_value(json).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn open_library_names_are_kept() {
        let mut w = workout();
        w.origin = Origin::OpenLibrary;
        assert_eq!(
            WorkoutRecord::new(&w, 200).name.as_deref(),
            Some("My secret plan")
        );
    }
}
